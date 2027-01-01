//! Hướng dẫn cho người chơi: thẻ nhắc việc theo vai khi chơi và bảng "Hướng dẫn chơi".
//!
//! Mọi con số trong chữ phải khớp luật ở `combat.rs`, `round.rs` và `clock.rs`.

use bevy::prelude::*;

use crate::{
    clock::{Clock, Phase, font, title},
    net::{Mode, Server, You},
    round::{AFTER_FEAST, Role, Round, Stage, VOTE_TIME},
    settings::{Open, Panel, Settings},
};

/// Thẻ mở màn dài hơn nên để lâu hơn (giây).
const INTRO_TIME: f32 = 15.0;
const ADVICE_TIME: f32 = 9.0;

const PAPER: Color = Color::srgb(0.894, 0.824, 0.659);
const TAN: Color = Color::srgb(0.804, 0.714, 0.518);
const INK: Color = Color::srgb(0.169, 0.102, 0.063);
pub const FADED: Color = Color::srgb(0.365, 0.275, 0.188);
pub const RED: Color = Color::srgb(0.478, 0.122, 0.078);
pub const WOOD: Color = Color::srgb(0.29, 0.173, 0.094);

/// Các trang của bảng Hướng dẫn chơi: tên trang, rồi từng dòng gồm nhãn và nội dung.
const PAGES: [(&str, &[(&str, &str)]); 5] = [
    (
        "Mục tiêu",
        &[
            (
                "Ngôi làng",
                "Có 8 nhân vật, trong đó 2 là ma sói. Chỗ thiếu người do bot đóng, và bot cũng có thể là sói.",
            ),
            ("Dân thắng", "Khi trong làng không còn con sói nào."),
            ("Sói thắng", "Khi số sói bằng hoặc hơn số người còn lại."),
            (
                "Máu",
                "Ai cũng có 5 tim, mất rồi không tự hồi. Chỉ người bị truy nã được tăng lên 9 tim, thoát thì giữ tối đa 5. Bị sói vồ trúng là chết ngay, trừ khi có khiên.",
            ),
            (
                "Đánh nhầm",
                "Chỉ nên đánh sói đang hiện hình hoặc người bị truy nã. Đánh người khác thì chính bạn mất 1 tim.",
            ),
            (
                "Khi chết",
                "Vai của bạn lộ ra cho cả làng. Bạn thành hồn ma: theo dõi người sống, và ban đêm thì gõ cửa hù họ.",
            ),
        ],
    ),
    (
        "Một ngày",
        &[
            (
                "Ban ngày",
                "90 giây. Để ý giọt máu mới rơi, gia cố cửa, tố cáo kẻ đáng ngờ. Mọi người cùng bấm Enter thì qua luôn.",
            ),
            (
                "Họp làng",
                "30 giây đầu của hoàng hôn để bỏ phiếu. Phiếu kín: bạn chỉ thấy tổng số phiếu của từng người.",
            ),
            (
                "Trưởng làng",
                "Bốc thăm công khai đầu ván, có thể trúng cả sói. Hòa từ 2 phiếu mỗi người thì Trưởng làng có 10 giây để chọn ai trong nhóm hòa bị truy nã. Trưởng làng chết thì làng bốc người khác.",
            ),
            (
                "Truy nã",
                "Người nhiều phiếu nhất bị cả làng đuổi đánh trong 35 giây. Dẫn đầu một mình thì cần ít nhất 3 phiếu; khi chỉ còn 3 người thì 2 phiếu là đủ.",
            ),
            (
                "Về nhà",
                "25 giây cuối của hoàng hôn (15 giây nếu Trưởng làng chọn trễ), kịp gia cố thêm một cánh cửa. Đêm xuống cửa mới đóng: ai cũng vào được trừ sói.",
            ),
            (
                "Ban đêm",
                "128 giây. Màn đen 3 giây đưa mọi người tới chỗ ngẫu nhiên, rồi sói bị giữ chân 5 giây cho dân chạy vào nhà. Đã vào thì tới sáng mới ra được, trừ khi cửa vỡ. Cả bầy chỉ cắn chết được một người, cắn xong thì trời sắp sáng.",
            ),
            (
                "Bình minh",
                "15 giây. Màn đen 3 giây lại đổi chỗ mọi người, sói về hình người. Cửa hỏng được sửa, mọi khiên đều tan.",
            ),
        ],
    ),
    (
        "Các vai",
        &[
            (
                "Ma sói",
                "Đêm hóa sói: vồ chết người, phá cửa bằng 3 cú. Vồ trượt thì choáng 2 giây. Trong 5 giây đếm ngược đầu đêm, sói không bị thương.",
            ),
            (
                "Kỵ sĩ",
                "Hiệu triệu: người ở gần đánh đau gấp đôi trong 12 giây, nhưng lộ vai. Mỗi đêm khiên đỡ một cú vồ.",
            ),
            (
                "Tiên tri",
                "Mỗi đêm soi một người còn sống, ở đâu cũng được. Soi xong đứng yên và phát sáng 3 giây.",
            ),
            (
                "Bảo vệ",
                "Từ hoàng hôn, trao khiên cho một người. Không che cùng một người hai lần liền.",
            ),
            (
                "Phù thủy",
                "Một bình cứu sống một cái xác, một bình độc giết ngay một người. Mỗi bình một lần cả ván.",
            ),
            (
                "Thợ săn",
                "Bị cắn hay bị đánh gục thì còn 6 giây để bắn một phát cuối. Chết vì thuốc độc thì không.",
            ),
            (
                "Dân làng",
                "Không có tuyệt chiêu, thắng nhờ quan sát và bỏ phiếu.",
            ),
            (
                "Lưu ý",
                "Mỗi vai đặc biệt nhiều nhất một người. Người thật được chia trước, rồi tối đa hai bot có thể là Kỵ sĩ, Tiên tri hoặc Bảo vệ.",
            ),
        ],
    ),
    (
        "Phím bấm",
        &[
            (
                "Di chuyển",
                "W A S D để đi, giữ Shift để chạy, Space để nhảy. Bấm chuột vào game để xoay góc nhìn.",
            ),
            (
                "Chuột trái",
                "Đánh. Khi là sói ban đêm: vồ người hoặc phá cửa.",
            ),
            (
                "Q",
                "Tuyệt chiêu của vai. Tiên tri: soi người trước mặt. Phù thủy: Q là bình cứu, R là bình độc.",
            ),
            (
                "E",
                "Ngày: gia cố cửa bên cạnh. Đêm: ném đuốc. Sói đang dính máu: rửa ở giếng. Đồ nghề dùng một lần mỗi ngày và một lần mỗi đêm.",
            ),
            (
                "1 đến 8",
                "Bỏ phiếu lúc họp làng, tố cáo vào lúc khác. Hòa phiếu: Trưởng làng chọn. Ban đêm chỉ Tiên tri dùng: soi người mang số đó.",
            ),
            ("Enter", "Bỏ qua ban ngày. Hết ván thì sang ván mới."),
            ("Giữ T", "Tua nhanh, chỉ khi chơi một mình."),
            ("H", "Bật hoặc tắt lời hướng dẫn khi đang chơi."),
            ("Esc", "Thả chuột. Bấm lần nữa để mở Cài đặt."),
        ],
    ),
    (
        "Manh mối",
        &[
            (
                "Vệt máu",
                "Cắn xong, sói nhỏ máu trên đường chạy. Nếu không rửa, ban ngày nó còn rơi ba giọt nữa ngay chỗ đang đứng. Dấu vết còn tới hoàng hôn.",
            ),
            (
                "Cạnh giếng",
                "Sói rửa máu ở giếng trong đêm thì ban ngày hết rơi máu. Nhưng tiếng nước trong đêm, hay vết đỏ cạnh giếng, là dấu nó để lại.",
            ),
            (
                "Hình người",
                "Ban đêm sói nào cũng phải hiện hình. Ai còn mang hình người trong đêm thì không phải là sói.",
            ),
            (
                "Tiếng động",
                "Gầm gừ, đập cửa, tiếng kêu đều vang lên đúng nơi xảy ra. Nghe hướng nào thì tránh hướng đó.",
            ),
            (
                "Cánh cửa",
                "Gia cố rồi thì chịu 5 cú vồ thay vì 3. Vết cào trên cửa nghĩa là sói đã thử vào. Cửa đóng cũng chặn đòn đánh, đuốc và chiêu phải nhắm của dân.",
            ),
            (
                "Ngọn đuốc",
                "Sói chạy nhanh hơn người. Ném đuốc trúng thì nó chậm hẳn trong 5 giây, để bạn kịp chạy vào nhà.",
            ),
            (
                "Lá phiếu",
                "Hãy bầu sớm: đôi khi bot bỏ phiếu theo người thật. Tố cáo chỉ là lời nói, không tính thành phiếu.",
            ),
        ],
    ),
];

