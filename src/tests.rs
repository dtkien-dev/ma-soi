//! Chạy cả game không cửa sổ, với đồng hồ giả 60 nhịp mỗi giây.

use std::{
    collections::HashSet,
    net::Ipv4Addr,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::{Duration, Instant},
};

use avian3d::prelude::*;
use bevy::{
    app::TaskPoolOptions,
    gltf::Gltf,
    input::{
        ButtonState, InputPlugin,
        keyboard::{Key, KeyboardInput, NativeKey},
        mouse::MouseButtonInput,
    },
    input_focus::InputFocus,
    prelude::*,
    state::app::StatesPlugin,
    text::EditableText,
    time::TimeUpdateStrategy,
    window::{CursorGrabMode, CursorOptions},
};
use bevy_replicon::{prelude::*, test_app::ServerTestAppExt};

use crate::{
    avatar::{Aura, Avatar, Blood, Corpse, Form, Pose, Shade},
    blood::Stain,
    bots::Bot,
    chat::{Chat, Crowd, Say},
    clock::{CYCLE, Clock, Phase},
    combat::{Attack, Bite, Die, Hurt, Intent, MAX_HEALTH, Status},
    houses::{Hinge, Model, Plain, Shown},
    hud::Veil,
    net::{Input, Mode, Order, Room, You},
    player::{OrbitCamera, Watching},
    round::{
        CHOICE_END, ELBOW_ROOM, HUNT_END, Human, Role, Round, SLOTS, Stage, Table, VOTE_TIME, Wish,
    },
    settings::{Open, Panel, Settings},
    sound::{Noise, Sound},
    village::{Door, TREES, from_house, house_of, open_ground, to_house, tree_spot},
};

const DUSK: f32 = 90.0;
/// Màn đen đầu đêm, rồi 5 giây sói bị giữ chân.
const BLACKOUT: f32 = 180.0;
const HEAD_START: f32 = 183.0;
/// Lúc sói bắt đầu săn. Nhảy thẳng tới đây thì bỏ qua cả việc đổi chỗ.
const NIGHT: f32 = 188.0;
const DAWN: f32 = 308.0;
/// Số ván toàn bot; đặt `GAMES=200` khi cần đo cân bằng.
const GAMES: usize = 8;

struct Game {
    app: App,
    window: Entity,
}

impl Game {
    fn new(mode: Mode) -> Self {
        Self::build(mode, false)
    }

    /// `models`: nạp cả mô hình thật, chậm hơn nên chỉ dùng cho test về hình.
    fn build(mode: Mode, models: bool) -> Self {
        let mut app = App::new();
        app.add_plugins((
            // Các test đã chạy song song với nhau, mỗi game không cần thêm luồng riêng.
            MinimalPlugins.set(TaskPoolPlugin {
                task_pool_options: TaskPoolOptions::with_num_threads(1),
            }),
            StatesPlugin,
            TransformPlugin,
            AssetPlugin::default(),
            InputPlugin,
        ))
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_resource::<ClearColor>()
        .init_resource::<GlobalAmbientLight>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 60.0,
        )));
        if models {
            app.add_plugins((
                ImagePlugin::default(),
                bevy::mesh::MeshPlugin,
                bevy::world_serialization::WorldSerializationPlugin,
                bevy::animation::AnimationPlugin,
                bevy::gltf::GltfPlugin::default(),
            ));
        }
        app.add_plugins((RepliconPlugins, crate::game));
        let window = app
            .world_mut()
            .spawn(CursorOptions {
                grab_mode: CursorGrabMode::Locked,
                ..default()
            })
            .id();
        app.insert_resource(mode);
        app.finish();
        app.cleanup();
        Self { app, window }
    }

    fn wait_for_models(&mut self) {
        let started = Instant::now();
        // Ba mô hình nhân vật, một file nhà cửa và một file cây cỏ.
        while self.world().resource::<Assets<Gltf>>().len() < 5 {
            assert!(started.elapsed().as_secs() < 60, "không nạp được mô hình");
            self.app.update();
        }
    }

    /// Một mình với vai cho trước, ván đã bắt đầu.
    fn solo(role: Role) -> Self {
        let mut game = Self::new(Mode::Solo);
        game.app.insert_resource(Wish(Some(role)));
        game.run(1.0);
        game.plain_bots();
        game
    }

    /// Bot dân đều là Dân làng, để khiên của bot Kỵ sĩ không làm nhiễu test. Bot sói giữ nguyên.
    fn plain_bots(&mut self) {
        let world = self.app.world_mut();
        let mut bots = world.query_filtered::<(&mut Role, &mut Status), With<Bot>>();
        for (mut role, mut status) in bots.iter_mut(world) {
            if *role != Role::Wolf {
                *role = Role::Villager;
                *status = Status::new(Role::Villager);
            }
        }
    }

    /// Một bot dân nhận vai này.
    fn cast(&mut self, role: Role) -> Entity {
        let me = self.me();
        let bot = self.alive(innocent).into_iter().find(|bot| *bot != me);
        let bot = bot.unwrap();
        let status = Status::new(role);
        self.world().entity_mut(bot).insert((role, status));
        bot
    }

    fn run(&mut self, seconds: f32) {
        for _ in 0..(seconds * 60.0).round() as u32 {
            self.app.update();
        }
    }

    fn world(&mut self) -> &mut World {
        self.app.world_mut()
    }

    fn set_clock(&mut self, seconds: f32) {
        self.world().resource_mut::<Clock>().0 = seconds;
        self.run(0.1);
    }

    fn press(&mut self, key: KeyCode) {
        self.world()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
    }

    /// Nhấn hoặc nhả qua sự kiện bàn phím, để game thấy cả khoảnh khắc vừa nhấn.
    fn key(&mut self, key_code: KeyCode, state: ButtonState) {
        let window = self.window;
        self.world().write_message(KeyboardInput {
            key_code,
            logical_key: Key::Unidentified(NativeKey::Unidentified),
            state,
            text: None,
            repeat: false,
            window,
        });
    }

    /// Nhấn rồi nhả một phím như người thật.
    fn tap(&mut self, key_code: KeyCode) {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            self.key(key_code, state);
            self.run(1.0 / 60.0);
        }
        self.run(1.0 / 60.0);
    }

    fn click(&mut self) {
        let window = self.window;
        for state in [ButtonState::Pressed, ButtonState::Released] {
            self.world().write_message(MouseButtonInput {
                button: MouseButton::Left,
                state,
                window,
            });
            self.run(1.0 / 60.0);
        }
        self.run(2.0 / 60.0);
    }

    fn order(&mut self, order: Order) {
        self.world().write_message(order);
        self.run(0.1);
    }

    /// Bot đứng yên, để test chỉ đo thứ cần đo.
    fn freeze_bots(&mut self) {
        let bots: Vec<_> = self
            .world()
            .query_filtered::<Entity, With<Bot>>()
            .iter(self.app.world())
            .collect();
        for bot in bots {
            self.world().entity_mut(bot).remove::<Bot>();
            self.world()
                .entity_mut(bot)
                .insert(crate::combat::Intent::default());
        }
    }

    fn me(&mut self) -> Entity {
        self.world()
            .query::<(Entity, &Human, &Avatar)>()
            .iter(self.app.world())
            .find(|(_, human, _)| human.0 == ClientId::Server)
            .unwrap()
            .0
    }

    fn get<C: Component + Clone>(&mut self, entity: Entity) -> C {
        self.app.world().get::<C>(entity).unwrap().clone()
    }

    fn at(&mut self, entity: Entity) -> Vec2 {
        self.get::<Transform>(entity).translation.xz()
    }

    fn place(&mut self, entity: Entity, at: Vec2) {
        self.world().get_mut::<Position>(entity).unwrap().0 = Vec3::new(at.x, 1.0, at.y);
        self.world().get_mut::<LinearVelocity>(entity).unwrap().0 = Vec3::ZERO;
    }

    fn look(&mut self, direction: Vec2) {
        let mut cameras = self.app.world_mut().query::<&mut OrbitCamera>();
        cameras.single_mut(self.app.world_mut()).unwrap().yaw = (-direction.x).atan2(-direction.y);
    }

    /// Đặt mình tại `from`, camera nhìn về `to`.
    fn aim(&mut self, from: Vec2, to: Vec2) {
        let me = self.me();
        self.place(me, from);
        self.look(to - from);
        self.run(0.1);
    }

    fn alive(&mut self, role: impl Fn(Role) -> bool) -> Vec<Entity> {
        self.world()
            .query_filtered::<(Entity, &Role), With<Avatar>>()
            .iter(self.app.world())
            .filter(|(_, dealt)| role(**dealt))
            .map(|(entity, _)| entity)
            .collect()
    }

    fn round(&mut self) -> Round {
        let mut rounds = self.app.world_mut().query::<&Round>();
        rounds.single(self.app.world()).unwrap().clone()
    }

    /// Ghi sẵn lá phiếu của từng ghế.
    fn set_votes(&mut self, votes: [Option<u8>; SLOTS as usize]) {
        self.world().resource_mut::<Table>().votes = votes;
        self.run(0.1);
    }

    fn set_round(&mut self, change: impl Fn(&mut Round)) {
        let world = self.app.world_mut();
        change(&mut world.query::<&mut Round>().single_mut(world).unwrap());
        self.run(1.0 / 60.0);
    }

    /// Hết giờ bỏ phiếu, làng chia đều phiếu cho những người này.
    fn tie(&mut self, mayor: u8, tied: &[u8]) {
        self.set_round(|round| round.mayor = Some(mayor));
        self.set_clock(DUSK + 1.0);
        self.set_votes(std::array::from_fn(|voter| {
            let share = SLOTS as usize / tied.len() * tied.len();
            (voter < share).then(|| tied[voter % tied.len()])
        }));
        self.set_clock(DUSK + VOTE_TIME);
    }

    fn votes(&self) -> [Option<u8>; SLOTS as usize] {
        self.app.world().resource::<Table>().votes
    }

    fn die(&mut self, victim: Entity) {
        self.world().trigger(Die { victim });
        self.run(0.1);
    }

    fn revive(&mut self, slot: u8) {
        let world = self.app.world_mut();
        let mut corpses = world.query::<(Entity, &Corpse)>();
        let corpse = corpses.iter(world).find(|(_, body)| body.0 == slot);
        let corpse = corpse.unwrap().0;
        world.trigger(crate::round::Revive { corpse });
        self.run(0.1);
    }

    fn door_health(&mut self, house: usize) -> u8 {
        self.world()
            .query::<&Door>()
            .iter(self.app.world())
            .find(|door| door.house == house)
            .unwrap()
            .health
    }

    /// Có dòng chữ nào trên màn hình chứa đoạn này không.
    fn sees(&mut self, part: &str) -> bool {
        let world = self.app.world_mut();
        world
            .query::<&Text>()
            .iter(world)
            .any(|text| text.0.contains(part))
    }

    /// Như `sees`, nhưng bỏ qua chữ nằm trong khung đang bị giấu.
    fn reads(&mut self, part: &str) -> bool {
        let world = self.app.world_mut();
        let mut texts = world.query::<(Entity, &Text)>();
        texts
            .iter(world)
            .filter(|(_, text)| text.0.contains(part))
            .any(|(entity, _)| {
                let mut parts = std::iter::successors(Some(entity), |&at| {
                    world.get::<ChildOf>(at).map(ChildOf::parent)
                });
                parts.all(|at| {
                    world
                        .get::<Node>(at)
                        .is_none_or(|node| node.display != Display::None)
                })
            })
    }

    /// Số dòng chữ trên màn hình chứa đoạn này.
    fn lines(&mut self, part: &str) -> usize {
        let world = self.app.world_mut();
        let mut texts = world.query::<&Text>();
        texts
            .iter(world)
            .map(|text| text.0.matches(part).count())
            .sum()
    }

    fn set_door(&mut self, house: usize, health: u8) {
        let world = self.app.world_mut();
        for mut door in world.query::<&mut Door>().iter_mut(world) {
            if door.house == house {
                door.health = health;
            }
        }
    }

    fn open(&self) -> Open {
        *self.app.world().resource::<Open>()
    }

    fn blood(&mut self) -> Vec<Vec2> {
        let world = self.app.world_mut();
        world
            .query_filtered::<&Pose, With<Blood>>()
            .iter(world)
            .map(|drop| drop.at.xz())
            .collect()
    }

    fn health(&mut self, entity: Entity) -> u8 {
        self.app.world().get::<Status>(entity).unwrap().health
    }
}

fn innocent(role: Role) -> bool {
    role != Role::Wolf
}

fn wolf(role: Role) -> bool {
    role == Role::Wolf
}

#[test]
fn walks_through_an_open_door_stops_at_the_wall_and_jumps() {
    let mut game = Game::solo(Role::Wolf);
    let me = game.me();
    // Nhà số 0 ở z = 20, cửa ở z = 17.6, mặt trong tường sau ở z = 22.3.
    game.aim(Vec2::new(0.0, 6.0), Vec2::ZERO);
    game.press(KeyCode::KeyS);
    game.run(6.0);
    let inside = game.at(me);
    assert!((21.5..22.3).contains(&inside.y), "trong nhà: {inside}");

    game.press(KeyCode::Space);
    game.run(0.3);
    assert!(game.get::<Transform>(me).translation.y > 1.5, "phải nhảy");
}

#[test]
fn overlapping_opposite_keys_turn_around_instead_of_stopping() {
    let mut game = Game::solo(Role::Villager);
    let me = game.me();
    game.aim(Vec2::new(0.0, 8.0), Vec2::ZERO);
    for (first, second, side) in [
        (KeyCode::KeyA, KeyCode::KeyD, Vec2::X),
        (KeyCode::KeyD, KeyCode::KeyA, Vec2::NEG_X),
        (KeyCode::KeyW, KeyCode::KeyS, Vec2::Y),
    ] {
        game.key(first, ButtonState::Pressed);
        game.run(0.3);
        game.key(second, ButtonState::Pressed);
        game.run(0.3);
        let velocity = game.get::<LinearVelocity>(me).xz();
        assert!(velocity.dot(side) > 4.5, "{second:?} bấm sau: {velocity}");
        // Nhả phím bấm sau thì quay lại theo phím còn giữ.
        game.key(second, ButtonState::Released);
        game.run(0.3);
        let velocity = game.get::<LinearVelocity>(me).xz();
        assert!(velocity.dot(side) < -4.5, "còn giữ {first:?}: {velocity}");
        game.key(first, ButtonState::Released);
        game.run(0.3);
    }
}

#[test]
fn walking_diagonally_into_a_wall_slides_along_it() {
    let mut game = Game::solo(Role::Villager);
    let me = game.me();
    // Mặt trước nhà số 0 ở z = 17.6.
    game.aim(Vec2::new(3.0, 16.5), Vec2::new(3.0, 20.0));
    game.press(KeyCode::KeyW);
    game.press(KeyCode::KeyD);
    game.run(0.6);
    let velocity = game.get::<LinearVelocity>(me).0;
    assert!(velocity.x < -3.3, "bị rít vào tường: {velocity}");
}

/// Mỗi clip người đóng vai mình đang phát đã đi được bao nhiêu phần của vòng (0 tới 1).
fn strides(game: &mut Game) -> Vec<f32> {
    let me = game.me();
    let world = game.app.world_mut();
    let mut children = world.query::<&Children>();
    let mut players = world.query::<(&AnimationPlayer, &AnimationGraphHandle)>();
    let (player, graph) = children
        .query(world)
        .iter_descendants(me)
        .find_map(|part| players.get(world, part).ok())
        .expect("phải có mô hình");
    let graph = world.resource::<Assets<AnimationGraph>>().get(&graph.0);
    let clips = world.resource::<Assets<AnimationClip>>();
    player
        .playing_animations()
        .map(|(&node, playing)| {
            let AnimationNodeType::Clip(clip) = &graph.unwrap().get(node).unwrap().node_type else {
                panic!("node không phải clip");
            };
            playing.seek_time() / clips.get(clip).unwrap().duration()
        })
        .collect()
}

#[test]
fn feet_keep_their_stride_when_starting_to_run() {
    let mut game = Game::build(Mode::Solo, true);
    game.app.insert_resource(Wish(Some(Role::Villager)));
    game.wait_for_models();
    game.run(1.0);
    game.aim(Vec2::new(-6.0, 8.0), Vec2::new(6.0, 8.0));
    game.press(KeyCode::KeyW);
    game.run(0.6);
    assert_eq!(strides(&mut game).len(), 1, "đang chạy bộ đều");
    game.press(KeyCode::ShiftLeft);
    for _ in 0..30 {
        game.run(1.0 / 60.0);
        if let [one, other] = strides(&mut game)[..] {
            let apart = (one - other).abs();
            assert!(apart.min(1.0 - apart) < 0.1, "lệch bước: {one} và {other}");
            return;
        }
    }
    panic!("không đổi sang chạy nhanh");
}

#[test]
fn clicking_the_settings_panel_never_strikes_or_grabs_the_mouse() {
    let mut game = Game::solo(Role::Villager);
    let window = game.window;
    let grab = |game: &mut Game| game.world().get::<CursorOptions>(window).unwrap().grab_mode;
    let panels = |game: &mut Game| {
        let world = game.app.world_mut();
        world.query::<&Panel>().iter(world).count()
    };
    let tap = |game: &mut Game| {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            game.world().write_message(KeyboardInput {
                key_code: KeyCode::Escape,
                logical_key: Key::Escape,
                state,
                text: None,
                repeat: false,
                window,
            });
            game.run(1.0 / 60.0);
        }
    };
    let me = game.me();

    tap(&mut game);
    assert_eq!(
        (grab(&mut game), panels(&mut game)),
        (CursorGrabMode::None, 0)
    );
    tap(&mut game);
    assert_eq!(panels(&mut game), 1);

    let clock = game.world().resource::<Clock>().0;
    game.click();
    assert_eq!(
        (grab(&mut game), panels(&mut game)),
        (CursorGrabMode::None, 1)
    );
    assert_eq!(game.world().get::<Attack>(me), Some(&Attack::Ready));
    assert!(game.world().resource::<Clock>().0 > clock, "ván vẫn chạy");

    // Bấm "Đóng" nhanh tới mức nhấn và nhả nằm trong cùng một khung hình.
    game.world().insert_resource(Open::Nothing);
    game.click();
    assert_eq!(
        (grab(&mut game), panels(&mut game)),
        (CursorGrabMode::None, 0)
    );
    game.click();
    assert_eq!(grab(&mut game), CursorGrabMode::Locked);
}

#[test]
fn reading_a_panel_never_moves_you_or_wastes_a_skill() {
    for panel in [Open::Settings, Open::Guide(0)] {
        let mut game = Game::solo(Role::Seer);
        game.freeze_bots();
        let (me, window) = (game.me(), game.window);
        game.set_clock(NIGHT + 1.0);
        game.aim(Vec2::new(8.0, 30.0), Vec2::new(8.0, 0.0));
        game.key(KeyCode::KeyW, ButtonState::Pressed);
        game.run(0.5);
        game.world()
            .get_mut::<CursorOptions>(window)
            .unwrap()
            .grab_mode = CursorGrabMode::None;
        game.world().insert_resource(panel);
        // Vẫn đang giữ W lúc bảng mở ra.
        game.run(0.5);
        let at = game.at(me);
        for key in [
            KeyCode::KeyQ,
            KeyCode::KeyE,
            KeyCode::KeyR,
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Enter,
            KeyCode::Space,
        ] {
            game.tap(key);
        }
        game.click();
        game.run(0.5);
        assert!(game.at(me).distance(at) < 0.1, "vẫn đi khi mở {panel:?}");
        assert_eq!(game.open(), panel);

        // Đóng rồi thì không có gì bấm lúc nãy được làm bù.
        game.key(KeyCode::KeyW, ButtonState::Released);
        game.run(0.1);
        game.tap(KeyCode::Escape);
        game.run(0.5);
        assert_eq!(game.open(), Open::Nothing);
        assert_eq!(game.get::<Attack>(me), Attack::Ready);
        let you = game.app.world().resource::<You>();
        assert!(you.skill_ready && you.tool_ready);
        assert_eq!(you.seen, [None; SLOTS as usize]);
        assert!(game.at(me).distance(at) < 0.1);
        let grab = game.world().get::<CursorOptions>(window).unwrap().grab_mode;
        assert_eq!(grab, CursorGrabMode::None);
    }
}

#[test]
fn the_guide_opens_from_the_menu_and_turns_pages() {
    let mut game = Game::new(Mode::Menu);
    let window = game.window;
    game.world()
        .get_mut::<CursorOptions>(window)
        .unwrap()
        .grab_mode = CursorGrabMode::None;
    game.run(0.1);
    assert!(game.sees("Hướng dẫn chơi") && !game.sees("Ngôi làng"));
    game.world().insert_resource(Open::Guide(0));
    game.run(0.1);
    assert!(game.sees("Ngôi làng"));
    game.tap(KeyCode::ArrowLeft);
    assert_eq!(game.open(), Open::Guide(0));
    for heading in ["Họp làng", "Lưu ý", "Di chuyển", "Vệt máu", "Vệt máu"] {
        game.tap(KeyCode::ArrowRight);
        assert!(game.sees(heading), "thiếu trang có {heading}");
    }
    assert!(!game.sees("Ngôi làng"), "chỉ hiện một trang");
    game.tap(KeyCode::ArrowLeft);
    assert!(game.sees("Di chuyển"));

    game.tap(KeyCode::Enter);
    assert_eq!(*game.app.world().resource::<Mode>(), Mode::Menu);
    game.tap(KeyCode::Escape);
    assert_eq!(game.open(), Open::Nothing);
    assert!(!game.sees("Di chuyển"));
    game.tap(KeyCode::Enter);
    assert_eq!(*game.app.world().resource::<Mode>(), Mode::Solo);
}

