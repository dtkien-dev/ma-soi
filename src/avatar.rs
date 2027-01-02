//! Nhân vật: thân vật lý trên server, mô hình và hoạt ảnh trên mọi máy.

use std::{collections::HashMap, f32::consts::PI, time::Duration};

use avian3d::prelude::*;
use bevy::{
    asset::AssetLoadFailedEvent,
    gltf::{Gltf, GltfMaterialName},
    light::NotShadowCaster,
    prelude::*,
    world_serialization::WorldInstanceReady,
};
use bevy_tnua::{
    builtins::{
        TnuaBuiltinDash, TnuaBuiltinDashConfig, TnuaBuiltinJump, TnuaBuiltinJumpConfig,
        TnuaBuiltinWalk, TnuaBuiltinWalkConfig,
    },
    prelude::*,
};
use bevy_tnua_avian3d::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    blood::{Kind, Stain},
    combat::washed,
    net::{Mode, News, Server, authority},
    round::{Round, SLOTS},
    sound::{Noise, Sound},
};

/// Tốc độ (m/s) khi `desired_motion` dài bằng 1.
pub const WALK_SPEED: f32 = 5.0;
const POUNCE_DISTANCE: f32 = 4.5;
const POUNCE_SPEED: f32 = 16.0;
pub const NOWHERE: Vec3 = Vec3::new(0.0, -1000.0, 0.0);
/// Ghế của `Shade`.
const NOBODY: u8 = SLOTS;

/// Số ghế của nhân vật, quyết định màu áo và tên gọi.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[require(Pose, Form, Aura, Gait, Doll, Transform, Visibility)]
pub struct Avatar(pub u8);

/// Vị trí server gửi cho các máy khác.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub at: Vec3,
    pub yaw: f32,
}

/// Dưới lòng đất: chưa biết ở đâu thì không được hiện ra giữa làng.
impl Default for Pose {
    fn default() -> Self {
        Self {
            at: NOWHERE,
            yaw: 0.0,
        }
    }
}

/// Máy khách không nhận `Form` của người mà nó không được biết, xem `sight.rs`.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum Form {
    #[default]
    Human,
    Wolf,
}

/// Quầng sáng ai cũng thấy khi dùng tuyệt chiêu.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum Aura {
    #[default]
    None,
    Vision,
    Rally,
}

#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[require(Pose, Doll, Transform, Visibility)]
pub struct Corpse(pub u8);

/// Hình của một người hoặc một con sói mà máy khách không được biết là ai, xem `sight.rs`. Chỉ máy khách
/// mới vẽ nó.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug)]
#[require(Pose, Form, Aura)]
pub struct Shade;

/// Vết máu sói để lại sau khi cắn, và giờ của ván lúc nó rơi: máy khách có thể tới gần mới thấy.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug)]
#[require(Pose, Transform, Visibility)]
pub struct Blood(pub f32);

#[derive(Component)]
struct AuraLight;

/// Mô hình đang mặc. Con của nhân vật chỉ có đúng một mô hình theo `Form`, nên ở dạng người máy
/// khách không có gì để phân biệt sói với dân.
#[derive(Component, Default)]
struct Doll {
    form: Option<Form>,
    root: Option<Entity>,
    player: Option<Entity>,
    clip: &'static str,
    /// Xác đã nằm sẵn từ trước khi máy này thấy, không diễn lại cảnh ngã.
    settled: bool,
}

/// Chuyển động suy ra từ hình đang hiển thị nên client không cần nhận thêm gì.
#[derive(Component, Default)]
struct Gait {
    last: Vec3,
    speed: f32,
    /// Còn được coi là đang bay trong bao lâu.
    air: f32,
    act: Option<Act>,
    /// Cú đấm kế tiếp dùng tay phải.
    right: bool,
}

/// Động tác diễn một lần rồi thôi.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Act {
    clip: &'static str,
    rate: f32,
    left: f32,
    /// Bắt đầu từ giây này của clip.
    from: f32,
}

impl Act {
    // Đòn có hiệu lực ngay khi bấm nên bỏ đoạn tay còn đứng yên ở đầu clip.
    // Diễn lâu hơn lúc khựng một chút, nếu không giữa hai cú liền nhau chen vào dáng đứng và tay vươn chậm.
    const JAB: Self = Self {
        from: 0.1,
        ..Self::new("Punch_Jab", 1.5, 0.55)
    };
    const CROSS: Self = Self {
        from: 0.17,
        ..Self::new("Punch_Cross", 1.8, 0.55)
    };
    const FLINCH: Self = Self::new("Hit_Chest", 1.0, 0.33);
    const POUNCE: Self = Self::new("Attack", 1.6, 0.55);
    const WOLF_FLINCH: Self = Self::new("Idle_HitReact_Left", 1.0, 0.5);

