//! Menu và mọi dòng chữ trên màn hình.

use std::net::Ipv4Addr;

use bevy::{input::keyboard::KeyboardInput, prelude::*};
use bevy_replicon::prelude::*;

use crate::{
    avatar::{Avatar, color, name, report_missing},
    clock::{Clock, Phase, font, title},
    net::{Mode, News, You, connect, lan_address},
    player::Watching,
    round::{Role, Round, SLOTS, Stage, VOTE_TIME, Wish},
    settings::{SettingsOpen, panel_closed},
};

const NEWS_TIME: f32 = 9.0;
const NEWS_LINES: usize = 7;

#[derive(Component)]
pub struct Menu;
#[derive(Component, Clone, Copy, PartialEq)]
enum Item {
    Solo,
    Wish,
    Host,
    Join,
    Settings,
}
#[derive(Component)]
struct Notice;
#[derive(Component)]
struct Status;
#[derive(Component)]
struct Hints;
#[derive(Component)]
struct Feed;
#[derive(Component)]
struct Banner;
#[derive(Component)]
struct Row(u8);

/// Địa chỉ đang gõ dở.
#[derive(Resource, Default)]
struct Address(String);
#[derive(Resource, Default)]
struct Lines(Vec<(f32, String)>);
#[derive(Resource)]
struct Lan(Option<Ipv4Addr>);
/// Giữ hai font luôn được nạp; `font` và `title` gọi chúng bằng tên.
#[derive(Resource)]
struct Fonts {
    _loaded: [Handle<Font>; 2],
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Address>()
        .init_resource::<Lines>()
        .insert_resource(Lan(lan_address()))
        .add_systems(Startup, setup)
        // Test chạy không có bộ nạp font.
        .add_systems(Startup, load_fonts.run_if(resource_exists::<Assets<Font>>))
        .add_systems(
            Update,
            report_missing::<Font>.run_if(resource_exists::<Fonts>),
        )
        .add_systems(
            Update,
            ((type_address, menu_keys).run_if(panel_closed), label_menu)
                .run_if(|mode: Res<Mode>| *mode == Mode::Menu),
        )
        .add_systems(
            Update,
            (show_status, show_hints, show_rows, show_banner)
                .run_if(|mode: Res<Mode>| *mode != Mode::Menu),
        )
        .add_systems(Update, show_news)
        // Bóng đổ để chữ đọc được trên cả trời sáng lẫn tường tối.
        .add_observer(|text: On<Add<Text>>, mut commands: Commands| {
            commands.entity(text.entity).insert(TextShadow {
                offset: Vec2::splat(1.5),
                color: Color::BLACK,
            });
        });
}

fn load_fonts(server: Res<AssetServer>, mut commands: Commands) {
    commands.insert_resource(Fonts {
        _loaded: ["AlegreyaSans-Medium.ttf", "GrenzeGotisch.ttf"]
            .map(|file| server.load(format!("fonts/{file}"))),
    });
}

fn corner(node: Node) -> Node {
    Node {
        position_type: PositionType::Absolute,
        ..node
    }
}