#[test]
fn guide_card_introduces_the_role_then_follows_the_phase() {
    let mut game = Game::solo(Role::Seer);
    game.freeze_bots();
    assert!(game.reads("Bạn là Tiên tri"));
    game.run(15.0);
    assert!(!game.reads("Bạn là Tiên tri"), "thẻ mở màn tự ẩn");

    game.set_clock(NIGHT + 1.0);
    assert!(game.reads("Chọn kẻ đáng ngờ nhất"));
    game.run(9.0);
    assert!(!game.reads("Chọn kẻ đáng ngờ nhất"), "đọc xong thì tự ẩn");
    let me = game.me();
    let mine = game.get::<Avatar>(me).0;
    game.order(Order::Vote((mine + 1) % SLOTS));
    assert!(game.reads("Kết quả đã ghi trong danh sách"));
    assert!(game.reads("Đang soi, đứng yên"));
    game.run(3.5);
    assert!(!game.reads("Đang soi"));
    // Đấm một cái chỉ khựng nửa giây, không phải bị choáng hay đang soi.
    game.order(Order::Strike(0.0));
    assert!(game.app.world().resource::<You>().stunned);
    assert!(!game.reads("Đang soi") && !game.reads("thăng bằng"));

    game.world().trigger(Die { victim: me });
    game.run(0.1);
    assert!(game.reads("Hồn ma") && game.reads("bầy sói đi săn"));
    // Ván mới với đúng vai cũ vẫn được giới thiệu lại.
    for victim in game.alive(wolf) {
        game.world().trigger(Die { victim });
    }
    game.run(0.1);
    assert!(!game.reads("Hồn ma"));
    game.order(Order::Ready);
    assert!(game.reads("Bạn là Tiên tri"));
}

#[test]
fn turning_the_guide_off_keeps_what_the_round_is_telling_you() {
    let mut game = Game::solo(Role::Seer);
    game.freeze_bots();
    let me = game.me();
    let mine = game.get::<Avatar>(me).0;
    let other = (mine + 1) % SLOTS;
    let name = crate::avatar::name;
    game.set_clock(NIGHT + 1.0);
    game.order(Order::Vote(other));
    game.run(15.0);
    game.set_clock(crate::clock::CYCLE);
    game.set_clock(crate::clock::CYCLE + DUSK + 1.0);
    game.order(Order::Vote(other));
    let hints = ["H: tắt hướng dẫn", "gia cố cửa bên cạnh", "WASD: đi"];
    assert!(hints.iter().all(|hint| game.reads(hint)));

    game.tap(KeyCode::KeyH);
    assert!(!game.app.world().resource::<Settings>().guide);
    assert!(game.reads("Đã tắt hướng dẫn"));
    for hint in hints {
        assert!(!game.reads(hint), "còn hiện: {hint}");
    }
    assert!(game.reads(&format!("Bạn là {} · Tiên tri · Máu", name(mine))));
    assert!(game.reads(&format!("Bạn đang bỏ phiếu cho {}", name(other))));
    assert!(game.reads("sói · 1 phiếu · bạn bầu"), "mất kết quả soi");
    game.set_clock(crate::clock::CYCLE + NIGHT + 1.0);
    assert!(!game.reads("Chọn kẻ đáng ngờ nhất"));

    game.run(9.0);
    game.tap(KeyCode::KeyH);
    assert!(game.reads("Đã bật hướng dẫn"));
    assert!(game.reads("Chọn kẻ đáng ngờ nhất"), "bật lại thì nhắc ngay");
    assert!(game.reads("WASD: đi"));
}

#[test]
fn closed_door_stops_wolves_only_and_opens_from_inside() {
    for (role, blocked) in [(Role::Wolf, true), (Role::Knight, false)] {
        let mut game = Game::solo(role);
        game.freeze_bots();
        let me = game.me();
        game.set_clock(NIGHT);
        game.aim(Vec2::new(0.0, 12.0), Vec2::new(0.0, 20.0));
        game.press(KeyCode::KeyW);
        game.run(3.0);
        let at = game.at(me);
        assert_eq!(at.y < 17.6, blocked, "{role:?} đứng tại {at}");

        if blocked {
            game.aim(from_house(0, Vec2::ZERO), Vec2::ZERO);
            game.run(3.0);
            let at = game.at(me);
            assert!(at.y < 16.0, "sói phải ra được khỏi nhà: {at}");
        }
    }
}

#[test]
fn villagers_walk_into_a_closed_house_but_cannot_leave_until_it_opens() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let me = game.me();
    game.set_clock(NIGHT);
    game.aim(
        from_house(2, Vec2::new(0.0, -7.0)),
        from_house(2, Vec2::ZERO),
    );
    game.key(KeyCode::KeyW, ButtonState::Pressed);
    // Cánh cửa phải mở ra trước mặt, và camera không bị nó dập vào đầu.
    let mut widest: f32 = 0.0;
    while to_house(2, game.at(me)).y < -0.5 {
        game.run(1.0 / 60.0);
        widest = widest.max(door_angle(&mut game, 2));
        let depth = to_house(2, game.at(me)).y;
        assert!(depth < -2.4 || widest > 1.0, "đi xuyên cánh gỗ");
        assert_ne!(game.get::<Visibility>(me), Visibility::Hidden, "{depth}");
    }
    game.run(1.5);
    assert_eq!(door_angle(&mut game, 2), 0.0, "rồi phải đóng lại");

    // Đi thẳng, chạy, chạy chéo và nhảy đều không ra được, và chỉ được nhắc một lần.
    for (x, keys) in [
        (0.0, vec![]),
        (0.0, vec![KeyCode::ShiftLeft]),
        (-1.5, vec![KeyCode::ShiftLeft, KeyCode::KeyD]),
        (1.5, vec![KeyCode::ShiftLeft, KeyCode::KeyA]),
        (0.0, vec![KeyCode::ShiftLeft, KeyCode::Space]),
    ] {
        let from = from_house(2, Vec2::new(x, 1.5));
        let ahead = from_house(2, Vec2::new(x, -5.0));
        game.aim(from, ahead);
        for &key in &keys {
            game.key(key, ButtonState::Pressed);
        }
        for _ in 0..90 {
            game.run(1.0 / 60.0);
            let spot = to_house(2, game.at(me));
            assert!(spot.y > -2.1 && spot.length() < 3.6, "{keys:?}: {spot}");
            assert_eq!(door_angle(&mut game, 2), 0.0, "cửa mở ra cho người bị nhốt");
        }
        for &key in &keys {
            game.key(key, ButtonState::Released);
        }
    }
    let lines = game.lines("Cửa đã cài then");
    assert_eq!(lines, 1);

    for opens in ["vỡ", "sáng"] {
        game.set_clock(NIGHT);
        game.aim(from_house(2, Vec2::ZERO), Vec2::ZERO);
        game.run(1.0);
        assert_eq!(house_of(game.at(me)), Some(2));
        if opens == "vỡ" {
            game.set_door(2, 0);
        } else {
            game.set_clock(DAWN + 4.0);
        }
        game.run(1.0);
        assert_eq!(house_of(game.at(me)), None, "cửa {opens} mà không ra được");
        game.set_door(2, 3);
    }
}

#[test]
fn every_round_says_again_that_the_door_is_barred() {
    let mut game = Game::solo(Role::Villager);
    for round in 1..=2 {
        game.freeze_bots();
        // Ghế được bốc lại mỗi ván; ngồi đúng ghế cũ mới lộ lời nhắc còn sót.
        let me = game.me();
        let mine = game.get::<Avatar>(me);
        for body in game.alive(|_| true) {
            if game.get::<Avatar>(body) == Avatar(0) {
                game.world().entity_mut(body).insert(mine);
            }
        }
        game.world().entity_mut(me).insert(Avatar(0));
        game.set_clock(NIGHT);
        game.aim(from_house(2, Vec2::ZERO), Vec2::ZERO);
        game.key(KeyCode::KeyW, ButtonState::Pressed);
        game.run(2.0);
        game.key(KeyCode::KeyW, ButtonState::Released);
        assert_eq!(game.lines("Cửa đã cài then"), 1, "ván {round}");
        for beast in game.alive(wolf) {
            game.die(beast);
        }
        game.run(16.0);
        assert_eq!(game.round().stage, Stage::Playing);
        assert_eq!(game.lines("Cửa đã cài then"), 0, "tin cũ phải hết trước");
    }
}

#[test]
fn a_door_swinging_for_a_villager_still_stops_a_wolf() {
    let mut game = Game::solo(Role::Wolf);
    game.freeze_bots();
    let me = game.me();
    game.set_clock(NIGHT);
    let guest = game.alive(innocent)[0];
    game.place(guest, from_house(2, Vec2::new(0.5, -3.0)));
    game.aim(
        from_house(2, Vec2::new(0.0, -5.0)),
        from_house(2, Vec2::ZERO),
    );
    game.press(KeyCode::KeyW);
    game.press(KeyCode::ShiftLeft);
    for _ in 0..90 {
        game.run(1.0 / 60.0);
        let depth = to_house(2, game.at(me)).y;
        assert!(depth < -2.5, "sói lọt vào theo: {depth}");
    }
    assert!(door_angle(&mut game, 2) > 1.0);
}

#[test]
fn nightfall_treats_a_wolf_in_a_doorway_like_anyone_else() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let people = game.alive(|_| true);
    game.set_clock(BLACKOUT - 0.5);
    for (house, &body) in people.iter().enumerate() {
        game.place(body, from_house(house, Vec2::new(0.0, -2.2)));
    }
    // Tới sát lúc đổi chỗ. Cửa đóng sớm hơn thì chỉ mình con sói bị đẩy đi, ai cũng thấy.
    game.run(1.3);
    for (house, &body) in people.iter().enumerate() {
        let depth = to_house(house, game.at(body)).y;
        assert!((depth + 2.2).abs() < 0.02, "bị cửa đẩy tới {depth}");
    }
}

#[test]
fn nobody_gets_stuck_or_thrown_in_a_doorway() {
    // Mỗi người đứng một chỗ trong khung cửa nhà mình, lúc cửa còn mở hoặc khi cửa đã đóng.
    for shut in [false, true] {
        for first in [-3.1, -2.7, -2.34, -2.0] {
            let mut game = Game::solo(Role::Villager);
            game.freeze_bots();
            // Phím của người thật sẽ ghi đè hướng đi mà test đặt.
            let me = game.me();
            game.world().entity_mut(me).remove::<Human>();
            let people = game.alive(innocent);
            game.set_clock(if shut { NIGHT } else { BLACKOUT - 0.5 });
            for (house, &body) in people.iter().enumerate() {
                let depth = first + 0.06 * house as f32;
                game.place(body, from_house(house, Vec2::new(0.0, depth)));
            }
            // Hình vẽ theo sau vị trí vật lý một nhịp.
            game.run(0.05);
            if !shut {
                // Bỏ qua lúc đổi chỗ, để có người đứng đó đúng lúc cửa đóng.
                game.run(0.3);
                game.world().resource_mut::<Clock>().0 = NIGHT;
            }
            for _ in 0..60 {
                game.run(1.0 / 60.0);
                for (house, &body) in people.iter().enumerate() {
                    let spot = to_house(house, game.at(body));
                    let start = first + 0.06 * house as f32;
                    // Chỉ được nhích vào trong, không bao giờ bị đẩy ra hay văng đi.
                    let range = start - 0.05..start.max(-1.7) + 0.05;
                    assert!(range.contains(&spot.y), "từ {start} tới {spot}");
                    assert!(spot.x.abs() < 0.1, "từ {start} tới {spot}");
                    let speed = game.get::<LinearVelocity>(body).0.length();
                    assert!(speed < 1.0, "từ {start} văng {speed} m/s");
                }
            }
            for outward in [true, false] {
                for (house, &body) in people.iter().enumerate() {
                    let way = Vec2::new(0.0, if outward { -1.0 } else { 1.0 });
                    let way = from_house(house, way) - from_house(house, Vec2::ZERO);
                    let mut intent = game.world().get_mut::<Intent>(body).unwrap();
                    (intent.direction, intent.speed) = (way, 1.0);
                }
                game.run(if outward { 1.0 } else { 2.0 });
                for (house, &body) in people.iter().enumerate() {
                    let spot = to_house(house, game.at(body));
                    let start = first + 0.06 * house as f32;
                    if !outward {
                        assert!(spot.y > 0.0, "kẹt trong khung cửa: {spot}");
                    } else if start < -2.42 {
                        assert!(spot.y < -4.0, "chưa vào mà bị giữ: {spot}");
                    } else if start > -2.38 {
                        assert!(spot.y > -2.4, "đã vào mà ra được: {spot}");
                    }
                }
            }
        }
    }
}

#[test]
fn bots_rest_inside_a_closed_house_even_when_rallied() {
    let mut game = Game::solo(Role::Villager);
    game.set_clock(NIGHT);
    let me = game.me();
    game.world().entity_mut(me).remove::<Human>();
    for beast in game.alive(wolf) {
        game.world().entity_mut(beast).remove::<Bot>();
        game.place(beast, from_house(5, Vec2::new(0.0, -5.0)));
        let mut intent = game.world().get_mut::<Intent>(beast).unwrap();
        intent.direction = Vec2::ZERO;
    }
    let folk = game.alive(innocent);
    for &body in &folk {
        game.place(body, from_house(5, Vec2::new(0.0, 0.5)));
        game.world().get_mut::<Status>(body).unwrap().rally = 12.0;
    }
    game.run(2.0);
    for body in folk.into_iter().filter(|body| *body != me) {
        let speed = game.get::<LinearVelocity>(body).0.length();
        let spot = to_house(5, game.at(body));
        assert!(speed < 0.3 && spot.y > 0.0, "húc cửa: {spot}, {speed} m/s");
    }
}

#[test]
fn everyone_is_home_before_night_on_several_days() {
    let mut game = Game::solo(Role::Villager);
    let me = game.me();
    game.world().entity_mut(me).despawn();
    for day in 0..4 {
        let start = day as f32 * crate::clock::CYCLE;
        game.set_clock(start);
        game.run(15.0);
        // Bỏ qua phần truy nã, còn đúng 25 giây để về nhà.
        game.set_clock(start + DUSK + HUNT_END);
        game.run(23.0);
        for bot in game.alive(|_| true) {
            let at = game.at(bot);
            assert!(house_of(at).is_some(), "ngày {day}, còn ở ngoài: {at}");
        }
    }
}

#[test]
fn missing_a_pounce_stuns_the_wolf() {
    let mut game = Game::solo(Role::Wolf);
    game.freeze_bots();
    let me = game.me();
    game.set_clock(NIGHT);
    assert_eq!(game.get::<Form>(me), Form::Wolf);
    let from = Vec2::new(8.0, 40.0);
    game.aim(from, Vec2::new(8.0, 50.0));
    game.click();
    game.run(0.5);
    let leap = game.at(me).distance(from);
    assert!((3.5..6.0).contains(&leap), "vồ xa {leap} m");
    assert!(matches!(game.get::<Attack>(me), Attack::Recovering(left) if left > 1.2));
    game.run(2.0);
    assert_eq!(game.get::<Attack>(me), Attack::Ready);
}

#[test]
fn wolf_breaks_a_door_bites_once_and_the_night_ends_early() {
    let mut game = Game::solo(Role::Wolf);
    game.freeze_bots();
    game.set_clock(NIGHT);
    let victim = game.alive(innocent)[0];
    game.place(victim, from_house(2, Vec2::new(0.0, 0.5)));
    for health in [2, 1, 0] {
        game.aim(
            from_house(2, Vec2::new(0.0, -5.0)),
            from_house(2, Vec2::ZERO),
        );
        game.click();
        game.run(1.2);
        assert_eq!(game.door_health(2), health);
    }
    assert_eq!(game.alive(innocent).len(), 6);
    game.aim(
        from_house(2, Vec2::new(0.0, -2.5)),
        from_house(2, Vec2::new(0.0, 0.5)),
    );
    game.click();
    game.run(0.6);
    assert_eq!(game.alive(innocent).len(), 5, "phải cắn chết");
    assert_eq!(
        game.world()
            .query::<&Corpse>()
            .iter(game.app.world())
            .count(),
        1
    );
    let clock = game.app.world().resource::<Clock>().0;
    assert!(clock > DAWN - 21.0, "sói no thì trời mau sáng: {clock}");
    game.run(22.0);
    assert_eq!(game.door_health(2), 3, "cửa được sửa khi trời sáng");
}

#[test]
fn skipping_a_day_never_costs_the_days_after_it() {
    // Bấm ban ngày thì qua ngày; bấm ban đêm thì không được tính cho hôm sau.
    for pressed_at in [10.0, NIGHT + 5.0] {
        let mut game = Game::solo(Role::Knight);
        game.freeze_bots();
        game.order(Order::Skill(0.0));
        assert!(!game.app.world().resource::<You>().skill_ready);
        game.set_clock(pressed_at);
        game.order(Order::Ready);
        game.set_clock(crate::clock::CYCLE - 0.05);
        game.run(1.0);
        let clock = game.app.world().resource::<Clock>();
        assert_eq!(
            (clock.day(), clock.phase()),
            (2, Phase::Day),
            "bấm lúc {pressed_at}"
        );
        assert!(game.app.world().resource::<You>().skill_ready);
    }
}

#[test]
fn voting_shows_your_own_choice_and_explains_refusals() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let me = game.me();
    let mine = game.get::<Avatar>(me).0;
    let others: Vec<u8> = (0..SLOTS).filter(|slot| *slot != mine).collect();
    let name = crate::avatar::name;
    let dead = game
        .alive(|_| true)
        .into_iter()
        .find(|&body| body != me && game.get::<Role>(body) == Role::Villager)
        .unwrap();
    let dead_slot = game.get::<Avatar>(dead).0;
    game.world().trigger(Die { victim: dead });
    // Chữ "Trưởng làng" chen giữa tên và số phiếu.
    game.set_round(|round| round.mayor = Some(mine));

    game.set_clock(DUSK + 1.0);
    assert!(game.sees("Bạn chưa bỏ phiếu"));
    let choices: Vec<u8> = others.into_iter().filter(|s| *s != dead_slot).collect();
    for &choice in &choices[..2] {
        game.order(Order::Vote(choice));
        assert_eq!(game.votes()[mine as usize], Some(choice));
        assert!(game.sees(&format!("Bạn đang bỏ phiếu cho {}", name(choice))));
        assert!(game.sees(&format!("{} · 1 phiếu · bạn bầu", name(choice))));
    }
    assert!(!game.sees(&format!("Bạn đang bỏ phiếu cho {}", name(choices[0]))));

    game.order(Order::Vote(dead_slot));
    assert!(game.sees(&format!("{} đã chết, hãy chọn người khác", name(dead_slot))));
    assert_eq!(game.votes()[mine as usize], Some(choices[1]));

    game.set_clock(NIGHT + 1.0);
    game.order(Order::Vote(choices[0]));
    assert!(game.sees("Ban đêm không tố cáo được"));
    assert!(!game.sees("bạn bầu"));
}

#[test]
fn a_late_vote_is_refused_in_private_instead_of_becoming_an_accusation() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let (mine, others) = seats(&mut game);
    let (a, b) = (others[0].0, others[1].0);
    // Không ai bầu; Trưởng làng không chọn; Trưởng làng chọn sớm rồi lỡ bấm thêm.
    for (day, tied, closes) in [
        (0.0, false, VOTE_TIME),
        (1.0, true, CHOICE_END),
        (2.0, true, VOTE_TIME + 4.0),
    ] {
        let dusk = day * crate::clock::CYCLE + DUSK;
        game.set_round(|round| round.mayor = Some(mine));
        game.set_clock(dusk + 1.0);
        if tied {
            game.set_votes([a, a, a, a, b, b, b, b].map(Some));
            game.set_clock(dusk + VOTE_TIME);
        }
        game.set_clock(dusk + closes - 0.12);
        if closes < CHOICE_END && tied {
            game.order(Order::Vote(a));
            assert_eq!(game.round().wanted, Some(a));
        }
        // Từng khung hình một, để không sót khung nào ngay lúc hết giờ.
        while game.app.world().resource::<Clock>().elapsed() < closes + 1.0 {
            let open = game.app.world().resource::<Clock>().elapsed() < closes;
            if !(open && tied) {
                game.world().write_message(Order::Vote(mine.min(b)));
            }
            game.run(1.0 / 60.0);
        }
        assert!(game.sees("Đã hết giờ bỏ phiếu."), "ngày {day}");
        assert!(!game.sees("Tôi nghi") && !game.sees("tự tố cáo"), "{day}");
        game.set_clock(dusk + closes + 2.5);
        game.order(Order::Vote(b));
        assert!(game.sees("Tôi nghi"), "sau đó lại tố cáo được");
        game.run(15.0);
    }
}

/// Ghế của mình rồi tới ghế của những người khác.
fn seats(game: &mut Game) -> (u8, Vec<(u8, Entity)>) {
    let me = game.me();
    let mine = game.get::<Avatar>(me).0;
    let others = game.alive(innocent).into_iter().filter(|body| *body != me);
    let others = others.collect::<Vec<_>>();
    let others = others
        .into_iter()
        .map(|body| (game.get::<Avatar>(body).0, body));
    (mine, others.collect())
}

#[test]
fn votes_for_someone_who_dies_are_returned_and_nobody_dead_is_hunted() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let (_, others) = seats(&mut game);
    let (slot, target) = others[0];
    game.set_clock(DUSK + 1.0);
    game.set_votes([Some(slot); SLOTS as usize]);
    assert!(game.sees("Bạn đang bỏ phiếu cho"));
    game.die(target);
    assert!(game.sees("Bạn chưa bỏ phiếu"));
    game.set_clock(DUSK + VOTE_TIME);
    assert!(!game.sees("TRUY NÃ"));

    // Chọn lại được.
    game.set_clock(DUSK + 1.0);
    game.order(Order::Vote(others[1].0));
    assert!(game.sees("Bạn đang bỏ phiếu cho"));
}

#[test]
fn the_dead_lose_their_vote() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let (mine, others) = seats(&mut game);
    let mut votes = [None; SLOTS as usize];
    for slot in [mine, others[0].0, others[1].0] {
        votes[slot as usize] = Some(others[2].0);
    }
    game.set_clock(DUSK + 1.0);
    game.set_votes(votes);
    game.die(others[0].1);
    game.set_clock(DUSK + VOTE_TIME);
    assert!(!game.sees("TRUY NÃ"), "chỉ còn 2 phiếu của người sống");
}