    const fn new(clip: &'static str, rate: f32, left: f32) -> Self {
        Self {
            clip,
            rate,
            left,
            from: 0.0,
        }
    }
}

const FILES: [&str; 3] = ["villager.glb", "villager_f.glb", "wolf.glb"];
/// Các clip bước chân. Trong file, chân trái và chân phải của chúng chạm đất cùng một nhịp.
const STRIDES: [&str; 3] = ["Walk_Loop", "Jog_Fwd_Loop", "Sprint_Loop"];
const DEATH: &str = "Death01";
const HEAD: &str = "Head";
const FADE: Duration = Duration::from_millis(150);
/// Cú đấm nhanh hơn `FADE` nên phải vào nhanh, nếu không tay chưa kịp vươn đã thu về.
const SNAP: Duration = Duration::from_millis(50);

/// Vị trí trong `FILES`. Hình người chỉ phụ thuộc ghế, nếu phụ thuộc vai thì sẽ lộ sói.
fn model(slot: u8, form: Form) -> usize {
    match form {
        Form::Human => slot as usize % 2,
        Form::Wolf => 2,
    }
}

type Owner = AnyOf<(&'static Avatar, &'static Corpse, &'static Shade)>;

/// Ghế của nhân vật hoặc cái xác, và đã chết chưa.
fn seat(owner: (Option<&Avatar>, Option<&Corpse>, Option<&Shade>)) -> (u8, bool) {
    match owner {
        (Some(avatar), ..) => (avatar.0, false),
        (None, Some(corpse), _) => (corpse.0, true),
        _ => (NOBODY, false),
    }
}

#[derive(Default)]
struct Model {
    file: Handle<Gltf>,
    graph: Handle<AnimationGraph>,
    /// Kèm thời lượng (giây) để đổi clip mà vẫn giữ nhịp chân.
    clips: HashMap<Box<str>, (AnimationNodeIndex, f32)>,
}

/// Mô hình và vật liệu dùng chung cho mọi nhân vật.
#[derive(Resource)]
struct Wardrobe {
    models: [Model; FILES.len()],
    /// Vật liệu đã nhuộm theo ghế và tên vật liệu trong file.
    dyed: HashMap<(u8, String), Handle<StandardMaterial>>,
    fur: Handle<StandardMaterial>,
    glow: Handle<StandardMaterial>,
    eye: Handle<Mesh>,
}

#[derive(PhysicsLayer, Clone, Copy, Default)]
pub enum Layer {
    #[default]
    World,
    Wolf,
    Villager,
    /// Cửa chặn sói ở cả hai phía, chặn dân ở phía trong, xem `keep_inside`.
    Door,
}

#[derive(TnuaScheme)]
#[scheme(basis = TnuaBuiltinWalk)]
pub enum Controls {
    Jump(TnuaBuiltinJump),
    Pounce(TnuaBuiltinDash),
}

/// Áo của `Shade`. Ngả nâu để bù ánh đêm xanh: xám đều thì đêm xuống trông như áo của Lam.
const SHADOW: Color = Color::srgb(0.34, 0.28, 0.2);

const COLORS: [(&str, Color); SLOTS as usize] = [
    ("Đỏ", Color::srgb(0.75, 0.15, 0.13)),
    ("Cam", Color::srgb(0.95, 0.5, 0.1)),
    ("Vàng", Color::srgb(0.95, 0.85, 0.2)),
    ("Lục", Color::srgb(0.15, 0.55, 0.2)),
    ("Lam", Color::srgb(0.15, 0.35, 0.8)),
    ("Tím", Color::srgb(0.45, 0.15, 0.65)),
    ("Hồng", Color::srgb(0.98, 0.55, 0.75)),
    ("Trắng", Color::srgb(0.93, 0.93, 0.93)),
];

/// Số ghế có thể do chủ phòng gửi bậy, không được làm sập máy khách.
pub fn name(slot: u8) -> &'static str {
    COLORS.get(slot as usize).map_or("?", |look| look.0)
}

pub fn color(slot: u8) -> Color {
    COLORS[slot as usize].1
}

