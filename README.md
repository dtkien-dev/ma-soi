# Ma Sói

Game hành động góc nhìn thứ 3 theo luật Ma Sói, viết bằng Rust và Bevy 0.20.
Một ván có 8 nhân vật, trong đó 2 là sói. Chỗ thiếu người do bot đóng, bot cũng có thể là sói.

## Chơi

```sh
cargo run --release          # chạy từ mã nguồn, lần đầu biên dịch mất vài phút
./scripts/bundle-macos.sh    # đóng gói dist/Ma Sói.app
```

- **Một mình:** chọn vai hoặc để ngẫu nhiên, rồi bấm Enter.
- **Cùng bạn bè:** một người chọn "Mở phòng" và đọc địa chỉ IP trên màn hình; người khác gõ địa chỉ
  đó ở menu rồi bấm Enter. Mọi người phải cùng mạng LAN và cùng phiên bản game. Muốn chơi qua
  Internet, chủ phòng phải mở cổng UDP 7777. Nên gọi thoại vì game chưa có khung chat.

## Một ngày trong làng

| Pha | Thời lượng | Diễn ra |
|---|---|---|
| Ngày | 90 giây | Quan sát, gia cố cửa, lần theo vết máu, tố cáo. Mọi người bấm Enter để bỏ qua |
| Hoàng hôn | 90 giây | 30 giây bỏ phiếu, 35 giây truy nã người nhiều phiếu nhất, rồi về nhà |
| Đêm | 120 giây | Sói hiện hình đi săn. Cả bầy chỉ cắn chết được một người mỗi đêm |
| Bình minh | 15 giây | Sói về hình người, cửa được sửa |

- **Dân thắng** khi hết sói. **Sói thắng** khi số sói bằng hoặc hơn số người còn lại.
- Cần 3 phiếu (hoặc quá nửa khi làng còn 3 người) và không hòa thì mới có người bị truy nã.
- Chỉ đánh được sói đang hiện hình hoặc người bị truy nã. Đánh người khác thì tự mất máu, trừ lúc
  cả làng đang truy nã hoặc bạn đang được Kỵ sĩ hiệu triệu.
- Người chết theo dõi người còn sống và gây tiếng động được.

## Vai

| Vai | Khả năng |
|---|---|
| Ma sói | Đêm: vồ chết người, phá cửa bằng 3 cú. Trượt thì choáng 2 giây |
| Kỵ sĩ | Q: hiệu triệu, người ở gần đánh đau gấp đôi và bot dám đánh sói, nhưng lộ vai. Mỗi đêm đỡ được một cú vồ |
| Tiên tri | Q ban đêm: soi một người, phải đứng yên và phát sáng 3 giây |
| Bảo vệ | Q từ hoàng hôn: đặt khiên lên một người, không chọn cùng người hai lần liền |
| Phù thủy | Q: cứu sống một cái xác. R: đầu độc một người. Mỗi bình dùng một lần cả ván |
| Thợ săn | Khi gục được bắn một phát cuối |
| Dân làng | Không có tuyệt chiêu, thắng nhờ bỏ phiếu |

## Phím

Bấm chuột để xoay camera, Esc thả chuột, Esc lần nữa mở hoặc đóng Cài đặt, WASD đi, Shift chạy, Space nhảy, chuột trái đánh hoặc vồ,
Q tuyệt chiêu, E gia cố cửa (ngày) hoặc ném đuốc làm chậm sói (đêm), 1-8 bỏ phiếu hoặc tố cáo.
Chơi một mình thì giữ T để tua thời gian.

## Cài đặt

Mở bằng nút "Cài đặt" ở menu, hoặc bấm Esc khi chuột đã thả. Bấm vào một mục để đổi, có hiệu lực
ngay. Ván chơi vẫn chạy trong lúc mở bảng.

| Mục | Lựa chọn |
|---|---|
| Chất lượng | Nhẹ: không bóng, không khử răng cưa, vẽ tối đa 720 dòng. Vừa (mặc định): có bóng. Đẹp: bóng nét, khử răng cưa |
| Khung hình | Tối đa 30, 60 (mặc định) hoặc không giới hạn |
| Âm lượng | Tắt tiếng, 25%, 50%, 75%, 100% |
| Độ nhạy chuột | 50% đến 200% |
| Màn hình | Cửa sổ hoặc toàn màn hình |

Máy yếu hoặc nóng thì chọn Nhẹ và 30 khung hình. Cài đặt được lưu ở `ma-soi/settings.txt` trong
`~/Library/Preferences` (macOS), `%LOCALAPPDATA%` (Windows) hoặc `~/.config` (Linux); xóa file này
để về mặc định.

## Mã nguồn

Server (chủ phòng) giữ toàn quyền, client chỉ gửi phím bấm. `net.rs` là giao thức, `round.rs` là luật
ván chơi, `combat.rs` là đòn đánh và tuyệt chiêu, `bots.rs` là bot, `village.rs` là bản đồ và cửa,
`settings.rs` là cài đặt, `avatar.rs` là nhân vật và hoạt ảnh.

Mô hình nhân vật nằm trong `assets/`, do Quaternius làm, giấy phép CC0 (xem `assets/LICENSES.txt`).
Thư mục này phải nằm cạnh file chạy.

Chạy `cargo test` để kiểm tra toàn bộ luật, kể cả nối mạng giả lập và ván toàn bot.