#[test]
fn bots_never_vote_for_the_dead() {
    let mut game = Game::solo(Role::Villager);
    game.set_clock(DUSK);
    let (_, others) = seats(&mut game);
    let (slot, suspect) = others[0];
    game.world().resource_mut::<Table>().suspect = Some(slot);
    game.die(suspect);
    game.run(VOTE_TIME - 1.0);
    let votes = game.votes();
    assert!(
        votes.iter().flatten().count() > 3,
        "bot chưa bầu: {votes:?}"
    );
    assert!(!votes.contains(&Some(slot)), "bầu người chết: {votes:?}");
}

#[test]
fn the_mayor_is_drawn_from_everyone_alive_and_loses_the_title_by_dying() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let mayor = game.round().mayor.expect("đầu ván phải có Trưởng làng");
    let name = crate::avatar::name(mayor);
    assert!(game.sees(&format!("Làng bốc thăm: {name} làm Trưởng làng.")));
    assert!(game.sees(" · Trưởng làng"));

    // Bốc nhiều lần thì ai cũng có lúc trúng, kể cả sói.
    let mut drawn = HashSet::new();
    for _ in 0..300 {
        game.set_round(|round| round.mayor = None);
        drawn.insert(game.round().mayor.unwrap());
    }
    assert_eq!(drawn.len(), SLOTS as usize);

    let (mine, others) = seats(&mut game);
    let (old, body) = others[0];
    game.set_round(|round| round.mayor = Some(mine));
    assert!(game.sees("Bạn là Trưởng làng"));
    game.set_round(|round| round.mayor = Some(old));
    assert!(!game.sees("Bạn là Trưởng làng"));
    game.die(body);
    let new = game.round().mayor.unwrap();
    assert_ne!(new, old);
    game.revive(old);
    assert_eq!(game.round().mayor, Some(new), "được cứu không lấy lại chức");
}

#[test]
fn every_round_draws_a_mayor_and_can_tie_on_the_first_day() {
    let mut game = Game::solo(Role::Villager);
    for _ in 0..2 {
        game.freeze_bots();
        let (mine, others) = seats(&mut game);
        assert!(game.round().mayor.unwrap() < SLOTS);
        game.tie(mine, &[others[0].0, others[1].0]);
        assert_eq!(game.round().tied.len(), 2);
        for victim in game.alive(wolf) {
            game.die(victim);
        }
        assert_eq!(game.round().stage, Stage::Over { village_won: true });
        assert!(game.round().tied.is_empty());
        // Ghế không có thật, để thấy ván sau có bốc lại không.
        game.set_round(|round| round.mayor = Some(99));
        game.run(16.0);
        assert_eq!(game.round().stage, Stage::Playing);
    }
}

#[test]
fn a_tie_waits_for_the_mayor_who_must_pick_one_of_the_tied() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let (mine, others) = seats(&mut game);
    let [a, b, c] = [others[0].0, others[1].0, others[2].0];
    game.tie(mine, &[a, b]);
    let round = game.round();
    assert_eq!(round.wanted, None);
    assert_eq!(HashSet::from([a, b]), round.tied.into_iter().collect());
    assert!(game.sees("Hòa phiếu · còn 10 giây"));
    assert!(game.sees("Bấm số để truy nã"));
    assert!(game.reads("chọn người bị truy nã"));

    game.order(Order::Vote(c));
    assert!(game.sees("không nằm trong những người hòa phiếu"));
    assert!(!game.sees("Tôi nghi"));
    assert_eq!((game.round().tied.len(), game.round().wanted), (2, None));

    // Chọn trễ 8 giây thì truy nã vẫn đủ 35 giây.
    let chosen = DUSK + VOTE_TIME + 8.0;
    game.set_clock(chosen);
    game.order(Order::Vote(b));
    let round = game.round();
    assert_eq!((round.wanted, round.tied), (Some(b), vec![]));
    assert_eq!(game.health(others[1].1), 9);
    game.set_clock(chosen + HUNT_END - VOTE_TIME - 1.0);
    assert_eq!(game.round().wanted, Some(b));
    game.set_clock(chosen + HUNT_END - VOTE_TIME + 0.2);
    assert_eq!(game.round().wanted, None);
    let clock = game.app.world().resource::<Clock>();
    assert_eq!(clock.phase(), Phase::Dusk, "hoàng hôn vẫn 90 giây");
}

#[test]
fn nobody_is_hunted_when_the_mayor_stays_silent_or_votes_are_too_few() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let (mine, others) = seats(&mut game);
    let (a, b) = (others[0].0, others[1].0);
    game.tie(mine, &[a, b]);
    game.set_clock(DUSK + CHOICE_END - 0.5);
    assert_eq!(game.round().tied.len(), 2);
    game.set_clock(DUSK + CHOICE_END);
    let round = game.round();
    assert_eq!((round.wanted, round.tied), (None, vec![]));
    assert!(game.sees("Trưởng làng không chọn ai"));

    let mut votes = [None; SLOTS as usize];
    // Hòa 1 phiếu mỗi người, rồi một người dẫn đầu mà mới có 2 phiếu.
    for (day, ballots) in [(1.0, vec![a, b]), (2.0, vec![a, a, b])] {
        votes[..ballots.len()].copy_from_slice(&ballots.into_iter().map(Some).collect::<Vec<_>>());
        let dusk = day * crate::clock::CYCLE + DUSK;
        game.set_clock(dusk + 1.0);
        game.set_votes(votes);
        game.set_clock(dusk + VOTE_TIME);
        let round = game.round();
        assert_eq!((round.wanted, round.tied), (None, vec![]));
        assert!(game.sees("Làng không thống nhất được"));
        game.run(10.0);
    }
}

#[test]
fn only_the_mayor_may_break_a_tie_even_when_tied() {
    let mut game = Game::solo(Role::Wolf);
    game.freeze_bots();
    let (mine, others) = seats(&mut game);
    let (a, b) = (others[0].0, others[1].0);
    game.tie(b, &[a, mine]);
    assert!(game.sees(&format!("Trưởng làng {} đang chọn", crate::avatar::name(b))));
    assert!(!game.reads("chọn người bị truy nã"));
    game.order(Order::Vote(a));
    assert!(game.sees("chỉ Trưởng làng được chọn"));
    assert!(!game.sees("Tôi nghi"));
    assert_eq!((game.round().tied.len(), game.round().wanted), (2, None));

    // Trưởng làng là sói và đang hòa vẫn được chọn, kể cả chọn mình.
    game.set_round(|round| round.mayor = Some(mine));
    game.order(Order::Vote(mine));
    assert_eq!(game.round().wanted, Some(mine));
}

#[test]
fn deaths_while_waiting_shrink_the_tie_and_replace_the_mayor() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let (_, others) = seats(&mut game);
    let slots: Vec<u8> = others.iter().map(|(slot, _)| *slot).collect();
    let mut tied = slots[..3].to_vec();
    game.tie(slots[3], &tied);
    tied.sort();
    assert_eq!(game.round().tied, tied, "hòa ba người 2 phiếu");
    game.die(others[3].1);
    let round = game.round();
    assert!(round.mayor.is_some_and(|mayor| mayor != slots[3]));
    assert_eq!(round.tied, tied, "người mới chọn tiếp");

    game.die(others[0].1);
    let round = game.round();
    tied.retain(|slot| *slot != slots[0]);
    assert_eq!((round.wanted, round.tied), (None, tied));
    // Trưởng làng cũng là người đang hòa: vừa phải bốc lại, vừa chỉ còn một người.
    game.set_round(|round| round.mayor = Some(slots[1]));
    game.die(others[1].1);
    let round = game.round();
    assert_eq!((round.wanted, round.tied), (Some(slots[2]), vec![]));
    assert!(round.mayor.is_some_and(|mayor| mayor != slots[1]));

    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let (mine, others) = seats(&mut game);
    game.tie(others[3].0, &[others[0].0, others[1].0]);
    game.set_clock(DUSK + CHOICE_END - 1.0);
    game.die(others[3].1);
    game.set_round(|round| round.mayor = Some(mine));
    game.order(Order::Vote(others[1].0));
    assert_eq!(game.round().wanted, Some(others[1].0));
}

#[test]
fn a_bot_mayor_waits_then_picks_without_peeking_at_roles() {
    let mut game = Game::solo(Role::Villager);
    game.set_clock(DUSK + 8.0);
    game.run(16.0);
    let slots = |game: &mut Game, role: fn(Role) -> bool| -> Vec<u8> {
        let bodies = game.alive(role);
        let slots = bodies.into_iter().map(|body| game.get::<Avatar>(body).0);
        slots.collect()
    };
    let (mine, _) = seats(&mut game);
    let wolves = slots(&mut game, wolf);
    let folk: Vec<u8> = slots(&mut game, innocent)
        .into_iter()
        .filter(|slot| *slot != mine)
        .collect();
    game.tie(folk[0], &[folk[1], wolves[0]]);
    game.run(3.0);
    assert_eq!(game.round().tied.len(), 2, "chưa được chọn vội");
    for bot in game.alive(|_| true) {
        let at = game.at(bot);
        let near = bot == game.me() || at.length() < 7.0;
        assert!(near, "bỏ họp khi chưa có quyết định: {at}");
    }
    game.run(1.0);
    let voted = [folk[1], wolves[0]][folk[0] as usize % 2];
    assert_eq!(game.round().wanted, Some(voted), "chọn người mình đã bầu");

    // Trưởng làng, lá phiếu của người đó, những người hòa và những ai có thể bị chọn.
    let cases = [
        (
            folk[0],
            None,
            [folk[1], wolves[0]],
            vec![folk[1], wolves[0]],
        ),
        (folk[0], None, [folk[0], wolves[0]], vec![wolves[0]]),
        (wolves[0], None, [wolves[1], folk[0]], vec![folk[0]]),
        (wolves[0], None, [wolves[0], folk[0]], vec![folk[0]]),
        (
            wolves[0],
            Some(wolves[1]),
            [wolves[1], folk[0]],
            vec![folk[0]],
        ),
        (wolves[0], None, [wolves[0], wolves[1]], wolves.clone()),
    ];
    for (mayor, vote, tied, expected) in cases {
        let mut chosen = HashSet::new();
        for _ in 0..40 {
            game.world().resource_mut::<Table>().votes[mayor as usize] = vote;
            game.world().resource_mut::<Clock>().0 = DUSK + VOTE_TIME + 5.0;
            game.set_round(|round| {
                round.wanted = None;
                round.mayor = Some(mayor);
                round.tied = tied.to_vec();
            });
            chosen.insert(game.round().wanted.unwrap());
        }
        assert_eq!(chosen, expected.into_iter().collect());
    }
}

#[test]
fn being_revived_never_refills_what_was_already_used() {
    for role in [Role::Seer, Role::Guard, Role::Knight] {
        let mut game = Game::solo(role);
        game.freeze_bots();
        let me = game.me();
        let mine = game.get::<Avatar>(me).0;
        let beast = game.alive(wolf)[0];
        let beast_slot = game.get::<Avatar>(beast).0;
        // Trước mặt không có ai thì Bảo vệ tự che mình.
        game.place(me, Vec2::new(8.0, 45.0));
        game.set_clock(NIGHT + 1.0);
        game.order(Order::Tool(0.0));
        game.order(match role {
            Role::Seer => Order::Vote(beast_slot),
            _ => Order::Skill(0.0),
        });
        if role != Role::Seer {
            // Cú vồ này chỉ làm vỡ khiên.
            game.world().trigger(Bite {
                victim: me,
                wolf: beast,
            });
        }
        game.die(me);
        game.revive(mine);
        let you = game.app.world().resource::<You>().clone();
        assert_eq!((you.slot, you.health), (Some(mine), MAX_HEALTH));
        let ready = (you.skill_ready, you.tool_ready, you.shield);
        assert_eq!(ready, (false, false, false), "{role:?} được cứu");

        // Nằm chết qua buổi sáng thì vẫn có lượt của ngày mới.
        let me = game.me();
        game.die(me);
        game.set_clock(crate::clock::CYCLE);
        game.revive(mine);
        let you = game.app.world().resource::<You>().clone();
        assert!(you.skill_ready && you.tool_ready, "{role:?} sang ngày mới");
        if role == Role::Guard {
            game.set_clock(crate::clock::CYCLE + DUSK + 1.0);
            game.order(Order::Skill(0.0));
            assert!(game.sees("Đêm trước đã bảo vệ chính mình"));
        }
    }
}

#[test]
fn dying_costs_the_shield_until_the_next_night() {
    let mut game = Game::solo(Role::Knight);
    game.freeze_bots();
    let shield = |game: &Game| game.app.world().resource::<You>().shield;
    let me = game.me();
    let mine = game.get::<Avatar>(me).0;
    game.set_clock(NIGHT + 1.0);
    assert!(shield(&game));
    game.die(me);
    game.revive(mine);
    assert!(!shield(&game), "được cứu mà còn khiên cũ");
    game.set_clock(crate::clock::CYCLE);
    game.set_clock(crate::clock::CYCLE + NIGHT + 1.0);
    assert!(shield(&game), "đêm sau phải có lại");
}

#[test]
fn a_pounce_still_in_the_air_at_dawn_does_not_count() {
    let mut game = Game::solo(Role::Wolf);
    game.freeze_bots();
    game.set_clock(NIGHT);
    let victim = game.alive(innocent)[0];
    let (from, to) = (Vec2::new(8.0, 45.0), Vec2::new(8.0, 48.5));
    game.place(victim, to);
    game.aim(from, to);
    game.world().resource_mut::<Clock>().0 = DAWN - 0.1;
    game.world()
        .write_message(Order::Strike(game_yaw(from, to)));
    game.run(3.0);
    assert_eq!(game.alive(innocent).len(), 6, "trời sáng rồi mà vẫn cắn");
    assert_eq!(game.blood().len(), 0);
    assert!(game.sees("Đêm qua sói không cắn được ai"));
}

#[test]
fn a_torch_never_slows_a_wolf_past_the_night() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let beast = game.alive(wolf)[0];
    let (from, to) = (Vec2::new(8.0, 45.0), Vec2::new(8.0, 49.0));
    game.set_clock(DAWN - 0.4);
    game.place(beast, to);
    game.aim(from, to);
    game.order(Order::Tool(game_yaw(from, to)));
    assert!(game.get::<Status>(beast).slow > 0.0);
    game.set_clock(DAWN + 3.1);
    game.place(beast, from);
    let mut intent = game.world().get_mut::<Intent>(beast).unwrap();
    (intent.direction, intent.speed) = (Vec2::Y, 1.0);
    game.run(0.5);
    let speed = game.get::<LinearVelocity>(beast).0.xz().length();
    assert!(speed > 4.5, "chạy chậm hơn người khác: {speed}");
}

#[test]
fn pouncing_on_a_dying_hunter_never_feeds_the_pack() {
    let mut game = Game::solo(Role::Hunter);
    game.freeze_bots();
    game.set_clock(NIGHT);
    let (me, beast) = (game.me(), game.alive(wolf)[0]);
    game.world().trigger(Hurt {
        victim: me,
        damage: u8::MAX,
    });
    game.run(0.1);
    let bite = |victim| Bite {
        victim,
        wolf: beast,
    };
    game.world().trigger(bite(me));
    assert_eq!(game.app.world().resource::<Table>().kills, 0);
    assert_eq!(game.get::<Status>(beast).bloody, 0.0);
    let other = game.alive(|role| role == Role::Villager)[0];
    game.world().trigger(bite(other));
    assert_eq!(game.app.world().resource::<Table>().kills, 1);
}

#[test]
fn keys_of_other_roles_do_nothing_and_say_why() {
    for (role, reason) in [
        (Role::Wolf, "Ma sói không có phím Q"),
        (Role::Villager, "Dân làng không có tuyệt chiêu"),
        (Role::Hunter, "Thợ săn không có phím Q"),
    ] {
        let mut game = Game::solo(role);
        game.freeze_bots();
        let near = Vec2::new(8.0, 6.0);
        let victim = game.alive(|dealt| dealt == Role::Villager);
        let me = game.me();
        let victim = *victim.iter().find(|&&body| body != me).unwrap();
        game.place(victim, near);
        game.aim(Vec2::new(8.0, 8.0), near);
        let yaw = game_yaw(Vec2::new(8.0, 8.0), near);
        game.order(Order::Skill(yaw));
        assert!(game.sees(reason), "{role:?}");
        game.order(Order::Poison(yaw));
        assert!(game.sees("Chỉ Phù thủy có bình độc"), "{role:?}");
        assert_eq!(game.alive(|_| true).len(), SLOTS as usize);
        let world = game.app.world_mut();
        let mut statuses = world.query::<&Status>();
        assert!(statuses.iter(world).all(|status| status.rally == 0.0));
    }
}

#[test]
fn torches_are_kept_at_dawn_and_a_dying_hunter_has_no_tools() {
    let mut game = Game::solo(Role::Hunter);
    game.freeze_bots();
    let me = game.me();
    game.set_clock(DAWN + 4.0);
    game.order(Order::Tool(0.0));
    assert!(game.sees("Sói đã về hình người"));
    assert!(game.app.world().get::<Status>(me).unwrap().tool_ready);

    game.set_clock(NIGHT + 1.0);
    game.world().trigger(Hurt {
        victim: me,
        damage: u8::MAX,
    });
    game.run(0.1);
    game.order(Order::Tool(0.0));
    assert!(game.app.world().get::<Status>(me).unwrap().tool_ready);
    assert!(game.sees("bắn phát cuối"));
}

#[test]
fn seer_checks_anyone_by_number_once_a_night_and_remembers() {
    let mut game = Game::solo(Role::Seer);
    game.freeze_bots();
    let me = game.me();
    let mine = game.get::<Avatar>(me).0;
    let name = crate::avatar::name;
    let seen = |game: &Game| game.app.world().resource::<You>().seen;
    let ready = |game: &Game| game.app.world().resource::<You>().skill_ready;
    let beasts = game.alive(wolf);
    let (beast, other) = (beasts[0], beasts[1]);
    let friends: Vec<_> = game.alive(|role| role == Role::Villager);
    let slots = [beast, other, friends[0], friends[1]].map(|body| game.get::<Avatar>(body).0);
    let [beast_slot, other_slot, friend_slot, dead_slot] = slots;
    // Con sói ngồi trong nhà số 4, ở phía bên kia làng, sau nhiều bức tường.
    game.place(beast, from_house(4, Vec2::ZERO));
    game.place(me, from_house(0, Vec2::ZERO));
    game.world().trigger(Die { victim: friends[1] });
    // Chữ "Trưởng làng" chen giữa tên và kết quả soi.
    game.set_round(|round| round.mayor = Some(mine));

    // Chưa tới đêm thì phím số vẫn là tố cáo, Q thì báo lý do.
    game.set_clock(10.0);
    game.order(Order::Vote(beast_slot));
    assert!(game.sees(&format!("Tôi nghi {} là sói", name(beast_slot))));
    game.order(Order::Skill(0.0));
    assert!(game.sees("Chỉ soi được vào ban đêm"));

    game.set_clock(NIGHT + 1.0);
    game.order(Order::Vote(mine));
    assert!(game.sees("Không cần tự soi mình"));
    game.order(Order::Vote(dead_slot));
    assert!(game.sees(&format!("{} đã chết, hãy chọn người khác", name(dead_slot))));
    game.world().entity_mut(me).insert(Attack::Recovering(0.05));
    game.world().write_message(Order::Vote(beast_slot));
    game.run(0.2);
    assert!(game.sees("Chưa lấy lại thăng bằng"));
    assert!(ready(&game), "bị từ chối thì không mất lượt");
    assert_eq!(seen(&game), [None; SLOTS as usize]);

    game.order(Order::Vote(beast_slot));
    assert!(game.sees(&format!("Bạn thấy: {} LÀ SÓI", name(beast_slot))));
    assert!(game.sees(&format!("{} · sói", name(beast_slot))));
    assert!(!ready(&game));
    assert!(matches!(game.get::<Attack>(me), Attack::Recovering(left) if left > 2.0));
    // Cả hai cách chung một lượt mỗi đêm.
    game.run(3.5);
    game.order(Order::Vote(friend_slot));
    game.order(Order::Skill(0.0));
    assert!(game.sees("Tuyệt chiêu đã dùng"));
    assert_eq!(seen(&game)[friend_slot as usize], None);

    let day = crate::clock::CYCLE;
    game.set_clock(day);
    game.set_clock(day + NIGHT + 1.0);
    game.order(Order::Vote(friend_slot));
    assert!(game.sees(&format!("{} · không phải sói", name(friend_slot))));

    // Đêm sau nữa soi bằng Q, vẫn vào cùng cuốn sổ.
    game.run(3.5);
    game.set_clock(2.0 * day);
    game.set_clock(2.0 * day + NIGHT + 1.0);
    let near = Vec2::new(8.0, 6.0);
    game.place(other, near);
    game.aim(Vec2::new(8.0, 8.0), near);
    game.order(Order::Skill(game_yaw(Vec2::new(8.0, 8.0), near)));
    let notes = seen(&game);
    assert_eq!(notes[other_slot as usize], Some(true));
    assert_eq!(notes.iter().flatten().count(), 3);

    // Chết rồi được cứu thì vẫn nhớ, sang ván mới với vai khác thì quên.
    game.die(me);
    assert_eq!(game.app.world().resource::<You>().slot, None);
    assert_eq!(seen(&game), notes);
    game.revive(mine);
    assert_eq!(game.app.world().resource::<You>().slot, Some(mine));
    assert_eq!(seen(&game), notes);
    game.app.insert_resource(Wish(Some(Role::Villager)));
    for victim in [beast, other] {
        game.world().trigger(Die { victim });
    }
    game.run(0.1);
    game.order(Order::Ready);
    assert_eq!(game.round().stage, Stage::Playing);
    assert_eq!(seen(&game), [None; SLOTS as usize]);
}