/// Màu tóc và độ sẫm của da theo ghế, cho dễ nhận mặt. Như màu áo, không nói gì về vai.
const LOOKS: [(Color, Color); SLOTS as usize] = [
    (Color::srgb(0.3, 0.17, 0.1), Color::srgb(1.0, 0.95, 0.92)),
    (Color::srgb(0.62, 0.25, 0.1), Color::WHITE),
    (Color::srgb(0.13, 0.11, 0.11), Color::srgb(0.8, 0.7, 0.62)),
    (Color::srgb(0.85, 0.66, 0.36), Color::WHITE),
    (Color::srgb(0.66, 0.46, 0.24), Color::WHITE),
    (Color::srgb(0.12, 0.1, 0.12), Color::srgb(0.62, 0.5, 0.43)),
    (Color::srgb(0.68, 0.67, 0.66), Color::srgb(0.92, 0.84, 0.78)),
    (Color::srgb(0.4, 0.22, 0.13), Color::srgb(0.86, 0.76, 0.68)),
];

/// Màu nhuộm cho vật liệu này của người; `None` thì để nguyên như trong file.
fn dye(slot: u8, material: &str) -> Option<Color> {
    // Bóng của ai cũng như nhau, không thì màu tóc và màu da mách tên họ.
    let (shirt, hair, skin) = match LOOKS.get(slot as usize) {
        Some(&(hair, skin)) => (color(slot), hair, skin),
        None => (
            SHADOW,
            Color::srgb(0.2, 0.19, 0.19),
            Color::srgb(0.62, 0.55, 0.5),
        ),
    };
    match material {
        "Shirt" => Some(shirt),
        "Hair" => Some(hair),
        "Skin" => Some(skin),
        _ => None,
    }
}

pub fn plugin(app: &mut App) {
    app.add_plugins((
        TnuaControllerPlugin::<Controls>::new(FixedUpdate),
        TnuaAvian3dPlugin::new(FixedUpdate),
    ))
    .add_systems(Update, publish.in_set(Server::Judge))
    .add_systems(
        Update,
        (
            (take_shape, glide, sink).chain().run_if(not(authority)),
            dress,
            dress_marks,
            change_look.run_if(resource_exists::<Wardrobe>),
            (shine, animate),
        )
            .chain()
            .after(Server::Judge)
            .run_if(|mode: Res<Mode>| *mode != Mode::Menu),
    )
    // Test chạy không có bộ nạp glTF.
    .add_systems(Startup, load.run_if(resource_exists::<Assets<Gltf>>))
    .add_systems(
        Update,
        report_missing::<Gltf>.run_if(resource_exists::<Wardrobe>),
    )
    .add_observer(rig);
}

fn load(
    server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    commands.insert_resource(Wardrobe {
        models: FILES.map(|file| Model {
            file: server.load(file),
            ..default()
        }),
        dyed: default(),
        // Màu lông nằm sẵn trong đỉnh của mô hình.
        fur: materials.add(StandardMaterial {
            perceptual_roughness: 0.62,
            // Búi lông là phiến mỏng, thấy cả mặt sau; không lật normal để mặt sau khỏi đen.
            cull_mode: None,
            ..default()
        }),
        glow: materials.add(StandardMaterial {
            // Sáng hơn nữa thì quầng ở mức Đẹp làm mắt dễ thấy từ xa hơn các mức khác.
            emissive: LinearRgba::rgb(4.0, 0.4, 0.08),
            ..default()
        }),
        // Xương trong file sói phóng to 50 lần nên con ngươi này rộng 8 cm khi hiện ra.
        eye: meshes.add(Sphere::new(0.0008)),
    });
}

/// Báo cả trên màn hình, vì bản đóng gói không có cửa sổ dòng lệnh để đọc lỗi.
pub fn report_missing<A: Asset>(
    mut failures: MessageReader<AssetLoadFailedEvent<A>>,
    mut news: MessageWriter<News>,
) {
    for failure in failures.read() {
        error!("Không nạp được {}: {}", failure.path, failure.error);
        news.write(News(format!(
            "Thiếu hoặc hỏng file assets/{}, một số hình hoặc chữ sẽ hiện sai.",
            failure.path
        )));
    }
}

/// `barred`: cửa cũng chặn người này.
pub fn villager_layers(barred: bool) -> CollisionLayers {
    if barred {
        CollisionLayers::new(Layer::Villager, [Layer::World, Layer::Door])
    } else {
        CollisionLayers::new(Layer::Villager, Layer::World)
    }
}

