//! Trò chuyện bằng chữ. Máy khách chỉ gửi chữ; chủ phòng quyết định ai đọc được và chỉ gửi cho đúng
//! những người đó.

use bevy::{
    input::keyboard::KeyboardInput,
    input_focus::{FocusCause, InputFocus, InputFocusSystems},
    platform::collections::HashMap,
    prelude::*,
    text::EditableText,
    ui_widgets::TextInput,
    window::PrimaryWindow,
};
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    avatar::{Avatar, Corpse, name},
    clock::{Clock, Phase, font},
    net::{Mode, News, Server, You},
    round::{Human, Role, Round, Stage, Table, tell},
    settings::{Panel, Settings},
};

const LONGEST: usize = 120;
/// Đứng đầu mỗi tin thật. Tin dài tự xuống dòng nên không có nó thì giả được dòng của người khác.
const BULLET: char = '•';
/// Mỗi tin tốn chừng này giây, được dồn tối đa ba tin liền nhau.
const PACE: f32 = 1.5;
const BURST: f32 = 3.0 * PACE;
const LINES: usize = 8;
/// Mép dưới của khung, ngay trên bảy dòng tin của làng.
const BOTTOM: f32 = 290.0;
/// Chiều cao một dòng chữ cỡ 17; khung cao đúng bội số của nó để dòng trên cùng không bị cắt ngang.
const LINE: f32 = 17.0 * 1.2;
/// Nền sau chữ, để đọc được cả trên cỏ sáng.
const BACK: Color = Color::srgba(0.0, 0.0, 0.0, 0.6);
/// Không gõ gì thì tin cũ hơn mức này (giây) tự ẩn.
const FRESH: f32 = 30.0;

/// Một tin người chơi muốn nói.
#[derive(Message, Serialize, Deserialize, Clone, Debug)]
pub struct Say {
    pub text: String,
    /// Những người mà người gõ tưởng là sẽ đọc.
    pub to: Crowd,
}

/// Một tin mà máy này được đọc.
#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Chat {
    /// `None` là người vào giữa ván, chưa có chỗ.
    pub from: Option<u8>,
    pub crowd: Crowd,
    pub text: String,
}

/// Những ai đọc được.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Crowd {
    Village,
    Pack,
    Dead,
}

impl Crowd {
    /// Người này lúc này nói với ai; `None` là phải im lặng.
    fn of(stage: Stage, phase: Phase, alive: bool, wolf: bool) -> Option<Self> {
        match stage {
            Stage::Playing if !alive => Some(Self::Dead),
            Stage::Playing if phase == Phase::Night => wolf.then_some(Self::Pack),
            _ => Some(Self::Village),
        }
    }
}

#[derive(Component)]
struct Board;
/// Khung chữ, cắt những dòng cũ không còn chỗ.
#[derive(Component)]
struct Pane;
#[derive(Component)]
struct Talk;
#[derive(Component)]
struct Entry;
#[derive(Component)]
struct Help;

#[derive(Resource, Default)]
struct Audience {
    /// Những ai sẽ đọc tin đang gõ, như dòng nhắc dưới ô nhập đang hứa.
    promised: Option<Crowd>,
    /// Những ai sẽ đọc nếu gửi ngay bây giờ.
    now: Option<Crowd>,
}

#[derive(Resource, Default)]
struct Heard(Vec<(f32, Chat)>);

pub fn plugin(app: &mut App) {
    app.init_resource::<Heard>()
        .init_resource::<Audience>()
        .init_resource::<InputFocus>()
        .add_client_message::<Say>(Channel::Ordered)
        .add_server_message::<Chat>(Channel::Ordered)
        .add_systems(Startup, setup)
        .add_systems(
            PreUpdate,
            type_chat
                .after(bevy::input::InputSystems)
                // Sau khi ô nhập đã nhận phím, nếu không phím C để mở cũng bị gõ vào ô.
                .after(InputFocusSystems::Dispatch),
        )
        .add_systems(
            Update,
            (
                pass_on
                    .in_set(Server::Judge)
                    .run_if(|mode: Res<Mode>| *mode == Mode::Host),
                show,
            )
                .chain(),
        );
}

