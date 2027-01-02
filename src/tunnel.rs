//! Đường hầm chơi qua Internet bằng mã phòng.
//!
//! Renet vẫn gửi UDP như khi chơi trong LAN, nhưng gửi tới một cổng trên chính máy này; đường hầm chở
//! từng gói sang máy kia bằng QUIC của `iroh`, tự xuyên NAT hoặc đi nhờ relay công cộng. Mã phòng là
//! khóa công khai của chủ phòng, tạo mới mỗi lần mở; khóa bí mật chỉ nằm trong bộ nhớ.

use std::{
    net::{Ipv4Addr, UdpSocket},
    sync::{Arc, Mutex, PoisonError},
    thread::JoinHandle,
    time::Duration,
};

use bevy::prelude::*;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMap, RelayMode, RelayUrl,
    endpoint::{
        Builder, ConnectError, ConnectingError, Connection, ConnectionError, QuicTransportConfig,
        SendDatagramError, TransportErrorCode,
    },
};
use tokio::{
    net::TcpStream,
    sync::{Semaphore, oneshot},
    task::JoinSet,
    time::{sleep, timeout},
};

use crate::{net::PROTOCOL_ID, round::SLOTS};

/// Phải ngắn hơn 15 giây mà renet chờ, để báo được lý do thật.
const PATIENCE: Duration = Duration::from_secs(12);
/// Gói lớn nhất của netcode.
const PACKET: usize = 1400;
/// Rộng hơn số chỗ trong phòng: người rớt mạng vào lại được ngay, và phòng đầy thì renet tự từ chối.
const GUESTS: usize = 2 * SLOTS as usize;
/// Cảnh báo TLS "no application protocol": hai bên khác phiên bản game.
const WRONG_VERSION: u8 = 120;

pub const FULL: &str = "Phòng đã đầy.";
const OFFLINE: &str = "Chưa nối được Internet nên chưa có mã phòng, game vẫn đang thử.";

#[derive(Default)]
struct State {
    code: Option<EndpointId>,
    failure: Option<&'static str>,
}

type Shared = Arc<Mutex<State>>;