/// Nút bấm dùng chung cho menu và bảng cài đặt.
pub fn button() -> impl Bundle {
    (
        Node {
            width: px(520),
            padding: UiRect::axes(px(20), px(12)),
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(Color::srgba(0.25, 0.12, 0.1, 0.9)),
    )
}

fn setup(mut commands: Commands) {
    commands.spawn((
        Status,
        Text::default(),
        font(20.0),
        corner(Node {
            top: px(54),
            left: px(20),
            ..default()
        }),
    ));
    commands.spawn((
        Hints,
        Text::default(),
        font(16.0),
        corner(Node {
            bottom: px(16),
            left: px(20),
            ..default()
        }),
    ));
    commands.spawn((
        Feed,
        Text::default(),
        font(18.0),
        corner(Node {
            bottom: px(80),
            left: px(20),
            ..default()
        }),
    ));
    commands
        .spawn(corner(Node {
            top: percent(18),
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        }))
        .with_child((
            Banner,
            Text::default(),
            title(44.0),
            TextLayout::justify(Justify::Center),
        ));
    commands
        .spawn(corner(Node {
            top: px(16),
            right: px(20),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::End,
            ..default()
        }))
        .with_children(|list| {
            for slot in 0..SLOTS {
                list.spawn((
                    Row(slot),
                    Text::default(),
                    font(18.0),
                    TextColor(color(slot).lighter(0.15)),
                    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
                    // Chưa vào ván thì dòng trống vẫn hiện nền thành một vạch đen.
                    Visibility::Hidden,
                ));
            }
        });

    commands
        .spawn((
            Menu,
            corner(Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(14),
                ..default()
            }),
            BackgroundColor(Color::srgba(0.02, 0.02, 0.06, 0.6)),
        ))
        .with_children(|menu| {
            menu.spawn((Text::new("Ma Sói"), title(96.0)));
            for item in [
                Item::Solo,
                Item::Wish,
                Item::Host,
                Item::Join,
                Item::Settings,
            ] {
                menu.spawn((item, button()))
                    .with_child((Text::default(), font(24.0)))
                    .observe(move |_: On<PointerClick>, mut commands: Commands| {
                        commands.queue(move |world: &mut World| choose(world, item));
                    });
            }
            menu.spawn((Notice, Text::default(), font(18.0)));
        });
}

fn choose(world: &mut World, item: Item) {
    if *world.resource::<Mode>() != Mode::Menu {
        return;
    }
    let mode = match item {
        Item::Solo => Mode::Solo,
        Item::Host => Mode::Host,
        Item::Settings => {
            world.resource_mut::<SettingsOpen>().0 = true;
            return;
        }
        Item::Wish => {
            let mut wish = world.resource_mut::<Wish>();
            wish.0 = match wish.0 {
                None => Some(Role::Wolf),
                Some(Role::Wolf) => Some(Role::Knight),
                Some(Role::Knight) => Some(Role::Seer),
                Some(Role::Seer) => Some(Role::Guard),
                Some(Role::Guard) => Some(Role::Witch),
                Some(Role::Witch) => Some(Role::Hunter),
                Some(Role::Hunter) => Some(Role::Villager),
                Some(Role::Villager) => None,
            };
            return;
        }
        Item::Join => {
            let typed = world.resource::<Address>().0.clone();
            match typed.parse() {
                Ok(ip) => Mode::Join(ip),
                Err(_) => {
                    notice(
                        world,
                        "Gõ địa chỉ IP của chủ phòng, ví dụ 192.168.1.5".into(),
                    );
                    return;
                }
            }
        }
    };
    if let Err(error) = connect(world, mode) {
        notice(world, format!("Không kết nối được: {error}"));
        return;
    }
    let mut menus = world.query_filtered::<Entity, With<Menu>>();
    if let Ok(menu) = menus.single(world) {
        world.despawn(menu);
    }
}

fn notice(world: &mut World, text: String) {
    let mut notices = world.query_filtered::<&mut Text, With<Notice>>();
    if let Ok(mut notice) = notices.single_mut(world) {
        notice.0 = text;
    }
}

fn type_address(mut keys: MessageReader<KeyboardInput>, mut address: ResMut<Address>) {
    for key in keys.read().filter(|key| key.state.is_pressed()) {
        if key.key_code == KeyCode::Backspace {
            address.0.pop();
        } else if let Some(text) = &key.text {
            let allowed = text.chars().filter(|c| c.is_ascii_digit() || *c == '.');
            address.0.extend(allowed);
            address.0.truncate(15);
        }
    }
}

fn menu_keys(keys: Res<ButtonInput<KeyCode>>, address: Res<Address>, mut commands: Commands) {
    if keys.just_pressed(KeyCode::Enter) {
        let item = if address.0.is_empty() {
            Item::Solo
        } else {
            Item::Join
        };
        commands.queue(move |world: &mut World| choose(world, item));
    }
}

