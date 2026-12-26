//! Nhân vật: thân vật lý trên server, hình khối và chuyển động trên mọi máy.

use std::f32::consts::PI;

use avian3d::prelude::*;
use bevy::prelude::*;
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
    net::{Mode, Server, authority},
    round::SLOTS,
};

/// Tốc độ (m/s) khi `desired_motion` dài bằng 1.
pub const WALK_SPEED: f32 = 5.0;
const POUNCE_DISTANCE: f32 = 4.5;
const POUNCE_SPEED: f32 = 16.0;

/// Số ghế của nhân vật, quyết định màu áo và tên gọi.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[require(Pose, Form, Aura, Gait, Transform, Visibility)]
pub struct Avatar(pub u8);

/// Vị trí server gửi cho các máy khác.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub at: Vec3,
    pub yaw: f32,
}

// shortcut: ban đêm client biết nhân vật nào đang mang hình sói, bản client bị sửa có thể đọc ra
// tên; khi chơi với người lạ thì dùng visibility filter của replicon để giấu sói ở xa.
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
#[require(Pose, Transform, Visibility)]
pub struct Corpse(pub u8);

/// Vết máu sói để lại sau khi cắn.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug)]
#[require(Pose, Transform, Visibility)]
pub struct Blood;

#[derive(Component)]
struct HumanLook;
#[derive(Component)]
struct WolfLook;
#[derive(Component)]
struct AuraLight;
/// Tay chân; số là độ lệch pha khi bước.
#[derive(Component)]
struct Limb(f32);

/// Nhịp bước, tính từ quãng đường vừa đi nên client không cần nhận thêm gì.
#[derive(Component, Default)]
struct Gait {
    last: Vec3,
    stride: f32,
    swing: f32,
}

#[derive(PhysicsLayer, Clone, Copy, Default)]
pub enum Layer {
    #[default]
    World,
    Wolf,
    Villager,
    /// Cửa chỉ chặn sói, dân làng mở cửa đi qua được.
    Door,
}

#[derive(TnuaScheme)]
#[scheme(basis = TnuaBuiltinWalk)]
pub enum Controls {
    Jump(TnuaBuiltinJump),
    Pounce(TnuaBuiltinDash),
}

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

pub fn name(slot: u8) -> &'static str {
    COLORS[slot as usize].0
}

pub fn color(slot: u8) -> Color {
    COLORS[slot as usize].1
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
            glide.run_if(not(authority)),
            dress,
            dress_marks,
            (change_look, shine, step),
        )
            .chain()
            .after(Server::Judge)
            .run_if(|mode: Res<Mode>| *mode != Mode::Menu),
    );
}