#[test]
fn only_the_seer_learns_what_the_seer_saw() {
    let mut network = two_villagers();
    let guest = network.guest();
    let host = network.host.me();
    network.host.world().entity_mut(guest).insert(Role::Seer);
    let slot = network.host.get::<Avatar>(host).0;
    network.host.set_clock(NIGHT + 1.0);
    network.run(0.3);

    // Dân làng bấm số ban đêm thì không soi được ai.
    let target = network.you().slot.unwrap();
    network.host.world().write_message(Order::Vote(target));
    network.run(0.3);
    assert!(network.host.sees("Ban đêm không tố cáo được"));
    let seen = |game: &Game| game.app.world().resource::<You>().seen;
    assert_eq!(seen(&network.client), [None; SLOTS as usize]);

    network.client.world().write_message(Order::Vote(slot));
    network.run(0.3);
    assert_eq!(network.you().seen[slot as usize], Some(false));
    assert!(network.client.sees("không phải sói"));
    assert_eq!(seen(&network.host), [None; SLOTS as usize]);
    assert!(!network.host.sees("không phải sói"));
    assert!(!network.host.sees("Bạn thấy"));
}

/// Sói vừa cắn chết một người ở `from`, còn đang nhỏ máu.
fn bloody_wolf(from: Vec2) -> (Game, Entity) {
    let mut game = Game::solo(Role::Wolf);
    game.freeze_bots();
    game.set_clock(NIGHT);
    let victim = game.alive(innocent)[0];
    let me = game.me();
    game.place(victim, from + Vec2::X);
    game.aim(from, Vec2::ZERO);
    game.world().trigger(Bite { victim, wolf: me });
    (game, me)
}

#[test]
fn blood_shows_the_first_steps_then_thins_out_long_before_dawn() {
    let (mut game, me) = bloody_wolf(Vec2::new(0.0, 30.0));
    game.run(3.0);
    assert_eq!(game.blood().len(), 5, "vệt dày trong 3 giây đầu");
    game.run(7.5);
    assert_eq!(game.blood().len(), 8, "rồi thưa dần và hết sau 10 giây");
    let clock = game.app.world().resource::<Clock>();
    assert_eq!(clock.phase(), Phase::Night);
    assert!((9.0..10.0).contains(&clock.remaining()), "còn dư để chuồn");

    // Cắn sát giờ sáng: về hình người thì thôi nhỏ máu.
    game.world().get_mut::<Status>(me).unwrap().bloody = 10.0;
    game.set_clock(DAWN + 0.1);
    let drops = game.blood().len();
    game.run(3.0);
    assert_eq!(game.blood().len(), drops);
}

#[test]
fn a_wolf_can_run_to_the_well_and_wash_off_the_blood() {
    // Trước cửa một ngôi nhà, là chỗ hay cắn nhất.
    let (mut game, me) = bloody_wolf(from_house(2, Vec2::ZERO));
    let tool_ready = |game: &Game| game.app.world().get::<Status>(me).unwrap().tool_ready;
    game.order(Order::Tool(0.0));
    assert!(game.sees("Hãy tới sát giếng"));
    assert!(game.sees("có thể rửa ở giếng"));
    assert!(!game.sees("rửa sạch máu"));

    game.press(KeyCode::KeyW);
    game.press(KeyCode::ShiftLeft);
    let mut spent = 0.1;
    while !game.sees("rửa sạch máu") {
        game.run(0.1);
        spent += 0.1;
        assert!(spent < 3.0, "không kịp tới giếng, đang ở {}", game.at(me));
    }
    game.world().write_message(Order::Tool(0.0));
    let splash = (0..6).any(|_| {
        game.run(1.0 / 60.0);
        let mut sounds = game.world().resource_mut::<Messages<Sound>>();
        sounds
            .drain()
            .any(|sound| sound.noise == Noise::Splash && sound.at == Some(Vec3::Y))
    });
    assert!(
        splash,
        "tiếng nước phải phát từ giếng, không phải từ con sói"
    );
    game.run(0.1);
    assert!(tool_ready(&game), "không tốn đồ dùng");
    assert!(!game.app.world().resource::<You>().bloody);
    let drops = game.blood();
    assert!(
        drops.iter().any(|at| at.length() < 2.1),
        "để lại vết bên giếng"
    );
    // Nhà số 2 nằm ở phía +X, nên sói chạy về -X và các vệt phải chỉ hướng đó.
    let world = game.app.world_mut();
    let mut trail = world.query_filtered::<&Pose, With<Blood>>();
    let running = trail
        .iter(world)
        .filter(|drop| (3.0..18.0).contains(&drop.at.x));
    let ways: Vec<Vec3> = running
        .map(|drop| Quat::from_rotation_y(drop.yaw) * Vec3::NEG_Z)
        .collect();
    assert!(!ways.is_empty());
    assert!(ways.iter().all(|way| way.x < -0.95), "{ways:?}");
    game.run(6.0);
    assert_eq!(game.blood().len(), drops.len(), "rửa rồi thì hết nhỏ máu");
}

#[test]
fn only_an_unwashed_wolf_drips_by_day_and_dusk_ends_it() {
    for washed in [false, true] {
        let (mut game, me) = bloody_wolf(Vec2::new(0.0, 30.0));
        if washed {
            game.place(me, Vec2::new(2.0, 0.0));
            game.run(0.1);
            game.order(Order::Tool(0.0));
        }
        game.run(0.1);
        assert_eq!(game.app.world().resource::<You>().bloody, !washed);
        game.set_clock(DAWN + 5.0);
        let night = game.blood().len();
        game.set_clock(CYCLE + 5.0);
        assert_eq!(game.blood().len(), night, "chưa tới giờ rơi giọt nào");
        for drops in 1..=3 {
            game.set_clock(CYCLE + 30.0 * drops as f32 - 20.5);
            game.run(1.0);
            let new = game.blood().len() - night;
            assert_eq!(new, if washed { 0 } else { drops });
        }
        if !washed {
            let at = game.at(me);
            assert!(game.blood().iter().any(|drop| drop.distance(at) < 0.5));
        }
        game.set_clock(CYCLE + DUSK + 1.0);
        assert!(game.blood().is_empty());
        assert!(!game.app.world().resource::<You>().bloody);
    }
}

#[test]
fn ghosts_knock_only_at_night_and_nobody_can_flood_the_village() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let me = game.me();
    let target = game.alive(wolf)[0];
    let target = game.get::<Avatar>(target).0;
    let accusations = |game: &mut Game| game.lines("Tôi nghi");
    for _ in 0..5 {
        game.order(Order::Vote(target));
    }
    assert_eq!(accusations(&mut game), 1);
    assert!(game.sees("Bạn vừa lên tiếng"));
    game.run(5.0);
    game.order(Order::Vote(target));
    assert_eq!(accusations(&mut game), 2);

    game.die(me);
    game.run(5.0);
    let knocks = |game: &mut Game| {
        let mut count = 0;
        for _ in 0..10 {
            game.world().write_message(Order::Haunt(target));
            game.run(1.0 / 60.0);
            let mut sounds = game.world().resource_mut::<Messages<Sound>>();
            count += sounds
                .drain()
                .filter(|sound| sound.noise == Noise::Ghost)
                .count();
        }
        count
    };
    assert_eq!(knocks(&mut game), 0, "ban ngày gõ là chỉ điểm sói");
    assert!(game.sees("Hồn ma chỉ gõ cửa được vào ban đêm"));
    assert!(!game.sees("Q: gõ cửa hồn ma"));
    // Chờ cú gõ cuối được xử lý xong, kẻo nó tới nơi khi trời đã tối.
    game.run(0.1);
    game.set_clock(NIGHT + 1.0);
    assert!(game.sees("Q: gõ cửa hồn ma"));
    assert_eq!(knocks(&mut game), 1);
    game.run(5.1);
    assert_eq!(knocks(&mut game), 1);
}

#[test]
fn bots_use_torches_doors_and_their_own_skills() {
    // Về nhà thì gia cố cửa, kể cả sói.
    let mut game = Game::solo(Role::Villager);
    game.set_clock(DUSK + VOTE_TIME);
    game.set_votes(default());
    game.run(20.0);
    let barred = (0..8).filter(|&house| game.door_health(house) == 5).count();
    assert!(barred >= 2, "chỉ có {barred} cửa được gia cố");

    // Sói tới gần thì ném đuốc.
    let mut game = Game::solo(Role::Wolf);
    let me = game.me();
    let bot = game.cast(Role::Villager);
    game.set_clock(NIGHT + 1.0);
    let thrown = (0..100).any(|_| {
        let at = game.at(bot);
        if house_of(at).is_none() {
            game.place(me, at + Vec2::new(3.0, 0.0));
        }
        game.run(0.1);
        !game.get::<Status>(bot).tool_ready
    });
    assert!(thrown, "bot không ném đuốc");

    // Kỵ sĩ hiệu triệu khi có sói ở gần và có người nghe thấy.
    let mut game = Game::solo(Role::Wolf);
    let me = game.me();
    let knight = game.cast(Role::Knight);
    game.set_clock(NIGHT + 1.0);
    let spot = Vec2::new(8.0, 8.0);
    for friend in game.alive(innocent) {
        game.place(friend, spot);
    }
    game.place(me, spot + Vec2::new(4.0, 0.0));
    game.run(0.2);
    assert!(!game.get::<Status>(knight).skill_ready);

    // Bảo vệ đặt được khiên, Tiên tri vào nhà rồi mới soi và bầu theo điều đã thấy.
    let mut game = Game::solo(Role::Villager);
    let guard = game.cast(Role::Guard);
    game.set_clock(NIGHT + 1.0);
    assert!(!game.get::<Status>(guard).skill_ready);
    let mut game = Game::solo(Role::Villager);
    let seer = game.cast(Role::Seer);
    game.set_clock(NIGHT + 1.0);
    game.place(seer, from_house(0, Vec2::ZERO));
    game.run(0.2);
    assert!(!game.get::<Status>(seer).skill_ready);
    assert!(!game.sees("Bạn thấy"), "kết quả soi của bot là bí mật");
    assert_eq!(
        game.app.world().resource::<You>().seen,
        [None; SLOTS as usize]
    );
    let beast = game.alive(wolf)[0];
    let beast = game.get::<Avatar>(beast).0;
    let mine = game.get::<Avatar>(seer).0;
    let mut seen = [Some(false); SLOTS as usize];
    seen[beast as usize] = Some(true);
    game.world().resource_mut::<Table>().seen = seen;
    game.set_clock(CYCLE + DUSK + 1.0);
    game.set_votes(default());
    game.set_clock(CYCLE + DUSK + VOTE_TIME - 1.0);
    assert_eq!(game.votes()[mine as usize], Some(beast));
}

/// Chỗ đứng và hướng mặt của mọi người còn sống.
fn stances(game: &mut Game) -> Vec<(Entity, Vec3, Quat)> {
    let world = game.app.world_mut();
    let mut bodies = world.query_filtered::<(Entity, &Transform), With<Avatar>>();
    let bodies = bodies.iter(world);
    bodies
        .map(|(body, at)| (body, at.translation, at.rotation))
        .collect()
}

#[test]
fn nothing_can_be_done_or_wasted_in_the_blackout() {
    for (role, start) in [
        Role::Seer,
        Role::Knight,
        Role::Guard,
        Role::Witch,
        Role::Wolf,
    ]
    .into_iter()
    .flat_map(|role| [(role, BLACKOUT), (role, DAWN)])
    {
        let mut game = Game::solo(role);
        let me = game.me();
        // Nhảy từ trước đó một chút, để tới bình minh thì sói đang mang hình sói.
        game.set_clock(start - 0.2);
        game.run(0.2);
        // Người đang chạy cần một chút để đứng lại.
        game.run(0.3);
        game.key(KeyCode::KeyW, ButtonState::Pressed);
        game.key(KeyCode::Space, ButtonState::Pressed);
        // Một lượt trước khi đổi chỗ, một lượt sau.
        for wait in [0.0, 0.9] {
            game.run(wait);
            let before = stances(&mut game);
            for key in [
                KeyCode::KeyQ,
                KeyCode::KeyE,
                KeyCode::KeyR,
                KeyCode::Digit1,
                KeyCode::Digit2,
            ] {
                game.tap(key);
            }
            game.click();
            for ((_, now, _), (_, then, _)) in stances(&mut game).iter().zip(&before) {
                assert!(now.distance(*then) < 0.1, "{role:?} từ {then} tới {now}");
            }
        }
        game.key(KeyCode::KeyW, ButtonState::Released);
        game.key(KeyCode::Space, ButtonState::Released);
        assert!(game.app.world().resource::<Clock>().blackout());
        assert_eq!(game.sees("Màn đêm buông xuống"), start == BLACKOUT);
        assert_eq!(game.sees("Trời sắp sáng"), start == DAWN);
        assert!(!game.sees("Tôi nghi"));

        // Hết màn đen, kể cả khi sói đã được thả, cũng không có gì nổ ra bù.
        game.freeze_bots();
        for _ in 0..70 {
            game.run(0.1);
            assert_eq!(game.get::<Attack>(me), Attack::Ready, "{role:?}");
        }
        let you = game.app.world().resource::<You>();
        assert!(
            you.skill_ready && you.tool_ready && you.poison_ready,
            "{role:?} mất lượt"
        );
        assert_eq!(you.seen, [None; SLOTS as usize]);
        assert!(game.blood().is_empty());
    }
}

#[test]
fn only_a_howl_from_nowhere_is_heard_in_the_blackout() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let me = game.me();
    game.die(me);
    game.set_clock(BLACKOUT - 0.2);
    let mut heard = vec![];
    while game.app.world().resource::<Clock>().0 < HEAD_START - 0.1 {
        // Hồn ma gõ liên tục cũng không được làm lộ ai vừa bị đưa tới đâu.
        if game.app.world().resource::<Clock>().blackout() {
            game.world().write_message(Order::Haunt(0));
        }
        game.run(1.0 / 60.0);
        let mut sounds = game.world().resource_mut::<Messages<Sound>>();
        heard.extend(sounds.drain().map(|sound| (sound.noise, sound.at)));
    }
    assert_eq!(heard, [(Noise::Howl, None)]);
}

#[test]
fn a_dying_hunter_keeps_the_last_shot_through_the_blackout() {
    let mut game = Game::solo(Role::Hunter);
    game.freeze_bots();
    let me = game.me();
    game.set_clock(BLACKOUT - 4.0);
    game.world().trigger(Hurt {
        victim: me,
        damage: u8::MAX,
    });
    // Còn 2 giây để bắn khi màn đen dài 3 giây buông xuống.
    game.run(4.5);
    game.click();
    game.run(2.7);
    assert!(!game.app.world().resource::<Clock>().blackout());
    assert!(
        game.app.world().get::<Avatar>(me).is_some(),
        "mất phát cuối"
    );
    // Bắn ra chỗ trống: trúng con sói đang bị giữ chân thì phát đó không tính.
    game.aim(Vec2::new(8.0, 45.0), Vec2::new(8.0, 60.0));
    game.click();
    game.run(0.3);
    assert!(game.app.world().get::<Avatar>(me).is_none());

    // Bắn ngay trước màn đen thì vẫn ngã tại chỗ, không bị mang đi nơi khác rồi mới ngã.
    let mut game = Game::solo(Role::Hunter);
    game.freeze_bots();
    let me = game.me();
    game.aim(Vec2::new(8.0, 45.0), Vec2::new(8.0, 60.0));
    game.world().trigger(Hurt {
        victim: me,
        damage: u8::MAX,
    });
    game.set_clock(BLACKOUT - 0.3);
    game.order(Order::Strike(0.0));
    game.run(0.5);
    assert!(game.app.world().resource::<Clock>().blackout());
    assert!(game.app.world().get::<Avatar>(me).is_none());
}

#[test]
fn everyone_is_moved_somewhere_random_and_clear_while_it_is_dark() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let everyone = game.alive(|_| true);
    let mut last: Vec<Vec2> = vec![];
    let (mut same_spot, mut same_facing) = (0, 0);
    for (night, dusk) in [0, 1, 2]
        .into_iter()
        .flat_map(|night| [(night, true), (night, false)])
    {
        let start = night as f32 * crate::clock::CYCLE + if dusk { BLACKOUT } else { DAWN };
        let (old, new) = if dusk {
            (Form::Human, Form::Wolf)
        } else {
            (Form::Wolf, Form::Human)
        };
        game.set_clock(start - 1.0);
        // Nửa làng trốn trong nhà, nửa kia đứng ngoài, tất cả cùng nhìn một hướng.
        for (i, &body) in everyone.iter().enumerate() {
            let spot = Vec2::new(0.0, if i % 2 == 0 { 0.5 } else { -7.0 });
            game.place(body, from_house(i, spot));
            game.world().get_mut::<Rotation>(body).unwrap().0 = Quat::IDENTITY;
        }
        game.run(0.5);
        let before = stances(&mut game);
        assert_eq!(game.alive(|_| true).len(), 8);
        game.set_clock(start + 0.8);
        for ((_, now, _), (_, then, _)) in stances(&mut game).iter().zip(&before) {
            assert!(
                now.distance(*then) < 0.1,
                "đổi chỗ khi màn còn chưa đen hẳn"
            );
        }
        for body in game.alive(wolf) {
            assert_eq!(game.get::<Form>(body), old);
        }
        game.run(0.3);
        let after = stances(&mut game);
        let spots: Vec<Vec2> = after.iter().map(|(_, at, _)| at.xz()).collect();
        for (i, (body, at, facing)) in after.iter().enumerate() {
            assert!(open_ground(at.xz()), "đêm {night}: {at}");
            assert!((0.8..1.2).contains(&at.y), "rơi hoặc kẹt: {at}");
            same_spot += usize::from(at.distance(before[i].1) < 0.1);
            same_facing += usize::from(facing.angle_between(before[i].2) < 0.001);
            for other in &spots[..i] {
                assert!(other.distance(at.xz()) > ELBOW_ROOM - 0.1);
            }
            let is_wolf = game.get::<Role>(*body) == Role::Wolf;
            assert_eq!(
                game.get::<Form>(*body),
                if is_wolf { new } else { Form::Human }
            );
        }
        assert_ne!(spots, last, "đêm nào cũng như nhau");
        // Đứng yên tới hết màn đen, không trôi và không bị đổi chỗ lần nữa.
        game.run(1.7);
        for ((body, now, _), then) in stances(&mut game).iter().zip(&spots) {
            assert!(now.xz().distance(*then) < 0.1, "trôi từ {then} tới {now}");
            assert!(game.get::<LinearVelocity>(*body).0.length() < 0.2);
        }
        last = spots;
    }
    // Tính chung mọi lần: tình cờ trùng một lần thì được, còn ai bị bỏ quên sẽ trùng ít nhất ba.
    assert!(same_spot <= 1, "{same_spot} lượt không đổi chỗ");
    assert!(same_facing <= 1, "{same_facing} lượt còn giữ hướng mặt");
}

#[test]
fn wolves_wait_out_the_head_start_while_villagers_run() {
    let mut game = Game::solo(Role::Wolf);
    game.freeze_bots();
    let me = game.me();
    game.set_clock(HEAD_START);
    assert!(game.sees("Sói bắt đầu săn sau 5 giây") && game.sees("Bạn đang bị giữ chân"));
    let (from, to) = (Vec2::new(8.0, 45.0), Vec2::new(8.0, 47.0));
    let victim = game.alive(innocent)[0];
    game.place(victim, to);
    game.aim(from, to);
    game.press(KeyCode::KeyA);
    game.press(KeyCode::Space);
    while game.app.world().resource::<Clock>().0 < NIGHT - 0.2 {
        game.click();
        assert!(game.at(me).distance(from) < 0.1, "sói đi được");
        assert_eq!(game.get::<Attack>(me), Attack::Ready, "sói vồ được");
    }
    assert_eq!(game.alive(innocent).len(), 6);
    game.run(0.3);
    assert!(!game.sees("Sói bắt đầu săn"));
    assert!(game.at(me).distance(from) > 0.05, "hết giờ thì đi được");
    game.world()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    game.run(0.5);
    game.aim(from, to);
    game.click();
    game.run(0.6);
    assert_eq!(game.alive(innocent).len(), 5, "hết giờ thì vồ được");

    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let me = game.me();
    game.set_clock(HEAD_START);
    assert!(game.sees("Chạy vào nhà ngay"));
    game.aim(Vec2::new(0.0, 6.0), Vec2::new(0.0, 20.0));
    game.press(KeyCode::KeyW);
    game.run(3.0);
    let at = game.at(me);
    assert_eq!(house_of(at), Some(0), "dân phải vào kịp nhà: {at}");
}

#[test]
fn a_held_wolf_cannot_be_hurt_and_nothing_is_wasted_on_it() {
    let (mine, near) = (Vec2::new(8.0, 45.0), Vec2::new(8.0, 46.2));
    let yaw = game_yaw(mine, near);
    for role in [Role::Villager, Role::Witch, Role::Hunter] {
        let mut game = Game::solo(role);
        game.freeze_bots();
        let me = game.me();
        let beast = game.alive(wolf)[0];
        game.set_clock(HEAD_START);
        game.place(beast, near);
        game.aim(mine, near);
        match role {
            Role::Witch => game.order(Order::Poison(yaw)),
            Role::Hunter => {
                game.world().trigger(Hurt {
                    victim: me,
                    damage: u8::MAX,
                });
                game.run(0.1);
                game.order(Order::Strike(yaw));
            }
            _ => {
                game.order(Order::Strike(yaw));
                game.order(Order::Tool(yaw));
            }
        }
        assert!(game.sees("Sói chưa được săn"), "{role:?}");
        assert_eq!(game.alive(wolf).len(), 2);
        let status = game.app.world().get::<Status>(beast).unwrap();
        assert_eq!((status.health, status.slow), (MAX_HEALTH, 0.0));
        assert!(game.alive(|_| true).contains(&me), "{role:?}");
        let you = game.app.world().resource::<You>();
        assert!(you.poison_ready && you.tool_ready);
        assert_eq!(you.last_shot, role == Role::Hunter);
    }
}