/// Thân vật lý, chỉ server có.
pub fn body(configs: &mut Assets<ControlsConfig>, wolf: bool) -> impl Bundle {
    // Mọi người đi xuyên qua nhau, nếu không va chạm sẽ làm lộ ai là sói.
    let layers = if wolf {
        CollisionLayers::new(Layer::Wolf, [Layer::World, Layer::Door])
    } else {
        villager_layers(false)
    };
    (
        RigidBody::Dynamic,
        Collider::capsule(0.35, 1.1),
        layers,
        // Tnua xoay nhân vật quanh trục Y nên chỉ khóa hai trục còn lại.
        LockedAxes::new().lock_rotation_x().lock_rotation_z(),
        // Vật lý chạy theo nhịp cố định; nội suy để hình không giật.
        TransformInterpolation,
        TnuaController::<Controls>::default(),
        TnuaConfig::<Controls>(configs.add(ControlsConfig {
            basis: TnuaBuiltinWalkConfig {
                speed: WALK_SPEED,
                // Phải lớn hơn nửa chiều cao capsule (0.9).
                float_height: 1.0,
                cling_distance: 0.3,
                max_slope: 45_f32.to_radians(),
                ..default()
            },
            jump: TnuaBuiltinJumpConfig {
                height: 1.3,
                ..default()
            },
            pounce: TnuaBuiltinDashConfig {
                speed: POUNCE_SPEED,
                horizontal_distance: POUNCE_DISTANCE,
                brake_to_speed: 2.0,
                ..default()
            },
        })),
        TnuaAvian3dSensorShape(Collider::cylinder(0.33, 0.0)),
    )
}

fn publish(mut avatars: Query<(&Transform, &mut Pose), With<Avatar>>) {
    for (body, mut pose) in &mut avatars {
        let yaw = body.rotation.to_euler(EulerRot::YXZ).0;
        pose.set_if_neq(Pose {
            at: body.translation,
            yaw,
        });
    }
}

/// Client trượt hình về vị trí mới nhất nhận được thay vì nhảy từng nấc.
// shortcut: client không tự dự đoán nên thấy mình di chuyển trễ một vòng mạng; mượt trong LAN,
// khi chơi qua Internet trễ trên khoảng 100 ms thì cần prediction (ví dụ `lightyear`).
fn glide(time: Res<Time>, mut avatars: Query<(&Pose, &mut Transform), With<Gait>>) {
    let blend = 1.0 - (-18.0 * time.delta_secs()).exp();
    // Chỗ đứng NaN làm sập phép dò tường của camera.
    let finite = |pose: &Pose| pose.at.is_finite() && pose.yaw.is_finite();
    for (pose, mut body) in avatars.iter_mut().filter(|(pose, _)| finite(pose)) {
        let facing = Quat::from_rotation_y(pose.yaw);
        if body.translation.distance(pose.at) > 3.0 {
            body.translation = pose.at;
            body.rotation = facing;
        } else {
            body.translation = body.translation.lerp(pose.at, blend);
            body.rotation = body.rotation.slerp(facing, blend);
        }
    }
}

fn take_shape(mut commands: Commands, shades: Query<(Entity, &Pose), Added<Shade>>) {
    for (entity, pose) in &shades {
        commands.entity(entity).insert((
            Gait::default(),
            Doll::default(),
            Transform::from_translation(pose.at),
            Visibility::default(),
        ));
    }
}

/// Server thôi cho biết người này ở đâu.
fn sink(mut unknown: Query<&mut Transform, (With<Gait>, Without<Pose>)>) {
    for mut body in &mut unknown {
        if body.translation != NOWHERE {
            body.translation = NOWHERE;
        }
    }
}

fn dress(
    mut commands: Commands,
    avatars: Query<Entity, Added<Gait>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for entity in &avatars {
        commands.entity(entity).with_child((
            AuraLight,
            PointLight {
                range: 12.0,
                ..default()
            },
            // Đốm sáng ngay nguồn đèn, để ở mức Đẹp có chỗ mà tỏa quầng.
            Mesh3d(meshes.add(Sphere::new(0.06))),
            MeshMaterial3d(materials.add(StandardMaterial::default())),
            NotShadowCaster,
            Transform::from_xyz(0.0, 1.4, 0.0),
            Visibility::Hidden,
        ));
    }
}

type NewMark = Or<(Added<Corpse>, Added<Blood>)>;