/// Mục tiêu, tuyệt chiêu và mẹo đầu tiên của vai.
fn intro(role: Role) -> [&'static str; 3] {
    match role {
        Role::Wolf => [
            "Thắng khi số sói bằng hoặc hơn số người còn lại.",
            "Đêm xuống bạn hóa sói, vồ trúng là chết người. Mỗi đêm cả bầy chỉ cắn được một người.",
            "Ban ngày hãy sống như một người dân. Tên đồng bọn nằm ở góc trái trên.",
        ],
        Role::Knight => [
            "Thắng khi trong làng không còn con sói nào.",
            "Hiệu triệu: ai ở gần bạn cũng đánh đau gấp đôi trong 12 giây, nhưng cả làng biết vai bạn. Mỗi đêm khiên đỡ một cú vồ.",
            "Đừng phí lúc yên bình. Hãy để dành cho đêm hoặc lúc truy nã.",
        ],
        Role::Seer => [
            "Thắng khi trong làng không còn con sói nào.",
            "Mỗi đêm soi một người còn sống, ở đâu cũng được, để biết đó có phải sói không.",
            "Soi ở chỗ kín vì bạn sẽ phát sáng. Kết quả ghi trong danh sách, chỉ mình bạn thấy.",
        ],
        Role::Guard => [
            "Thắng khi trong làng không còn con sói nào.",
            "Mỗi đêm trao khiên cho một người, kể cả chính mình. Khiên đỡ được một cú vồ.",
            "Không che được cùng một người hai lần liền, nên hãy tính trước cho đêm sau.",
        ],
        Role::Witch => [
            "Thắng khi trong làng không còn con sói nào.",
            "Một bình cứu sống cái xác ở cạnh bạn, một bình độc giết ngay một người. Mỗi bình dùng một lần cả ván.",
            "Ai chết cũng lộ vai. Xem vai rồi hãy quyết định có cứu không.",
        ],
        Role::Hunter => [
            "Thắng khi trong làng không còn con sói nào.",
            "Khi bị đánh gục, bạn còn 6 giây để bắn một phát. Trúng ai, người đó chết.",
            "Suốt ván hãy để ý xem ai đáng ngờ nhất, để phát cuối không phí.",
        ],
        Role::Villager => [
            "Thắng khi trong làng không còn con sói nào.",
            "Không có tuyệt chiêu. Vũ khí của bạn là lá phiếu và đôi mắt.",
            "Gia cố một cánh cửa trước khi trời tối: nó chịu được 5 cú vồ thay vì 3.",
        ],
    }
}