#[test]
fn bots_reach_a_house_during_the_head_start() {
    let mut game = Game::solo(Role::Villager);
    let me = game.me();
    game.world().entity_mut(me).despawn();
    game.set_clock(BLACKOUT);
    game.run(2.8);
    let wolves = game.alive(wolf);
    let held: Vec<_> = wolves.iter().map(|&body| game.at(body)).collect();
    game.run(5.0);
    for (body, at) in wolves.into_iter().zip(held) {
        assert!(game.at(body).distance(at) < 0.1, "sói bot không chờ");
    }
    for body in game.alive(innocent) {
        let at = game.at(body);
        assert!(house_of(at).is_some(), "còn ở ngoài: {at}");
    }
}

/// Cánh cửa đang mở bao nhiêu (rad).
fn door_angle(game: &mut Game, house: usize) -> f32 {
    let world = game.app.world_mut();
    let mut hinges = world.query::<(&Hinge, &Transform)>();
    let (_, turn) = hinges.iter(world).nth(house).unwrap();
    turn.rotation.angle_between(Quat::IDENTITY)
}

/// Tên các phần của cánh cửa đang hiện và cửa đang mở hay đóng.
fn door_looks(game: &mut Game, house: usize) -> (Vec<&'static str>, bool) {
    let world = game.app.world_mut();
    let mut hinges = world.query::<(&Hinge, &Transform, &Children)>();
    let mut parts = world.query_filtered::<(&Model, &Visibility), With<Shown>>();
    let (_, turn, children) = hinges.iter(world).nth(house).unwrap();
    let shown = children
        .iter()
        .filter_map(|part| parts.get(world, part).ok())
        .filter(|(_, visibility)| **visibility != Visibility::Hidden)
        .map(|(model, _)| model.0)
        .collect();
    (shown, turn.rotation.angle_between(Quat::IDENTITY) > 1.5)
}

#[test]
fn doors_show_whether_they_are_open_reinforced_scratched_or_broken() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    game.run(0.5);
    assert_eq!(door_looks(&mut game, 0), (vec!["Door"], true));
    game.set_clock(NIGHT);
    for (health, parts) in [
        (5, vec!["Door", "Bar1", "Bar2"]),
        (4, vec!["Door", "Bar1"]),
        (3, vec!["Door"]),
        (2, vec!["Door", "Claw1"]),
        (1, vec!["Door", "Claw1", "Claw2"]),
        (0, vec!["DoorBroken"]),
    ] {
        let world = game.app.world_mut();
        for mut door in world.query::<&mut Door>().iter_mut(world) {
            door.health = health;
        }
        game.run(0.5);
        assert_eq!(door_looks(&mut game, 0), (parts, health == 0));
    }
}

#[test]
fn every_building_gets_its_model_and_loses_its_plain_blocks() {
    let mut game = Game::build(Mode::Menu, true);
    game.wait_for_models();
    game.run(0.1);
    let world = game.app.world_mut();
    let mut plain = world.query_filtered::<(), (With<Plain>, With<Mesh3d>)>();
    assert_eq!(plain.iter(world).count(), 0);
    let mut models = world.query::<(&Model, Option<&Children>)>();
    let mut looks = world.query::<&MeshMaterial3d<StandardMaterial>>();
    for (model, parts) in models.iter(world) {
        let parts: Vec<_> = parts.map_or(vec![], |parts| {
            looks.iter_many(world, parts).flatten().collect()
        });
        assert!(!parts.is_empty(), "thiếu {}", model.0);
        assert!(parts.iter().all(|look| look.0 != Handle::default()));
    }
}

/// Đồ vật không có va chạm nên không được nằm ở nơi có người đứng, và không được thành chỗ nấp.
#[test]
fn props_stay_clear_of_bots_doors_and_never_hide_a_person() {
    let mut game = Game::build(Mode::Menu, true);
    game.wait_for_models();
    game.run(0.1);
    let steps = crate::bots::tests::footsteps();
    let world = game.app.world_mut();
    let mut models = world.query::<(&Model, &Children, &ChildOf)>();
    let mut checked = 0;
    for (model, parts, house) in models.iter(world) {
        let yard = model.0.starts_with("Yard");
        if !yard && !model.0.starts_with("Room") {
            continue;
        }
        checked += 1;
        let at = world.get::<Transform>(house.0).unwrap().translation.xz();
        let house = house_of(at).unwrap();
        let cell = |at: Vec2| (at * 20.0).round().as_ivec2();
        let steps: HashSet<IVec2> = steps
            .iter()
            .map(|step| to_house(house, *step))
            .filter(|step| step.length() < 7.0)
            .map(cell)
            .collect();
        let mut taken = HashSet::new();
        for part in parts {
            let mesh = &world.get::<Mesh3d>(*part).unwrap().0;
            let mesh = world.resource::<Assets<Mesh>>().get(mesh).unwrap();
            for triangle in mesh.triangles().unwrap() {
                let [a, b, c] = triangle.vertices;
                let pieces = (a.distance(b).max(a.distance(c)) / 0.05).ceil().max(1.0) as u32;
                for (i, j) in (0..=pieces).flat_map(|i| (0..=pieces - i).map(move |j| (i, j))) {
                    let point = a + ((b - a) * i as f32 + (c - a) * j as f32) / pieces as f32;
                    // Đèn tường và mái sạp ở trên đầu mọi người.
                    if point.y < 1.9 {
                        taken.insert(cell(point.xz()));
                    }
                    let hinge = Vec3::new(0.8, point.y, -2.5);
                    let swept = point.z < -2.5 && point.distance(hinge) < 1.65;
                    assert!(!swept, "{} vướng cánh cửa ở {point}", model.0);
                    let beside_wall = point.x.abs() < 3.65 && point.z.abs() < 3.2;
                    assert!(beside_wall, "{} xa tường ở {point}", model.0);
                    let low = !yard || model.0 == "YardStall" || point.y < 1.0;
                    assert!(low, "{} che được người ở {point}", model.0);
                }
            }
        }
        for spot in &taken {
            // Nửa bề ngang nhân vật là 35 cm, trừ sai số làm tròn ô 5 cm.
            let clear = steps
                .iter()
                .all(|step| (step - spot).as_vec2().length() > 6.0);
            let at = spot.as_vec2() / 20.0;
            assert!(clear, "{} chắn đường ở {at}", model.0);
        }
    }
    assert_eq!(checked, 16);
}

/// Đồ trang trí không có va chạm, nên không được nằm trên đường bot, và quạ phải ở trên đầu mọi người.
#[test]
fn decorations_never_block_bots_and_the_fence_stands_at_the_wall() {
    let mut game = Game::build(Mode::Menu, true);
    game.wait_for_models();
    game.run(0.1);
    let steps = crate::bots::tests::footsteps();
    let world = game.app.world_mut();
    let mut models = world.query::<(&Model, &Children, &GlobalTransform)>();
    let mut seen = vec![];
    for (model, parts, place) in models.iter(world) {
        if !["Palisade", "Graves", "Scarecrow", "Crow"].contains(&model.0) {
            continue;
        }
        seen.push(model.0);
        for part in parts {
            assert!(world.get::<Collider>(*part).is_none());
            let mesh = &world.get::<Mesh3d>(*part).unwrap().0;
            let mesh = world.resource::<Assets<Mesh>>().get(mesh).unwrap();
            for corner in mesh.triangles().unwrap().flat_map(|side| side.vertices) {
                let at = place.transform_point(corner);
                let far = at.xz().abs().max_element();
                match model.0 {
                    "Palisade" => assert!((59.45..60.1).contains(&far), "{at}"),
                    "Crow" => assert!(at.y > 2.5, "{at}"),
                    _ => {
                        assert!(at.y < 0.9 || model.0 == "Scarecrow", "che được người");
                        let near = steps.iter().map(|step| step.distance(at.xz()));
                        assert!(near.fold(f32::MAX, f32::min) > 0.5, "chắn đường ở {at}");
                        let trees = (0..TREES).map(|i| tree_spot(i).distance(at.xz()));
                        assert!(trees.fold(f32::MAX, f32::min) > 0.5, "dính cây ở {at}");
                    }
                }
            }
        }
    }
    let count = |name| seen.iter().filter(|other| **other == name).count();
    let counts = ["Palisade", "Graves", "Scarecrow", "Crow"].map(count);
    assert_eq!(counts, [80, 1, 1, 6]);
}

#[test]
fn two_wolves_biting_in_the_same_frame_kill_only_one() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    game.set_clock(NIGHT);
    let wolves = game.alive(wolf);
    let victims = game.alive(innocent);
    for (&victim, &wolf) in victims.iter().zip(&wolves) {
        game.world().trigger(Bite { victim, wolf });
    }
    game.run(0.1);
    assert_eq!(game.alive(innocent).len(), 5);
}

#[test]
fn striking_an_innocent_looking_person_only_hurts_yourself() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let me = game.me();
    for target in [
        game.alive(wolf)[0],
        game.alive(|role| role == Role::Villager)[0],
    ] {
        if target == me {
            continue;
        }
        let before = game.health(me);
        game.place(target, Vec2::new(8.0, 6.8));
        game.aim(Vec2::new(8.0, 8.0), Vec2::new(8.0, 6.8));
        game.click();
        game.run(0.8);
        assert_eq!(game.health(target), MAX_HEALTH);
        assert_eq!(game.health(me), before - 1);
        assert!(game.sees("Đánh người không bị truy nã"));
        game.place(target, Vec2::new(30.0, 40.0));
    }
}

#[test]
fn striking_turns_the_body_towards_the_target() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let me = game.me();
    game.place(me, Vec2::new(8.0, 8.0));
    for direction in [Vec2::X, Vec2::NEG_X] {
        game.order(Order::Strike(game_yaw(Vec2::ZERO, direction)));
        game.run(0.6);
        let facing = game.get::<Transform>(me).forward().xz();
        assert!(facing.dot(direction) > 0.95, "mặt quay về {facing}");
    }
}

#[test]
fn hitting_a_friend_in_a_rally_hurts_nobody() {
    let mut game = Game::solo(Role::Knight);
    game.freeze_bots();
    let me = game.me();
    let friend = game.alive(|role| role == Role::Villager)[0];
    game.place(friend, Vec2::new(8.0, 6.8));
    game.aim(Vec2::new(8.0, 8.0), Vec2::new(8.0, 6.8));
    game.order(Order::Skill(0.0));
    game.click();
    assert!(matches!(game.get::<Attack>(me), Attack::Recovering(_)));
    assert_eq!(game.health(me), MAX_HEALTH);
    assert_eq!(game.health(friend), MAX_HEALTH);
}

#[test]
fn wanted_person_can_be_beaten_and_is_pardoned_when_time_runs_out() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let target = game.alive(wolf)[0];
    let slot = game.get::<Avatar>(target).0;
    game.set_clock(DUSK);
    game.set_votes([Some(slot); SLOTS as usize]);
    game.set_clock(DUSK + VOTE_TIME);
    assert_eq!(game.round().wanted, Some(slot));
    let before = game.health(target);
    game.place(target, Vec2::new(8.0, 6.8));
    game.aim(Vec2::new(8.0, 8.0), Vec2::new(8.0, 6.8));
    game.click();
    assert_eq!(game.health(target), before - 1);

    game.set_clock(DUSK + HUNT_END - 1.0);
    assert_eq!(game.round().wanted, Some(slot));
    game.set_clock(DUSK + HUNT_END);
    assert_eq!(game.round().wanted, None);
    assert_eq!(game.health(target), MAX_HEALTH);
}

#[test]
fn fast_forward_speeds_up_the_world_whenever_people_act() {
    let mut game = Game::solo(Role::Villager);
    let measure = |game: &mut Game, start: f32| {
        game.set_clock(start);
        let elapsed = |game: &Game| {
            let world = game.app.world();
            let time = world.resource::<Time<Virtual>>().elapsed_secs();
            (world.resource::<Clock>().0, time)
        };
        let before = elapsed(game);
        game.run(1.0);
        let after = elapsed(game);
        (after.0 - before.0, after.1 - before.1)
    };
    game.press(KeyCode::KeyT);
    let (clock, world) = measure(&mut game, 10.0);
    assert!(clock > 25.0 && world < 1.1, "ngày: {clock} s, {world} s");
    let (clock, world) = measure(&mut game, DUSK + 1.0);
    assert!(clock > 4.0, "hoàng hôn: {clock} s");
    assert!((clock - world).abs() < 0.1, "lệch: {clock} s, {world} s");
    game.world()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::KeyT);
    let (clock, _) = measure(&mut game, DUSK + 1.0);
    assert!((clock - 1.0).abs() < 0.1, "thả T: {clock} s");
}

#[test]
fn every_special_role_can_use_its_skill() {
    let near = Vec2::new(8.0, 6.0);
    let mine = Vec2::new(8.0, 8.0);

    let mut game = Game::solo(Role::Guard);
    game.freeze_bots();
    game.set_clock(NIGHT);
    let friend = game.alive(|role| role == Role::Villager)[0];
    let beast = game.alive(wolf)[0];
    game.place(friend, near);
    game.aim(mine, near);
    game.press(KeyCode::KeyQ);
    game.order(Order::Skill(game_yaw(mine, near)));
    let bite = |game: &mut Game| {
        game.world().trigger(Bite {
            victim: friend,
            wolf: beast,
        });
        game.run(0.1);
    };
    bite(&mut game);
    assert_eq!(
        game.alive(innocent).len(),
        6,
        "khiên phải đỡ được cú vồ đầu"
    );
    bite(&mut game);
    assert_eq!(game.alive(innocent).len(), 5, "khiên chỉ đỡ một lần");

    let mut game = Game::solo(Role::Witch);
    game.freeze_bots();
    let victims = game.alive(|role| role == Role::Villager);
    game.place(victims[0], near);
    game.run(0.1);
    game.world().trigger(Die { victim: victims[0] });
    game.aim(mine, near);
    assert_eq!(game.alive(innocent).len(), 5);
    game.order(Order::Skill(0.0));
    assert_eq!(game.alive(innocent).len(), 6, "bình cứu");
    let wolves = game.alive(wolf);
    for body in game.alive(innocent) {
        if body != game.me() {
            game.place(body, Vec2::new(40.0, 40.0));
        }
    }
    game.place(wolves[0], near);
    game.aim(mine, near);
    game.order(Order::Poison(game_yaw(mine, near)));
    assert_eq!(game.alive(wolf).len(), 1, "bình độc");

    let mut game = Game::solo(Role::Hunter);
    game.freeze_bots();
    let me = game.me();
    let wolves = game.alive(wolf);
    game.place(wolves[0], Vec2::new(8.0, -8.0));
    game.aim(mine, Vec2::new(8.0, -8.0));
    game.world().trigger(Hurt {
        victim: me,
        damage: u8::MAX,
    });
    game.run(0.5);
    assert_eq!(game.alive(innocent).len(), 6, "thợ săn còn được bắn");
    game.click();
    game.run(0.3);
    assert_eq!(game.alive(wolf).len(), 1, "phát cuối");
    assert_eq!(game.alive(innocent).len(), 5, "bắn xong thì chết");

    let mut game = Game::solo(Role::Knight);
    game.freeze_bots();
    game.order(Order::Skill(0.0));
    let rallied = game
        .world()
        .query::<&Status>()
        .iter(game.app.world())
        .filter(|status| status.rally > 0.0)
        .count();
    assert!(rallied >= 2, "chỉ {rallied} người nghe hiệu triệu");

    let mut game = Game::solo(Role::Seer);
    game.freeze_bots();
    let target = game.alive(wolf)[0];
    game.set_clock(NIGHT);
    game.place(target, near);
    game.aim(mine, near);
    game.order(Order::Skill(game_yaw(mine, near)));
    assert!(!game.app.world().resource::<You>().skill_ready);
}

/// Kết quả đòn của vai này lên một người đứng ngay ngoài cửa, mình chạm cánh cửa từ phía trong.
fn reaches_through_the_door(role: Role, order: fn(f32) -> Order, health: u8) -> bool {
    let mut game = Game::solo(role);
    game.freeze_bots();
    game.set_clock(NIGHT);
    let me = game.me();
    let target = game.alive(wolf)[0];
    game.set_door(2, health);
    let (mine, outside) = (
        from_house(2, Vec2::new(0.0, -1.97)),
        from_house(2, Vec2::new(0.0, -2.95)),
    );
    game.place(target, outside);
    game.aim(mine, outside);
    if role == Role::Hunter {
        game.world().trigger(Hurt {
            victim: me,
            damage: u8::MAX,
        });
        game.run(0.1);
    }
    game.order(order(game_yaw(mine, outside)));
    let seen = game.app.world().resource::<You>().seen;
    game.app
        .world()
        .get::<Status>(target)
        .is_none_or(|status| status.health < MAX_HEALTH || status.slow > 0.0 || status.shield)
        || seen.iter().any(Option::is_some)
}

#[test]
fn a_closed_door_stops_every_strike_and_skill_but_not_the_seers_numbers() {
    let cases: [(Role, fn(f32) -> Order); 6] = [
        (Role::Villager, Order::Strike),
        (Role::Hunter, Order::Strike),
        (Role::Villager, Order::Tool),
        (Role::Witch, Order::Poison),
        (Role::Guard, Order::Skill),
        (Role::Seer, Order::Skill),
    ];
    let through = |health| {
        cases.map(|(role, order)| (order(0.0), reaches_through_the_door(role, order, health)))
    };
    let (closed, broken) = (through(3), through(0));
    assert!(closed.iter().all(|case| !case.1), "xuyên cửa: {closed:?}");
    assert!(broken.iter().all(|case| case.1), "cửa vỡ: {broken:?}");

    let mut game = Game::solo(Role::Seer);
    game.freeze_bots();
    game.set_clock(NIGHT);
    let target = game.alive(wolf)[0];
    let slot = game.get::<Avatar>(target).0;
    game.aim(from_house(2, Vec2::ZERO), Vec2::ZERO);
    game.order(Order::Vote(slot));
    let seen = game.app.world().resource::<You>().seen;
    assert_eq!(seen[slot as usize], Some(true));
}

#[test]
fn the_door_stops_a_skill_only_when_it_stands_between_the_two() {
    // Tâm cửa ở -2,4; thân người chạm cửa trong khoảng nửa mét hai bên.
    for (mine, theirs, reaches) in [
        (-1.98, -0.9, true),
        (-2.2, -1.2, true),
        (-2.2, -3.2, false),
        (-2.6, -3.6, true),
        (-2.6, -1.6, false),
        (-2.85, -1.7, false),
    ] {
        let mut game = Game::solo(Role::Guard);
        game.freeze_bots();
        game.set_clock(NIGHT);
        let friend = game.alive(|role| role == Role::Villager)[0];
        let [from, to] = [mine, theirs].map(|y| from_house(2, Vec2::new(0.0, y)));
        game.place(friend, to);
        game.aim(from, to);
        game.order(Order::Skill(game_yaw(from, to)));
        let shielded = game.get::<Status>(friend).shield;
        assert_eq!(shielded, reaches, "từ {mine} tới {theirs}");
    }
}

#[test]
fn a_strike_lands_on_whoever_is_in_front_not_on_someone_overlapping_you() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    game.set_clock(NIGHT);
    let me = game.me();
    let beast = game.alive(wolf)[0];
    let friend = game.alive(innocent);
    let friend = friend.into_iter().find(|&body| body != me).unwrap();
    let mine = Vec2::new(8.0, 8.0);
    let mut hits = vec![];
    for turn in 0..8 {
        let side = Vec2::from_angle(turn as f32 * std::f32::consts::FRAC_PI_4);
        game.world().get_mut::<Status>(me).unwrap().health = MAX_HEALTH;
        game.world().get_mut::<Status>(beast).unwrap().health = MAX_HEALTH;
        game.place(beast, mine + Vec2::X * 1.2);
        game.place(friend, mine + side * 0.3);
        game.aim(mine, mine + Vec2::X);
        game.click();
        hits.push(game.health(beast) < MAX_HEALTH);
        game.run(0.6);
    }
    assert!(!hits[0], "người đứng chắn phía trước phải đỡ đòn");
    assert_eq!(
        hits[3..6],
        [true; 3],
        "người đứng sau lưng đỡ đòn: {hits:?}"
    );
}

#[test]
fn hugging_a_wall_never_spoils_a_strike_along_it() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    game.set_clock(NIGHT);
    let me = game.me();
    let beast = game.alive(wolf)[0];
    let mut hits = vec![];
    for degrees in 0..6 {
        game.world().get_mut::<Status>(beast).unwrap().health = MAX_HEALTH;
        // Đi thẳng vào tường bên của nhà số 0 rồi đấm dọc theo tường.
        let wall = |x: f32, y: f32| from_house(0, Vec2::new(x, y));
        game.aim(wall(3.6, 0.0), wall(0.0, 0.0));
        game.press(KeyCode::KeyW);
        game.run(1.0);
        game.world()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        let at = to_house(0, game.at(me));
        assert!((3.3..3.4).contains(&at.x), "chưa áp vào tường: {at}");
        game.place(beast, from_house(0, at + Vec2::Y * 1.2));
        let slant = Vec2::from_angle((degrees as f32).to_radians()).rotate(Vec2::Y);
        game.look(from_house(0, at + slant) - from_house(0, at));
        game.run(0.1);
        game.click();
        hits.push(game.health(beast) < MAX_HEALTH);
        game.run(0.6);
    }
    assert_eq!(hits, [true; 6], "trúng khi lệch vào tường 0 đến 5 độ");
}