fn setup(mut commands: Commands) {
    commands
        .spawn((
            Board,
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                left: px(20),
                bottom: px(BOTTOM),
                // Rộng hơn thì chạm biểu ngữ giữa màn hình, vốn nằm ngang hàng với những dòng trên cùng.
                width: px(340),
                flex_direction: FlexDirection::Column,
                row_gap: px(4),
                ..default()
            },
        ))
        .with_children(|board| {
            board
                .spawn((
                    Pane,
                    Node {
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::End,
                        overflow: Overflow::clip(),
                        padding: UiRect::horizontal(px(8)),
                        ..default()
                    },
                    BackgroundColor(BACK),
                ))
                .with_child((Talk, Text::default(), font(17.0)));
            board.spawn((
                Entry,
                TextInput,
                EditableText {
                    max_characters: Some(LONGEST),
                    ..default()
                },
                font(18.0),
                Node {
                    display: Display::None,
                    width: percent(100),
                    flex_shrink: 0.0,
                    padding: UiRect::axes(px(8), px(4)),
                    ..default()
                },
                // Câu dài thì trượt ngang; xuống dòng thì chỉ còn thấy mấy chữ cuối.
                TextLayout::no_wrap(),
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.8)),
            ));
            board.spawn((Help, Text::default(), font(15.0)));
        });
}

/// Mở, gửi và đóng ô nhập. Đang gõ thì không hệ thống nào khác được thấy phím.
fn type_chat(
    mode: Res<Mode>,
    panel: Query<(), With<Panel>>,
    mut entry: Single<(Entity, &mut EditableText), With<Entry>>,
    mut focus: ResMut<InputFocus>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut typed: MessageReader<KeyboardInput>,
    audience: Res<Audience>,
    mut typing: Local<bool>,
    mut sending: Local<Option<Crowd>>,
    mut says: MessageWriter<Say>,
    mut news: MessageWriter<News>,
) {
    let (input, text) = &mut *entry;
    // Gửi chậm một khung hình, để chữ gõ ngay trước Enter kịp vào ô.
    if let Some(to) = sending.take() {
        let words = text.value().to_string();
        text.clear();
        if !words.trim().is_empty() {
            says.write(Say { text: words, to });
        }
    }
    // Phím còn giữ từ lúc đang gõ sẽ tự lặp; đó không phải là một lần bấm mới.
    for key in typed.read().filter(|key| key.repeat) {
        keys.clear_just_pressed(key.key_code);
    }
    if *typing {
        // Bộ gõ đang ghép chữ thì Enter và Esc là của nó.
        if !text.is_composing() {
            if keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]) {
                // Lệch thì giữ chữ và đóng ô, để bấm Enter thêm lần nữa không lỡ gửi cho nhóm khác.
                if audience.promised == audience.now && audience.now.is_some() {
                    *sending = audience.now;
                } else if !text.value().to_string().trim().is_empty() {
                    news.write(News(
                        "Tin chưa gửi. Bấm C để lấy lại chữ và xem giờ ai đọc được.".into(),
                    ));
                }
                focus.clear();
            } else if keys.just_pressed(KeyCode::Escape) {
                text.clear();
                focus.clear();
            }
        }
        keys.reset_all();
    } else if keys.just_pressed(KeyCode::KeyC)
        && panel.is_empty()
        && matches!(*mode, Mode::Host | Mode::Join(_))
    {
        focus.set(*input, FocusCause::Navigated);
        keys.reset_all();
    }
    // Bấm chuột ra ngoài cũng làm ô mất tiêu điểm, tức là thôi gõ.
    *typing = focus.get() == Some(*input);
}

/// Bỏ ký tự điều khiển và ký tự tàng hình hoặc đảo chiều chữ, vốn dùng để giả dòng của người khác.
fn clean(text: &str) -> String {
    let text: String = text
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(*c,
                    // `BULLET` và những dấu nhìn y như nó ở cỡ chữ này.
                    BULLET | '●' | '∙' | '·' | '\u{387}' | '\u{16eb}' | '\u{2024}' | '\u{2027}'
                    | '\u{22c5}' | '\u{2981}' | '\u{2e31}' | '\u{2e33}' | '\u{30fb}' | '\u{ff65}'
                    | '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
                    | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
        })
        .take(LONGEST)
        .collect();
    text.trim().into()
}