/// Việc nên làm ở pha này khi không có gì đặc biệt; `None` là người đã chết.
fn tip(role: Option<Role>, phase: Phase) -> &'static str {
    match (role, phase) {
        (Some(Role::Wolf), Phase::Day) => {
            "Hãy đi lại, trò chuyện như một người dân và tránh xa cái xác. Hình người của bạn không khác gì ai."
        }
        (Some(Role::Wolf), Phase::Dusk) => {
            "Dồn phiếu vào một người vô tội. Đủ phiếu là cả làng đuổi đánh người đó; hòa thì Trưởng làng chọn."
        }
        (Some(Role::Wolf), Phase::Night) => {
            "Rình người đi lẻ, hoặc phá cửa vào nhà. Nhắm cho chắc: vồ trượt là choáng 2 giây."
        }
        (Some(Role::Wolf), Phase::Dawn) => {
            "Bạn đã về hình người ở một chỗ khác, không ai biết bạn vừa ở đâu. Cứ trà trộn vào dân làng."
        }
        (Some(Role::Knight), Phase::Day) => {
            "Giữ tiếng hiệu triệu cho đêm hoặc lúc truy nã. Dùng bây giờ chỉ làm lộ vai của bạn."
        }
        (Some(Role::Knight), Phase::Dusk) => {
            "Giữ tiếng hiệu triệu tới lúc truy nã: người quanh bạn sẽ đánh kẻ đó đau gấp đôi."
        }
        (Some(Role::Knight), Phase::Night) => {
            "Sói vồ vào khiên của bạn sẽ choáng 2 giây. Đó là lúc hiệu triệu mọi người đánh nó."
        }
        (Some(Role::Knight), Phase::Dawn) => {
            "Khiên tan rồi, đêm sau mới có lại. Ban ngày mà thấy giọt máu mới, hãy nhìn xem ai vừa ở đó."
        }
        (Some(Role::Seer), Phase::Day) => {
            "Hãy dẫn dắt làng bằng điều bạn đã thấy, nhưng đừng vội nhận mình là Tiên tri kẻo sói tìm tới."
        }
        (Some(Role::Seer), Phase::Dusk) => {
            "Nếu đã biết ai là sói, hãy bầu kẻ đó thật sớm: đôi khi bot bỏ phiếu theo bạn."
        }
        (Some(Role::Seer), Phase::Night) => {
            "Chọn kẻ đáng ngờ nhất mà soi, xa mấy cũng được. Vào chỗ kín trước: soi xong bạn đứng yên 3 giây."
        }
        (Some(Role::Seer), Phase::Dawn) => {
            "Sói đã về hình người. Nếu đã soi trúng một con, hãy tìm nó và để mắt suốt ngày."
        }
        (Some(Role::Guard), Phase::Day) => {
            "Hoàng hôn mới trao khiên được. Hãy đoán xem đêm nay sói nhắm ai và nhớ màu áo người đó."
        }
        (Some(Role::Guard), Phase::Dusk) => {
            "Khiên trao từ lúc này giữ tới bình minh. Nhìn vào một người để che họ, nhìn chỗ trống để che mình."
        }
        (Some(Role::Guard), Phase::Night) => {
            "Khiên chưa trao! Hãy che người đang bị sói rình, hoặc che chính mình nếu không có ai ở gần."
        }
        (Some(Role::Guard), Phase::Dawn) => {
            "Trời sáng là mọi khiên đều tan. Đêm tới phải che một người khác, hãy nghĩ trước từ bây giờ."
        }
        (Some(Role::Witch), Phase::Day) => {
            "Ai đã chết thì xác vẫn nằm đó cho bạn cứu. Xem vai của họ trong danh sách rồi hãy quyết định."
        }
        (Some(Role::Witch), Phase::Dusk) => {
            "Bình độc giết ngay, không cần làng đồng ý. Nhưng giết nhầm người tốt là giúp bầy sói."
        }
        (Some(Role::Witch), Phase::Night) => {
            "Ai gục cũng còn cứu được, không cần vội: xác nằm lại tới hết ván. Đang ở trong nhà thì chờ sáng hãy tới."
        }
        (Some(Role::Witch), Phase::Dawn) => {
            "Sói đã về hình người và hết vồ được. Muốn cứu ai thì đây là lúc an toàn để tới bên xác."
        }
        (Some(Role::Hunter), Phase::Day) => {
            "Nghe xem ai tố cáo ai, và nhớ lấy kẻ đáng ngờ nhất. Phát cuối của bạn chỉ có một viên."
        }
        (Some(Role::Hunter), Phase::Dusk) => {
            "Bầu cho kẻ bạn ngờ nhất. Nếu chính bạn bị làng đánh gục, bạn vẫn còn phát cuối."
        }
        (Some(Role::Hunter), Phase::Night) => {
            "Nếu bị cắn, bạn không đi được nữa nhưng còn 6 giây để bắn. Con sói vẫn đang ở rất gần."
        }
        (Some(Role::Hunter), Phase::Dawn) => {
            "Xem đêm qua có ai chết không và máu mới rơi cạnh ai, rồi chọn kẻ bạn sẽ nhắm tới."
        }
        (Some(Role::Villager), Phase::Day) => {
            "Sói chưa rửa máu thì ban ngày vẫn rơi vài giọt. Thấy giọt mới ở đâu, hãy nhìn xem ai vừa ở đó."
        }
        (Some(Role::Villager), Phase::Dusk) => {
            "Bầu cho kẻ bạn ngờ nhất. Hai người ngang phiếu nhất là hòa, khi đó Trưởng làng chọn một người."
        }
        (Some(Role::Villager), Phase::Night) => {
            "Chạy vào nhà rồi lùi xa cửa. Vào rồi thì tới sáng mới ra được, trừ khi sói phá vỡ cửa."
        }
        (Some(Role::Villager), Phase::Dawn) => {
            "Ai cũng vừa bị đổi chỗ, nên vệt máu cũ không chỉ ra ai. Giọt rơi trong ban ngày mới đáng ngờ."
        }
        (None, Phase::Day) => {
            "Bạn là hồn ma của làng. Cứ theo dõi người sống và đoán xem ai là kẻ giấu mặt."
        }
        (None, Phase::Dusk) => {
            "Hồn ma không bỏ phiếu được. Đêm xuống bạn mới gõ cửa được cạnh người bạn đang theo."
        }
        (None, Phase::Night) => {
            "Giờ bạn thấy rõ bầy sói đi săn. Hãy theo một con và gõ cửa hồn ma để báo động cho người sống."
        }
        (None, Phase::Dawn) => {
            "Trời đã sáng, sói lại mang hình người. Cứ theo xem chúng trà trộn vào làng ra sao."
        }
    }
}