fn label_menu(
    wish: Res<Wish>,
    address: Res<Address>,
    items: Query<(&Item, &Children)>,
    mut texts: Query<&mut Text>,
) {
    for (item, children) in &items {
        let label = match item {
            Item::Solo => "Chơi một mình (Enter)".into(),
            Item::Wish => format!(
                "Vai khi chơi một mình: {}",
                wish.0.map_or("Ngẫu nhiên", Role::name)
            ),
            Item::Host => "Mở phòng cho bạn bè".into(),
            Item::Join if address.0.is_empty() => "Vào phòng: gõ địa chỉ IP".into(),
            Item::Join => format!("Vào phòng: {} (Enter)", address.0),
            Item::Settings => "Cài đặt (Esc)".into(),
        };
        for &child in children {
            if let Ok(mut text) = texts.get_mut(child) {
                text.set_if_neq(Text(label.clone()));
            }
        }
    }
}

fn show_status(
    mode: Res<Mode>,
    lan: Res<Lan>,
    you: Res<You>,
    clock: Res<Clock>,
    client: Res<State<ClientState>>,
    round: Option<Single<&Round>>,
    watching: Res<Watching>,
    mut status: Single<&mut Text, With<Status>>,
) {
    let text = match (&*mode, client.get(), round) {
        (Mode::Join(ip), ClientState::Connecting, _) => format!("Đang kết nối tới {ip}…"),
        (Mode::Join(ip), ClientState::Disconnected, _) => {
            format!("Mất kết nối với {ip}. Hãy đóng game và vào lại.")
        }
        (_, _, None) => "Đang tải…".into(),
        (_, _, Some(round)) => match (round.stage, you.slot) {
            (Stage::Lobby, _) => {
                let address = match (&*mode, lan.0) {
                    (Mode::Host, Some(ip)) => format!("\nBạn bè vào bằng địa chỉ: {ip}"),
                    _ => String::new(),
                };
                let start = if *mode == Mode::Host {
                    "Bấm Enter để bắt đầu"
                } else {
                    "Chờ chủ phòng bắt đầu"
                };
                format!("Phòng chờ: {} người. {start}.{address}", round.humans)
            }
            (_, None) => format!(
                "Bạn đã chết. Đang theo {} · Chuột trái: đổi người · Q: gõ cửa hồn ma",
                name(watching.0)
            ),
            (_, Some(slot)) => {
                let role = you.role.map_or("?", Role::name);
                let mut text = format!(
                    "Bạn là {} · {role} · Máu {}",
                    name(slot),
                    "♥".repeat(you.health as usize)
                );
                let mates: Vec<_> = you
                    .pack
                    .iter()
                    .filter(|&&mate| mate != slot)
                    .map(|&mate| name(mate))
                    .collect();
                if !mates.is_empty() {
                    text += &format!("\nĐồng bọn: {}", mates.join(", "));
                }
                if you.last_shot {
                    text += "\nPHÁT CUỐI: nhắm và bấm chuột trái!";
                } else if you.stunned && clock.phase() == Phase::Night {
                    text += "\nĐang choáng…";
                }
                if clock.phase() == Phase::Day && round.humans > 1 && round.ready > 0 {
                    text += &format!("\n{}/{} người muốn bỏ qua ngày", round.ready, round.humans);
                }
                text
            }
        },
    };
    status.set_if_neq(Text(text));
}