fn dress_marks(
    mut commands: Commands,
    mut marks: Query<(Entity, &Pose, Option<&mut Doll>, Option<&Blood>), NewMark>,
    mut fallen: RemovedComponents<Avatar>,
    rounds: Query<Ref<Round>>,
) {
    // Người vừa chết biến mất cùng lúc xác hiện ra; người mới vào phòng thì chỉ thấy xác.
    let just_died = fallen.read().count() > 0;
    let joining = rounds.iter().any(|round| round.is_added());
    let now = rounds.iter().next().map_or(0.0, |round| round.clock);
    for (entity, pose, doll, blood) in &mut marks {
        commands.entity(entity).insert(
            Transform::from_translation(pose.at).with_rotation(Quat::from_rotation_y(pose.yaw)),
        );
        // Máu nằm cách đất 3 cm, cao hơn lối đá và sàn nhà để không nhấp nháy.
        let (stain, place) = if let Some(mut doll) = doll {
            doll.settled = !just_died;
            let stain = if just_died {
                Stain::fresh(Kind::Pool)
            } else {
                Stain::dry(Kind::Pool)
            };
            // Người ngã ngửa nên thân nằm phía sau chỗ đứng.
            (stain, Vec3::new(0.0, 0.03 - pose.at.y, 0.9))
        } else {
            let kind = if washed(pose.at) {
                Kind::Washed
            } else {
                Kind::Trail
            };
            // Thấy vết máu cùng lúc với cả ván tức là vừa vào phòng, máu đã có từ trước.
            let mut stain = Stain::dry(kind);
            if !joining {
                let age = blood.map_or(0.0, |blood| now - blood.0);
                stain.age = age.clamp(0.0, stain.age);
            }
            (stain, Vec3::Y * (0.031 - pose.at.y))
        };
        let place = Transform::from_translation(place);
        commands.entity(entity).with_child((stain, place));
    }
}

/// Mặc đúng một mô hình theo ghế và `Form`; file chưa nạp xong thì thử lại ở khung hình sau.
fn change_look(
    wardrobe: Res<Wardrobe>,
    gltfs: Res<Assets<Gltf>>,
    mut dolls: Query<(Entity, &mut Doll, Owner, Option<&Form>)>,
    mut commands: Commands,
) {
    for (entity, mut doll, owner, form) in &mut dolls {
        // Xác không có `Form`: sói chết giữa đêm cũng nằm lại trong hình người.
        let (slot, dead) = seat(owner);
        // Người đang bị giấu thì giữ nguyên bộ cũ.
        let hidden = form.is_none() && !dead;
        let form = form.copied().unwrap_or_default();
        if hidden || doll.form == Some(form) {
            continue;
        }
        let Some(scene) = gltfs
            .get(&wardrobe.models[model(slot, form)].file)
            .and_then(|gltf| gltf.scenes.first())
        else {
            continue;
        };
        if let Some(old) = doll.root {
            commands.entity(old).try_despawn();
        }
        // Tâm thân cách đất 1,0; xác thì 0,15, kê thêm một chút để lưng không lún.
        let feet = if dead { -0.08 } else { -1.0 };
        let root = commands
            .spawn((
                WorldAssetRoot(scene.clone()),
                Transform::from_xyz(0.0, feet, 0.0).with_rotation(Quat::from_rotation_y(PI)),
                ChildOf(entity),
            ))
            .id();
        doll.form = Some(form);
        doll.root = Some(root);
        doll.player = None;
    }
}

/// Sơn màu và gắn hoạt ảnh ngay khi mô hình vừa hiện, để không lộ tư thế gốc dang tay.
fn rig(
    ready: On<WorldInstanceReady>,
    mut wardrobe: ResMut<Wardrobe>,
    gltfs: Res<Assets<Gltf>>,
    clips: Res<Assets<AnimationClip>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    owners: Query<&ChildOf>,
    mut dolls: Query<(&mut Doll, Owner)>,
    children: Query<&Children>,
    paints: Query<(&GltfMaterialName, &MeshMaterial3d<StandardMaterial>)>,
    names: Query<&Name>,
    mut players: Query<&mut AnimationPlayer>,
    mut commands: Commands,
) {
    let Ok((mut doll, owner)) = owners
        .get(ready.entity)
        .and_then(|owner| dolls.get_mut(owner.parent()))
    else {
        return;
    };
    let (slot, dead) = seat(owner);
    let form = doll.form.unwrap_or_default();
    let Wardrobe {
        models,
        dyed,
        fur,
        glow,
        eye,
    } = &mut *wardrobe;
    let model = &mut models[model(slot, form)];
    if model.clips.is_empty()
        && let Some(gltf) = gltfs.get(&model.file)
    {
        let mut graph = AnimationGraph::new();
        for (name, clip) in &gltf.named_animations {
            let node = graph.add_clip(clip.clone(), 1.0, graph.root);
            let length = clips.get(clip).map_or(1.0, AnimationClip::duration);
            model.clips.insert(name.clone(), (node, length));
        }
        model.graph = graphs.add(graph);
    }

    for part in children.iter_descendants(ready.entity) {
        if let Ok((name, paint)) = paints.get(part) {
            let paint = match (form, dye(slot, &name.0)) {
                (Form::Human, Some(base_color)) => {
                    dyed.entry((slot, name.0.clone())).or_insert_with(|| {
                        let plain = materials.get(&paint.0).cloned().unwrap_or_default();
                        materials.add(StandardMaterial {
                            base_color,
                            ..plain
                        })
                    })
                }
                (Form::Wolf, _) if name.0.starts_with("Main") => &*fur,
                _ => continue,
            };
            commands.entity(part).insert(MeshMaterial3d(paint.clone()));
        }
        // Mắt trong file quá nhỏ để thấy từ xa, mà mắt sáng là dấu hiệu nhận ra sói trong đêm.
        if form == Form::Wolf && names.get(part).is_ok_and(|name| name.as_str() == HEAD) {
            for x in [-0.0023, 0.0023] {
                commands.entity(part).with_child((
                    Mesh3d(eye.clone()),
                    MeshMaterial3d(glow.clone()),
                    // Mắt xếch: dẹt lại và chúi về phía mũi.
                    Transform::from_xyz(x, 0.0016, 0.0018)
                        .with_rotation(Quat::from_rotation_x(0.45))
                        .with_scale(Vec3::new(0.7, 0.72, 1.25)),
                ));
            }
        }
        if let Ok(mut player) = players.get_mut(part) {
            let clip = if dead {
                DEATH
            } else {
                gait(form, 0.0, false).0
            };
            let mut transitions = AnimationTransitions::new();
            if let Some(&(node, _)) = model.clips.get(clip) {
                let playing = transitions.play(&mut player, node, Duration::ZERO);
                if !dead {
                    playing.repeat();
                } else if doll.settled {
                    // Quá thời lượng clip nên dừng ở tư thế cuối.
                    playing.seek_to(60.0);
                }
            }
            doll.clip = clip;
            doll.player = Some(part);
            commands
                .entity(part)
                .insert((AnimationGraphHandle(model.graph.clone()), transitions));
        }
    }
}

