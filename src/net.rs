//! Chế độ chơi, giao thức mạng và kết nối.
//!
//! Server giữ toàn quyền: client chỉ gửi phím bấm và nhận lại trạng thái. Chơi một mình
//! dùng đúng luồng đó, tin nhắn được phát lại tại chỗ thay vì đi qua mạng.

use std::{
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    str::FromStr,
    time::SystemTime,
};

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use bevy_replicon_renet::{
    RenetChannelsExt, RenetClient, RenetServer,
    netcode::{
        ClientAuthentication, NetcodeClientTransport, NetcodeServerTransport, ServerAuthentication,
        ServerConfig,
    },
    renet::ConnectionConfig,
};
use iroh::{Endpoint, EndpointId, RelayMode, endpoint::presets};
use serde::{Deserialize, Serialize};

use crate::{
    avatar::{Aura, Avatar, Blood, Corpse, Form, Pose, Shade},
    round::{Role, Round, SLOTS},
    sound::Sound,
    tunnel::Tunnel,
};

const PORT: u16 = 7777;
/// Đổi khi giao thức thay đổi để bản cũ không vào nhầm phòng bản mới.
pub const PROTOCOL_ID: u64 = 0x3A50_1006;

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    #[default]
    Menu,
    Solo,
    Host,
    Join(Room),
}

/// Nơi chủ phòng đang chờ.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Room {
    Lan(Ipv4Addr),
    Code(EndpointId),
}

impl FromStr for Room {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let lan = text.parse().map(Self::Lan);
        lan.or_else(|_| text.to_lowercase().parse().map(Self::Code))
            .map_err(|_| ())
    }
}

/// Máy này có quyền quyết định luật chơi không (chơi một mình hoặc chủ phòng).
pub fn authority(mode: Res<Mode>) -> bool {
    matches!(*mode, Mode::Solo | Mode::Host)
}

/// Các hệ thống chỉ chạy trên máy có quyền quyết định, theo thứ tự này trong mỗi khung hình.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Server {
    Think,
    Act,
    Judge,
}

/// Phím đang giữ, gửi liên tục nên mất vài gói cũng không sao.
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug, Default)]
pub struct Input {
    /// Hướng đi trên mặt đất (x, z).
    pub direction: Vec2,
    pub run: bool,
    pub jump: bool,
}

/// Hành động bấm một lần. Số thực là góc nhìn quanh trục Y.
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug)]
pub enum Order {
    Strike(f32),
    Skill(f32),
    Tool(f32),
    Poison(f32),
    /// Bỏ phiếu lúc họp làng, tố cáo miệng vào lúc khác.
    Vote(u8),
    Ready,
    /// Hồn ma gây tiếng động cạnh người đang theo dõi.
    Haunt(u8),
}

/// Những gì chỉ riêng một người chơi được biết.
#[derive(Message, Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct You {
    /// `None` khi đã chết hoặc chưa có chỗ.
    pub slot: Option<u8>,
    pub role: Option<Role>,
    /// Đồng bọn, chỉ sói mới nhận được.
    pub pack: Vec<u8>,
    pub health: u8,
    pub shield: bool,
    pub stunned: bool,
    pub skill_ready: bool,
    pub tool_ready: bool,
    pub poison_ready: bool,
    /// Thợ săn đang được bắn phát cuối.
    pub last_shot: bool,
    /// Sói đã cắn mà chưa rửa máu.
    pub bloody: bool,
    /// Tiên tri đã soi ra ai là sói (`true`), ai không. Chỉ Tiên tri mới nhận được.
    pub seen: [Option<bool>; SLOTS as usize],
    /// Lá phiếu của chính mình.
    pub vote: Option<u8>,
}

#[derive(Message, Serialize, Deserialize, Clone, Debug)]
pub struct News(pub String);

pub fn plugin(app: &mut App) {
    // Thứ tự đăng ký phải giống nhau ở server và client.
    app.init_resource::<Mode>()
        .init_resource::<You>()
        .replicate::<Avatar>()
        .replicate::<Pose>()
        .replicate::<Form>()
        .replicate::<Aura>()
        .replicate::<Corpse>()
        .replicate::<Blood>()
        .replicate::<Shade>()
        .replicate::<Round>()
        .add_client_message::<Input>(Channel::Unreliable)
        .add_client_message::<Order>(Channel::Ordered)
        .add_server_message::<You>(Channel::Ordered)
        .add_server_message::<News>(Channel::Ordered)
        .add_server_message::<Sound>(Channel::Unordered)
        .configure_sets(
            Update,
            (Server::Think, Server::Act, Server::Judge)
                .chain()
                .run_if(authority),
        )
        .add_systems(PreUpdate, remember_you.after(ClientSystems::Receive));
}

fn remember_you(mut messages: MessageReader<You>, mut you: ResMut<You>) {
    if let Some(latest) = messages.read().last() {
        *you = latest.clone();
    }
}

/// Mở phòng (chủ phòng) hoặc gọi tới chủ phòng.
pub fn connect(world: &mut World, mode: Mode) -> Result {
    let channels = world.resource::<RepliconChannels>();
    let config = ConnectionConfig {
        server_channels_config: channels.server_configs(),
        client_channels_config: channels.client_configs(),
        ..default()
    };
    let current_time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?;
    match mode {
        Mode::Menu | Mode::Solo => {}
        Mode::Host => {
            let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT))?;
            let transport = NetcodeServerTransport::new(
                ServerConfig {
                    current_time,
                    max_clients: SLOTS as usize - 1,
                    protocol_id: PROTOCOL_ID,
                    authentication: ServerAuthentication::Unsecure,
                    public_addresses: default(),
                },
                socket,
            )?;
            // Cổng đã mở nên bạn bè trong LAN vẫn vào được dù đường hầm hỏng.
            world.insert_resource(Tunnel::host(
                Endpoint::builder(presets::N0),
                RelayMode::Default.relay_map(),
                PORT,
            )?);
            world.insert_resource(RenetServer::new(config));
            world.insert_resource(transport);
        }
        Mode::Join(room) => {
            let (socket, server_addr) = match room {
                Room::Lan(ip) => (
                    UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?,
                    SocketAddr::from((ip, PORT)),
                ),
                Room::Code(code) => {
                    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
                    let mouth = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
                    mouth.connect(socket.local_addr()?)?;
                    let server_addr = mouth.local_addr()?;
                    let tunnel = Tunnel::join(Endpoint::builder(presets::N0), code, mouth)?;
                    world.insert_resource(tunnel);
                    (socket, server_addr)
                }
            };
            let transport = NetcodeClientTransport::new(
                current_time,
                ClientAuthentication::Unsecure {
                    client_id: current_time.as_nanos() as u64,
                    protocol_id: PROTOCOL_ID,
                    server_addr,
                    user_data: None,
                },
                socket,
            )?;
            world.insert_resource(RenetClient::new(config));
            world.insert_resource(transport);
        }
    }
    world.insert_resource(mode);
    Ok(())
}

/// Địa chỉ trong mạng LAN để đọc cho bạn bè. `connect` của UDP không gửi gói nào ra ngoài.
pub fn lan_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()? {
        SocketAddr::V4(address) => Some(*address.ip()),
        SocketAddr::V6(_) => None,
    }
}
