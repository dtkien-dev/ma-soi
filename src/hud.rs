//! Menu và mọi dòng chữ trên màn hình.

use std::net::Ipv4Addr;

use bevy::{
    clipboard::Clipboard, input::keyboard::KeyboardInput, picking::hover::Hovered, prelude::*,
    text::FontCx,
};
use bevy_replicon::prelude::*;
use bevy_replicon_renet::netcode::{NetcodeClientTransport, NetcodeDisconnectReason};

use crate::{
    avatar::{Aura, Avatar, color, name, report_missing},
    clock::{BLACKOUT, Clock, Phase, font, title},
    guide::{FADED, RED, WOOD, ink, paper},
    net::{Mode, News, Room, You, connect, lan_address},
    player::Watching,
    round::{CHOICE_END, Role, Round, SLOTS, Stage, VOTE_TIME, Wish},
    settings::{Open, Settings, panel_closed},
    tunnel::{FULL, Tunnel},
    village::at_well,
};

/// Nền sau chữ, để đọc được cả trên trời sáng.
const ROW: Color = Color::srgba(0.0, 0.0, 0.0, 0.55);
/// Nền danh sách người chơi, đủ đặc để mái ngói sáng phía sau không làm chìm chữ.
const BOARD: Color = Color::srgba(0.09, 0.055, 0.035, 0.96);
/// Chữ của người đã chết trên nền đó.
const DEAD: Color = Color::srgb(0.72, 0.68, 0.61);
/// Dòng của người mình đang bỏ phiếu.
const CHOSEN: Color = Color::srgb(0.42, 0.24, 0.03);
const NEWS_TIME: f32 = 9.0;
const NEWS_LINES: usize = 7;
const PARCHMENT: Color = Color::srgb(0.93, 0.87, 0.74);
const ASH: Color = Color::srgb(0.55, 0.52, 0.47);
const GOLD: Color = Color::srgb(0.9, 0.72, 0.36);

#[derive(Component)]
pub struct Menu;
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
enum Item {
    #[default]
    Solo,
    Wish,
    Host,
    Join,
    Guide,
    Settings,
}
const ITEMS: [Item; 6] = [
    Item::Solo,
    Item::Wish,
    Item::Host,
    Item::Join,
    Item::Guide,
    Item::Settings,
];
/// Mục đang chọn bằng bàn phím.
#[derive(Resource, Default)]
struct Picked(Item);
/// Chỗ của logo.
#[derive(Component)]
struct Title;
#[derive(Component)]
struct Notice;
#[derive(Component)]
struct Status;
/// Những phím có nhắc trên màn hình.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Key {
    Strike,
    Skill,
    Poison,
    Tool,
    Vote,
    Ready,
}
const KEYS: [(Key, &str); 6] = [
    (Key::Strike, "Chuột trái"),
    (Key::Skill, "Q"),
    (Key::Poison, "R"),
    (Key::Tool, "E"),
    (Key::Vote, "1-8"),
    (Key::Ready, "Enter"),
];
/// Khung phím và việc nó làm được. Mỗi phím có một chỗ ở cả hai hàng: hàng của vai và hàng chung.
#[derive(Component)]
struct Hint {
    key: Key,
    special: bool,
}
#[derive(Component)]
struct HintRow {
    special: bool,
}
#[derive(Component)]
enum Line {
    Role,
    Note,
    Moves,
}
#[derive(Component)]
struct Feed;
#[derive(Component)]
struct Banner;
/// Lá phiếu của chính mình, ngay dưới `Banner`.
#[derive(Component)]
struct Ballot;
/// Bảng danh sách người chơi.
#[derive(Component)]
struct Board;
#[derive(Component)]
struct Row(u8);

/// Mã phòng hoặc địa chỉ đang gõ dở.
#[derive(Resource, Default)]
struct Address(String);

impl Address {
    fn add(&mut self, text: &str) {
        let allowed = text
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '.');
        self.0.extend(allowed);
        // Đủ cho một mã phòng.
        self.0.truncate(64);
    }

    fn paste(&mut self, clipboard: Option<&mut Clipboard>) {
        let copied = clipboard.and_then(|clipboard| clipboard.fetch_text().poll_result());
        if let Some(Ok(text)) = copied {
            self.0.clear();
            self.add(&text);
        }
    }
}

#[derive(Resource, Default)]
struct Lines(Vec<(f32, String)>);
#[derive(Resource)]
struct Lan(Option<Ipv4Addr>);
#[derive(Resource)]
struct Logo(Handle<Image>);
/// Màn đen đầu đêm và đầu bình minh: phủ thế giới nhưng nằm dưới mọi dòng chữ và bảng.
#[derive(Component)]
pub struct Veil;
/// Giây để tối hẳn, phải xong trước khi server đổi chỗ mọi người.
const DARKEN: f32 = 0.5;
/// Giây để sáng lại, chỉ bắt đầu khi màn đen đã hết giờ.
const BRIGHTEN: f32 = 0.3;

/// Giữ hai font luôn được nạp; `font` và `title` gọi chúng bằng tên.
#[derive(Resource)]
struct Fonts {
    _loaded: [Handle<Font>; 2],
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Address>()
        .init_resource::<Picked>()
        .init_resource::<Lines>()
        .insert_resource(Lan(lan_address()))
        .add_systems(Startup, setup)
        // Test chạy không có bộ nạp font.
        .add_systems(Startup, load_fonts.run_if(resource_exists::<Assets<Font>>))
        .add_systems(
            Update,
            report_missing::<Font>.run_if(resource_exists::<Fonts>),
        )
        // Đa số test không có bộ nạp ảnh.
        .add_systems(Startup, load_logo.run_if(resource_exists::<Assets<Image>>))
        .add_systems(
            Update,
            (show_logo, report_missing::<Image>).run_if(resource_exists::<Logo>),
        )
        .add_systems(
            Update,
            ((type_address, menu_keys).run_if(panel_closed), label_menu)
                .run_if(|mode: Res<Mode>| *mode == Mode::Menu),
        )
        .add_systems(
            Update,
            (show_veil, show_status, show_hints, show_rows, show_banner)
                .run_if(|mode: Res<Mode>| *mode != Mode::Menu),
        )
        .add_systems(
            Update,
            copy_code.run_if(|mode: Res<Mode>| *mode == Mode::Host),
        )
        .add_systems(Update, (show_news, light_buttons))
        // Bóng đổ để chữ đọc được trên cả trời sáng lẫn tường tối.
        .add_observer(|text: On<Add<Text>>, mut commands: Commands| {
            commands.entity(text.entity).insert_if_new(TextShadow {
                offset: Vec2::splat(1.5),
                color: Color::BLACK,
            });
        });
}