/// Thân vật lý, chỉ server có.
pub fn body(configs: &mut Assets<ControlsConfig>, wolf: bool) -> impl Bundle {
    // Mọi người đi xuyên qua nhau, nếu không va chạm sẽ làm lộ ai là sói.
    let layers = if wolf {
        CollisionLayers::new(Layer::Wolf, [Layer::World, Layer::Door])
    } else {
        CollisionLayers::new(Layer::Villager, Layer::World)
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
fn glide(time: Res<Time>, mut avatars: Query<(&Pose, &mut Transform), With<Avatar>>) {
    let blend = 1.0 - (-18.0 * time.delta_secs()).exp();
    for (pose, mut body) in &mut avatars {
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

/// Hộp có trục xoay ở đầu trên, dùng cho tay chân.
fn hanging(size: Vec3) -> Mesh {
    Mesh::from(Cuboid::from_size(size)).translated_by(Vec3::NEG_Y * size.y / 2.0)
}

fn dress(
    mut commands: Commands,
    avatars: Query<(Entity, &Avatar), Added<Avatar>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, avatar) in &avatars {
        let shirt = materials.add(color(avatar.0));
        let skin = materials.add(Color::srgb(0.9, 0.7, 0.55));
        let trousers = materials.add(Color::srgb(0.22, 0.17, 0.14));
        let hair = materials.add(Color::srgb(0.17, 0.1, 0.06));
        let fur = materials.add(Color::srgb(0.2, 0.18, 0.2));
        let eyes = materials.add(StandardMaterial {
            emissive: LinearRgba::rgb(8.0, 0.6, 0.1),
            ..default()
        });
        commands.entity(entity).with_children(|avatar| {
            avatar
                .spawn((HumanLook, Transform::default(), Visibility::default()))
                .with_children(|human| {
                    for (size, offset, material) in [
                        (Vec3::new(0.55, 0.7, 0.32), Vec3::ZERO, &shirt),
                        (Vec3::new(0.4, 0.4, 0.4), Vec3::new(0.0, 0.57, 0.0), &skin),
                        (
                            Vec3::new(0.44, 0.14, 0.44),
                            Vec3::new(0.0, 0.78, 0.0),
                            &hair,
                        ),
                        (Vec3::new(0.44, 0.3, 0.1), Vec3::new(0.0, 0.66, 0.2), &hair),
                        (Vec3::splat(0.07), Vec3::new(-0.1, 0.6, -0.2), &hair),
                        (Vec3::splat(0.07), Vec3::new(0.1, 0.6, -0.2), &hair),
                    ] {
                        human.spawn((
                            Mesh3d(meshes.add(Cuboid::from_size(size))),
                            MeshMaterial3d(material.clone()),
                            Transform::from_translation(offset),
                        ));
                    }
                    for (size, hinge, phase, material) in [
                        (
                            Vec3::new(0.22, 0.65, 0.25),
                            Vec3::new(-0.15, -0.35, 0.0),
                            0.0,
                            &trousers,
                        ),
                        (
                            Vec3::new(0.22, 0.65, 0.25),
                            Vec3::new(0.15, -0.35, 0.0),
                            PI,
                            &trousers,
                        ),
                        (
                            Vec3::new(0.16, 0.65, 0.2),
                            Vec3::new(-0.36, 0.33, 0.0),
                            PI,
                            &shirt,
                        ),
                        (
                            Vec3::new(0.16, 0.65, 0.2),
                            Vec3::new(0.36, 0.33, 0.0),
                            0.0,
                            &shirt,
                        ),
                    ] {
                        human.spawn((
                            Limb(phase),
                            Mesh3d(meshes.add(hanging(size))),
                            MeshMaterial3d(material.clone()),
                            Transform::from_translation(hinge),
                        ));
                    }
                });
            avatar
                .spawn((WolfLook, Transform::default(), Visibility::Hidden))
                .with_children(|wolf| {
                    for (size, offset, material) in [
                        (Vec3::new(0.6, 0.6, 1.3), Vec3::new(0.0, -0.2, 0.1), &fur),
                        (Vec3::splat(0.45), Vec3::new(0.0, 0.2, -0.65), &fur),
                        (Vec3::new(0.22, 0.2, 0.35), Vec3::new(0.0, 0.1, -1.0), &fur),
                        (Vec3::new(0.1, 0.2, 0.1), Vec3::new(-0.15, 0.5, -0.6), &fur),
                        (Vec3::new(0.1, 0.2, 0.1), Vec3::new(0.15, 0.5, -0.6), &fur),
                        (Vec3::new(0.12, 0.12, 0.6), Vec3::new(0.0, 0.0, 1.0), &fur),
                        (Vec3::splat(0.08), Vec3::new(-0.12, 0.28, -0.88), &eyes),
                        (Vec3::splat(0.08), Vec3::new(0.12, 0.28, -0.88), &eyes),
                    ] {
                        wolf.spawn((
                            Mesh3d(meshes.add(Cuboid::from_size(size))),
                            MeshMaterial3d(material.clone()),
                            Transform::from_translation(offset),
                        ));
                    }
                    for (x, z, phase) in [
                        (-0.2, -0.4, 0.0),
                        (0.2, -0.4, PI),
                        (-0.2, 0.6, PI),
                        (0.2, 0.6, 0.0),
                    ] {
                        wolf.spawn((
                            Limb(phase),
                            Mesh3d(meshes.add(hanging(Vec3::new(0.15, 0.55, 0.15)))),
                            MeshMaterial3d(fur.clone()),
                            Transform::from_xyz(x, -0.45, z),
                        ));
                    }
                });
            avatar.spawn((
                AuraLight,
                PointLight {
                    range: 12.0,
                    ..default()
                },
                Transform::from_xyz(0.0, 1.4, 0.0),
                Visibility::Hidden,
            ));
        });
    }
}

type NewMark = Or<(Added<Corpse>, Added<Blood>)>;

fn dress_marks(
    mut commands: Commands,
    marks: Query<(Entity, &Pose, Option<&Corpse>), NewMark>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, pose, corpse) in &marks {
        let (mesh, paint) = match corpse {
            Some(corpse) => (Cuboid::new(0.6, 0.3, 1.7).into(), color(corpse.0)),
            None => (
                Mesh::from(Cylinder::new(0.35, 0.02)),
                Color::srgb(0.4, 0.02, 0.02),
            ),
        };
        commands.entity(entity).insert((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials.add(paint)),
            Transform::from_translation(pose.at).with_rotation(Quat::from_rotation_y(pose.yaw)),
        ));
        if corpse.is_some() {
            commands.entity(entity).with_child((
                Mesh3d(meshes.add(Cylinder::new(1.0, 0.02))),
                MeshMaterial3d(materials.add(Color::srgb(0.4, 0.02, 0.02))),
                Transform::from_xyz(0.0, -0.13, 0.0),
            ));
        }
    }
}

fn change_look(
    avatars: Query<(&Form, &Children)>,
    mut looks: Query<(&mut Visibility, Has<WolfLook>), Or<(With<HumanLook>, With<WolfLook>)>>,
) {
    for (form, children) in &avatars {
        for &child in children {
            if let Ok((mut visibility, wolf)) = looks.get_mut(child) {
                visibility.set_if_neq(if wolf == (*form == Form::Wolf) {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
        }
    }
}

fn shine(
    avatars: Query<(&Aura, &Children)>,
    mut lights: Query<(&mut Visibility, &mut PointLight), With<AuraLight>>,
) {
    for (aura, children) in &avatars {
        for &child in children {
            let Ok((mut visibility, mut light)) = lights.get_mut(child) else {
                continue;
            };
            light.color = match aura {
                Aura::None => {
                    visibility.set_if_neq(Visibility::Hidden);
                    continue;
                }
                Aura::Vision => Color::srgb(0.6, 0.3, 1.0),
                Aura::Rally => Color::srgb(1.0, 0.75, 0.2),
            };
            visibility.set_if_neq(Visibility::Inherited);
        }
    }
}

/// Vung tay chân theo tốc độ di chuyển.
fn step(
    time: Res<Time>,
    mut avatars: Query<(Entity, &Transform, &mut Gait)>,
    children: Query<&Children>,
    mut limbs: Query<(&Limb, &mut Transform), Without<Gait>>,
) {
    let delta = time.delta_secs().max(1e-4);
    for (entity, body, mut gait) in &mut avatars {
        let moved = body.translation.xz().distance(gait.last.xz()).min(1.0);
        gait.last = body.translation;
        gait.stride += moved * 2.6;
        let swing = (moved / delta / WALK_SPEED).min(1.4) * 0.6;
        gait.swing += (swing - gait.swing) * (12.0 * delta).min(1.0);
        for child in children.iter_descendants(entity) {
            if let Ok((limb, mut hinge)) = limbs.get_mut(child) {
                hinge.rotation = Quat::from_rotation_x((gait.stride + limb.0).sin() * gait.swing);
            }
        }
    }
}