/// Tiêu đề và câu nên đọc lúc này. Chỉ dựa vào những gì chính người chơi được biết.
fn advice(you: &You, round: &Round, clock: &Clock) -> Option<(&'static str, &'static str)> {
    if round.stage != Stage::Playing {
        return None;
    }
    let phase = clock.phase();
    let Some(role) = you.role else {
        return Some(("Hồn ma", tip(None, phase)));
    };
    let wolf = role == Role::Wolf;
    if you.last_shot {
        return Some((
            "Phát cuối",
            "Đạn trúng ai người đó chết, kể cả người vô tội. Quá 6 giây mà không bắn là mất.",
        ));
    }
    if phase == Phase::Dusk {
        if round.wanted.is_some() && round.wanted == you.slot {
            return Some((
                "Bạn bị truy nã",
                "Đừng đánh trả, vô ích. Hãy chạy vòng quanh các căn nhà: trụ tới khi hết giờ là làng tha cho.",
            ));
        }
        if round.wanted.is_some() {
            return Some((
                "Truy nã",
                if wolf {
                    "Hãy đuổi theo như mọi người. Đứng ngoài nhìn dễ khiến làng để ý tới bạn."
                } else {
                    "Đánh kẻ bị truy nã nếu bạn tin làng đúng. Người đó chết thì vai sẽ lộ ra."
                },
            ));
        }
        if !round.tied.is_empty() {
            return Some((
                "Hòa phiếu",
                if round.mayor == you.slot {
                    "Bạn là Trưởng làng: bấm số của một người đang hòa. Hết giờ mà chưa chọn thì không ai bị truy nã."
                } else {
                    "Chỉ Trưởng làng được chọn ai bị truy nã. Hãy nhớ người đó chọn ai: Trưởng làng cũng có thể là sói."
                },
            ));
        }
        if clock.elapsed() >= VOTE_TIME {
            return Some((
                "Về nhà",
                if wolf {
                    "Cứ đi lại như mọi người. Bạn chỉ hóa sói trong màn đen, khi ai cũng đã bị đổi chỗ, nên không ai thấy."
                } else {
                    "Đêm xuống ai cũng bị đưa tới chỗ khác, kể cả người trong nhà. Khi hết màn đen, bạn có 5 giây để chạy."
                },
            ));
        }
    }
    let (skill, poison) = (you.skill_ready, you.poison_ready);
    let text = match (role, phase) {
        // Ngày đầu chưa có manh mối nào, thẻ mở màn đã nói đủ.
        (_, Phase::Day) if clock.day() == 1 => return None,
        (Role::Wolf, Phase::Day) if you.bloody => {
            return Some((
                "Chưa rửa máu",
                "Thỉnh thoảng bạn lại rơi một giọt ngay chỗ đứng. Hãy đi lại luôn và tránh xa những cặp mắt tò mò.",
            ));
        }
        (Role::Wolf, Phase::Night) if you.bloody => {
            return Some((
                "Vệt máu",
                "Máu nhỏ sau lưng đang chỉ đường tới bạn. Không rửa ở giếng thì ban ngày vẫn rơi máu; rửa thì có tiếng nước.",
            ));
        }
        (Role::Wolf, Phase::Night) if clock.remaining() <= AFTER_FEAST => {
            return Some((
                "Sắp sáng",
                "Không cần tìm chỗ nấp: màn đen đưa bạn tới chỗ khác rồi bạn mới về hình người.",
            ));
        }
        (Role::Knight, Phase::Night) if !skill => {
            "Cả làng đã biết bạn là Kỵ sĩ, sói cũng biết. Đánh cùng mọi người, đừng đứng một mình."
        }
        (Role::Knight, Phase::Night) if !you.shield => {
            "Khiên đã vỡ, cú vồ sau là chết. Lùi vào nhà, hoặc hiệu triệu nếu có người ở gần."
        }
        (Role::Seer, Phase::Night) if !skill => {
            "Kết quả đã ghi trong danh sách, chỉ bạn thấy. Ánh tím có thể đã làm lộ chỗ bạn: lùi xa cửa."
        }
        (Role::Guard, Phase::Night) if !skill => {
            "Khiên đã trao và chỉ đỡ một cú vồ. Giờ hãy lo cho mình: vào nhà và lùi xa cửa."
        }
        (Role::Witch, _) if !skill && poison => {
            "Bạn chỉ còn bình độc. Hãy giữ cho kẻ bạn chắc là sói: giết nhầm người tốt là giúp bầy sói."
        }
        // Hết chiêu thì việc nên làm cũng như Dân làng.
        (Role::Witch, _) if !skill => tip(Some(Role::Villager), phase),
        (Role::Witch, Phase::Dusk) if !poison => tip(Some(Role::Villager), phase),
        (Role::Knight | Role::Guard, Phase::Day | Phase::Dusk) if !skill => {
            tip(Some(Role::Villager), phase)
        }
        _ => tip(Some(role), phase),
    };
    let heading = match phase {
        Phase::Day => "Ban ngày",
        Phase::Dusk => "Hoàng hôn",
        Phase::Night => "Đêm xuống",
        Phase::Dawn => "Bình minh",
    };
    Some((heading, text))
}