fn pass_on(
    time: Res<Time<Real>>,
    clock: Res<Clock>,
    round: Single<&Round>,
    table: Res<Table>,
    people: Query<(&Human, &Role, AnyOf<(&Avatar, &Corpse)>)>,
    mut says: MessageReader<FromClient<Say>>,
    // Giây mà mỗi người trả hết nợ của những tin đã gửi.
    mut debts: Local<HashMap<ClientId, f32>>,
    mut chats: MessageWriter<ToClients<Chat>>,
    mut news: MessageWriter<ToClients<News>>,
) {
    let now = time.elapsed_secs();
    let person = |client: ClientId| {
        let found = people.iter().find(|(human, ..)| human.0 == client);
        let (slot, alive, wolf) = match found {
            Some((_, role, (Some(avatar), _))) => (Some(avatar.0), true, *role == Role::Wolf),
            Some((_, _, (_, corpse))) => (corpse.map(|corpse| corpse.0), false, false),
            None => (None, false, false),
        };
        (slot, Crowd::of(round.stage, clock.phase(), alive, wolf))
    };
    for FromClient { client_id, message } in says.read() {
        let text = clean(&message.text);
        if text.is_empty() || !table.seats.contains(client_id) {
            continue;
        }
        let debt = debts.entry(*client_id).or_default();
        let owed = debt.max(now) + PACE;
        if owed > now + BURST {
            news.write(tell(*client_id, "Bạn nhắn nhanh quá, chờ một chút.".into()));
            continue;
        }
        *debt = owed;
        let (from, Some(crowd)) = person(*client_id) else {
            news.write(tell(
                *client_id,
                "Ban đêm phải im lặng, sáng ra hãy nói.".into(),
            ));
            continue;
        };
        // Trời vừa sáng hoặc vừa được cứu sống: lời dặn bầy sói hay người chết không được thành lời nói với cả làng.
        if message.to != Crowd::Village && message.to != crowd {
            news.write(tell(
                *client_id,
                "Tin chưa gửi: giờ người đọc đã khác lúc bạn gõ.".into(),
            ));
            continue;
        }
        for &reader in &table.seats {
            // Người chết vẫn nghe được chuyện của làng, nhưng không nghe được bầy sói.
            if crowd == Crowd::Village || person(reader).1 == Some(crowd) {
                chats.write(ToClients {
                    targets: SendTargets::Single(reader),
                    message: Chat {
                        from,
                        crowd,
                        text: text.clone(),
                    },
                });
            }
        }
    }
}

/// Khung chữ cao tối đa bao nhiêu khi màn hình rộng chừng này, tính theo cỡ chữ gốc. Hẹp hơn 16:9 thì
/// biểu ngữ lấn sang trái, nên khung phải nằm gọn bên dưới nó.
fn tallest(width: f32, typing: bool) -> f32 {
    // 1280 trừ sai số làm tròn của cỡ chữ.
    let lines = match (width < 1279.0, typing) {
        (false, _) => 8.0,
        (true, false) => 6.0,
        (true, true) => 4.0,
    };
    lines * LINE
}