/// Bỏ tài nguyên này là đóng đường hầm.
#[derive(Resource)]
pub struct Tunnel {
    state: Shared,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Tunnel {
    /// Chở khách từ Internet vào cổng `port` của máy này, nhờ relay gần nhất trong `relays`.
    pub fn host(builder: Builder, relays: RelayMap, port: u16) -> std::io::Result<Self> {
        Self::dig(builder, relays, move |endpoint, state| {
            welcome(endpoint, state, port)
        })
    }

    /// Chở gói của `socket` tới phòng. `socket` phải nối sẵn với cổng của game.
    pub fn join(
        builder: Builder,
        room: impl Into<EndpointAddr>,
        socket: UdpSocket,
    ) -> std::io::Result<Self> {
        socket.set_nonblocking(true)?;
        let room = room.into();
        Self::dig(builder, RelayMap::empty(), move |endpoint, state| {
            visit(endpoint, state, room, socket)
        })
    }

    fn dig<F: Future<Output = ()>>(
        mut builder: Builder,
        relays: RelayMap,
        work: impl FnOnce(Endpoint, Shared) -> F + Send + 'static,
    ) -> std::io::Result<Self> {
        let state = Shared::default();
        let (stop, stopped) = oneshot::channel::<()>();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let shared = state.clone();
        let thread = std::thread::Builder::new()
            .name("tunnel".into())
            .spawn(move || {
                runtime.block_on(async {
                    builder = builder.transport_config(limits());
                    if let Some(relay) = nearest(&relays).await {
                        builder = builder.relay_mode(RelayMode::Custom(relay.into()));
                    }
                    let endpoint = match builder.alpns(vec![protocol()]).bind().await {
                        Ok(endpoint) => endpoint,
                        Err(error) => {
                            error!("Không mở được đường hầm: {error}");
                            return fail(&shared, "Máy này không cho game dùng mạng.");
                        }
                    };
                    tokio::select! {
                        () = work(endpoint.clone(), shared) => {}
                        // Chừa chút thời gian chở nốt lời chào tạm biệt của renet.
                        () = async { _ = stopped.await; sleep(Duration::from_millis(150)).await } => {}
                    }
                    _ = timeout(Duration::from_secs(2), endpoint.close()).await;
                });
            })?;
        Ok(Self {
            state,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    pub fn code(&self) -> Option<EndpointId> {
        lock(&self.state).code
    }

    pub fn failure(&self) -> Option<&'static str> {
        lock(&self.state).failure
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            _ = thread.join();
        }
    }
}

fn lock(state: &Shared) -> std::sync::MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn fail(state: &Shared, why: &'static str) {
    lock(state).failure = Some(why);
}

/// Mặc định bên kia mở được 100 luồng hai chiều mà game không bao giờ đọc, mỗi luồng giữ hơn 1 MB bộ nhớ.
fn limits() -> QuicTransportConfig {
    QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(0_u32.into())
        .stream_receive_window((PACKET as u32).into())
        .build()
}

/// Khác phiên bản thì bị từ chối ngay lúc bắt tay.
fn protocol() -> Vec<u8> {
    format!("ma-soi/{PROTOCOL_ID:x}").into_bytes()
}

/// Relay nào bắt tay TCP xong trước là gần nhất. iroh 1.7 tự chọn thì có mạng bị đưa từ Việt Nam sang
/// tận Mỹ: nó bỏ qua relay không trả lời phép đo UDP, dù relay ấy gần hơn nhiều.
async fn nearest(relays: &RelayMap) -> Option<RelayUrl> {
    let mut race = JoinSet::new();
    for url in relays.urls::<Vec<_>>() {
        race.spawn(async move {
            let port = url.port_or_known_default()?;
            TcpStream::connect((url.host_str()?, port)).await.ok()?;
            Some(url)
        });
    }
    timeout(Duration::from_secs(2), async {
        while let Some(finished) = race.join_next().await {
            if let Ok(Some(url)) = finished {
                return Some(url);
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
}

async fn welcome(endpoint: Endpoint, state: Shared, port: u16) {
    let announce = async {
        if timeout(PATIENCE, endpoint.online()).await.is_err() {
            fail(&state, OFFLINE);
            endpoint.online().await;
        }
        *lock(&state) = State {
            code: Some(endpoint.id()),
            failure: None,
        };
        std::future::pending::<()>().await;
    };
    let seats = Arc::new(Semaphore::new(GUESTS));
    let receive = async {
        while let Some(caller) = endpoint.accept().await {
            let Ok(seat) = seats.clone().try_acquire_owned() else {
                caller.refuse();
                continue;
            };
            tokio::spawn(async move {
                let _seat = seat;
                // Mỗi khách một cổng riêng, nên renet thấy họ như những máy khác nhau.
                if let Ok(connection) = caller.await
                    && let Ok(socket) = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await
                    && socket.connect((Ipv4Addr::LOCALHOST, port)).await.is_ok()
                {
                    carry(&connection, socket).await;
                }
            });
        }
    };
    tokio::select! {
        () = announce => {}
        () = receive => {}
    }
}

async fn visit(endpoint: Endpoint, state: Shared, room: EndpointAddr, socket: UdpSocket) {
    let why = match timeout(PATIENCE, endpoint.connect(room, &protocol())).await {
        Ok(Ok(connection)) => {
            if let Ok(socket) = tokio::net::UdpSocket::from_std(socket) {
                carry(&connection, socket).await;
            }
            "Mất kết nối với chủ phòng."
        }
        Ok(Err(error)) => explain(&error),
        // Không tới được cả relay thì lỗi ở mạng của máy này, không phải ở mã.
        Err(_) if timeout(Duration::ZERO, endpoint.online()).await.is_err() => {
            "Máy này chưa nối được Internet."
        }
        Err(_) => "Không tìm thấy phòng. Mã có thể đã cũ: mỗi lần mở phòng là một mã mới.",
    };
    fail(&state, why);
}

fn explain(error: &ConnectError) -> &'static str {
    if let ConnectError::Connecting {
        source:
            ConnectingError::ConnectionError {
                source: ConnectionError::ConnectionClosed(close),
                ..
            },
        ..
    } = error
    {
        if close.error_code == TransportErrorCode::crypto(WRONG_VERSION) {
            return "Chủ phòng dùng phiên bản game khác. Hai máy phải cùng phiên bản.";
        }
        if close.error_code == TransportErrorCode::CONNECTION_REFUSED {
            return FULL;
        }
    }
    "Không tìm thấy phòng. Mã sai, phòng đã đóng hoặc máy chưa có Internet."
}

/// Chở gói hai chiều cho tới khi mất kết nối.
async fn carry(connection: &Connection, socket: tokio::net::UdpSocket) {
    let socket = Arc::new(socket);
    let mut buffer = [0; PACKET];
    loop {
        tokio::select! {
            packet = connection.read_datagram() => match packet {
                Ok(packet) => _ = socket.send(&packet).await,
                Err(_) => return,
            },
            // Lỗi ở đây chỉ là cổng bên kia chưa mở hoặc vừa đóng, gói sau vẫn đi được.
            packet = socket.recv(&mut buffer) => if let Ok(size) = packet {
                send(connection, &buffer[..size]);
            },
            stream = connection.accept_uni() => {
                let Ok(mut stream) = stream else { return };
                let socket = socket.clone();
                tokio::spawn(timeout(PATIENCE, async move {
                    if let Ok(packet) = stream.read_to_end(PACKET).await {
                        _ = socket.send(&packet).await;
                    }
                }));
            }
        }
    }
}

/// Datagram của QUIC thường chỉ chứa được gần 1.200 byte, gói nào của renet to hơn thì đi bằng một luồng riêng.
fn send(connection: &Connection, packet: &[u8]) {
    let sent = connection.send_datagram(packet.to_vec().into());
    if let Err(SendDatagramError::TooLarge) = sent {
        let (connection, packet) = (connection.clone(), packet.to_vec());
        tokio::spawn(timeout(Duration::from_secs(1), async move {
            if let Ok(mut stream) = connection.open_uni().await {
                _ = stream.write_all(&packet).await;
                _ = stream.finish();
                _ = stream.stopped().await;
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::atomic::{AtomicUsize, Ordering::Relaxed},
        time::Instant,
    };

    use iroh::{SecretKey, endpoint::presets};

    use super::*;

    static ROUND: AtomicUsize = AtomicUsize::new(0);

    /// Một cổng đang trống trên máy này.
    fn port() -> u16 {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.local_addr().unwrap().port()
    }

    /// Không relay, không tra cứu: test này không đụng tới Internet.
    fn offline(port: u16) -> Builder {
        Endpoint::builder(presets::Minimal)
            .relay_mode(iroh::RelayMode::Disabled)
            .bind_addr((Ipv4Addr::LOCALHOST, port))
            .unwrap()
    }

    /// Cổng giả làm renet của chủ phòng: nhận gì trả nấy.
    fn echo() -> u16 {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = socket.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let mut buffer = [0; PACKET];
            while let Ok((size, from)) = socket.recv_from(&mut buffer) {
                _ = socket.send_to(&buffer[..size], from);
            }
        });
        port
    }

    /// Đường hầm của khách, kèm cổng mà renet của khách dùng.
    fn guest(builder: Builder, room: impl Into<EndpointAddr>) -> (Tunnel, UdpSocket) {
        let game = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mouth = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        mouth.connect(game.local_addr().unwrap()).unwrap();
        game.connect(mouth.local_addr().unwrap()).unwrap();
        game.set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        (Tunnel::join(builder, room, mouth).unwrap(), game)
    }

    /// Gửi lại tới khi gói quay về, như renet vẫn làm.
    fn bounce(game: &UdpSocket, size: usize) -> Duration {
        // Mỗi lần một nội dung, để không nhận nhầm gói gửi lại của lần trước.
        let round = ROUND.fetch_add(1, Relaxed);
        let packet: Vec<u8> = (0..size).map(|i| (i + round) as u8).collect();
        let mut buffer = [0; PACKET];
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(20) {
            let sent = Instant::now();
            game.send(&packet).unwrap();
            while let Ok(got) = game.recv(&mut buffer) {
                if buffer[..got] == packet {
                    return sent.elapsed();
                }
            }
        }
        panic!("gói {size} byte không quay về");
    }

    fn wait<T>(mut ready: impl FnMut() -> Option<T>) -> T {
        let started = Instant::now();
        loop {
            if let Some(value) = ready() {
                return value;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "chờ quá lâu");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn packets_of_every_size_cross_and_closing_the_room_is_noticed() {
        let (key, at) = (SecretKey::generate(), port());
        let room = EndpointAddr::new(key.public()).with_ip_addr((Ipv4Addr::LOCALHOST, at).into());
        let host = Tunnel::host(offline(at).secret_key(key), RelayMap::empty(), echo()).unwrap();
        let (first, game) = guest(offline(0), room.clone());
        let (second, other) = guest(offline(0), room);
        // Gói to nhất của netcode không vừa một datagram.
        for size in [1, 300, 1200, PACKET] {
            bounce(&game, size);
            bounce(&other, size);
        }
        assert_eq!((first.failure(), second.failure()), (None, None));
        drop(second);
        bounce(&game, 300);
        drop(host);
        assert_eq!(wait(|| first.failure()), "Mất kết nối với chủ phòng.");
    }

    /// Gói của game chỉ đi bằng datagram và luồng một chiều; luồng hai chiều chỉ để làm đầy bộ nhớ.
    #[tokio::test]
    async fn a_guest_cannot_pile_up_streams_nobody_reads() {
        let (key, at) = (SecretKey::generate(), port());
        let room = EndpointAddr::new(key.public()).with_ip_addr((Ipv4Addr::LOCALHOST, at).into());
        let _host = Tunnel::host(offline(at).secret_key(key), RelayMap::empty(), echo()).unwrap();
        let guest = offline(0).bind().await.unwrap();
        let connection = guest.connect(room, &protocol()).await.unwrap();
        let second = Duration::from_secs(1);
        assert!(timeout(second, connection.open_uni()).await.is_ok());
        assert!(timeout(second, connection.open_bi()).await.is_err());
    }

    #[tokio::test]
    async fn the_relay_that_answers_first_is_chosen() {
        let open = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let near = format!("http://{}", open.local_addr().unwrap());
        let closed = format!("http://127.0.0.1:{}", port());
        let relays = |urls: &[&String]| RelayMap::try_from_iter(urls.iter().map(|u| u.as_str()));
        let chosen = nearest(&relays(&[&closed, &near]).unwrap()).await;
        assert_eq!(chosen, Some(near.parse().unwrap()));
        assert_eq!(nearest(&relays(&[&closed]).unwrap()).await, None);
    }

    #[test]
    fn a_different_version_or_an_unknown_code_is_explained() {
        let (key, at) = (SecretKey::generate(), port());
        let room = EndpointAddr::new(key.public()).with_ip_addr((Ipv4Addr::LOCALHOST, at).into());
        let (lost, _game) = guest(offline(0), key.public());
        assert!(wait(|| lost.failure()).starts_with("Không tìm thấy phòng"));

        let old = offline(at)
            .secret_key(key)
            .alpns(vec![b"ma-soi/0".to_vec()]);
        std::thread::spawn(move || {
            let mut runtime = tokio::runtime::Builder::new_current_thread();
            let runtime = runtime.enable_all().build().unwrap();
            runtime.block_on(async {
                let old = old.bind().await.unwrap();
                while let Some(caller) = old.accept().await {
                    tokio::spawn(async { _ = caller.await });
                }
            });
        });
        let (stranger, _game) = guest(offline(0), room);
        assert!(wait(|| stranger.failure()).contains("phiên bản game khác"));
    }

    /// Cần Internet thật: `cargo test relay -- --ignored --nocapture`.
    #[test]
    #[ignore = "cần Internet"]
    fn a_code_works_through_the_public_relay() {
        let n0 = || Endpoint::builder(presets::N0);
        let started = Instant::now();
        let host = Tunnel::host(n0(), RelayMode::Default.relay_map(), echo()).unwrap();
        let code = wait(|| host.code());
        println!("có mã sau {:?}", started.elapsed());
        // Khách không có đường IP nào nên mọi gói phải qua relay.
        for (way, builder) in [("relay", n0().clear_ip_transports()), ("thẳng", n0())] {
            let started = Instant::now();
            let (_guest, game) = guest(builder, code);
            bounce(&game, 300);
            println!("{way}: gói đầu về sau {:?}", started.elapsed());
            std::thread::sleep(Duration::from_secs(2));
            for size in [300, PACKET] {
                let mut times: Vec<_> = (0..40).map(|_| bounce(&game, size)).collect();
                times.sort();
                println!(
                    "{way}, {size} byte: giữa {:?}, chậm nhất {:?}",
                    times[20], times[39]
                );
            }
        }
        drop(host);
        let (late, _game) = guest(n0(), code);
        let started = Instant::now();
        println!(
            "mã cũ: {} ({:?})",
            wait(|| late.failure()),
            started.elapsed()
        );
    }
}