#[derive(Component)]
struct Card;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Intro(Role),
    Advice(Phase, &'static str, &'static str),
}

/// Thẻ đang hiện gì và từ lúc nào.
#[derive(Default)]
struct Shown {
    role: Option<Role>,
    /// Thẻ mở màn còn hiện tới lúc này.
    intro_until: f32,
    page: Option<Page>,
    since: f32,
}

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, setup).add_systems(
        Update,
        (
            turn_page,
            // Trước `Server`, để `You` và `Round` cùng thuộc một khung hình.
            show_card
                .before(Server::Think)
                .run_if(|mode: Res<Mode>| *mode != Mode::Menu),
        ),
    );
}

pub fn paper(node: Node) -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            border: UiRect::all(px(5)),
            border_radius: BorderRadius::all(px(4)),
            ..node
        },
        BorderColor::all(WOOD),
        BackgroundColor(PAPER),
        Outline::new(px(1), px(0), Color::srgb(0.725, 0.541, 0.282)),
    )
}

/// Chữ trên giấy, không có bóng đen như chữ trên trời.
pub fn ink(text: impl Into<String>, font: TextFont, color: Color) -> impl Bundle {
    (
        Text::new(text),
        font,
        TextColor(color),
        TextShadow {
            color: Color::NONE,
            ..default()
        },
    )
}