#[test]
fn an_early_click_is_remembered_but_only_just_before_you_recover() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let me = game.me();
    let punches = |game: &mut Game, wait: f32| {
        game.run(1.0);
        game.aim(Vec2::new(8.0, 8.0), Vec2::new(8.0, 60.0));
        game.order(Order::Strike(0.0));
        game.run(wait - 0.1);
        game.order(Order::Strike(0.0));
        // Cú đầu hết khựng ở 0,5 giây; còn khựng ở 0,7 giây là do cú thứ hai.
        game.run(0.6 - wait);
        matches!(game.get::<Attack>(me), Attack::Recovering(_))
    };
    assert!(!punches(&mut game, 0.2), "bấm quá sớm");
    assert!(punches(&mut game, 0.42), "bấm sớm 0,08 giây mà mất");

    // Bấm sớm rồi bị cắn gục thì cú đó không được thành phát súng cuối.
    let mut game = Game::solo(Role::Hunter);
    game.freeze_bots();
    let me = game.me();
    game.set_clock(NIGHT);
    game.aim(Vec2::new(8.0, 45.0), Vec2::new(8.0, 60.0));
    game.order(Order::Strike(0.0));
    game.run(0.3);
    game.world().write_message(Order::Strike(0.0));
    game.run(0.05);
    assert!(matches!(game.get::<Attack>(me), Attack::Recovering(left) if left < 0.1));
    game.world().trigger(Hurt {
        victim: me,
        damage: u8::MAX,
    });
    game.run(1.0);
    assert!(game.app.world().get::<Avatar>(me).is_some());
    assert!(game.app.world().resource::<You>().last_shot);
}

/// Màu của lời nhắc đang hiện có đoạn này, đang bị làm mờ hay không.
fn dimmed(game: &mut Game, part: &str) -> bool {
    let world = game.app.world_mut();
    let mut texts = world.query::<(&Text, &TextColor)>();
    let color = texts
        .iter(world)
        .find(|(text, _)| text.0.contains(part))
        .expect("phải có lời nhắc")
        .1;
    color.0.to_srgba().red < 0.7
}

#[test]
fn every_skill_and_tool_waits_until_you_recover_and_costs_nothing() {
    let near = Vec2::new(8.0, 6.0);
    let mine = Vec2::new(8.0, 8.0);
    let cases: [(Role, fn(f32) -> Order, &str); 3] = [
        (Role::Seer, Order::Skill, "soi người trước mặt"),
        (Role::Witch, Order::Poison, "đầu độc người trước mặt"),
        (Role::Villager, Order::Tool, "ném đuốc làm chậm sói"),
    ];
    for (role, order, label) in cases {
        let mut game = Game::solo(role);
        game.freeze_bots();
        game.set_clock(NIGHT);
        let target = game.alive(wolf)[0];
        game.place(target, near);
        game.aim(mine, near);
        assert!(!dimmed(&mut game, label));
        game.order(Order::Strike(game_yaw(near, mine)));
        assert!(dimmed(&mut game, label), "{role:?}: lời nhắc phải mờ");
        game.order(order(game_yaw(mine, near)));
        assert!(game.sees("Chưa lấy lại thăng bằng"), "{role:?}");
        let you = game.app.world().resource::<You>().clone();
        assert!(you.skill_ready && you.poison_ready && you.tool_ready);
        assert_eq!(game.alive(wolf).len(), 2);
        game.run(0.6);
        assert!(!dimmed(&mut game, label));
        game.order(order(game_yaw(mine, near)));
        let you = game.app.world().resource::<You>().clone();
        assert!(!(you.skill_ready && you.poison_ready && you.tool_ready));
    }
}

#[test]
fn a_torch_that_hits_makes_the_wolf_cry_out_and_tells_its_player() {
    let mut game = Game::solo(Role::Wolf);
    game.freeze_bots();
    game.set_clock(NIGHT);
    let me = game.me();
    let thrower = game.alive(innocent)[0];
    let (mine, near) = (Vec2::new(8.0, 8.0), Vec2::new(8.0, 4.0));
    for (yaw, hit) in [(game_yaw(mine, near), false), (game_yaw(near, mine), true)] {
        game.aim(mine, near);
        game.place(thrower, near);
        game.world().get_mut::<Status>(thrower).unwrap().tool_ready = true;
        game.run(0.1);
        game.world().resource_mut::<Messages<Sound>>().clear();
        game.world().get_mut::<Intent>(thrower).unwrap().tool = Some(yaw);
        game.run(1.0 / 60.0);
        let at = game.get::<Transform>(me).translation;
        let world = game.app.world();
        let cried = world
            .resource::<Messages<Sound>>()
            .iter_current_update_messages()
            .any(|sound| {
                sound.noise == Noise::Hurt && sound.at.is_some_and(|from| from.distance(at) < 0.1)
            });
        game.run(0.1);
        assert_eq!(cried, hit);
        assert_eq!(game.sees("Bạn trúng đuốc"), hit);
        assert_eq!(game.get::<Status>(me).slow > 0.0, hit);
        assert_eq!(game.health(me), MAX_HEALTH);
    }
}

#[test]
fn the_hunter_turns_to_shoot_once_then_falls() {
    let mut game = Game::solo(Role::Hunter);
    game.freeze_bots();
    let me = game.me();
    game.set_clock(NIGHT);
    let wolves = game.alive(wolf);
    let mine = Vec2::new(8.0, 8.0);
    game.place(wolves[0], mine + Vec2::X * 6.0);
    game.place(wolves[1], mine - Vec2::X * 6.0);
    for body in game.alive(innocent) {
        if body != me {
            game.place(body, Vec2::new(40.0, 40.0));
        }
    }
    game.aim(mine, mine - Vec2::X);
    game.order(Order::Strike(game_yaw(
        mine,
        mine - Vec2::X * 6.0 + Vec2::Y * 60.0,
    )));
    game.world().trigger(Hurt {
        victim: me,
        damage: u8::MAX,
    });
    game.run(0.1);
    game.order(Order::Strike(game_yaw(Vec2::ZERO, Vec2::X)));
    assert_eq!(game.alive(wolf), [wolves[1]], "phát đầu trúng ngay");
    assert!(!game.app.world().resource::<You>().last_shot);
    game.order(Order::Strike(game_yaw(Vec2::ZERO, Vec2::NEG_X)));
    assert!(game.app.world().get::<Avatar>(me).is_some(), "ngã quá sớm");
    game.run(0.2);
    assert_eq!(game.alive(wolf), [wolves[1]], "chỉ có một phát");
    assert!(game.app.world().get::<Avatar>(me).is_none(), "phải ngã");
    let world = game.app.world_mut();
    let mut corpses = world.query::<(&Corpse, &Transform)>();
    let turned = corpses.iter(world).any(|(_, body)| {
        body.translation.xz().distance(mine) < 0.5 && body.forward().xz().dot(Vec2::X) > 0.9
    });
    assert!(turned, "không quay mặt về phía bắn");
}

#[test]
fn the_revived_get_up_facing_the_way_they_fell() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let me = game.me();
    let slot = game.get::<Avatar>(me).0;
    game.place(me, Vec2::new(8.0, 8.0));
    game.order(Order::Strike(game_yaw(Vec2::ZERO, Vec2::X)));
    game.run(0.6);
    game.die(me);
    game.revive(slot);
    let me = game.me();
    let facing = game.get::<Transform>(me).forward().xz();
    assert!(facing.dot(Vec2::X) > 0.9, "mặt quay về {facing}");
}

#[test]
fn the_camera_stays_with_the_fallen_for_two_seconds() {
    let camera = |game: &mut Game| {
        let world = game.app.world_mut();
        let mut cameras = world.query_filtered::<&Transform, With<OrbitCamera>>();
        cameras.single(world).unwrap().translation
    };
    // Giây từ lúc chết tới lúc camera rời đi.
    let leaves = |game: &mut Game| {
        let me = game.me();
        game.place(me, Vec2::new(8.0, 45.0));
        game.run(0.2);
        let slot = game.get::<Avatar>(me).0;
        let before = camera(game);
        game.world().trigger(Die { victim: me });
        let left = (0..240).find(|_| {
            game.run(1.0 / 60.0);
            camera(game).distance(before) > 1.0
        });
        (
            slot,
            left.expect("camera phải sang người khác") as f32 / 60.0,
        )
    };
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    game.set_clock(NIGHT);
    let (slot, seconds) = leaves(&mut game);
    assert!((1.9..2.1).contains(&seconds), "rời đi sau {seconds} giây");
    game.run(0.1);
    assert!(game.sees("Đang theo"));
    game.revive(slot);
    assert_eq!(game.app.world().resource::<Watching>().0, slot);

    // Bấm chuột thì đi ngay, kể cả khi đang ở lại.
    let me = game.me();
    game.die(me);
    assert_eq!(game.app.world().resource::<Watching>().0, slot);
    assert!(game.sees("Bạn đã chết") && !game.sees("Đang theo"));
    game.click();
    assert_ne!(game.app.world().resource::<Watching>().0, slot);

    // Chết ngay trước màn đen: camera rời đi khi trời còn đen, và không bao giờ theo ai lúc đổi chỗ.
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    game.set_clock(BLACKOUT - 0.3);
    let (_, seconds) = leaves(&mut game);
    assert!((1.9..2.1).contains(&seconds), "rời đi sau {seconds} giây");
    assert_eq!(view(&mut game).0, 1.0);

    // Được cứu khi camera còn ở lại thì về với mình.
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let me = game.me();
    let slot = game.get::<Avatar>(me).0;
    game.die(me);
    game.run(1.0);
    game.revive(slot);
    game.run(2.0);
    assert_eq!(game.app.world().resource::<Watching>().0, slot);
    assert!(!game.sees("Bạn đã chết"));
}

#[test]
fn the_screen_brightens_gently_only_after_the_blackout() {
    for start in [BLACKOUT, DAWN] {
        let mut game = Game::solo(Role::Villager);
        game.freeze_bots();
        game.set_clock(start + 2.0);
        let mut last = 1.0;
        let mut steps = 0;
        while last > 0.0 {
            game.run(1.0 / 60.0);
            let shade = view(&mut game).0;
            if game.app.world().resource::<Clock>().blackout() {
                assert_eq!(shade, 1.0);
            }
            assert!((last - 0.1..=last).contains(&shade), "{last} sang {shade}");
            steps += u32::from((0.001..0.999).contains(&shade));
            last = shade;
        }
        assert!((15..=19).contains(&steps), "sáng dần trong {steps} khung");
        if start == BLACKOUT {
            let left = game.app.world().resource::<Clock>().head_start().unwrap();
            assert!((4.6..4.75).contains(&left), "đếm ngược còn {left}");
        }
    }
}

/// Clip của thời lượng `length` đang phát trên người này: giây trong clip và độ đậm.
fn clip(game: &mut Game, body: Entity, length: f32) -> Option<(f32, f32)> {
    let world = game.app.world_mut();
    let mut children = world.query::<&Children>();
    let mut players = world.query::<(&AnimationPlayer, &AnimationGraphHandle)>();
    let (player, graph) = children
        .query(world)
        .iter_descendants(body)
        .find_map(|part| players.get(world, part).ok())?;
    let graph = world.resource::<Assets<AnimationGraph>>().get(&graph.0)?;
    player.playing_animations().find_map(|(&node, playing)| {
        let AnimationNodeType::Clip(clip) = &graph.get(node)?.node_type else {
            return None;
        };
        let clip = world.resource::<Assets<AnimationClip>>().get(clip)?;
        ((clip.duration() - length).abs() < 0.01).then(|| (playing.seek_time(), playing.weight()))
    })
}

#[test]
fn the_fist_lands_with_the_hit_and_a_pounce_never_outlasts_the_recovery() {
    let mut game = Game::build(Mode::Solo, true);
    game.app.insert_resource(Wish(Some(Role::Villager)));
    game.wait_for_models();
    game.run(1.0);
    game.freeze_bots();
    let me = game.me();
    game.aim(Vec2::new(8.0, 8.0), Vec2::new(8.0, 60.0));
    game.run(0.5);
    // Thời lượng clip của tay trái rồi tay phải, và giây mà tay vươn hết trong file hình.
    let fists = [(0.867, 0.2), (1.0, 0.25)];
    let (mut punches, mut since) = (0, 0);
    let mut landed = vec![];
    // Bấm liên tục để đấm nhanh hết mức: hai tay phải luân phiên, tay nào cũng vươn hết kịp lúc.
    while punches < 5 {
        let ready = game.get::<Attack>(me) == Attack::Ready;
        game.world()
            .write_message(Order::Strike(game_yaw(Vec2::ZERO, Vec2::Y)));
        game.run(1.0 / 60.0);
        since += 1;
        if ready && game.get::<Attack>(me) != Attack::Ready {
            assert_eq!(landed.len(), punches, "tay chưa vươn: {landed:?}");
            (punches, since) = (punches + 1, 1);
        }
        if landed.len() < punches {
            let (length, reach) = fists[landed.len() % 2];
            if clip(&mut game, me, length).is_some_and(|(at, weight)| at >= reach && weight > 0.9) {
                landed.push(since as f32 / 60.0);
            }
        }
    }
    let slow = landed.iter().any(|seconds| *seconds > 0.101);
    assert!(!slow, "tay vươn hết sau {landed:?} giây");

    let mut game = Game::build(Mode::Solo, true);
    game.app.insert_resource(Wish(Some(Role::Wolf)));
    game.wait_for_models();
    game.run(1.0);
    game.plain_bots();
    game.freeze_bots();
    game.set_clock(NIGHT);
    let me = game.me();
    let victim = game.alive(innocent)[0];
    let from = Vec2::new(8.0, 40.0);
    game.place(victim, from + Vec2::Y * 1.5);
    game.aim(from, from + Vec2::Y);
    game.run(0.5);
    game.press(KeyCode::KeyW);
    game.world()
        .write_message(Order::Strike(game_yaw(Vec2::ZERO, Vec2::Y)));
    game.run(0.4);
    assert_eq!(game.alive(innocent).len(), 5, "phải cắn trúng");
    let sliding = (0..60)
        .filter(|_| {
            game.run(1.0 / 60.0);
            let speed = game.get::<LinearVelocity>(me).0.xz().length();
            let held = clip(&mut game, me, 1.333).is_some_and(|(_, weight)| weight > 0.5);
            speed > 3.0 && held
        })
        .count();
    assert!(sliding <= 6, "chân trượt {sliding} khung");
}

fn game_yaw(from: Vec2, to: Vec2) -> f32 {
    crate::combat::yaw_of(to - from)
}

#[test]
fn both_sides_can_win_and_a_new_round_follows() {
    for (losers, village_won) in [(wolf as fn(Role) -> bool, true), (innocent, false)] {
        let mut game = Game::solo(Role::Villager);
        for victim in game.alive(losers) {
            if game.alive(wolf).len() < game.alive(innocent).len() || village_won {
                game.world().trigger(Die { victim });
                game.run(0.1);
            }
        }
        let round = game.round();
        assert_eq!(round.stage, Stage::Over { village_won });
        assert!(
            round.roles.iter().all(Option::is_some),
            "hết ván thì lộ hết vai"
        );
        game.run(16.0);
        assert_eq!(game.round().stage, Stage::Playing);
        assert_eq!(game.alive(|_| true).len(), SLOTS as usize);
    }
}

/// Ván toàn bot phải tự kết thúc được và đúng luật từng đêm. Tỉ lệ thắng chỉ in ra để cân bằng.
#[test]
fn bot_only_rounds_finish() {
    let total = std::env::var("GAMES").map_or(GAMES, |games| games.parse().unwrap());
    let left = AtomicUsize::new(total);
    let play_all = || {
        let mut wins = 0;
        while left
            .try_update(Relaxed, Relaxed, |left| left.checked_sub(1))
            .is_ok()
        {
            wins += usize::from(play_bots());
        }
        wins
    };
    let wins: usize = std::thread::scope(|scope| {
        let tables: Vec<_> = (0..GAMES).map(|_| scope.spawn(play_all)).collect();
        tables.into_iter().map(|table| table.join().unwrap()).sum()
    });
    println!("dân thắng {wins}/{total} ván");
}

fn play_bots() -> bool {
    let mut game = Game::new(Mode::Solo);
    game.run(0.5);
    // Nửa số khung hình cho nhanh; vật lý vẫn chạy theo nhịp cố định riêng.
    game.app
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 30.0,
        )));
    let me = game.me();
    let slot = game.get::<Avatar>(me).0;
    game.world()
        .entity_mut(me)
        .remove_with_requires::<Human>()
        .insert(Bot::new(slot));
    let mut at_nightfall = (0, 0);
    for _ in 0..2000 {
        game.run(1.0);
        let clock = Clock(game.app.world().resource::<Clock>().0);
        if let Stage::Over { village_won } = game.round().stage {
            return village_won;
        }
        let alive = game.alive(innocent).len();
        match clock.phase() {
            // Ban ngày không có gì để đo.
            Phase::Day => game.world().resource_mut::<Clock>().hurry(1.0),
            Phase::Night if at_nightfall.0 != clock.day() => at_nightfall = (clock.day(), alive),
            Phase::Night => assert!(alive + 1 >= at_nightfall.1, "một đêm chết quá một người"),
            _ => {}
        }
    }
    panic!("ván không kết thúc");
}

struct Network {
    host: Game,
    client: Game,
}

impl Network {
    fn new() -> Self {
        let [host, client] =
            [Mode::Host, Mode::Join(Room::Lan(Ipv4Addr::LOCALHOST))].map(Game::new);
        Self::connect(host, client)
    }

    fn with_models() -> Self {
        let [host, client] = [Mode::Host, Mode::Join(Room::Lan(Ipv4Addr::LOCALHOST))].map(|mode| {
            let mut game = Game::build(mode, true);
            game.wait_for_models();
            game
        });
        Self::connect(host, client)
    }

    fn connect(host: Game, client: Game) -> Self {
        let mut network = Self { host, client };
        network.host.run(0.5);
        network.host.app.connect_client(&mut network.client.app);
        network.run(0.5);
        network
    }

    fn run(&mut self, seconds: f32) {
        for _ in 0..(seconds * 60.0).round() as u32 {
            self.host.app.update();
            self.host.app.exchange_with_client(&mut self.client.app);
            self.client.app.update();
            self.host.app.exchange_with_client(&mut self.client.app);
        }
    }

    fn you(&self) -> You {
        self.client.app.world().resource::<You>().clone()
    }

    /// Nhân vật của khách, trên máy chủ.
    fn guest(&mut self) -> Entity {
        let slot = self.you().slot.unwrap();
        self.host
            .alive(|_| true)
            .into_iter()
            .find(|&entity| self.host.app.world().get::<Avatar>(entity) == Some(&Avatar(slot)))
            .unwrap()
    }
}

#[test]
fn guest_joins_plays_and_never_learns_secret_roles() {
    let mut network = Network::new();
    assert!(network.you().slot.is_some(), "khách phải có chỗ");
    assert_eq!(network.you().role, None, "chưa bắt đầu thì chưa có vai");
    assert_eq!(network.client.round().stage, Stage::Lobby);

    network.host.world().write_message(Order::Ready);
    network.run(0.5);
    let you = network.you();
    assert_eq!(network.client.round().stage, Stage::Playing);
    let guest = network.guest();
    assert_eq!(you.role, Some(network.host.get::<Role>(guest)));
    assert_eq!(you.pack.is_empty(), you.role != Some(Role::Wolf));
    assert!(network.client.round().roles.iter().all(Option::is_none));
    let leaked = network
        .client
        .world()
        .query::<&Role>()
        .iter(network.client.app.world())
        .count();
    assert_eq!(leaked, 0, "vai của người khác không được tới máy khách");

    // Phím của khách di chuyển nhân vật trên máy chủ, và hình trên máy khách đi theo.
    network.host.place(guest, Vec2::new(6.0, 6.0));
    network.client.look(Vec2::new(0.0, 1.0));
    network.client.press(KeyCode::KeyW);
    network.run(1.0);
    let moved = network.host.at(guest);
    assert!(moved.y > 9.0, "khách không đi được: {moved}");
    let seen = network
        .client
        .world()
        .query::<(&Avatar, &Transform)>()
        .iter(network.client.app.world())
        .find(|(avatar, _)| Some(avatar.0) == you.slot)
        .unwrap()
        .1
        .translation
        .xz();
    assert!(
        seen.distance(moved) < 0.8,
        "lệch hình: {seen} so với {moved}"
    );
}

/// Hình và chỗ mà máy này biết: của từng ghế, rồi của những cái bóng không tên. Trên máy khách, đây là
/// đúng những gì nó nhận được từ server.
fn known(game: &mut Game) -> (Vec<(u8, Form, Vec3)>, Vec<(Form, Vec3)>) {
    let world = game.app.world_mut();
    let mut avatars = world.query::<(&Avatar, &Form, &Pose)>();
    let mut named: Vec<_> = avatars
        .iter(world)
        .map(|(avatar, form, pose)| (avatar.0, *form, pose.at))
        .filter(|look| look.2.y > -10.0)
        .collect();
    named.sort_by_key(|look| look.0);
    let mut shades = world.query_filtered::<(&Form, &Pose), With<Shade>>();
    let shades = shades.iter(world).map(|(form, pose)| (*form, pose.at));
    (named, shades.filter(|look| look.1.y > -10.0).collect())
}

/// Độ đen của màn hình, rồi hình và chỗ của từng ghế như máy này đang vẽ.
fn view(game: &mut Game) -> (f32, Vec<(u8, Form, Vec3)>) {
    let world = game.app.world_mut();
    let mut veils = world.query_filtered::<&BackgroundColor, With<Veil>>();
    let shade = veils.single(world).unwrap().0.alpha();
    let mut avatars = world.query::<(&Avatar, &Form, &Transform)>();
    let avatars = avatars.iter(world);
    let mut seen: Vec<_> = avatars
        .map(|(avatar, form, at)| (avatar.0, *form, at.translation))
        .collect();
    seen.sort_by_key(|look| look.0);
    (shade, seen)
}

#[test]
fn guests_never_see_anyone_change_even_on_a_slow_network() {
    for (start, wolves) in [(BLACKOUT, 2), (DAWN, 0)] {
        watch_a_slow_blackout(start, wolves);
    }
}