fn load_fonts(server: Res<AssetServer>, fonts: Option<ResMut<FontCx>>, mut commands: Commands) {
    // Bevy quên font hệ thống sau mỗi khung hình: mỗi lần dòng máu đổi là nạp lại font có ♥ như font
    // mới, kèm một ảnh chữ 1 MB không bao giờ được trả. Một chữ ♥ ẩn giữ font đó để bộ nhớ đệm chung
    // tìm lại được.
    commands.spawn((Text::new("♥"), font(20.0), Visibility::Hidden));
    if let Some(mut fonts) = fonts {
        fonts.source_cache.make_shared();
    }
    commands.insert_resource(Fonts {
        _loaded: ["AlegreyaSans-Medium.ttf", "GrenzeGotisch.ttf"]
            .map(|file| server.load(format!("fonts/{file}"))),
    });
}

fn load_logo(server: Res<AssetServer>, mut commands: Commands) {
    commands.insert_resource(Logo(server.load("logo.png")));
}

/// Chữ "Ma Sói" đứng tạm cho tới khi có ảnh, và ở lại nếu thiếu file.
fn show_logo(
    logo: Res<Logo>,
    images: Res<Assets<Image>>,
    titles: Query<Entity, With<Title>>,
    mut commands: Commands,
) {
    if !images.contains(&logo.0) {
        return;
    }
    for entity in &titles {
        commands
            .entity(entity)
            .remove::<Title>()
            .despawn_children()
            .insert((
                ImageNode::new(logo.0.clone()),
                Node {
                    width: px(460),
                    ..default()
                },
            ));
    }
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
        Hovered::default(),
        Node {
            width: px(340),
            padding: UiRect::axes(px(14), px(5)),
            border: UiRect::all(px(2)),
            border_radius: BorderRadius::all(px(4)),
            justify_content: JustifyContent::Center,
            ..default()
        },
        BorderColor::all(WOOD),
        BackgroundColor(WOOD),
    )
}