fn setup(mut commands: Commands) {
    commands.spawn((
        Card,
        paper(Node {
            display: Display::None,
            position_type: PositionType::Absolute,
            // Ngay dưới danh sách người chơi.
            top: px(206),
            right: px(20),
            width: px(330),
            padding: UiRect::axes(px(14), px(8)),
            row_gap: px(5),
            ..default()
        }),
    ));
}

fn show_card(
    time: Res<Time<Real>>,
    you: Res<You>,
    clock: Res<Clock>,
    settings: Res<Settings>,
    round: Option<Single<&Round>>,
    mut shown: Local<Shown>,
    card: Single<(Entity, &mut Node), With<Card>>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs();
    let role = you.role.filter(|_| {
        round
            .as_ref()
            .is_some_and(|round| round.stage == Stage::Playing)
    });
    if shown.role != role {
        shown.role = role;
        shown.intro_until = now + INTRO_TIME;
    }
    let page = match (role, round) {
        // Bật lại thì trang được tính là mới, nên câu đang cần lại hiện ra.
        _ if !settings.guide => None,
        (Some(role), _) if now < shown.intro_until => Some(Page::Intro(role)),
        (_, Some(round)) => advice(&you, &round, &clock)
            .map(|(heading, text)| Page::Advice(clock.phase(), heading, text)),
        _ => None,
    };
    let (entity, mut node) = card.into_inner();
    if shown.page != page {
        shown.page = page;
        shown.since = now;
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|card| write_card(card, page));
    }
    let visible = match page {
        Some(Page::Intro(_)) => true,
        Some(Page::Advice(..)) => now - shown.since < ADVICE_TIME,
        None => false,
    };
    let display = if visible {
        Display::Flex
    } else {
        Display::None
    };
    if node.display != display {
        node.display = display;
    }
}

