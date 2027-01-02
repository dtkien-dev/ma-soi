<h1><img src="assets/logo.png" width="480" alt="Ma Sói"></h1>

Game hành động góc nhìn thứ 3 theo luật Ma Sói, viết bằng Rust và Bevy 0.20.

**16+** · Có máu và yếu tố kinh dị (tự đánh giá, không phải nhãn chính thức).

Một ván có 8 nhân vật, trong đó 2 là sói. Chỗ thiếu người do bot đóng, bot cũng có thể là sói. Tối đa hai bot
có thể là Kỵ sĩ, Tiên tri hoặc Bảo vệ.

## Tải game

Bấm vào file đúng với máy của bạn. Không cần tài khoản GitHub, không cần cài thêm gì trên macOS và Windows.

| Máy | Tải về | Dung lượng |
|---|---|---|
| macOS, chip Apple và Intel | [ma-soi-macos.zip](https://github.com/dtkien-dev/ma-soi/releases/download/v0.4.0/ma-soi-macos.zip) | 80 MB |
| Windows 64-bit | [ma-soi-windows-x86_64.zip](https://github.com/dtkien-dev/ma-soi/releases/download/v0.4.0/ma-soi-windows-x86_64.zip) | 44 MB |
| Linux 64-bit | [ma-soi-linux-x86_64.tar.gz](https://github.com/dtkien-dev/ma-soi/releases/download/v0.4.0/ma-soi-linux-x86_64.tar.gz) | 49 MB |

Đây là bản thử nghiệm: bản Mac mới chạy trên máy M4, bản Windows mới mở thử trên một máy, bản Linux chưa ai chơi thử trên máy thật.
Mọi bản đã đăng nằm ở [trang phát hành](https://github.com/dtkien-dev/ma-soi/releases). Muốn chơi cùng nhau thì ai cũng phải tải cùng một phiên bản.
Bản 0.4.0 không chơi chung phòng với các bản trước.

**macOS**

1. Mở file zip để giải nén, kéo `Ma Sói.app` vào thư mục Applications rồi mở.
2. App chưa được Apple xác minh nên lần đầu sẽ bị chặn: bấm Done.
3. Vào System Settings > Privacy & Security, kéo xuống bấm Open Anyway, rồi bấm Open.
4. Khi máy hỏi quyền truy cập mạng nội bộ, hãy cho phép để chơi cùng bạn bè.

**Windows**

1. Bấm chuột phải vào file zip, chọn Extract All. Đừng mở game ngay bên trong file zip.
2. Mở `ma-soi.exe` trong thư mục vừa giải nén, giữ nguyên thư mục `assets` bên cạnh.
3. File chưa ký nên SmartScreen hiện "Windows protected your PC": bấm More info > Run anyway. Máy do công
   ty quản lý hoặc bật Smart App Control có thể chặn hẳn.
4. Khi tường lửa hỏi, chủ phòng cần cho phép game.

**Linux**

1. Giải nén và mở: `tar -xzf ma-soi-linux-x86_64.tar.gz && ./ma-soi/ma-soi`.
2. Cần glibc 2.39 trở lên (Ubuntu 24.04 hoặc mới hơn), trình điều khiển Vulkan (`mesa-vulkan-drivers`
   hoặc của NVIDIA), ALSA, udev, fontconfig, thư viện Wayland và một font có dấu tiếng Việt.
3. Muốn có icon trong menu ứng dụng: sửa hai đường dẫn trong `ma-soi.desktop` rồi chép file đó vào
   `~/.local/share/applications/`.

Chưa có bản cho trình duyệt và điện thoại.

## Chơi

- **Một mình:** chọn vai hoặc để ngẫu nhiên, rồi bấm Enter. Menu dùng được cả chuột lẫn phím mũi tên lên, xuống.
- **Cùng bạn bè, ở đâu cũng được:** một người chọn "Mở phòng", đợi vài giây cho hiện mã phòng rồi bấm K để sao
  chép và gửi cho bạn bè. Người khác sao chép mã đó, bấm "Vào phòng" ở menu (hoặc Ctrl+V, trên Mac là
  Cmd+V, rồi Enter). Không phải chỉnh router, không cần tài khoản. Mỗi lần mở phòng là một mã mới.
- **Cùng mạng LAN:** có thể gõ địa chỉ IP hiện dưới mã phòng thay cho mã. Cách này không cần Internet,
  nhưng không mã hóa. Đang mở phòng thì ai cùng mạng cũng vào được, không cần mã, nên đừng mở ở Wi-Fi công cộng.

Mọi người phải cùng phiên bản game, tối đa 8 người một phòng. Ván đang chạy mà có người rời phòng thì người vào kế tiếp
nhận đúng ghế đó, còn sống hay đã chết; nếu không có ghế như vậy thì thay một bot còn sống. Hết bot thì chỉ xem,
ban đêm chỉ thấy bóng không tên.

Lần đầu chơi thì mở "Hướng dẫn chơi" ở menu. Trong ván, thẻ giấy bên phải nhắc vai của bạn nên làm gì ở từng
pha; bấm H để tắt hoặc bật.

### Mã phòng hoạt động ra sao

Game dùng thư viện [iroh](https://github.com/n0-computer/iroh) để nối thẳng hai máy; không nối thẳng được thì đi vòng
qua máy chủ trung chuyển (relay) công cộng của công ty n0. Dữ liệu được mã hóa giữa hai máy, relay không đọc được,
nhưng n0 thấy địa chỉ IP, giờ giấc và dung lượng; người trong phòng cũng có thể thấy IP của nhau. Ai có mã đều vào
được phòng, nên chỉ gửi cho người quen.

Relay này miễn phí, [chỉ dành cho thử nghiệm và chơi cho vui](https://docs.iroh.computer/iroh-services/relays/public),
có giới hạn tốc độ và không cam kết luôn chạy. Khi nó ngừng hoặc bỏ hỗ trợ bản iroh cũ thì mã phòng không dùng được,
còn chơi trong LAN vẫn bình thường.

### Trò chuyện

Khi chơi cùng bạn bè, bấm C để gõ, Enter để gửi, Esc để thôi. Mỗi tin tối đa 120 ký tự.

| Lúc | Ai nói được với ai |
|---|---|
| Phòng chờ, hết ván | Tất cả |
| Ngày, hoàng hôn, bình minh | Người sống nói, cả phòng đọc được |
| Đêm | Chỉ bầy sói nói với nhau |
| Đã chết | Chỉ nói với người chết, vẫn đọc được chuyện của làng nhưng không đọc được của bầy sói |

Đang gõ cho bầy sói hoặc người chết mà trời sáng hay được cứu sống thì tin đó không gửi đi. Mỗi tin thật bắt đầu bằng dấu •.

### Chủ phòng biết hết

Máy khách chỉ nhận những gì người chơi ở đó được biết: ban đêm, người khuất sau tường không được gửi tới, còn sói và
người đứng xa hơn 25 m chỉ là cái bóng không tên. Nhưng máy chủ phòng chạy cả ván nên giữ mọi bí mật, kể cả vai của
từng người. Hãy để người bạn tin làm chủ phòng.

## Một ngày trong làng

| Pha | Thời lượng | Diễn ra |
|---|---|---|
| Ngày | 90 giây | Quan sát, gia cố cửa, để ý giọt máu mới, tố cáo. Mọi người bấm Enter để bỏ qua |
| Hoàng hôn | 90 giây | 30 giây bỏ phiếu (hòa thì Trưởng làng có thêm tối đa 10 giây để chọn), 35 giây truy nã người nhiều phiếu nhất, rồi còn 15 đến 25 giây chuẩn bị cho đêm |
| Đêm | 128 giây | Màn đen 3 giây: ai cũng bị đưa tới một chỗ ngẫu nhiên ngoài trời, sói hóa hình. Rồi sói bị giữ chân 5 giây cho dân chạy vào nhà, sau đó mới đi săn. Cả bầy chỉ cắn chết được một người mỗi đêm, cắn xong thì trời sáng sau 20 giây |
| Bình minh | 15 giây | Màn đen 3 giây: ai cũng bị đổi chỗ lần nữa, sói về hình người. Cửa được sửa |

- **Dân thắng** khi hết sói. **Sói thắng** khi số sói bằng hoặc hơn số người còn lại.
- Người dẫn đầu một mình cần 3 phiếu (hoặc quá nửa khi làng còn 3 người) mới bị truy nã.
- Đầu ván làng bốc thăm một Trưởng làng, ai cũng biết là ai và có thể trúng cả sói. Hòa từ 2 phiếu
  mỗi người thì Trưởng làng bấm số chọn một trong những người đang hòa, kể cả chính mình; không chọn thì không ai bị
  truy nã. Trưởng làng chết thì làng bốc người khác, được cứu sống cũng không lấy lại chức.
- Chỉ đánh được sói đang hiện hình hoặc người bị truy nã. Đánh người khác thì tự mất máu, trừ lúc
  cả làng đang truy nã hoặc bạn đang được Kỵ sĩ hiệu triệu.
- Phiếu kín: ai cũng thấy tổng số phiếu của từng người, nhưng chỉ thấy lá phiếu của chính mình.
- Sói vừa cắn xong thì nhỏ máu: 3 giây đầu thành vệt dày, đuôi vệt chỉ hướng nó chạy, rồi thưa dần
  và hết sau 10 giây. Sói bấm E cạnh giếng giữa làng để rửa thì hết nhỏ máu ngay, nhưng ở gần sẽ nghe
  tiếng nước và còn lại một vết máu bên giếng. Không rửa thì ban ngày nó còn rơi ba giọt ngay chỗ
  đang đứng, tới hoàng hôn mới hết.
- Trong 5 giây đếm ngược đầu đêm, sói chưa đi săn và cũng không bị thương.
- Ban đêm dân vào nhà lúc nào cũng được, nhưng đã vào thì tới sáng mới ra được, trừ khi cửa bị phá vỡ.
  Cửa đóng cũng chặn đòn đánh, đuốc và chiêu phải nhắm của dân; Tiên tri soi bằng phím số thì không bị chặn.
- Người chết theo dõi được người còn sống; ban đêm thì gây tiếng động được, nhưng ban ngày thì không.
- Tố cáo hay gây tiếng động xong phải chờ 5 giây mới làm tiếp được.

## Vai

| Vai | Khả năng |
|---|---|
| Ma sói | Đêm: vồ chết người, phá cửa bằng 3 cú. Trượt thì choáng 2 giây. E cạnh giếng: rửa máu |
| Kỵ sĩ | Q: hiệu triệu, người ở gần đánh đau gấp đôi và bot dám đánh sói, nhưng lộ vai. Mỗi đêm đỡ được một cú vồ |
| Tiên tri | Ban đêm, mỗi đêm một lần: bấm 1-8 để soi một người ở bất cứ đâu, hoặc Q để soi người trước mặt. Phải đứng yên và phát sáng 3 giây. Kết quả ghi cạnh tên trong danh sách, chỉ mình bạn thấy |
| Bảo vệ | Q từ hoàng hôn: đặt khiên lên một người, không chọn cùng người hai lần liền |
| Phù thủy | Q: cứu sống một cái xác. R: đầu độc một người. Mỗi bình dùng một lần cả ván |
| Thợ săn | Khi gục được bắn một phát cuối |
| Dân làng | Không có tuyệt chiêu, thắng nhờ bỏ phiếu |

## Phím

Bấm chuột để xoay camera, Esc thả chuột, Esc lần nữa mở hoặc đóng Cài đặt, WASD đi, Shift chạy, Space nhảy, chuột trái đánh hoặc vồ,
Q tuyệt chiêu của vai, R bình độc (chỉ Phù thủy), 1-8 bỏ phiếu hoặc tố cáo (Tiên tri ban đêm: soi; Trưởng làng khi hòa phiếu: chọn người bị truy nã), Enter bỏ qua ngày.
E là đồ dùng vai nào cũng có: gia cố cửa (ngày) hoặc ném đuốc làm chậm sói (đêm).
Góc dưới màn hình chỉ hiện những phím dùng được ngay lúc đó.
C trò chuyện, K sao chép mã phòng (chủ phòng).
H tắt hoặc bật lời hướng dẫn và nhắc phím. Chơi một mình thì giữ T để tua thời gian.

## Cài đặt

Mở bằng nút "Cài đặt" ở menu, hoặc bấm Esc khi chuột đã thả. Nút cuối bảng để về menu chính, hoặc thoát
game nếu đang ở menu. Bấm vào một mục để đổi, có hiệu lực
ngay. Trong lúc mở bảng, nhân vật đứng yên nhưng ván chơi vẫn chạy.

| Mục | Lựa chọn |
|---|---|
| Chất lượng | Nhẹ: không bóng, không khử răng cưa, bớt cỏ, vẽ tối đa 720 dòng. Vừa (mặc định): có bóng, khử răng cưa. Đẹp: bóng nét, quầng sáng quanh lửa và mặt trăng |
| Khung hình | Tối đa 30, 60 (mặc định) hoặc không giới hạn |
| Âm lượng | Tắt tiếng, 25%, 50%, 75%, 100% |
| Độ nhạy chuột | 50% đến 200% |
| Màn hình | Cửa sổ hoặc toàn màn hình |
| Hướng dẫn | Bật (mặc định) hoặc tắt. Tắt thì ẩn thẻ nhắc việc và khung nhắc phím |
| Máu | Đầy đủ (mặc định) hoặc giảm: máu màu nâu xám, không bóng, không loang. Cỡ vết và độ sáng giữ nguyên vì máu là manh mối |

Máy yếu hoặc nóng thì chọn Nhẹ và 30 khung hình. Cài đặt được lưu ở `ma-soi/settings.txt` trong
`~/Library/Preferences` (macOS), `%LOCALAPPDATA%` (Windows) hoặc `~/.config` (Linux); xóa file này
để về mặc định.

## Chạy từ mã nguồn

Cài [Rust](https://rustup.rs) 1.97.1 trở lên rồi gõ `cargo run --release`. Lần đầu biên dịch mất vài phút.
Windows cần thêm Visual Studio Build Tools (phần C++), Ubuntu cần:

```sh
sudo apt-get install g++ pkg-config libx11-dev libasound2-dev libudev-dev libwayland-dev \
    libxkbcommon-x11-0 libfontconfig1-dev
```

Đóng gói vào `dist/` ngay trên hệ điều hành đó: `./scripts/bundle-macos.sh` cho macOS, `./scripts/bundle.sh`
cho Linux và Windows (trong Git Bash). Mỗi lần push lên `master`, `.github/workflows/build.yml` tự test và
đóng gói cả ba; file nằm ở mục Artifacts của lần chạy trong
[tab Actions](https://github.com/dtkien-dev/ma-soi/actions).

## Mã nguồn

Server (chủ phòng) giữ toàn quyền, client chỉ gửi phím bấm. `net.rs` là giao thức, `tunnel.rs` là đường hầm mã phòng, `chat.rs` là trò chuyện,
`sight.rs` giấu sói khỏi máy khách, `round.rs` là luật
ván chơi, `combat.rs` là đòn đánh và tuyệt chiêu, `bots.rs` là bot, `village.rs` là bản đồ và cửa,
`houses.rs` là hình nhà cửa và đồ vật, `nature.rs` là hình cây cỏ, `clock.rs` là giờ giấc và bầu trời,
`settings.rs` là cài đặt, `guide.rs` là hướng dẫn chơi, `avatar.rs` là nhân vật và hoạt ảnh,
`blood.rs` là hình vết máu.

Mô hình nhân vật, nhà cửa, đồ vật và cây cỏ nằm trong `assets/`, do Quaternius và Kay Lousberg (bia mộ) làm, giấy phép CC0 (lông sói, cỏ và lửa do script trong `scripts/art/` tạo thêm); hai font chữ theo
giấy phép OFL (xem `assets/LICENSES.txt`).
Thư mục này phải nằm cạnh file chạy.

Chạy `cargo test` để kiểm tra toàn bộ luật, kể cả nối mạng giả lập và ván toàn bot. Có Internet thì chạy thêm
`cargo test relay -- --ignored --nocapture` để thử mã phòng qua relay thật.