/// Rê chuột thì nền sáng lên; đang chọn bằng bàn phím thì có viền vàng.
fn light_buttons(
    picked: Res<Picked>,
    mut buttons: Query<(
        &Hovered,
        Option<&Item>,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
) {
    for (hovered, item, mut back, mut edge) in &mut buttons {
        let wood = if hovered.get() { CHOSEN } else { WOOD };
        let rim = if item == Some(&picked.0) { GOLD } else { wood };
        back.set_if_neq(BackgroundColor(wood));
        edge.set_if_neq(BorderColor::all(rim));
    }
}

fn hint_row(special: bool) -> impl Bundle {
    (
        HintRow { special },
        Node {
            display: Display::None,
            align_items: AlignItems::Center,
            // Không cho xuống dòng: ở cửa sổ nhỏ sai số làm tròn có lúc đẩy phím cuối xuống, đè lên dòng dưới.
            column_gap: px(14),
            padding: UiRect::axes(px(10), px(4)),
            border: UiRect::left(px(3)),
            ..default()
        },
        BorderColor::all(if special { GOLD } else { ASH }),
        BackgroundColor(ROW),
    )
}

fn hint_keys(row: &mut ChildSpawnerCommands, special: bool) {
    for (key, cap) in KEYS {
        row.spawn((
            Hint { key, special },
            Node {
                display: Display::None,
                align_items: AlignItems::Center,
                column_gap: px(6),
                ..default()
            },
        ))
        .with_children(|hint| {
            hint.spawn((
                Node {
                    padding: UiRect::axes(px(8), px(1)),
                    border: UiRect::all(px(1)).with_bottom(px(3)),
                    border_radius: BorderRadius::all(px(4)),
                    ..default()
                },
                BorderColor::all(GOLD),
                BackgroundColor(Color::srgb(0.16, 0.1, 0.07)),
            ))
            .with_child((Text::new(cap), font(17.0), TextColor(PARCHMENT)));
            hint.spawn((Text::default(), font(17.0), TextColor(PARCHMENT)));
        });
    }
}

fn setup(mut commands: Commands) {
    commands.spawn((
        Veil,
        corner(Node {
            width: percent(100),
            height: percent(100),
            ..default()
        }),
        BackgroundColor(Color::NONE),
        // Trên tấm hình phóng to thế giới ở mức Nhẹ, cũng có `GlobalZIndex` là -1.
        GlobalZIndex(-1),
        ZIndex(1),
        Pickable::IGNORE,
    ));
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
    commands
        .spawn(corner(Node {
            bottom: px(14),
            left: px(20),
            right: px(20),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Start,
            row_gap: px(6),
            ..default()
        }))
        .with_children(|corner| {
            corner.spawn((Feed, Text::default(), font(18.0)));
            corner.spawn(hint_row(true)).with_children(|row| {
                row.spawn((Line::Role, Text::default(), title(26.0), TextColor(GOLD)));
                hint_keys(row, true);
                row.spawn((
                    Line::Note,
                    Text::default(),
                    font(17.0),
                    TextColor(PARCHMENT),
                ));
            });
            corner.spawn(hint_row(false)).with_children(|row| {
                row.spawn((
                    Text::new("Vai nào cũng có"),
                    title(20.0),
                    TextColor(PARCHMENT),
                ));
                hint_keys(row, false);
            });
            corner.spawn((
                Line::Moves,
                Text::default(),
                font(15.0),
                TextColor(PARCHMENT),
            ));
        });
    let side = |min_width| Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width,
        ..default()
    };
    commands
        .spawn(corner(Node {
            // Dưới danh sách người chơi, vì dòng dài nhất của nó chạy tới giữa màn hình.
            top: px(196),
            width: percent(100),
            ..default()
        }))
        .with_children(|row| {
            row.spawn(side(px(0)));
            row.spawn(Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|center| {
                center.spawn((
                    Banner,
                    Text::default(),
                    title(44.0),
                    TextLayout::justify(Justify::Center),
                ));
                center.spawn((
                    Ballot,
                    Text::default(),
                    font(24.0),
                    TextLayout::justify(Justify::Center),
                    TextColor(GOLD),
                    BackgroundColor(ROW),
                    Visibility::Hidden,
                ));
            });
            // Cửa sổ hẹp thì lùi sang trái, chừa chỗ cho thẻ nhắc việc ở `guide.rs`.
            row.spawn(side(px(360)));
        });
    commands
        .spawn((
            Board,
            corner(Node {
                top: px(10),
                right: px(20),
                flex_direction: FlexDirection::Column,
                padding: UiRect::axes(px(10), px(5)),
                border_radius: BorderRadius::all(px(4)),
                ..default()
            }),
            BackgroundColor(BOARD),
            // Chưa vào ván thì chưa có gì để ghi.
            Visibility::Hidden,
        ))
        .with_children(|list| {
            for slot in 0..SLOTS {
                list.spawn(Node {
                    align_items: AlignItems::Center,
                    column_gap: px(8),
                    ..default()
                })
                .with_children(|row| {
                    // Màu áo nằm ở ô vuông; chữ luôn sáng màu để ô nào cũng đọc được.
                    row.spawn((
                        Node {
                            width: px(13),
                            height: px(13),
                            border: UiRect::all(px(1)),
                            border_radius: BorderRadius::all(px(3)),
                            ..default()
                        },
                        BorderColor::all(PARCHMENT),
                        BackgroundColor(color(slot)),
                    ));
                    row.spawn((
                        Row(slot),
                        Text::default(),
                        font(18.0),
                        TextColor(PARCHMENT),
                        BackgroundColor(Color::NONE),
                    ));
                });
            }
        });

    commands
        .spawn((
            Menu,
            corner(Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                // Nép sang trái để chừa ngôi làng.
                align_items: AlignItems::Start,
                justify_content: JustifyContent::Center,
                padding: UiRect::left(px(56)),
                row_gap: px(18),
                ..default()
            }),
        ))
        .with_children(|menu| {
            menu.spawn((Title, Node::default()))
                .with_child((Text::new("Ma Sói"), title(96.0)));
            menu.spawn(paper(Node {
                width: px(390),
                padding: UiRect::axes(px(20), px(14)),
                row_gap: px(7),
                ..default()
            }))
            .with_children(|page| {
                for item in ITEMS {
                    page.spawn((item, button()))
                        .with_child((Text::default(), font(21.0), TextColor(PARCHMENT)))
                        .observe(move |_: On<PointerClick>, mut commands: Commands| {
                            commands.queue(move |world: &mut World| choose(world, item));
                        });
                }
                page.spawn((Notice, ink("", font(17.0), RED)));
                for line in [
                    "Mũi tên lên, xuống: chọn · Enter: bấm",
                    "16+ · Có máu và yếu tố kinh dị (tự đánh giá, không phải nhãn chính thức)",
                ] {
                    page.spawn(ink(line, font(15.0), FADED));
                }
            });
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
            world.insert_resource(Open::Settings);
            return;
        }
        Item::Guide => {
            world.insert_resource(Open::Guide(0));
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
            // Bạn bè vừa gửi mã thì mã đang nằm sẵn trong bộ nhớ tạm, chỉ cần bấm nút.
            let typed = !world.resource::<Address>().0.is_empty();
            world.resource_scope(|world, mut address: Mut<Address>| {
                if !typed {
                    let clipboard = world.get_resource_mut::<Clipboard>();
                    address.paste(clipboard.map(Mut::into_inner));
                }
            });
            match world.resource::<Address>().0.parse() {
                Ok(room) => Mode::Join(room),
                Err(()) => {
                    // Thứ vừa dán không phải mã thì bỏ, để lần bấm sau dán lại.
                    if !typed {
                        world.resource_mut::<Address>().0.clear();
                    }
                    notice(
                        world,
                        "Mã phòng không đúng. Hãy sao chép lại cả mã chủ phòng gửi, hoặc gõ IP trong mạng LAN, ví dụ 192.168.1.5".into(),
                    );
                    return;
                }
            }
        }
    };
    if let Err(error) = connect(world, mode) {
        let text = if mode == Mode::Host {
            "Không mở được phòng. Máy này có đang mở phòng ở một cửa sổ khác không?"
        } else {
            "Máy này không cho game dùng mạng."
        };
        error!("{text} {error}");
        notice(world, text.into());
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

fn type_address(
    mut typed: MessageReader<KeyboardInput>,
    keys: Res<ButtonInput<KeyCode>>,
    mut clipboard: Option<ResMut<Clipboard>>,
    mut address: ResMut<Address>,
    mut picked: ResMut<Picked>,
    mut notices: Query<&mut Text, With<Notice>>,
) {
    let before = address.0.clone();
    let command = keys.any_pressed([
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ]);
    for key in typed.read().filter(|key| key.state.is_pressed()) {
        if key.key_code == KeyCode::Backspace {
            address.0.pop();
        } else if command {
            if key.key_code == KeyCode::KeyV {
                address.paste(clipboard.as_deref_mut());
                if !address.0.is_empty() {
                    picked.0 = Item::Join;
                }
            }
        } else if let Some(text) = &key.text {
            let before = address.0.len();
            address.add(text);
            if address.0.len() > before {
                picked.0 = Item::Join;
            }
        }
    }
    // Lời chê mã cũ không còn đúng với thứ vừa sửa.
    if address.0 != before {
        for mut notice in &mut notices {
            notice.0.clear();
        }
    }
}

/// K: sao chép mã phòng, cả khi ván đang chạy để mời thêm người.
fn copy_code(
    keys: Res<ButtonInput<KeyCode>>,
    tunnel: Option<Res<Tunnel>>,
    clipboard: Option<ResMut<Clipboard>>,
    mut news: MessageWriter<News>,
) {
    if !keys.just_pressed(KeyCode::KeyK) {
        return;
    }
    let (Some(code), Some(mut clipboard)) = (tunnel.and_then(|tunnel| tunnel.code()), clipboard)
    else {
        return;
    };
    let text = match clipboard.set_text(code.to_string()) {
        Ok(()) => "Đã sao chép mã phòng, hãy dán cho bạn bè.",
        Err(_) => "Máy không cho sao chép, hãy gõ lại mã phòng.",
    };
    news.write(News(text.into()));
}

fn menu_keys(keys: Res<ButtonInput<KeyCode>>, mut picked: ResMut<Picked>, mut commands: Commands) {
    let step = |key, step| if keys.just_pressed(key) { step } else { 0 };
    let steps = step(KeyCode::ArrowDown, 1) + step(KeyCode::ArrowUp, ITEMS.len() - 1);
    if steps > 0 {
        picked.0 = ITEMS[(picked.0 as usize + steps) % ITEMS.len()];
    }
    if keys.just_pressed(KeyCode::Enter) {
        let item = picked.0;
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
            Item::Solo => "Chơi một mình".into(),
            Item::Wish => format!(
                "Vai khi chơi một mình: {}",
                wish.0.map_or("Ngẫu nhiên", Role::name)
            ),
            Item::Host => "Mở phòng cho bạn bè".into(),
            Item::Join if address.0.is_empty() => "Vào phòng: dán mã hoặc gõ IP".into(),
            Item::Join if address.0.len() > 15 => format!("Vào phòng: {}…", &address.0[..12]),
            Item::Join => format!("Vào phòng: {}", address.0),
            Item::Guide => "Hướng dẫn chơi".into(),
            Item::Settings => "Cài đặt (Esc)".into(),
        };
        for &child in children {
            if let Ok(mut text) = texts.get_mut(child) {
                text.set_if_neq(Text(label.clone()));
            }
        }
    }
}