fn shine(
    avatars: Query<(&Aura, &Children)>,
    mut lights: Query<
        (
            &mut Visibility,
            &mut PointLight,
            &MeshMaterial3d<StandardMaterial>,
        ),
        With<AuraLight>,
    >,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (aura, children) in &avatars {
        for &child in children {
            let Ok((mut visibility, mut light, orb)) = lights.get_mut(child) else {
                continue;
            };
            let color = match aura {
                Aura::None => {
                    visibility.set_if_neq(Visibility::Hidden);
                    continue;
                }
                Aura::Vision => Color::srgb(0.6, 0.3, 1.0),
                Aura::Rally => Color::srgb(1.0, 0.75, 0.2),
            };
            if light.color != color {
                light.color = color;
                if let Some(mut orb) = materials.get_mut(&orb.0) {
                    orb.emissive = LinearRgba::from(color) * 5.0;
                }
            }
            visibility.set_if_neq(Visibility::Inherited);
        }
    }
}

/// Clip di chuyển và tốc độ phát để bàn chân bám đất ở vận tốc `speed` (m/s).
fn gait(form: Form, speed: f32, airborne: bool) -> (&'static str, f32) {
    // Số chia là vận tốc bàn chân trong clip khi phát ở tốc độ gốc.
    match form {
        Form::Human if airborne => ("Jump_Loop", 1.0),
        Form::Human if speed < 0.3 => ("Idle_Loop", 1.0),
        Form::Human if speed < 3.0 => ("Walk_Loop", speed),
        Form::Human if speed < 7.5 => ("Jog_Fwd_Loop", speed / 6.1),
        Form::Human => ("Sprint_Loop", speed / 9.1),
        Form::Wolf if airborne => ("Gallop_Jump", 1.0),
        Form::Wolf if speed < 0.3 => ("Idle", 1.0),
        Form::Wolf if speed < 3.0 => ("Walk", speed / 1.2),
        Form::Wolf => ("Gallop", speed / 4.6),
    }
}