fn write_card(card: &mut ChildSpawnerCommands, page: Option<Page>) {
    let Some(page) = page else { return };
    match page {
        Page::Intro(role) => {
            card.spawn(ink(format!("Bạn là {}", role.name()), title(27.0), RED));
            for (label, text) in ["Mục tiêu. ", "Tuyệt chiêu. ", "Mẹo. "]
                .into_iter()
                .zip(intro(role))
            {
                card.spawn(ink(label, font(19.0), RED)).with_child((
                    TextSpan::new(text),
                    font(19.0),
                    TextColor(INK),
                ));
            }
        }
        Page::Advice(_, heading, text) => {
            card.spawn(ink(heading, title(27.0), RED));
            card.spawn(ink(text, font(19.0), INK));
        }
    }
    card.spawn(ink("H: tắt hướng dẫn", font(15.0), FADED))
        .insert(Node {
            align_self: AlignSelf::End,
            ..default()
        });
}

fn turn_page(keys: Res<ButtonInput<KeyCode>>, mut open: ResMut<Open>) {
    let Open::Guide(page) = *open else { return };
    let next = if keys.just_pressed(KeyCode::ArrowRight) {
        (page + 1).min(PAGES.len() - 1)
    } else if keys.just_pressed(KeyCode::ArrowLeft) {
        page.saturating_sub(1)
    } else {
        page
    };
    open.set_if_neq(Open::Guide(next));
}

/// Nút trong bảng; bấm thì mở `to`.
fn tab(row: &mut ChildSpawnerCommands, text: &str, dark: bool, to: Open) {
    row.spawn((
        Node {
            padding: UiRect::axes(px(18), px(5)),
            border_radius: BorderRadius::all(px(3)),
            ..default()
        },
        BackgroundColor(if dark { WOOD } else { TAN }),
    ))
    .with_child(ink(text, font(20.0), if dark { PAPER } else { INK }))
    .observe(move |_: On<PointerClick>, mut open: ResMut<Open>| *open = to);
}