const RETRY: &str = "Bấm Esc, chọn Về menu chính để thử lần nữa.";

fn show_status(
    mode: Res<Mode>,
    lan: Res<Lan>,
    you: Res<You>,
    clock: Res<Clock>,
    client: Res<State<ClientState>>,
    tunnel: Option<Res<Tunnel>>,
    transport: Option<Res<NetcodeClientTransport>>,
    round: Option<Single<&Round>>,
    watching: Res<Watching>,
    auras: Query<(&Avatar, &Aura)>,
    mut joined: Local<bool>,
    mut status: Single<&mut Text, With<Status>>,
) {
    *joined |= round.is_some();
    let failure = tunnel.as_ref().and_then(|tunnel| tunnel.failure());
    let full = transport.is_some_and(|transport| {
        transport.disconnect_reason() == Some(NetcodeDisconnectReason::ConnectionDenied)
    });
    let lost = *client.get() == ClientState::Disconnected;
    let text = match (&*mode, client.get(), round) {
        (Mode::Join(_), ..) if full => format!("{FULL}\n{RETRY}"),
        (Mode::Join(_), ..) if let Some(why) = failure => format!("{why}\n{RETRY}"),
        (Mode::Join(Room::Code(_)), ClientState::Connecting, _) => "Đang tìm phòng…".into(),
        (Mode::Join(Room::Lan(ip)), ClientState::Connecting, _) => {
            format!("Đang kết nối tới {ip}…")
        }
        (Mode::Join(Room::Lan(ip)), ..) if lost && !*joined => format!(
            "Không vào được phòng {ip}.\nHãy kiểm tra địa chỉ, và hai máy phải cùng phiên bản game.\n{RETRY}"
        ),
        (Mode::Join(_), ..) if lost => format!("Mất kết nối với chủ phòng.\n{RETRY}"),
        (_, _, None) => "Đang tải…".into(),
        (_, _, Some(round)) => match (round.stage, you.slot) {
            (Stage::Lobby, _) => {
                let mut address = String::new();
                if let Some(tunnel) = tunnel.filter(|_| *mode == Mode::Host) {
                    address += &match (tunnel.code(), failure) {
                        (Some(code), _) => format!("\nMã phòng (bấm K để sao chép):\n{code}"),
                        (None, Some(why)) => format!("\n{why}"),
                        (None, None) => "\nĐang tạo mã phòng…".into(),
                    };
                    if let Some(ip) = lan.0 {
                        address += &format!("\nCùng mạng LAN thì gõ IP cũng được: {ip}");
                    }
                }
                let start = if *mode == Mode::Host {
                    "Bấm Enter để bắt đầu"
                } else {
                    "Chờ chủ phòng bắt đầu"
                };
                format!("Phòng chờ: {} người. {start}.{address}", round.humans)
            }
            // Camera còn ở lại chỗ người vừa ngã.
            (_, None) if !auras.iter().any(|(avatar, _)| avatar.0 == watching.0) => {
                "Bạn đã chết · Chuột trái: theo người còn sống".into()
            }
            (_, None) => format!(
                "Bạn đã chết. Đang theo {} · Chuột trái: đổi người{}",
                name(watching.0),
                if clock.phase() == Phase::Night {
                    " · Q: gõ cửa hồn ma"
                } else {
                    ""
                }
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
                if round.mayor == Some(slot) {
                    text += "\nBạn là Trưởng làng";
                }
                if !mates.is_empty() {
                    text += &format!("\nĐồng bọn: {}", mates.join(", "));
                }
                if you.last_shot {
                    text += "\nPHÁT CUỐI: nhắm và bấm chuột trái!";
                } else if auras
                    .iter()
                    .any(|(avatar, aura)| avatar.0 == slot && *aura == Aura::Vision)
                {
                    text += "\nĐang soi, đứng yên…";
                } else if you.stunned
                    && you.role == Some(Role::Wolf)
                    && clock.phase() == Phase::Night
                {
                    // Cả lúc vồ trượt lẫn lúc khựng lại sau cú vồ trúng; người thường đấm chỉ khựng nửa giây.
                    text += "\nĐang lấy lại thăng bằng…";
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

/// Phím này là của riêng vai, hay ai cũng có.
fn special(key: Key, you: &You, night: bool) -> bool {
    let wolf_now = you.role == Some(Role::Wolf) && night;
    let seer_now = you.role == Some(Role::Seer) && night;
    match key {
        Key::Skill | Key::Poison => true,
        Key::Strike => wolf_now || you.last_shot,
        Key::Tool => wolf_now,
        Key::Vote => seer_now,
        Key::Ready => false,
    }
}

/// Việc phím này làm được ngay lúc này; `None` thì giấu đi. Phải khớp với luật ở `combat.rs` và
/// `round.rs`.
fn hint(
    key: Key,
    mode: &Mode,
    you: &You,
    round: &Round,
    clock: &Clock,
    beside_well: bool,
) -> Option<&'static str> {
    let phase = clock.phase();
    let night = phase == Phase::Night;
    if key == Key::Ready {
        let can_skip = you.slot.is_some() || round.humans == 0;
        return match round.stage {
            Stage::Over { .. } if !matches!(mode, Mode::Join(_)) => Some("chơi ván mới"),
            Stage::Playing if phase == Phase::Day && can_skip => Some("bỏ qua ngày"),
            _ => None,
        };
    }
    let role = you.role.filter(|_| round.stage == Stage::Playing)?;
    if clock.blackout() {
        return None;
    }
    let hunting = night && clock.head_start().is_none();
    if you.last_shot {
        return (key == Key::Strike).then_some("bắn phát cuối");
    }
    match key {
        Key::Strike if hunting && role == Role::Wolf => Some("vồ người, phá cửa"),
        Key::Strike if hunting => Some("đánh sói"),
        Key::Strike if round.wanted.is_some() && round.wanted != you.slot => {
            Some("đánh người bị truy nã")
        }
        Key::Skill if you.skill_ready => match role {
            Role::Knight => Some("hiệu triệu dân quanh bạn, sẽ lộ vai"),
            Role::Seer if night => Some("soi người trước mặt"),
            Role::Guard if night || phase == Phase::Dusk => Some("đặt khiên lên người trước mặt"),
            Role::Witch => Some("cứu sống xác bên cạnh"),
            _ => None,
        },
        Key::Poison if role == Role::Witch && you.poison_ready => Some("đầu độc người trước mặt"),
        Key::Tool if night && role == Role::Wolf => {
            (you.bloody && beside_well).then_some("rửa sạch máu")
        }
        Key::Tool if you.tool_ready => match phase {
            Phase::Day | Phase::Dusk => Some("gia cố cửa bên cạnh"),
            Phase::Night => hunting.then_some("ném đuốc làm chậm sói"),
            Phase::Dawn => None,
        },
        Key::Vote if night && role == Role::Seer => {
            you.skill_ready.then_some("soi một người bất kỳ")
        }
        Key::Vote if !round.tied.is_empty() => {
            (round.mayor == you.slot).then_some("chọn người bị truy nã")
        }
        Key::Vote if phase == Phase::Dusk && clock.elapsed() < VOTE_TIME => Some("bỏ phiếu"),
        Key::Vote if !night => Some("tố cáo"),
        _ => None,
    }
}

/// Vì sao lúc này vai không có phím riêng nào, hoặc điều cần nhớ về vai.
fn note(role: Role, you: &You, phase: Phase, beside_well: bool) -> &'static str {
    let night = phase == Phase::Night;
    match role {
        _ if you.last_shot => "",
        Role::Wolf if !night => "đêm xuống mới hóa sói",
        Role::Wolf if you.bloody && !beside_well => "đang dính máu, có thể rửa ở giếng giữa làng",
        Role::Wolf => "",
        Role::Villager => "không có tuyệt chiêu, thắng nhờ bỏ phiếu",
        Role::Hunter => "khi gục được bắn một phát cuối",
        Role::Witch if !you.skill_ready && !you.poison_ready => "đã dùng hết hai bình",
        Role::Witch => "",
        Role::Knight if you.shield => "khiên đỡ được một cú vồ",
        _ if !you.skill_ready => "đã dùng tuyệt chiêu, sáng mai có lại",
        Role::Seer if !night => "chờ đêm xuống để soi",
        Role::Guard if !night && phase != Phase::Dusk => "chờ hoàng hôn để đặt khiên",
        Role::Knight | Role::Seer | Role::Guard => "",
    }
}

fn show_hints(
    mode: Res<Mode>,
    you: Res<You>,
    clock: Res<Clock>,
    round: Option<Single<&Round>>,
    settings: Res<Settings>,
    bodies: Query<(&Avatar, &Transform)>,
    mut rows: Query<(&HintRow, &mut Node), Without<Hint>>,
    mut hints: Query<(&Hint, &mut Node, &Children)>,
    mut labels: Query<(&mut Text, &mut TextColor), Without<Line>>,
    mut lines: Query<(&Line, &mut Text)>,
) {
    let Some(round) = round else { return };
    let phase = clock.phase();
    let night = phase == Phase::Night;
    let beside_well = bodies
        .iter()
        .any(|(avatar, body)| Some(avatar.0) == you.slot && at_well(body.translation.xz()));
    let role = you
        .role
        .filter(|_| you.slot.is_some() && round.stage == Stage::Playing);
    let show = |node: &mut Mut<Node>, visible: bool| {
        let display = if visible {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    };
    let mut common = false;
    for (slot, mut node, children) in &mut hints {
        let text = hint(slot.key, &mode, &you, &round, &clock, beside_well)
            .filter(|_| settings.guide && special(slot.key, &you, night) == slot.special);
        show(&mut node, text.is_some());
        common |= text.is_some() && !slot.special;
        // Đang choáng thì chỉ làm mờ: đấm một cú là choáng nửa giây, ẩn đi hiện lại sẽ nhảy cả hàng.
        // Phát cuối thì choáng vẫn bắn được.
        let waiting = you.stunned
            && !you.last_shot
            && (slot.special || matches!(slot.key, Key::Strike | Key::Tool));
        if let Some(Ok((mut label, mut paint))) =
            children.get(1).map(|&label| labels.get_mut(label))
        {
            label.set_if_neq(Text(text.unwrap_or_default().into()));
            paint.set_if_neq(TextColor(if waiting { ASH } else { PARCHMENT }));
        }
    }
    for (row, mut node) in &mut rows {
        let visible = if row.special {
            settings.guide && role.is_some()
        } else {
            common
        };
        show(&mut node, visible);
    }
    // Người chết chỉ xoay camera, phần còn lại đã ghi ở dòng trạng thái.
    let walk = if you.slot.is_some() {
        "WASD: đi · Shift: chạy · Space: nhảy · "
    } else {
        ""
    };
    let fast = if *mode == Mode::Solo {
        " · Giữ T: tua"
    } else {
        ""
    };
    for (line, mut text) in &mut lines {
        text.set_if_neq(Text(match line {
            Line::Role => role.map_or("", Role::name).into(),
            Line::Note => role
                .map_or("", |role| note(role, &you, phase, beside_well))
                .into(),
            Line::Moves if !settings.guide => String::new(),
            Line::Moves => {
                format!("{walk}Bấm chuột: xoay camera · Esc: thả chuột, lần nữa mở Cài đặt · H: tắt hướng dẫn{fast}")
            }
        }));
    }
}

/// Phiếu kín: màn hình chỉ cho thấy tổng số phiếu và phiếu của chính mình.
fn my_vote(you: &You, round: &Round, clock: &Clock) -> Option<u8> {
    let playing = round.stage == Stage::Playing && clock.phase() == Phase::Dusk;
    you.vote.filter(|_| playing)
}

fn show_rows(
    clock: Res<Clock>,
    you: Res<You>,
    round: Option<Single<&Round>>,
    avatars: Query<&Avatar>,
    mut board: Single<&mut Visibility, With<Board>>,
    mut rows: Query<(&Row, &mut Text, &mut TextColor, &mut BackgroundColor)>,
) {
    let Some(round) = round else { return };
    let mine = my_vote(&you, &round, &clock);
    board.set_if_neq(Visibility::Inherited);
    for (row, mut text, mut paint, mut background) in &mut rows {
        let slot = row.0;
        let mut line = format!("{} {}", slot + 1, name(slot));
        if you.slot == Some(slot) {
            line += " (bạn)";
        }
        if round.mayor == Some(slot) {
            line += " · Trưởng làng";
        }
        if let Some(role) = round.roles[slot as usize] {
            line += &format!(" · {}", role.name());
        } else if you.pack.contains(&slot) {
            line += " · sói";
        } else if let Some(wolf) = you.seen[slot as usize] {
            line += if wolf {
                " · sói"
            } else {
                " · không phải sói"
            };
        }
        let dead = !avatars.iter().any(|avatar| avatar.0 == slot);
        if dead {
            line += " · đã chết";
        } else if round.wanted == Some(slot) {
            line += " · TRUY NÃ";
        } else if clock.phase() == Phase::Dusk {
            let votes = round.votes[slot as usize];
            if votes > 0 {
                line += &format!(" · {votes} phiếu");
            }
        }
        if mine == Some(slot) {
            line += " · bạn bầu";
        }
        let (ink, back) = if mine == Some(slot) {
            (Color::WHITE, CHOSEN)
        } else if dead {
            (DEAD, Color::NONE)
        } else if round.wanted == Some(slot) {
            (GOLD, Color::NONE)
        } else {
            (PARCHMENT, Color::NONE)
        };
        paint.set_if_neq(TextColor(ink));
        background.set_if_neq(BackgroundColor(back));
        text.set_if_neq(Text(line));
    }
}

/// Đọc giờ thẳng từ `Round`, vì nó tới cùng lúc với hình và chỗ mới; chờ `Clock` có thể trễ một khung hình.
fn show_veil(round: Option<Single<&Round>>, mut veil: Single<&mut BackgroundColor, With<Veil>>) {
    let clock = round
        .filter(|round| round.stage == Stage::Playing)
        .map(|round| Clock(round.clock));
    let shade = clock.map_or(0.0, |clock| match clock.phase() {
        _ if clock.blackout() => clock.elapsed() / DARKEN,
        Phase::Night | Phase::Dawn => 1.0 - (clock.elapsed() - BLACKOUT) / BRIGHTEN,
        Phase::Day | Phase::Dusk => 0.0,
    });
    veil.set_if_neq(BackgroundColor(
        Color::BLACK.with_alpha(shade.clamp(0.0, 1.0)),
    ));
}

fn show_banner(
    clock: Res<Clock>,
    open: Res<Open>,
    you: Res<You>,
    round: Option<Single<&Round>>,
    mut banner: Single<&mut Text, With<Banner>>,
    mut ballot: Single<(&mut Text, &mut Visibility), (With<Ballot>, Without<Banner>)>,
) {
    let mut choice = String::new();
    let text = match round.as_ref().map(|round| (round.stage, round.wanted)) {
        // Nằm đúng chỗ tiêu đề của bảng.
        _ if *open != Open::Nothing => String::new(),
        Some((Stage::Over { village_won }, _)) => if village_won {
            "Dân làng thắng\nHai con sói đã bị tiêu diệt"
        } else {
            "Ma sói thắng\nLàng không còn đủ người chống lại"
        }
        .into(),
        Some((Stage::Playing, Some(wanted))) => format!("Truy nã: {}", name(wanted)),
        Some((Stage::Playing, None))
            if let Some(round) = round.as_ref().filter(|round| !round.tied.is_empty()) =>
        {
            let list = |label: fn(u8) -> String| {
                let mut names: Vec<_> = round.tied.iter().map(|slot| label(*slot)).collect();
                let last = names.pop().unwrap_or_default();
                if names.is_empty() {
                    return last;
                }
                format!("{} hoặc {last}", names.join(", "))
            };
            choice = match round.mayor {
                mayor if mayor == you.slot => {
                    let keys = list(|slot| format!("{} ({})", slot + 1, name(slot)));
                    format!("Bấm số để truy nã: {keys}")
                }
                mayor => format!(
                    "Trưởng làng {} đang chọn: {}",
                    mayor.map_or("", name),
                    list(|slot| name(slot).into())
                ),
            };
            let left = (CHOICE_END - clock.elapsed()).max(0.0).ceil();
            format!("Hòa phiếu · còn {left} giây")
        }
        Some((Stage::Playing, None))
            if clock.phase() == Phase::Dusk && clock.elapsed() < VOTE_TIME =>
        {
            if you.slot.is_some() {
                choice = match round
                    .as_ref()
                    .and_then(|round| my_vote(&you, round, &clock))
                {
                    Some(target) => format!(
                        "Bạn đang bỏ phiếu cho {} · bấm số khác để đổi",
                        name(target)
                    ),
                    None => "Bạn chưa bỏ phiếu · bấm 1-8 để chọn".into(),
                };
            }
            format!(
                "Họp làng · còn {} giây để bỏ phiếu",
                (VOTE_TIME - clock.elapsed()).ceil()
            )
        }
        Some((Stage::Playing, None)) if clock.blackout() => {
            choice = "Ai cũng bị đưa tới một chỗ khác. Lúc này chưa làm gì được".into();
            if clock.phase() == Phase::Dawn {
                "Trời sắp sáng"
            } else {
                "Màn đêm buông xuống"
            }
            .into()
        }
        Some((Stage::Playing, None)) if let Some(left) = clock.head_start() => {
            choice = match you.role {
                None => "",
                Some(Role::Wolf) => "Bạn đang bị giữ chân: chưa đi, chưa vồ được",
                Some(_) => "Chạy vào nhà ngay!",
            }
            .into();
            format!("Sói bắt đầu săn sau {} giây", left.ceil())
        }
        _ => String::new(),
    };
    banner.set_if_neq(Text(text));
    let (line, visibility) = &mut *ballot;
    visibility.set_if_neq(if choice.is_empty() {
        // Dòng trống vẫn hiện nền thành một vạch mờ giữa màn hình.
        Visibility::Hidden
    } else {
        Visibility::Inherited
    });
    line.set_if_neq(Text(choice));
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

#[cfg(test)]
mod tests {
    use super::*;

    const DUSK: f32 = 90.0;
    /// Lúc sói bắt đầu săn.
    const NIGHT: f32 = 188.0;
    const DAWN: f32 = 308.0;

    fn keys(you: &You, round: &Round, at: f32, beside_well: bool) -> Vec<Key> {
        KEYS.map(|(key, _)| key)
            .into_iter()
            .filter(|&key| hint(key, &Mode::Host, you, round, &Clock(at), beside_well).is_some())
            .collect()
    }

    /// Độ tương phản theo WCAG.
    fn contrast(ink: Color, back: Color) -> f32 {
        let [a, b] = [ink, back].map(|color| color.luminance() + 0.05);
        a.max(b) / a.min(b)
    }

    #[test]
    fn player_list_is_readable_over_any_background() {
        let over = |behind: Color| behind.mix(&BOARD.with_alpha(1.0), BOARD.alpha());
        for back in [over(Color::WHITE), over(Color::BLACK)] {
            for ink in [PARCHMENT, GOLD, DEAD] {
                let ratio = contrast(ink, back);
                assert!(ratio >= 4.5, "{ink:?} trên {back:?}: {ratio}");
            }
        }
        for button in [WOOD, CHOSEN] {
            assert!(contrast(PARCHMENT, button) >= 4.5);
        }
    }

    #[test]
    fn arrows_walk_the_menu_and_typing_an_address_picks_join() {
        let mut app = App::new();
        app.init_resource::<Picked>()
            .init_resource::<Address>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<KeyboardInput>()
            .add_systems(Update, (type_address, menu_keys).chain());
        let notice = app.world_mut().spawn((Notice, Text::new("Mã sai"))).id();
        let mut press = |key| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(key);
            app.update();
            app.world().resource::<Picked>().0
        };
        assert_eq!(press(KeyCode::ArrowUp), Item::Settings);
        assert_eq!(press(KeyCode::ArrowDown), Item::Solo);
        assert_eq!(press(KeyCode::ArrowDown), Item::Wish);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        for (text, expected) in [("ế", Item::Wish), ("1", Item::Join)] {
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::Digit1,
                logical_key: bevy::input::keyboard::Key::Character(text.into()),
                state: bevy::input::ButtonState::Pressed,
                text: Some(text.into()),
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
            app.update();
            assert_eq!(app.world().resource::<Picked>().0, expected);
            let warned = !app.world().get::<Text>(notice).unwrap().0.is_empty();
            assert_eq!(
                warned,
                expected != Item::Join,
                "sửa địa chỉ thì thôi báo lỗi"
            );
        }
        // Ctrl+V là dán, không được gõ thêm chữ v.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ControlLeft);
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::KeyV,
            logical_key: bevy::input::keyboard::Key::Character("v".into()),
            state: bevy::input::ButtonState::Pressed,
            text: Some("v".into()),
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        assert_eq!(app.world().resource::<Address>().0, "1");
    }

    #[test]
    fn rewriting_the_hearts_does_not_load_their_font_again() {
        let mut app = App::new();
        let no_gpu = bevy::render::settings::WgpuSettings {
            backends: None,
            ..default()
        };
        app.add_plugins(
            DefaultPlugins
                .set(bevy::render::RenderPlugin {
                    render_creation: no_gpu.into(),
                    ..default()
                })
                .disable::<bevy::winit::WinitPlugin>()
                .disable::<bevy::audio::AudioPlugin>()
                .disable::<bevy::log::LogPlugin>(),
        )
        .add_systems(Startup, load_fonts);
        app.finish();
        app.cleanup();
        app.world_mut().spawn(Camera2d);
        let status = app.world_mut().spawn((Text::default(), font(20.0))).id();
        let mut sheets = Vec::new();
        for health in [5, 4, 3, 2] {
            app.world_mut().get_mut::<Text>(status).unwrap().0 = "♥".repeat(health);
            // Đủ lâu để Bevy kịp quên font.
            for _ in 0..5 {
                app.update();
            }
            sheets.push(app.world().resource::<bevy::text::FontAtlasSet>().len());
        }
        assert!(sheets[0] > 0, "chữ phải được vẽ thật");
        assert_eq!(sheets[0], sheets[3], "{sheets:?}");
    }

    #[test]
    fn a_copied_code_survives_spaces_and_capitals() {
        let code = iroh::SecretKey::from_bytes(&[7; 32]).public();
        let mut address = Address::default();
        address.add(&format!("  {}\r\n", code.to_string().to_uppercase()));
        assert_eq!(address.0.parse(), Ok(Room::Code(code)));
    }

    #[test]
    fn hints_only_list_keys_that_work_right_now() {
        use Key::*;
        let playing = Round {
            stage: Stage::Playing,
            ..default()
        };
        let you = |role| You {
            slot: Some(0),
            role: Some(role),
            skill_ready: true,
            tool_ready: true,
            poison_ready: true,
            ..default()
        };
        // Phím riêng của vai lúc ngày, hoàng hôn, đêm, bình minh.
        let special: [(Role, [&[Key]; 4]); 7] = [
            (Role::Wolf, [&[], &[], &[], &[]]),
            (Role::Villager, [&[], &[], &[], &[]]),
            (Role::Hunter, [&[], &[], &[], &[]]),
            (Role::Knight, [&[Skill], &[Skill], &[Skill], &[Skill]]),
            (Role::Seer, [&[], &[], &[Skill, Vote], &[]]),
            (Role::Guard, [&[], &[Skill], &[Skill], &[]]),
            (
                Role::Witch,
                [
                    &[Skill, Poison],
                    &[Skill, Poison],
                    &[Skill, Poison],
                    &[Skill, Poison],
                ],
            ),
        ];
        for (role, phases) in special {
            let night: &[Key] = if role == Role::Wolf {
                &[Strike]
            } else {
                &[Strike, Tool]
            };
            let common: [&[Key]; 4] = [&[Tool, Vote, Ready], &[Tool, Vote], night, &[Vote]];
            for (i, at) in [1.0, DUSK + 1.0, NIGHT + 1.0, DAWN + 4.0]
                .into_iter()
                .enumerate()
            {
                let expected: Vec<Key> = KEYS
                    .map(|(key, _)| key)
                    .into_iter()
                    .filter(|key| phases[i].contains(key) || common[i].contains(key))
                    .collect();
                assert_eq!(
                    keys(&you(role), &playing, at, false),
                    expected,
                    "{role:?} lúc {at}"
                );
            }
        }

        let hunt = Round {
            wanted: Some(3),
            ..playing.clone()
        };
        let hunting = DUSK + VOTE_TIME + 1.0;
        let villager = you(Role::Villager);
        assert_eq!(keys(&villager, &hunt, hunting, false), [Strike, Tool, Vote]);
        let wanted = You {
            slot: Some(3),
            ..villager.clone()
        };
        assert_eq!(keys(&wanted, &hunt, hunting, false), [Tool, Vote]);

        let tie = Round {
            mayor: Some(0),
            tied: vec![0, 3],
            ..playing.clone()
        };
        assert_eq!(keys(&villager, &tie, hunting, false), [Tool, Vote]);
        assert_eq!(keys(&wanted, &tie, hunting, false), [Tool]);

        let dying = You {
            last_shot: true,
            ..you(Role::Hunter)
        };
        assert_eq!(keys(&dying, &playing, NIGHT, false), [Strike]);
        let bloody = You {
            bloody: true,
            ..you(Role::Wolf)
        };
        assert_eq!(keys(&bloody, &playing, NIGHT, false), [Strike]);
        assert_eq!(keys(&bloody, &playing, NIGHT, true), [Strike, Tool]);

        let (dark, countdown) = (NIGHT - 6.0, NIGHT - 3.0);
        assert_eq!(keys(&you(Role::Seer), &playing, dark, false), []);
        assert_eq!(keys(&villager, &playing, DAWN + 1.0, false), []);
        assert_eq!(keys(&dying, &playing, dark, false), []);
        assert_eq!(keys(&you(Role::Wolf), &playing, countdown, false), []);
        assert_eq!(
            keys(&you(Role::Seer), &playing, countdown, false),
            [Skill, Vote]
        );

        let over = Round {
            stage: Stage::Over { village_won: true },
            ..default()
        };
        assert_eq!(keys(&villager, &over, 1.0, false), [Ready]);
        assert_eq!(keys(&villager, &Round::default(), 1.0, false), []);
        assert_eq!(keys(&You::default(), &playing, NIGHT, false), []);
    }
}