/// `wolves`: số sói đang hiện hình sau khi hết màn đen.
fn watch_a_slow_blackout(start: f32, wolves: usize) {
    let mut network = two_villagers();
    let me = network.you().slot.unwrap();
    network.host.set_clock(start - 0.5);
    network.run(0.3);
    let (shade, before) = view(&mut network.client);
    assert_eq!(shade, 0.0);
    let mut darkest: f32 = 0.0;
    // Mạng nghẽn: cứ 0,3 giây mới có một đợt tin.
    for _ in 0..14 {
        network.host.run(0.3);
        let Network { host, client } = &mut network;
        host.app.exchange_with_client(&mut client.app);
        for _ in 0..18 {
            client.app.update();
            let (shade, now) = view(client);
            darkest = darkest.max(shade);
            // Mất dấu ai cũng là một thay đổi.
            let changed = before.iter().any(|then| {
                let now = now.iter().find(|now| now.0 == then.0);
                now.is_none_or(|now| now.1 != then.1 || now.2.distance(then.2) > 0.1)
            });
            assert!(
                shade == 1.0 || !changed || darkest == 1.0,
                "thấy đổi hình hoặc đổi chỗ khi màn mới đen {shade}"
            );
            if darkest == 1.0 && shade == 0.0 {
                let (_, truth) = view(host);
                let (_, shades) = known(client);
                for mine in &now {
                    let real = truth.iter().find(|real| real.0 == mine.0).unwrap();
                    assert_eq!((mine.1, real.1), (Form::Human, Form::Human));
                    assert!(mine.2.distance(real.2) < 0.05, "còn trượt ở ghế {}", mine.0);
                }
                for (form, at) in shades {
                    let real = |real: &&(u8, Form, Vec3)| real.2.distance(at) < 0.05;
                    assert_eq!(truth.iter().find(real).map(|real| real.1), Some(form));
                }
                assert!(now.iter().any(|look| look.0 == me), "phải thấy chính mình");
                let real = truth.iter().filter(|look| look.1 == Form::Wolf);
                assert_eq!(real.count(), wolves);
            }
        }
        host.app.exchange_with_client(&mut client.app);
    }
    let (shade, after) = view(&mut network.client);
    assert_eq!((darkest, shade), (1.0, 0.0));
    if wolves == 0 {
        assert_eq!(after.len(), SLOTS as usize, "sáng ra ai cũng hiện lại");
    }
    assert_eq!(network.client.sees("Sói bắt đầu săn sau"), wolves > 0);
}

/// Khách đứng ở (-13, 5) ban đêm, ai cũng đứng yên: [dân ở gần, dân ở xa, dân trong nhà đóng cửa,
/// sói ở gần, sói sau lưng nhà].
fn night_scene() -> (Network, [Entity; 5]) {
    set_night_scene(two_villagers())
}

fn set_night_scene(mut network: Network) -> (Network, [Entity; 5]) {
    let guest = network.guest();
    let people = network.host.alive(innocent);
    let mut people = people.into_iter().filter(|&body| body != guest);
    let wolves = network.host.alive(wolf);
    let near = people.next().unwrap();
    let far = people.next().unwrap();
    let inside = people.next().unwrap();
    network.host.set_clock(NIGHT + 1.0);
    for (body, at) in [
        (guest, Vec2::new(-13.0, 5.0)),
        (near, Vec2::new(-6.0, 5.0)),
        (far, Vec2::new(15.0, 5.0)),
        (inside, from_house(0, Vec2::new(0.0, 1.0))),
        (wolves[0], Vec2::new(-8.0, -1.0)),
        (wolves[1], from_house(4, Vec2::new(0.0, 6.0))),
    ] {
        network.host.place(body, at);
    }
    // Những người còn lại cũng vào nhà.
    for (i, body) in people.enumerate() {
        let at = from_house(2 + i, Vec2::new(0.0, 1.0));
        network.host.place(body, at);
    }
    network.run(1.0);
    (network, [near, far, inside, wolves[0], wolves[1]])
}

#[test]
fn a_guest_sees_a_wolf_but_is_never_told_who_it_is() {
    let (mut network, [near, far, inside, close_wolf, hidden_wolf]) = night_scene();
    let mut slot = |body| network.host.get::<Avatar>(body).0;
    let slots = [near, far, inside, close_wolf, hidden_wolf].map(&mut slot);
    let at = |network: &mut Network, body| network.host.get::<Pose>(body).at;
    let [near_at, far_at, inside_at, wolf_at, hidden_at] =
        [near, far, inside, close_wolf, hidden_wolf].map(|body| at(&mut network, body));

    let (named, shades) = known(&mut network.client);
    assert!(named.iter().all(|look| look.1 == Form::Human));
    let place = |slot| named.iter().find(|look| look.0 == slot).map(|look| look.2);
    assert!(place(slots[0]).is_some_and(|seen| seen.distance(near_at) < 0.2));
    for hidden in &slots[1..] {
        assert_eq!(place(*hidden), None, "ghế {hidden} không được lộ chỗ đứng");
    }
    let shade = |at: Vec3| shades.iter().find(|look| look.1.distance(at) < 0.3);
    assert_eq!(shade(wolf_at).map(|look| look.0), Some(Form::Wolf));
    assert_eq!(shade(far_at).map(|look| look.0), Some(Form::Human));
    assert!(
        shade(near_at).is_none(),
        "một người không được hiện hai lần"
    );
    assert!(shade(inside_at).is_none() && shade(hidden_at).is_none());

    // Thành phần của những ghế bị giấu phải giống hệt nhau, dù là sói hay dân.
    let world = network.client.world();
    let mut avatars = world.query::<(&Avatar, Has<Pose>, Has<Form>, Has<Aura>)>();
    for (avatar, pose, form, aura) in avatars.iter(world) {
        if slots[1..].contains(&avatar.0) {
            assert_eq!([pose, form, aura], [false; 3], "ghế {}", avatar.0);
        }
    }

    // Sói tới sát bên vẫn không có tên.
    network.host.place(close_wolf, Vec2::new(-12.0, 4.0));
    network.run(0.3);
    let (named, shades) = known(&mut network.client);
    assert!(named.iter().all(|look| look.0 != slots[3]));
    assert!(shades.iter().any(|look| look.0 == Form::Wolf));
}

#[test]
fn the_pack_and_the_dead_still_see_every_wolf_by_name() {
    let (mut network, [_, _, inside, wolves @ ..]) = night_scene();
    let guest = network.guest();
    let slots = wolves.map(|wolf| network.host.get::<Avatar>(wolf).0);
    let names = |network: &mut Network| {
        let (named, shades) = known(&mut network.client);
        let named: Vec<_> = named.iter().map(|look| (look.0, look.1)).collect();
        (named, shades.iter().any(|look| look.0 == Form::Wolf))
    };
    network.host.world().entity_mut(guest).insert(Role::Wolf);
    network.run(0.8);
    let (named, nameless) = names(&mut network);
    assert!(
        slots
            .iter()
            .all(|slot| named.contains(&(*slot, Form::Wolf)))
            && !nameless
    );
    let inside = network.host.get::<Avatar>(inside).0;
    assert!(
        named.iter().all(|look| look.0 != inside),
        "sói nhìn xuyên nhà"
    );

    network.host.die(guest);
    network.run(0.3);
    let (named, nameless) = names(&mut network);
    assert_eq!((named.len(), nameless), (SLOTS as usize - 1, false));
}

/// Nếu bóng hiện ra trước khi chủ nó bị đổi chỗ, hoặc tên hiện lại trước khi con sói rời chỗ, thì so vị
/// trí là ra ngay ai là sói.
#[test]
fn names_and_shades_never_share_a_place_during_the_blackout() {
    let mut network = two_villagers();
    let me = network.you().slot.unwrap();
    for start in [BLACKOUT, DAWN] {
        network.host.set_clock(start - 0.3);
        // Vị trí từng ghế và từng bóng mà khách nhận được trước màn đen.
        let mut then = known(&mut network.client);
        for _ in 0..180 {
            network.run(1.0 / 60.0);
            let now = known(&mut network.client);
            assert!(now.0.iter().all(|look| look.1 == Form::Human));
            let same = |a: Vec3, b: Vec3| a.distance(b) < 0.01;
            let caught = now
                .1
                .iter()
                .filter(|look| look.0 == Form::Wolf)
                .any(|wolf| then.0.iter().any(|old| old.0 != me && same(old.2, wolf.1)));
            let returned = then
                .1
                .iter()
                .filter(|look| look.0 == Form::Wolf)
                .any(|wolf| now.0.iter().any(|new| new.0 != me && same(new.2, wolf.1)));
            assert!(!caught && !returned, "lộ sói quanh giây {start}");
            then = now;
        }
    }
}

/// Quầng hiệu triệu còn sáng sau màn đen thì so người có quầng ban ngày với con sói có quầng ban đêm là ra.
#[test]
fn a_rally_never_outlasts_the_blackout() {
    for start in [BLACKOUT, DAWN] {
        let (mut network, [knight, _, _, wolf, _]) = night_scene();
        let status = Status::new(Role::Knight);
        let mut knight_body = network.host.world().entity_mut(knight);
        knight_body.insert((Role::Knight, status));
        network.host.set_clock(start - 1.0);
        network.host.place(knight, Vec2::new(-6.0, 5.0));
        network.host.place(wolf, Vec2::new(-4.0, 5.0));
        network.run(0.2);
        let rallied = |network: &mut Network| {
            let world = network.client.world();
            let mut auras = world.query::<&Aura>();
            auras
                .iter(world)
                .filter(|aura| **aura == Aura::Rally)
                .count()
        };
        network
            .host
            .world()
            .get_mut::<Intent>(knight)
            .unwrap()
            .skill = Some(0.0);
        network.run(0.2);
        assert!(rallied(&mut network) >= 2, "giây {start}");
        network.run(2.0);
        assert_eq!(rallied(&mut network), 0, "giây {start}");
        assert_eq!(network.host.get::<Status>(wolf).rally, 0.0);
    }
}

/// Máy thứ hai của một người đang chơi cũng vào xem được, nên người xem không được biết hơn người chơi.
#[test]
fn a_spectator_sees_nobody_by_name_at_night() {
    let [mut host, client] =
        [Mode::Host, Mode::Join(Room::Lan(Ipv4Addr::LOCALHOST))].map(Game::new);
    host.run(0.5);
    host.order(Order::Ready);
    // Không còn bot nào để nhường ghế.
    host.freeze_bots();
    host.set_clock(NIGHT);
    let mut network = Network::connect(host, client);
    assert_eq!(network.you().slot, None);
    let (named, shades) = known(&mut network.client);
    assert!(named.is_empty(), "{named:?}");
    assert_eq!(shades.len(), SLOTS as usize);
    // Chưa thấy ai thì camera nhìn toàn cảnh làng, không chui theo họ xuống đất.
    let world = network.client.world();
    let mut cameras = world.query_filtered::<&Transform, With<OrbitCamera>>();
    assert!(cameras.single(world).unwrap().translation.y > 0.0);
    let wolf = network.host.alive(wolf)[0];
    network.host.world().get_mut::<Status>(wolf).unwrap().bloody = 1.0;
    network.run(1.5);
    assert!(!network.host.blood().is_empty() && network.client.blood().is_empty());

    network.host.set_clock(DAWN + 5.0);
    network.run(0.3);
    assert_eq!(known(&mut network.client).0.len(), SLOTS as usize);

    // Người đang theo bị giấu thì camera ở lại chỗ đó, nhưng vẫn xoay được.
    let camera = |network: &mut Network| {
        network.run(1.0);
        let world = network.client.world();
        let mut cameras = world.query_filtered::<&Transform, With<OrbitCamera>>();
        *cameras.single(world).unwrap()
    };
    camera(&mut network);
    network.host.set_clock(NIGHT);
    let hidden = camera(&mut network);
    assert!(known(&mut network.client).0.is_empty());
    assert_eq!(camera(&mut network), hidden);
    let world = network.client.world();
    let mut orbits = world.query::<&mut OrbitCamera>();
    orbits.single_mut(world).unwrap().yaw += 1.0;
    let turned = camera(&mut network);
    assert!(turned.forward().angle_between(*hidden.forward()) > 0.5);
    assert!(turned.translation.distance(hidden.translation) < 11.0);
}

#[test]
fn a_guest_is_told_of_blood_only_after_coming_close() {
    let mut network = two_villagers();
    let guest = network.guest();
    network.host.place(guest, Vec2::new(-15.0, 5.0));
    let wolf = network.host.alive(wolf)[0];
    network.host.place(wolf, Vec2::new(15.0, 5.0));
    network.run(0.2);
    network
        .host
        .world()
        .get_mut::<Status>(wolf)
        .unwrap()
        .stained = true;
    network.host.set_clock(9.9);
    network.run(3.0);
    assert_eq!(network.host.blood().len(), 1);
    assert!(
        network.client.blood().is_empty(),
        "giọt máu chỉ điểm sói từ xa"
    );

    network.host.place(guest, Vec2::new(5.0, 5.0));
    network.run(0.3);
    assert_eq!(network.client.blood().len(), 1);
    let world = network.client.world();
    let age = world.query::<&Stain>().single(world).unwrap().age;
    assert!(
        (2.0..5.0).contains(&age),
        "máu cũ không được trông như vừa rơi: {age}"
    );
    // Đã thấy rồi thì không mất đi.
    network.host.place(guest, Vec2::new(-15.0, 5.0));
    network.run(1.0);
    assert_eq!(network.client.blood().len(), 1);
}

#[test]
fn fast_forward_never_skips_the_change_at_dawn() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    game.set_clock(DAWN - 2.0);
    game.press(KeyCode::KeyT);
    let (_, before) = view(&mut game);
    assert_eq!(before.iter().filter(|look| look.1 == Form::Wolf).count(), 2);
    let mut changed_in = None;
    while game.app.world().resource::<Clock>().phase() != Phase::Day {
        game.run(1.0 / 60.0);
        let (shade, now) = view(&mut game);
        if changed_in.is_none() && now.iter().all(|look| look.1 == Form::Human) {
            changed_in = Some(shade);
        }
    }
    assert_eq!(changed_in, Some(1.0), "hóa người khi màn chưa đen");
    let (_, after) = view(&mut game);
    let moved = after.iter().zip(&before);
    let moved = moved.filter(|(now, then)| now.2.distance(then.2) > 0.1);
    assert!(moved.count() >= SLOTS as usize - 1, "không ai đổi chỗ");
}

#[test]
fn empty_lines_never_leave_their_backdrop_on_the_screen() {
    let mut game = Game::solo(Role::Villager);
    for at in [
        1.0,
        DUSK + 1.0,
        DUSK + HUNT_END,
        BLACKOUT,
        HEAD_START,
        NIGHT,
        DAWN,
        DAWN + 5.0,
    ] {
        game.set_clock(at);
        let world = game.app.world_mut();
        let mut lines = world.query::<(&Text, &Visibility, &BackgroundColor)>();
        for (text, visibility, back) in lines.iter(world) {
            assert!(
                !text.0.is_empty()
                    || back.0.is_fully_transparent()
                    || *visibility == Visibility::Hidden,
                "giây {at}"
            );
        }
    }
    game.set_clock(crate::clock::CYCLE + DUSK + 1.0);
    let world = game.app.world_mut();
    let mut lines = world.query::<(&Text, &Visibility)>();
    let mut lines = lines.iter(world);
    let line = lines.find(|(text, _)| text.0.contains("Bạn chưa bỏ phiếu"));
    assert_ne!(line.unwrap().1, Visibility::Hidden);
}

#[test]
fn guests_learn_vote_totals_but_never_who_voted_for_whom() {
    let mut network = Network::new();
    network.host.world().write_message(Order::Ready);
    network.run(0.5);
    network.host.freeze_bots();
    network.host.set_clock(DUSK + 1.0);
    let mut received = vec![];
    for (hosts, guests) in [(0, 1), (1, 0)] {
        network.host.world().write_message(Order::Vote(hosts));
        network.client.world().write_message(Order::Vote(guests));
        network.run(0.3);
        let mine = format!("Bạn đang bỏ phiếu cho {}", crate::avatar::name(guests));
        assert!(network.client.sees(&mine));
        received.push(Round {
            clock: 0.0,
            ..network.client.round()
        });
    }
    assert_eq!(received[0], received[1], "đoán được ai bầu ai");
}

#[test]
fn guests_know_the_mayor_and_the_tied_but_not_who_voted_for_whom() {
    let mut network = two_villagers();
    let (host, others) = seats(&mut network.host);
    let guest = network.you().slot.unwrap();
    let tied: Vec<u8> = others.iter().map(|other| other.0).collect();
    let tied: Vec<u8> = tied.into_iter().filter(|slot| *slot != guest).collect();
    let (a, b) = (tied[0], tied[1]);
    network.host.tie(host, &[a, b]);
    network.run(0.3);
    let still = |network: &mut Network| Round {
        clock: 0.0,
        ..network.client.round()
    };
    let before = (still(&mut network), network.you());
    assert_eq!(before.0.mayor, Some(host));
    assert_eq!(
        HashSet::from([a, b]),
        before.0.tied.iter().copied().collect()
    );
    let banner = format!("Trưởng làng {} đang chọn", crate::avatar::name(host));
    assert!(network.client.sees(&banner) && network.client.sees("Hòa phiếu · còn"));
    assert!(network.host.sees("Bấm số để truy nã"));

    // Đổi phiếu của những người khác mà giữ nguyên tổng thì máy khách không thấy gì khác.
    let mut votes = network.host.votes();
    let first = (0..8).find(|i| *i != guest as usize && votes[*i] == Some(a));
    let second = (0..8).find(|i| *i != guest as usize && votes[*i] == Some(b));
    votes.swap(first.unwrap(), second.unwrap());
    network.host.set_votes(votes);
    network.run(0.3);
    assert_eq!(before, (still(&mut network), network.you()));

    // Lời từ chối chỉ tới người bấm.
    network.client.world().write_message(Order::Vote(a));
    network.run(0.3);
    assert!(network.client.sees("chỉ Trưởng làng được chọn"));
    assert!(!network.host.sees("chỉ Trưởng làng được chọn"));

    // Khách làm Trưởng làng rồi rời phòng: bot giữ chức và chọn thay.
    network.host.set_round(|round| round.mayor = Some(guest));
    network.run(0.3);
    assert!(network.client.sees("Bấm số để truy nã"));
    let Network { host, client } = &mut network;
    host.app.disconnect_client(&mut client.app);
    host.run(5.0);
    assert_eq!(host.round().mayor, Some(guest));
    assert!(host.round().wanted.is_some());
}

#[test]
fn vote_totals_stay_put_once_voting_ends() {
    // Chết lúc truy nã, chết trong đêm, hoặc bot nhường ghế cho người mới vào.
    for at in [DUSK + 40.0, NIGHT] {
        let mut network = two_villagers();
        let (host, others) = seats(&mut network.host);
        let guest = network.you().slot.unwrap();
        let voter = *others.iter().find(|other| other.0 != guest).unwrap();
        network.host.set_clock(DUSK + 1.0);
        let mut votes = [None; SLOTS as usize];
        (votes[voter.0 as usize], votes[guest as usize]) = (Some(guest), Some(host));
        network.host.set_votes(votes);
        network.host.set_clock(at);
        network.run(0.3);
        let before = network.client.round().votes;
        assert_eq!(before.iter().sum::<u8>(), 2);
        network.host.die(voter.1);
        network.run(0.3);
        assert_eq!(network.client.round().votes, before, "giây {at}");
        network.host.set_clock(crate::clock::CYCLE);
        network.host.set_clock(crate::clock::CYCLE + DUSK + 1.0);
        network.run(0.3);
        assert_eq!(network.client.round().votes, [0; SLOTS as usize]);
    }

    let [mut host, client] =
        [Mode::Host, Mode::Join(Room::Lan(Ipv4Addr::LOCALHOST))].map(Game::new);
    host.run(0.5);
    host.order(Order::Ready);
    let mine = seats(&mut host).0;
    host.set_clock(DUSK + VOTE_TIME - 1.0);
    host.set_votes([Some(mine); SLOTS as usize]);
    host.set_clock(DUSK + VOTE_TIME + 1.0);
    let mut network = Network::connect(host, client);
    assert!(network.you().slot.is_some());
    assert_eq!(network.client.round().votes[mine as usize], SLOTS);
}

/// Ván hai người thật đều là dân, hai con sói là bot đứng yên.
fn two_villagers() -> Network {
    cast_two_villagers(Network::new())
}

fn cast_two_villagers(mut network: Network) -> Network {
    network.host.world().write_message(Order::Ready);
    network.run(0.5);
    network.host.freeze_bots();
    let people = [network.host.me(), network.guest()];
    let mut wolves = 2;
    for body in network.host.alive(|_| true) {
        let role = if wolves > 0 && !people.contains(&body) {
            wolves -= 1;
            Role::Wolf
        } else {
            Role::Villager
        };
        network.host.world().entity_mut(body).insert(role);
    }
    network.run(0.1);
    network
}

#[test]
fn only_living_people_are_counted_for_skipping_the_day() {
    let mut network = two_villagers();
    network.host.world().write_message(Order::Ready);
    network.run(0.3);
    assert!(network.client.sees("1/2 người muốn bỏ qua ngày"));
    let host = network.host.me();
    network.host.die(host);
    network.run(0.3);
    assert!(!network.client.sees("người muốn bỏ qua ngày"));
    assert_eq!(
        network.host.app.world().resource::<Clock>().phase(),
        Phase::Day
    );
    network.client.world().write_message(Order::Ready);
    network.run(0.3);
    assert_eq!(
        network.host.app.world().resource::<Clock>().phase(),
        Phase::Dusk
    );
}

#[test]
fn the_dead_may_skip_the_day_once_nobody_real_is_alive() {
    let mut network = two_villagers();
    let (host, guest) = (network.host.me(), network.guest());
    network.host.die(host);
    network.run(0.3);
    assert!(!network.host.reads("bỏ qua ngày"), "khách còn sống");
    network.host.die(guest);
    network.run(0.3);
    assert!(network.host.reads("bỏ qua ngày") && network.client.reads("bỏ qua ngày"));
    network.client.world().write_message(Order::Ready);
    network.run(0.3);
    assert_eq!(
        network.host.app.world().resource::<Clock>().phase(),
        Phase::Dusk
    );
}

#[test]
fn never_getting_in_is_not_called_a_lost_connection() {
    let mut stranger = Game::new(Mode::Join(Room::Lan(Ipv4Addr::LOCALHOST)));
    stranger.run(0.1);
    assert!(stranger.sees("Không vào được phòng") && stranger.sees("cùng phiên bản"));

    let Network {
        mut host,
        mut client,
    } = Network::new();
    host.app.disconnect_client(&mut client.app);
    client.run(0.1);
    assert!(client.sees("Mất kết nối với chủ phòng") && !client.sees("Không vào được phòng"));
}