fn show_hints(
    mode: Res<Mode>,
    you: Res<You>,
    clock: Res<Clock>,
    mut hints: Single<&mut Text, With<Hints>>,
) {
    let phase = clock.phase();
    let night = phase == Phase::Night;
    let mut parts = vec![];
    if let Some(role) = you.role {
        let is_wolf_now = role == Role::Wolf && night;
        parts.push(if is_wolf_now {
            "Chuột trái: vồ dân, phá cửa (3 cú)"
        } else {
            "Chuột trái: đánh sói hoặc người bị truy nã"
        });
        if you.skill_ready {
            parts.push(match role {
                Role::Knight => "Q: hiệu triệu dân quanh bạn",
                Role::Seer if night => "Q: soi người trước mặt",
                Role::Seer => "Đêm xuống bấm Q để soi một người",
                Role::Guard => "Q: từ hoàng hôn, đặt khiên lên người trước mặt",
                Role::Witch => "Q: cứu sống xác bên cạnh",
                Role::Hunter => "Khi chết bạn được bắn một phát",
                Role::Wolf | Role::Villager => "",
            });
        }
        if role == Role::Witch && you.poison_ready {
            parts.push("R: đầu độc người trước mặt");
        }
        if role == Role::Knight && you.shield {
            parts.push("Khiên: đỡ được một cú vồ");
        }
        if you.tool_ready && !is_wolf_now {
            parts.push(if matches!(phase, Phase::Day | Phase::Dusk) {
                "E: gia cố cửa bên cạnh"
            } else {
                "E: ném đuốc làm chậm sói"
            });
        }
        if phase == Phase::Day {
            parts.push("Enter: bỏ qua ngày");
        }
    }
    parts.retain(|part| !part.is_empty());
    // Người chết chỉ xoay camera, phần còn lại đã ghi ở dòng trạng thái.
    let moves = if you.slot.is_some() {
        " · WASD: đi · Shift: chạy · Space: nhảy · 1-8: bỏ phiếu/tố cáo"
    } else {
        ""
    };
    let fast = if *mode == Mode::Solo {
        " · Giữ T: tua"
    } else {
        ""
    };
    let text = format!(
        "{}\nBấm chuột: xoay camera · Esc: thả chuột, bấm lần nữa để cài đặt{moves}{fast}",
        parts.join(" · ")
    );
    hints.set_if_neq(Text(text));
}

fn show_rows(
    clock: Res<Clock>,
    you: Res<You>,
    round: Option<Single<&Round>>,
    avatars: Query<&Avatar>,
    mut rows: Query<(&Row, &mut Text, &mut Visibility)>,
) {
    let Some(round) = round else { return };
    for (row, mut text, mut visibility) in &mut rows {
        visibility.set_if_neq(Visibility::Inherited);
        let slot = row.0;
        let mut line = format!("{} {}", slot + 1, name(slot));
        if you.slot == Some(slot) {
            line += " (bạn)";
        }
        if let Some(role) = round.roles[slot as usize] {
            line += &format!(" · {}", role.name());
        } else if you.pack.contains(&slot) {
            line += " · sói";
        }
        if !avatars.iter().any(|avatar| avatar.0 == slot) {
            line += " · đã chết";
        } else if round.wanted == Some(slot) {
            line += " · TRUY NÃ";
        } else if clock.phase() == Phase::Dusk {
            let votes = round
                .votes
                .iter()
                .filter(|vote| **vote == Some(slot))
                .count();
            if votes > 0 {
                line += &format!(" · {votes} phiếu");
            }
        }
        text.set_if_neq(Text(line));
    }
}

fn show_banner(
    clock: Res<Clock>,
    open: Res<SettingsOpen>,
    round: Option<Single<&Round>>,
    mut banner: Single<&mut Text, With<Banner>>,
) {
    let text = match round.as_ref().map(|round| (round.stage, round.wanted)) {
        // Nằm đúng chỗ tiêu đề bảng Cài đặt.
        _ if open.0 => String::new(),
        Some((Stage::Over { village_won }, _)) => if village_won {
            "Dân làng thắng\nHai con sói đã bị tiêu diệt"
        } else {
            "Ma sói thắng\nLàng không còn đủ người chống lại"
        }
        .into(),
        Some((Stage::Playing, Some(wanted))) => format!("Truy nã: {}", name(wanted)),
        Some((Stage::Playing, None))
            if clock.phase() == Phase::Dusk && clock.elapsed() < VOTE_TIME =>
        {
            format!(
                "Họp làng · còn {} giây để bỏ phiếu",
                (VOTE_TIME - clock.elapsed()).ceil()
            )
        }
        _ => String::new(),
    };
    banner.set_if_neq(Text(text));
}

fn show_news(
    time: Res<Time>,
    mut news: MessageReader<News>,
    mut lines: ResMut<Lines>,
    mut feed: Single<&mut Text, With<Feed>>,
) {
    let now = time.elapsed_secs();
    lines
        .0
        .extend(news.read().map(|line| (now, line.0.clone())));
    lines.0.retain(|(born, _)| now - born < NEWS_TIME);
    let skip = lines.0.len().saturating_sub(NEWS_LINES);
    let text: Vec<_> = lines.0[skip..].iter().map(|line| line.1.as_str()).collect();
    feed.set_if_neq(Text(text.join("\n")));
}