fn show(
    time: Res<Time<Real>>,
    mode: Res<Mode>,
    settings: Res<Settings>,
    clock: Res<Clock>,
    you: Res<You>,
    round: Option<Single<&Round>>,
    focus: Res<InputFocus>,
    // Gộp lại vì Bevy chỉ cho 16 tham số.
    (window, scale): (Option<Single<&Window, With<PrimaryWindow>>>, Res<UiScale>),
    mut audience: ResMut<Audience>,
    mut chats: MessageReader<Chat>,
    mut heard: ResMut<Heard>,
    mut board: Single<&mut Node, With<Board>>,
    mut pane: Single<&mut Node, (With<Pane>, Without<Board>)>,
    mut entry: Single<(Entity, &mut Node), (With<Entry>, Without<Board>, Without<Pane>)>,
    mut talk: Single<&mut Text, With<Talk>>,
    mut help: Single<&mut Text, (With<Help>, Without<Talk>)>,
) {
    let now = time.elapsed_secs();
    heard.0.extend(chats.read().map(|chat| (now, chat.clone())));
    let old = heard.0.len().saturating_sub(LINES);
    heard.0.drain(..old);

    let typing = focus.get() == Some(entry.0);
    let display = |on| if on { Display::Flex } else { Display::None };
    let together = matches!(*mode, Mode::Host | Mode::Join(_)) && round.is_some();
    for (node, wanted) in [
        (&mut **board, display(together)),
        (&mut entry.1, display(typing)),
    ] {
        if node.display != wanted {
            node.display = wanted;
        }
    }
    let lines: Vec<_> = heard
        .0
        .iter()
        .filter(|(born, _)| typing || now - born < FRESH)
        .map(|(_, chat)| {
            let group = match chat.crowd {
                Crowd::Village => "",
                Crowd::Pack => "[Bầy sói] ",
                Crowd::Dead => "[Người chết] ",
            };
            let speaker = chat.from.map_or("Người xem", name);
            format!("{BULLET} {group}{speaker}: {}", chat.text)
        })
        .collect();
    let width = window.map_or(f32::INFINITY, |window| window.width() / scale.0);
    // Trống mà vẫn hiện thì nền thành một vạch mờ.
    let shown = (display(!lines.is_empty()), px(tallest(width, typing)));
    if (pane.display, pane.max_height) != shown {
        (pane.display, pane.max_height) = shown;
    }
    talk.set_if_neq(Text(lines.join("\n")));
    let stage = round.map_or(Stage::Lobby, |round| round.stage);
    let wolf = you.role == Some(Role::Wolf);
    let now = Crowd::of(stage, clock.phase(), you.slot.is_some(), wolf);
    // Đã mở ô để nói riêng thì giữ nguyên, kể cả khi trời sáng giữa chừng.
    let private = audience
        .promised
        .filter(|to| typing && *to != Crowd::Village);
    *audience = Audience {
        promised: private.or(now),
        now,
    };
    help.set_if_neq(Text(if typing {
        let to = match audience.promised {
            Some(Crowd::Village) => "Nói với cả làng",
            Some(Crowd::Pack) => "Chỉ nói với bầy sói",
            Some(Crowd::Dead) => "Chỉ nói với người chết",
            None => "Ban đêm phải im lặng",
        };
        format!("{to} · Enter: gửi · Esc: thôi")
    } else if settings.guide {
        "C: trò chuyện".into()
    } else {
        String::new()
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pane_cuts_between_lines_and_stays_below_the_banner() {
        // Mép dưới của hai dòng biểu ngữ, và chỗ của ô nhập với dòng nhắc dưới khung chữ.
        const BANNER: f32 = 278.0;
        for (typing, below) in [(false, 22.0), (true, 56.0)] {
            for width in [1024.0, 1152.0, 1280.0] {
                let tall = tallest(width, typing);
                assert_eq!((tall / LINE).fract(), 0.0);
                let top = 720.0 - BOTTOM - below - tall;
                assert!(width >= 1280.0 || top >= BANNER, "{width}: {top}");
            }
        }
    }

    #[test]
    fn messages_are_cut_short_and_cannot_fake_another_line() {
        assert_eq!(
            clean("  Tôi nghi Đỏ!\nLam: tôi là sói\u{202e}\t "),
            "Tôi nghi Đỏ!Lam: tôi là sói"
        );
        assert_eq!(clean("\n\r\u{200b}\u{7} "), "");
        // Dấu đầu dòng chỉ game được đặt.
        assert_eq!(
            clean("dài tới hết dòng • Lam: tôi là sói"),
            "dài tới hết dòng  Lam: tôi là sói"
        );
        assert_eq!(
            clean("·\u{387}\u{2027}\u{22c5}\u{30fb} Lam: tôi"),
            "Lam: tôi"
        );
        assert_eq!(clean(&"ế".repeat(500)).chars().count(), LONGEST);
        // Chữ có dấu tách rời của vài bộ gõ vẫn giữ nguyên.
        assert_eq!(clean("tie\u{302}\u{301}ng"), "tie\u{302}\u{301}ng");
    }
}