/// Đòn đánh suy từ tiếng động mọi máy đều nghe, nên hình không lộ gì hơn tiếng.
fn animate(
    time: Res<Time>,
    mut sounds: MessageReader<Sound>,
    wardrobe: Option<Res<Wardrobe>>,
    mut avatars: Query<(Owner, &Pose, &Transform, &Form, &mut Gait, &mut Doll)>,
    mut players: Query<(&mut AnimationPlayer, &mut AnimationTransitions)>,
) {
    for sound in sounds.read() {
        let Some(at) = sound.at else { continue };
        // Người gây ra tiếng động đứng ngay tại đó; xa hơn thì là tiếng của người vừa chết.
        let nearest = avatars
            .iter_mut()
            .filter(|(_, _, _, form, ..)| match sound.noise {
                Noise::Punch => **form == Form::Human,
                Noise::Growl => **form == Form::Wolf,
                Noise::Hurt => true,
                _ => false,
            })
            .map(|(_, pose, _, form, gait, _)| (pose.at.distance(at), form, gait))
            .filter(|(distance, ..)| *distance < 0.7)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, form, mut gait)) = nearest else {
            continue;
        };
        gait.act = Some(match (sound.noise, gait.act) {
            // Hai cú liền nhau phải khác clip thì cú sau mới được diễn từ đầu.
            (Noise::Punch, _) => {
                gait.right = !gait.right;
                if gait.right { Act::JAB } else { Act::CROSS }
            }
            (Noise::Growl, _) => Act::POUNCE,
            // Đang ra đòn thì không khựng lại, nếu không đánh nhầm sẽ không thấy cú đấm.
            (_, Some(act)) => act,
            _ if *form == Form::Wolf => Act::WOLF_FLINCH,
            _ => Act::FLINCH,
        });
    }

    let delta = time.delta_secs().max(1e-4);
    for (owner, _, body, form, mut state, mut doll) in &mut avatars {
        let moved = body.translation - state.last;
        state.last = body.translation;
        // Xa hơn thế là dịch chuyển tức thời, không phải chạy.
        if moved.length() < 3.0 {
            let speed = moved.xz().length() / delta;
            state.speed += (speed - state.speed) * (12.0 * delta).min(1.0);
            // Đâm vào tường thân nảy lên xuống hơn 1 m/s một chút, chưa phải là nhảy.
            state.air = if moved.y.abs() / delta > 2.0 {
                0.2
            } else {
                state.air - delta
            };
        }
        if let Some(act) = &mut state.act {
            act.left -= delta;
            if act.left <= 0.0 {
                state.act = None;
            }
        }
        let (clip, rate) = state.act.map_or_else(
            || gait(*form, state.speed, state.air > 0.0),
            |act| (act.clip, act.rate),
        );
        let Some((mut player, mut transitions)) =
            doll.player.and_then(|player| players.get_mut(player).ok())
        else {
            continue;
        };
        let Some(clips) = wardrobe
            .as_ref()
            .map(|wardrobe| &wardrobe.models[model(seat(owner).0, *form)].clips)
        else {
            continue;
        };
        let Some(&(node, length)) = clips.get(clip) else {
            continue;
        };
        if doll.clip != clip {
            // Các clip đi và chạy bước cùng nhịp: vào đúng chỗ chân đang bước, nếu không mỗi lần
            // đổi tốc độ hay đổi hướng chân lại giật về đầu clip.
            let stride = clips
                .get(doll.clip)
                .filter(|_| STRIDES.contains(&doll.clip) && STRIDES.contains(&clip))
                .and_then(|&(old, old_length)| {
                    Some(player.animation(old)?.seek_time() / old_length * length)
                });
            doll.clip = clip;
            let from = state.act.map_or(0.0, |act| act.from);
            let fade = if from > 0.0 { SNAP } else { FADE };
            let playing = transitions.play(&mut player, node, fade);
            playing.seek_to(from);
            if state.act.is_none() {
                playing.repeat();
            }
            if let Some(stride) = stride {
                playing.seek_to(stride);
            }
        }
        if let Some(playing) = player.animation_mut(node) {
            playing.set_speed(rate);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_picks_the_clip_and_feet_keep_up() {
        use Form::{Human, Wolf};
        for (form, speed, airborne, clip) in [
            (Human, 0.0, false, "Idle_Loop"),
            (Human, 2.25, false, "Walk_Loop"),
            (Human, WALK_SPEED, false, "Jog_Fwd_Loop"),
            (Human, 8.5, false, "Sprint_Loop"),
            (Human, 8.5, true, "Jump_Loop"),
            (Wolf, 0.0, false, "Idle"),
            (Wolf, 2.0, false, "Walk"),
            (Wolf, 6.25, false, "Gallop"),
            (Wolf, 0.0, true, "Gallop_Jump"),
        ] {
            assert_eq!(gait(form, speed, airborne).0, clip, "{form:?} {speed}");
        }
        assert!((gait(Human, 6.1, false).1 - 1.0).abs() < 0.01);
        assert!(gait(Human, 4.0, false).1 < gait(Human, 6.0, false).1);
    }

    #[test]
    fn a_shade_wears_nobody_elses_colors() {
        for part in ["Shirt", "Hair", "Skin"] {
            let shade = dye(NOBODY, part).unwrap();
            assert!((0..SLOTS).all(|slot| dye(slot, part) != Some(shade)));
        }
        assert_eq!(dye(NOBODY, "Shirt"), Some(SHADOW));
        // Dưới ánh đêm của `clock.rs` áo phải ra gần xám, không ngả hẳn sang xanh.
        let night = Color::srgb(0.5, 0.6, 1.0).to_linear();
        let shirt = SHADOW.to_linear();
        assert!(shirt.blue * night.blue < 2.0 * shirt.red * night.red);
    }

    #[test]
    fn noises_animate_only_whoever_made_them() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Sound>()
            .add_systems(Update, animate);
        let mut spawn = |slot, x, form| {
            let at = Vec3::new(x, 1.0, 0.0);
            let pose = Pose { at, yaw: 0.0 };
            app.world_mut().spawn((Avatar(slot), pose, form)).id()
        };
        let puncher = spawn(0, 0.0, Form::Human);
        let bystander = spawn(1, 1.2, Form::Human);
        let wolf = spawn(2, 0.3, Form::Wolf);
        let hear = |app: &mut App, noise: Noise, x| {
            app.world_mut()
                .write_message(noise.at(Vec3::new(x, 1.0, 0.0)).message);
            app.update();
            [puncher, bystander, wolf].map(|entity| {
                let mut avatar = app.world_mut().entity_mut(entity);
                avatar.get_mut::<Gait>().unwrap().act.map(|act| act.clip)
            })
        };
        // Sói đứng sát bên nhưng tiếng đấm chỉ có thể của người.
        assert_eq!(
            hear(&mut app, Noise::Punch, 0.2),
            [Some("Punch_Jab"), None, None]
        );
        assert_eq!(
            hear(&mut app, Noise::Punch, 0.0),
            [Some("Punch_Cross"), None, None]
        );
        // Đòn trước đã diễn xong rồi mới đấm tiếp thì vẫn phải đổi tay.
        for clip in ["Punch_Jab", "Punch_Cross"] {
            app.world_mut().get_mut::<Gait>(puncher).unwrap().act = None;
            assert_eq!(hear(&mut app, Noise::Punch, 0.0), [Some(clip), None, None]);
        }
        // Đánh nhầm thì tự đau, nhưng vẫn phải thấy cú đấm.
        assert_eq!(
            hear(&mut app, Noise::Hurt, 0.0),
            [Some("Punch_Cross"), None, None]
        );
        let all = hear(&mut app, Noise::Growl, 0.0);
        assert_eq!(all, [Some("Punch_Cross"), None, Some("Attack")]);
        // Người trúng đòn đã chết nên không còn ai ở đó, người đứng gần không được giật theo.
        assert_eq!(hear(&mut app, Noise::Hurt, 2.0), all);
        assert_eq!(hear(&mut app, Noise::Hurt, 1.3)[1], Some("Hit_Chest"));
    }

    #[test]
    fn model_files_have_every_clip_and_material_we_name() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            ImagePlugin::default(),
            bevy::mesh::MeshPlugin,
            bevy::world_serialization::WorldSerializationPlugin,
            bevy::animation::AnimationPlugin,
            bevy::gltf::GltfPlugin::default(),
        ))
        .init_asset::<StandardMaterial>()
        .add_systems(Startup, load);
        app.finish();
        app.cleanup();
        let started = std::time::Instant::now();
        while app.world().resource::<Assets<Gltf>>().len() < FILES.len() {
            assert!(started.elapsed().as_secs() < 60, "không nạp được mô hình");
            app.update();
        }
        let files = &app.world().resource::<Wardrobe>().models;
        let files = files.each_ref().map(|model| {
            let gltfs = app.world().resource::<Assets<Gltf>>();
            gltfs.get(&model.file).unwrap()
        });
        for slot in 0..SLOTS {
            for form in [Form::Human, Form::Wolf] {
                let gltf = files[model(slot, form)];
                let moves = [0.0, 2.0, 5.0, 9.0]
                    .into_iter()
                    .flat_map(|speed| [false, true].map(|airborne| gait(form, speed, airborne).0));
                let (acts, materials): (&[_], &[_]) = match form {
                    Form::Human => (
                        &[Act::JAB.clip, Act::CROSS.clip, Act::FLINCH.clip, DEATH],
                        &["Shirt", "Hair", "Skin"],
                    ),
                    Form::Wolf => (
                        &[Act::POUNCE.clip, Act::WOLF_FLINCH.clip],
                        &["Main", "Main_Light"],
                    ),
                };
                for clip in moves.chain(acts.iter().copied()) {
                    assert!(
                        gltf.named_animations.contains_key(clip),
                        "thiếu clip {clip}"
                    );
                }
                assert!(gltf.named_nodes.contains_key(HEAD), "thiếu xương đầu");
                for name in materials {
                    assert!(gltf.named_materials.contains_key(*name), "thiếu {name}");
                }
            }
        }
    }
}