pub fn open_book(commands: &mut Commands, page: usize) {
    let rule = |node: Node| {
        (
            Node {
                border: UiRect::vertical(px(1)),
                ..node
            },
            BorderColor::all(Color::srgb(0.647, 0.541, 0.345)),
        )
    };
    commands
        .spawn((
            Panel,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.02, 0.06, 0.6)),
            GlobalZIndex(1),
        ))
        .with_children(|panel| {
            panel
                .spawn(paper(Node {
                    width: px(1040),
                    height: px(640),
                    padding: UiRect::axes(px(28), px(14)),
                    row_gap: px(10),
                    ..default()
                }))
                .with_children(|book| {
                    book.spawn(ink("Hướng dẫn chơi", title(42.0), RED))
                        .insert(Node {
                            align_self: AlignSelf::Center,
                            ..default()
                        });
                    book.spawn(Node {
                        justify_content: JustifyContent::Center,
                        column_gap: px(8),
                        ..default()
                    })
                    .with_children(|tabs| {
                        for (i, (name, _)) in PAGES.iter().enumerate() {
                            tab(tabs, name, i == page, Open::Guide(i));
                        }
                    });
                    book.spawn(rule(Node {
                        flex_grow: 1.0,
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::SpaceEvenly,
                        ..default()
                    }))
                    .with_children(|rows| {
                        for (label, text) in PAGES[page].1 {
                            rows.spawn(Node {
                                align_items: AlignItems::FlexStart,
                                ..default()
                            })
                            .with_children(|row| {
                                row.spawn(ink(*label, font(22.0), RED)).insert(Node {
                                    width: px(168),
                                    flex_shrink: 0.0,
                                    ..default()
                                });
                                row.spawn(ink(*text, font(21.0), INK));
                            });
                        }
                    });
                    book.spawn(Node {
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|foot| {
                        foot.spawn(ink("Phím mũi tên trái, phải: lật trang", font(17.0), FADED));
                        tab(foot, "Đóng (Esc)", true, Open::Nothing);
                    });
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROLES: [Role; 7] = [
        Role::Wolf,
        Role::Villager,
        Role::Knight,
        Role::Seer,
        Role::Guard,
        Role::Witch,
        Role::Hunter,
    ];
    /// Một ngày, hoàng hôn, đêm và bình minh của ngày thứ hai.
    const PHASES: [f32; 4] = [324.0, 414.0, 504.0, 632.0];

    fn playing() -> Round {
        Round {
            stage: Stage::Playing,
            ..default()
        }
    }

    fn you(role: Role) -> You {
        You {
            slot: Some(0),
            role: Some(role),
            shield: role == Role::Knight,
            skill_ready: true,
            tool_ready: true,
            poison_ready: true,
            ..default()
        }
    }

    fn read(you: &You, round: &Round, at: f32) -> (&'static str, &'static str) {
        let (heading, text) =
            advice(you, round, &Clock(at)).expect("lúc nào cũng phải có lời nhắc");
        assert!(text.chars().count() <= 110, "quá dài: {text}");
        (heading, text)
    }

    #[test]
    fn every_role_has_its_own_short_advice_in_every_phase() {
        let mut seen = std::collections::HashSet::new();
        for at in PHASES {
            for role in ROLES {
                let (_, text) = read(&you(role), &playing(), at);
                assert!(seen.insert(text), "{role:?} trùng câu: {text}");
            }
            assert!(seen.insert(read(&You::default(), &playing(), at).1));
        }
        assert_eq!(
            advice(&you(Role::Wolf), &playing(), &Clock(5.0)),
            None,
            "đã có thẻ mở màn"
        );
        for stage in [Stage::Lobby, Stage::Over { village_won: true }] {
            let round = Round { stage, ..default() };
            assert_eq!(advice(&you(Role::Wolf), &round, &Clock(400.0)), None);
        }
    }

    #[test]
    fn advice_follows_what_just_happened() {
        let [day, dusk, night, dawn] = PHASES;
        let hunting = dusk + VOTE_TIME;
        let hunt = |slot| Round {
            wanted: Some(slot),
            ..playing()
        };
        for role in ROLES {
            assert_eq!(read(&you(role), &hunt(0), hunting).0, "Bạn bị truy nã");
            assert_eq!(read(&you(role), &hunt(3), hunting).0, "Truy nã");
            assert_eq!(read(&you(role), &playing(), hunting).0, "Về nhà");
            let tie = |mayor| Round {
                mayor: Some(mayor),
                tied: vec![0, 3],
                ..playing()
            };
            let (mine, theirs) = (tie(0), tie(3));
            assert!(read(&you(role), &mine, hunting).1.contains("bấm số"));
            assert!(!read(&you(role), &theirs, hunting).1.contains("bấm số"));
        }
        let shot = You {
            last_shot: true,
            ..you(Role::Hunter)
        };
        assert_eq!(read(&shot, &playing(), night).0, "Phát cuối");
        let bloody = You {
            bloody: true,
            ..you(Role::Wolf)
        };
        assert_eq!(read(&bloody, &playing(), dawn - 15.0).0, "Vệt máu");
        assert_eq!(read(&bloody, &playing(), day).0, "Chưa rửa máu");
        assert_eq!(
            read(&you(Role::Wolf), &playing(), dawn - 15.0).0,
            "Sắp sáng"
        );

        let spent = |role| You {
            skill_ready: false,
            ..you(role)
        };
        for role in [Role::Knight, Role::Seer, Role::Guard, Role::Witch] {
            assert_ne!(
                read(&spent(role), &playing(), night),
                read(&you(role), &playing(), night)
            );
        }
        let broken = You {
            shield: false,
            ..you(Role::Knight)
        };
        assert!(read(&broken, &playing(), night).1.contains("Khiên đã vỡ"));
        // Sáng ra lượt soi chưa được nạp lại, nhưng lời nhắc vẫn phải là của Tiên tri.
        assert_eq!(
            read(&spent(Role::Seer), &playing(), dawn),
            read(&you(Role::Seer), &playing(), dawn)
        );
        let empty = You {
            poison_ready: false,
            ..spent(Role::Witch)
        };
        for at in PHASES {
            assert_eq!(
                read(&empty, &playing(), at),
                read(&you(Role::Villager), &playing(), at)
            );
        }
    }

    #[test]
    fn advice_never_depends_on_other_peoples_secrets() {
        // Phiếu và vai đã lộ của người khác không được đổi lời nhắc, kẻo nhìn thẻ mà đoán ra gì đó.
        let mut loud = playing();
        loud.votes = [3; 8];
        loud.roles[3] = Some(Role::Wolf);
        for role in ROLES {
            for at in PHASES {
                assert_eq!(
                    read(&you(role), &loud, at),
                    read(&you(role), &playing(), at)
                );
            }
            let text = intro(role).join(" ");
            assert!(!text.is_empty() && text.chars().count() < 260, "{role:?}");
        }
    }
}