#[test]
fn refusals_reach_only_the_person_who_pressed() {
    let mut network = Network::new();
    network.host.world().write_message(Order::Ready);
    network.run(0.5);
    network.host.freeze_bots();
    let guest = network.guest();
    network
        .host
        .world()
        .entity_mut(guest)
        .insert(Role::Villager);
    network.client.world().write_message(Order::Skill(0.0));
    network.run(0.3);
    assert!(network.client.sees("Dân làng không có tuyệt chiêu"));
    assert!(!network.host.sees("không có tuyệt chiêu."));
}

#[test]
fn the_guide_switch_stays_on_this_machine() {
    let mut network = Network::new();
    network.host.world().write_message(Order::Ready);
    network.run(0.5);
    let guide = |game: &Game| game.app.world().resource::<Settings>().guide;
    let press = |game: &mut Game| {
        game.key(KeyCode::KeyH, ButtonState::Pressed);
        game.key(KeyCode::KeyH, ButtonState::Released);
    };
    press(&mut network.host);
    network.run(0.3);
    assert!(network.host.sees("Đã tắt hướng dẫn") && !guide(&network.host));
    assert!(!network.client.sees("Đã tắt hướng dẫn") && guide(&network.client));
    press(&mut network.host);
    press(&mut network.client);
    network.run(0.3);
    assert!(network.client.sees("Đã tắt hướng dẫn") && !guide(&network.client));
    assert!(guide(&network.host));
}

#[test]
fn guest_leaving_is_replaced_by_a_bot() {
    let mut network = Network::new();
    network.host.world().write_message(Order::Ready);
    network.run(0.5);
    let guest = network.guest();
    let Network { host, client } = &mut network;
    host.app.disconnect_client(&mut client.app);
    host.run(0.5);
    assert!(host.app.world().get::<Bot>(guest).is_some());
    assert!(host.app.world().get::<Friction>(guest).is_none());
    assert_eq!(host.round().humans, 1);
    assert_eq!(host.round().stage, Stage::Playing);
}

/// Ra rồi vào lại không được xem thêm vai của bot, cũng không được sống lại.
#[test]
fn coming_back_gives_the_same_seat_dead_or_alive() {
    let mut network = Network::new();
    network.host.world().write_message(Order::Ready);
    network.run(0.3);
    let before = network.you();
    let back = |network: Network| {
        let Network {
            mut host,
            mut client,
        } = network;
        host.app.disconnect_client(&mut client.app);
        host.run(0.1);
        Network::connect(host, Game::new(Mode::Join(Room::Lan(Ipv4Addr::LOCALHOST))))
    };
    for _ in 0..4 {
        network = back(network);
        let now = network.you();
        assert_eq!((now.slot, now.role), (before.slot, before.role));
    }
    let guest = network.guest();
    network.host.die(guest);
    network.run(0.1);
    for _ in 0..2 {
        network = back(network);
        assert_eq!(network.you().slot, None);
    }
    network.host.revive(before.slot.unwrap());
    network.run(0.3);
    assert_eq!(network.you().slot, before.slot);
}

#[test]
fn a_newcomer_casts_their_own_vote_and_leaves_it_to_the_bot() {
    let [mut host, client] =
        [Mode::Host, Mode::Join(Room::Lan(Ipv4Addr::LOCALHOST))].map(Game::new);
    host.run(0.5);
    host.order(Order::Ready);
    host.set_clock(DUSK + 5.0);
    let mine = seats(&mut host).0;
    host.set_votes([Some(mine); SLOTS as usize]);
    let mut network = Network::connect(host, client);
    let seat = network.you().slot.unwrap() as usize;
    let mut votes = [Some(mine); SLOTS as usize];
    votes[seat] = None;
    assert_eq!(network.host.votes(), votes);
    assert_eq!(network.you().vote, None);
    assert!(network.client.sees("Bạn chưa bỏ phiếu"));

    let choice = (0..SLOTS).find(|slot| ![mine, seat as u8].contains(slot));
    network
        .client
        .world()
        .write_message(Order::Vote(choice.unwrap()));
    network.run(0.3);
    let Network { host, client } = &mut network;
    host.app.disconnect_client(&mut client.app);
    host.run(0.5);
    votes[seat] = choice;
    assert_eq!(host.votes(), votes, "bot thay giữ lá phiếu");
}

#[test]
fn garbage_input_from_the_network_is_ignored() {
    let mut game = Game::solo(Role::Villager);
    game.freeze_bots();
    let me = game.me();
    game.place(me, Vec2::new(8.0, 8.0));
    for direction in [Vec2::splat(f32::NAN), Vec2::splat(f32::INFINITY)] {
        game.world().write_message(Input {
            direction,
            ..default()
        });
        game.order(Order::Strike(f32::NAN));
        game.order(Order::Vote(200));
        game.order(Order::Haunt(200));
    }
    game.run(0.5);
    assert!(game.at(me).distance(Vec2::new(8.0, 8.0)) < 1.0);
}

#[test]
fn a_hostile_host_never_crashes_a_guest() {
    let mut network = two_villagers();
    network.host.set_clock(DUSK + 1.0);
    network.run(0.2);
    let client = &mut network.client;
    let world = client.world();
    world.write_message(Chat {
        from: Some(200),
        crowd: Crowd::Village,
        text: "x".into(),
    });
    for mut pose in world.query::<&mut Pose>().iter_mut(world) {
        pose.at = Vec3::NAN;
    }
    client.run(0.1);
    for clock in [f32::NAN, f32::INFINITY, 1e30, -1e30] {
        client.set_round(|round| {
            round.clock = clock;
            round.wanted = Some(200);
        });
    }
    client.set_round(|round| {
        round.wanted = None;
        round.tied = vec![200; 2];
    });
    client.world().write_message(You {
        slot: Some(200),
        role: Some(Role::Wolf),
        pack: vec![200, 201],
        vote: Some(200),
        ..default()
    });
    client.run(0.1);
}

/// Mỗi nhân vật còn sống: ghế, dạng, file mô hình và số thực thể con.
fn looks(game: &mut Game) -> Vec<(u8, Form, String, usize)> {
    let world = game.app.world_mut();
    let mut avatars = world.query::<(Entity, &Avatar, &Form)>();
    let mut roots = world.query::<&WorldAssetRoot>();
    let mut children = world.query::<&Children>();
    let mut seen: Vec<_> = avatars
        .iter(world)
        .map(|(entity, avatar, form)| {
            let tree = children.query(world);
            let mut files = roots
                .query(world)
                .iter_many(tree.get(entity).unwrap())
                .flatten()
                .map(|root| root.0.path().unwrap().path().display().to_string())
                .collect::<Vec<_>>();
            assert_eq!(files.len(), 1, "phải có đúng một mô hình: {files:?}");
            let parts = tree.iter_descendants(entity).count();
            (avatar.0, *form, files.remove(0), parts)
        })
        .collect();
    seen.sort_by_key(|look| look.0);
    seen
}

/// Giây thứ mấy của clip mà cái xác duy nhất đang diễn.
fn corpse_clip_time(game: &mut Game) -> f32 {
    let world = game.app.world_mut();
    let corpse = world
        .query_filtered::<Entity, With<Corpse>>()
        .single(world)
        .unwrap();
    let mut children = world.query::<&Children>();
    let mut players = world.query::<&AnimationPlayer>();
    let player = children
        .query(world)
        .iter_descendants(corpse)
        .find_map(|part| players.get(world, part).ok())
        .expect("xác phải có mô hình");
    player.playing_animations().next().unwrap().1.seek_time()
}

#[test]
fn models_follow_the_seat_and_never_tell_who_is_a_wolf() {
    let mut network = Network::with_models();
    network.host.world().write_message(Order::Ready);
    network.run(0.5);
    network.host.freeze_bots();
    let guest = network.guest();
    for body in network.host.alive(|_| true) {
        let role = network.host.get::<Role>(body);
        if body == guest && role == Role::Wolf {
            let other = network.host.alive(innocent)[0];
            network.host.world().entity_mut(other).insert(Role::Wolf);
            network.host.world().entity_mut(body).insert(Role::Villager);
        }
    }
    let by_day = looks(&mut network.client);
    assert_eq!(by_day.len(), SLOTS as usize);
    for (slot, form, file, parts) in &by_day {
        let expected = ["villager.glb", "villager_f.glb"][*slot as usize % 2];
        assert_eq!((*form, file.as_str()), (Form::Human, expected));
        assert!(*parts > 50, "ghế {slot} chưa có hình: {parts}");
        assert_eq!(
            *parts,
            by_day[*slot as usize % 2].3,
            "ghế {slot} khác số bộ phận"
        );
    }

    network.host.set_clock(NIGHT);
    network.run(0.5);
    for game in [&mut network.host, &mut network.client] {
        for (slot, form, file, _) in looks(game) {
            assert_eq!(form == Form::Wolf, file == "wolf.glb", "ghế {slot}: {file}");
        }
    }
    let wolves = |looks: &[(u8, Form, String, usize)]| {
        looks.iter().filter(|look| look.1 == Form::Wolf).count()
    };
    assert_eq!(wolves(&looks(&mut network.host)), 2);
    assert_eq!(wolves(&looks(&mut network.client)), 0, "khách là dân");

    // Sáng ra sói không để lại dấu vết nào trong hình người.
    network.host.set_clock(DAWN + 1.0);
    network.run(0.5);
    assert_eq!(looks(&mut network.client), by_day);
}

/// Mỗi cái bóng: dạng, file mô hình và clip đang diễn.
fn shades(game: &mut Game) -> Vec<(Form, String, Vec<AnimationNodeIndex>)> {
    let world = game.app.world_mut();
    let mut shades = world.query_filtered::<(Entity, &Form), With<Shade>>();
    let mut roots = world.query::<&WorldAssetRoot>();
    let mut children = world.query::<&Children>();
    let mut players = world.query::<&AnimationPlayer>();
    let (roots, tree, players) = (
        roots.query(world),
        children.query(world),
        players.query(world),
    );
    shades
        .iter(world)
        .map(|(shade, form)| {
            let files: Vec<_> = roots
                .iter_many(tree.get(shade).unwrap())
                .flatten()
                .map(|root| root.0.path().unwrap().path().display().to_string())
                .collect();
            let clips = tree
                .iter_descendants(shade)
                .filter_map(|part| players.get(part).ok())
                .flat_map(|player| player.playing_animations().map(|(&clip, _)| clip))
                .collect();
            (*form, files.join(" "), clips)
        })
        .collect()
}

#[test]
fn shades_get_a_body_that_moves_and_never_tells_the_seat() {
    let network = cast_two_villagers(Network::with_models());
    let (mut network, [.., wolf, _]) = set_night_scene(network);
    // Mọi dân làng khác đứng ở xa, nên có cả ghế chẵn lẫn ghế lẻ: hình thật của họ là nam và nữ.
    let people = [network.host.me(), network.guest()];
    let others = network.host.alive(innocent);
    let others = others.into_iter().filter(|body| !people.contains(body));
    for (i, body) in others.enumerate() {
        network
            .host
            .place(body, Vec2::new(15.0, 4.0 + 1.5 * i as f32));
    }
    network.run(0.5);

    let seen = shades(&mut network.client);
    let (people, wolves): (Vec<_>, Vec<_>) = seen.iter().partition(|shade| shade.0 == Form::Human);
    assert!(people.len() >= 4 && !wolves.is_empty(), "{seen:?}");
    for (form, file, clips) in &seen {
        let expected = match form {
            Form::Human => "villager.glb",
            Form::Wolf => "wolf.glb",
        };
        assert_eq!(file, expected);
        assert!(!clips.is_empty(), "bóng {form:?} phải có hoạt cảnh");
    }

    let standing = wolves[0].2.clone();
    for step in 0..30 {
        let at = Vec2::new(-8.0 + 0.1 * step as f32, -1.0);
        network.host.place(wolf, at);
        network.run(1.0 / 60.0);
    }
    let running = shades(&mut network.client);
    let mut wolves = running.iter().filter(|shade| shade.0 == Form::Wolf);
    assert!(
        wolves.any(|shade| shade.2 != standing),
        "bóng sói chạy mà vẫn diễn clip đứng yên"
    );
}

#[test]
fn corpses_fall_once_and_already_lie_down_for_latecomers() {
    let mut network = Network::with_models();
    network.host.world().write_message(Order::Ready);
    network.run(0.5);
    network.host.freeze_bots();
    let guest = network.guest();
    let victim = network.host.alive(innocent);
    let victim = victim.into_iter().find(|&victim| victim != guest).unwrap();
    network.host.world().trigger(Die { victim });
    network.run(0.5);
    // Ai cũng đứng quanh giọt máu thì ai cũng được biết có nó.
    let at = Vec3::new(6.0, 0.02, 6.0);
    for body in network.host.alive(|_| true) {
        network.host.place(body, Vec2::new(8.0, 8.0));
    }
    network.run(0.1);
    let now = network.host.app.world().resource::<Clock>().0;
    network
        .host
        .world()
        .spawn((Replicated, Blood(now), Pose { at, yaw: 0.0 }));
    network.run(0.1);
    let ages_of = |game: &mut Game| {
        let world = game.app.world_mut();
        let mut stains = world.query::<&Stain>();
        let ages: Vec<f32> = stains.iter(world).map(|stain| stain.age).collect();
        ages
    };
    let ages = ages_of(&mut network.client);
    assert!(ages.len() == 2 && ages.iter().all(|age| *age < 5.0));
    let falling = corpse_clip_time(&mut network.client);
    assert!((0.1..1.0).contains(&falling), "phải thấy ngã: {falling}");

    // Người vào sau thay một bot đứng cạnh đó.
    let mut seats = network.host.alive(|_| true).into_iter();
    let seat = seats.find(|&body| network.host.app.world().get::<Human>(body).is_none());
    let seat = seat.unwrap();
    let slot = network.host.get::<Avatar>(seat).0;
    network.host.world().entity_mut(seat).insert(Bot::new(slot));

    let Network { host, .. } = &mut network;
    let mut late = Game::build(Mode::Join(Room::Lan(Ipv4Addr::LOCALHOST)), true);
    late.wait_for_models();
    host.app.connect_client(&mut late.app);
    for _ in 0..30 {
        host.app.update();
        host.app.exchange_with_client(&mut late.app);
        late.app.update();
        host.app.exchange_with_client(&mut late.app);
    }
    let ages = ages_of(&mut late);
    assert!(
        ages.len() == 2 && ages.iter().all(|age| *age > 50.0),
        "{ages:?}"
    );
    let lying = corpse_clip_time(&mut late);
    assert!(lying > 2.4, "người vào sau thấy xác chết lại: {lying}");
}

/// Những tin trò chuyện vừa tới máy này.
fn chats(game: &mut Game) -> Vec<(Crowd, String)> {
    let mut messages = game.world().resource_mut::<Messages<Chat>>();
    messages
        .drain()
        .map(|chat| (chat.crowd, chat.text))
        .collect()
}

fn say(text: &str, to: Crowd) -> Say {
    let text = text.into();
    Say { text, to }
}

/// Cả hai người cùng nói, rồi ai đọc được gì: (chủ phòng, khách).
fn talk(network: &mut Network) -> [Vec<(Crowd, String)>; 2] {
    // Chờ hết giới hạn tốc độ gửi của lần trước.
    network.run(1.6);
    for (game, text) in [(&mut network.host, "chủ"), (&mut network.client, "khách")] {
        chats(game);
        game.world().write_message(say(text, Crowd::Village));
    }
    let mut heard = [vec![], vec![]];
    for _ in 0..6 {
        network.run(1.0 / 60.0);
        heard[0].extend(chats(&mut network.host));
        heard[1].extend(chats(&mut network.client));
    }
    heard
}

#[test]
fn chat_reaches_only_the_machines_allowed_to_read_it() {
    let said = |crowd, text: &str| (crowd, text.to_string());
    let mut network = two_villagers();
    let (host, guest) = (network.host.me(), network.guest());
    let both = || vec![said(Crowd::Village, "chủ"), said(Crowd::Village, "khách")];
    assert_eq!(talk(&mut network), [both(), both()], "ban ngày");

    network.host.set_clock(NIGHT);
    assert_eq!(talk(&mut network), [vec![], vec![]], "dân nói ban đêm");
    assert!(network.client.sees("Ban đêm phải im lặng"));

    network.host.world().entity_mut(guest).insert(Role::Wolf);
    let pack = vec![said(Crowd::Pack, "khách")];
    assert_eq!(
        talk(&mut network),
        [vec![], pack],
        "sói nói, dân không nghe"
    );
    network
        .host
        .world()
        .entity_mut(guest)
        .insert(Role::Villager);

    network.host.set_clock(1.0);
    network.host.die(host);
    let [dead, living] = talk(&mut network);
    assert_eq!(living, [said(Crowd::Village, "khách")]);
    assert_eq!(
        dead,
        [said(Crowd::Dead, "chủ"), said(Crowd::Village, "khách")]
    );

    network.host.die(guest);
    let ghosts = vec![said(Crowd::Dead, "chủ"), said(Crowd::Dead, "khách")];
    assert_eq!(talk(&mut network), [ghosts.clone(), ghosts]);
}

#[test]
fn words_meant_for_the_pack_or_the_dead_never_reach_the_village() {
    let mut network = two_villagers();
    // Tin gõ lúc đêm hoặc lúc còn chết, tới nơi thì trời đã sáng hoặc đã được cứu sống.
    for to in [Crowd::Pack, Crowd::Dead] {
        chats(&mut network.host);
        network.client.world().write_message(say("cắn Đỏ", to));
        network.run(0.1);
        assert!(chats(&mut network.host).is_empty());
        assert!(network.client.sees("Tin chưa gửi") && !network.host.sees("Tin chưa gửi"));
    }

    // Mở ô lúc đêm, trời sáng rồi mới bấm Enter.
    let guest = network.guest();
    network.host.world().entity_mut(guest).insert(Role::Wolf);
    network.host.set_clock(DAWN - 1.0);
    network.run(0.2);
    network.client.tap(KeyCode::KeyC);
    network.run(0.1);
    assert!(network.client.sees("Chỉ nói với bầy sói"));
    network.host.set_clock(DAWN + 5.0);
    network.run(0.2);
    assert!(network.client.sees("Chỉ nói với bầy sói"));
    let world = network.client.world();
    let mut entries = world.query::<&mut EditableText>();
    let mut entry = entries.single_mut(world).unwrap();
    // Test không có bộ dàn chữ để nhận phím gõ.
    *entry = EditableText::new("cắn Đỏ");
    network.run(0.1);
    // Bấm lỡ hai lần cũng không được gửi.
    network.client.tap(KeyCode::Enter);
    network.client.tap(KeyCode::Enter);
    network.run(0.3);
    assert!(!network.host.sees("cắn Đỏ"));
    // Chữ vẫn còn: mở lại thì thấy ai sẽ đọc, muốn gửi thì gửi.
    network.client.tap(KeyCode::KeyC);
    network.run(0.1);
    assert!(network.client.reads("Nói với cả làng"));
    network.client.tap(KeyCode::Enter);
    network.run(0.3);
    assert!(network.host.sees("cắn Đỏ"));
}

#[test]
fn chat_floods_are_stopped_and_only_the_sender_is_told() {
    let mut network = two_villagers();
    for i in 0..10 {
        network
            .client
            .world()
            .write_message(say(&format!("tin {i}"), Crowd::Village));
    }
    chats(&mut network.host);
    let mut heard = vec![];
    for _ in 0..6 {
        network.run(1.0 / 60.0);
        heard.extend(chats(&mut network.host));
    }
    assert_eq!(heard.len(), 3);
    assert!(network.client.sees("nhắn nhanh quá") && !network.host.sees("nhắn nhanh quá"));
}

#[test]
fn typing_never_plays_the_game() {
    let mut network = two_villagers();
    network.host.set_clock(DUSK + 1.0);
    let me = network.host.me();
    let host = &mut network.host;
    host.place(me, Vec2::new(6.0, 6.0));
    host.key(KeyCode::KeyW, ButtonState::Pressed);
    host.run(0.2);
    host.tap(KeyCode::KeyC);
    let typing = |game: &Game| game.app.world().resource::<InputFocus>().get().is_some();
    assert!(typing(host) && host.reads("Nói với cả làng"));
    host.run(0.5);
    let before = host.at(me);
    let guide = host.app.world().resource::<Settings>().guide;
    for key in [KeyCode::KeyW, KeyCode::KeyH, KeyCode::KeyE, KeyCode::Digit3] {
        host.key(key, ButtonState::Pressed);
        host.run(0.1);
    }
    assert!(host.at(me).distance(before) < 0.1, "đang gõ mà vẫn đi");
    assert_eq!(host.app.world().resource::<Settings>().guide, guide);
    assert_eq!(host.votes(), [None; SLOTS as usize]);
    assert!(host.get::<Status>(me).tool_ready);

    let mut inputs = host.app.world_mut().query::<&mut EditableText>();
    let mut input = inputs.single_mut(host.app.world_mut()).unwrap();
    input.editor_mut().set_text("Đỏ là sói, tin tôi đi");
    host.tap(KeyCode::Enter);
    network.run(0.2);
    assert!(!typing(&network.host));
    for game in [&mut network.host, &mut network.client] {
        assert!(game.reads(": Đỏ là sói, tin tôi đi"));
    }

    // Esc chỉ bỏ chữ đang gõ: không thả chuột, không mở Cài đặt.
    network.host.tap(KeyCode::KeyC);
    network.host.tap(KeyCode::Escape);
    assert!(!typing(&network.host) && network.host.open() == Open::Nothing);
    let window = network.host.window;
    let cursor = network.host.app.world().get::<CursorOptions>(window);
    assert_eq!(cursor.unwrap().grab_mode, CursorGrabMode::Locked);

    let mut solo = Game::solo(Role::Villager);
    solo.tap(KeyCode::KeyC);
    assert!(!typing(&solo) && !solo.reads("trò chuyện"));
}
