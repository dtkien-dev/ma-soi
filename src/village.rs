//! Ngôi làng: giếng ở giữa, nhà xếp vòng tròn, rừng bao quanh. Hình của cây cỏ ở `nature.rs`.

use std::f32::consts::TAU;

use avian3d::prelude::*;
use bevy::{mesh::VertexAttributeValues, prelude::*};
use bevy_replicon::prelude::*;

use crate::{
    avatar::{Form, Layer},
    clock::{Clock, Phase},
    round::Round,
};

pub const HOUSES: usize = 8;
pub const HOUSE_RING: f32 = 20.0;
pub const DOOR_HEALTH: u8 = 3;
pub const TREES: u32 = 90;
/// Nửa cạnh của khu vực chơi, chặn bằng tường vô hình.
const HALF_SIZE: f32 = 60.0;
/// Rộng hơn tầm sương để không thấy mép đất.
pub const GROUND_SIZE: f32 = 600.0;

#[derive(Component)]
pub struct Door {
    pub house: usize,
    /// Số cú vồ còn chịu được.
    pub health: u8,
}

#[derive(Component)]
struct Torch;
/// Mặt đất, màu trơn cho tới khi texture nạp xong.
#[derive(Component)]
pub struct Ground;

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, setup).add_systems(
        Update,
        (
            follow_server.run_if(in_state(ClientState::Connected)),
            update_doors,
            light_torches,
        )
            .chain(),
    );
}

fn house_transform(house: usize) -> Transform {
    let angle = house as f32 * TAU / HOUSES as f32;
    // Cửa (-Z) quay về phía giếng.
    Transform::from_translation(Vec3::new(angle.sin(), 0.0, angle.cos()) * HOUSE_RING)
        .looking_at(Vec3::ZERO, Vec3::Y)
}

/// Đổi tọa độ mặt đất (x, z) sang hệ của ngôi nhà: tâm nhà là gốc, cửa ở y = -2.4.
pub fn to_house(house: usize, point: Vec2) -> Vec2 {
    let house = house_transform(house);
    (house.rotation.inverse() * (Vec3::new(point.x, 0.0, point.y) - house.translation)).xz()
}

pub fn from_house(house: usize, local: Vec2) -> Vec2 {
    house_transform(house)
        .transform_point(Vec3::new(local.x, 0.0, local.y))
        .xz()
}

/// Gốc cây thứ `i`; góc vàng rải cây đều mà không cần số ngẫu nhiên.
pub fn tree_spot(i: u32) -> Vec2 {
    let angle = i as f32 * 2.399_963;
    let radius = 30.0 + 28.0 * (i as f32 / TREES as f32).sqrt();
    Vec2::new(angle.sin(), angle.cos()) * radius
}

/// Tính cả người đang đứng trong khung cửa.
fn in_house(house: usize, point: Vec2) -> bool {
    let local = to_house(house, point);
    let room = local.x.abs() < 3.0 && (-2.4..2.5).contains(&local.y);
    let doorway = local.x.abs() < 0.8 && (-3.0..-2.4).contains(&local.y);
    room || doorway
}

/// Ngôi nhà chứa điểm này.
pub fn house_of(point: Vec2) -> Option<usize> {
    (0..HOUSES).find(|&house| in_house(house, point))
}

/// Đã vào hẳn bên trong, không tính người đứng ngoài sát cửa.
pub fn indoors(house: usize, point: Vec2) -> bool {
    in_house(house, point) && to_house(house, point).y > -2.4
}

/// Cửa đóng khi đêm xuống và được sửa lúc bình minh. Sói ở trong nhà thì mở cửa ra được.
fn update_doors(
    clock: Res<Clock>,
    mut commands: Commands,
    avatars: Query<(&Form, &Transform), Without<Door>>,
    mut doors: Query<(
        Entity,
        &Door,
        &mut Transform,
        &mut Visibility,
        Has<ColliderDisabled>,
    )>,
) {
    let night = clock.phase() == Phase::Night;
    for (entity, door, mut transform, mut visibility, open) in &mut doors {
        // Mỗi cú vồ làm cửa xiêu đi một chút.
        let tilt = Quat::from_rotation_z(0.07 * DOOR_HEALTH.saturating_sub(door.health) as f32);
        if transform.rotation != tilt {
            transform.rotation = tilt;
        }
        let wolf_inside = avatars
            .iter()
            .any(|(form, body)| *form == Form::Wolf && indoors(door.house, body.translation.xz()));
        let should_open = !night || door.health == 0 || wolf_inside;
        if should_open && !open {
            commands.entity(entity).insert(ColliderDisabled);
            *visibility = Visibility::Hidden;
        } else if !should_open && open {
            commands.entity(entity).remove::<ColliderDisabled>();
            *visibility = Visibility::Inherited;
        }
    }
}

/// Client chép độ bền cửa từ server.
fn follow_server(round: Single<&Round>, mut doors: Query<&mut Door>) {
    for mut door in &mut doors {
        door.health = round.doors[door.house];
    }
}

/// Đuốc quanh giếng, chỉ cháy khi trời tối.
fn light_torches(
    time: Res<Time>,
    clock: Res<Clock>,
    mut torches: Query<(&mut PointLight, &Transform), With<Torch>>,
) {
    let lit = clock.phase() != Phase::Day;
    for (mut light, at) in &mut torches {
        let flicker = (time.elapsed_secs() * 9.0 + at.translation.x * 3.0).sin() * 0.12;
        light.intensity = if lit {
            250_000.0 * (1.0 + flicker)
        } else {
            0.0
        };
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut paint = |r, g, b| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(r, g, b),
            perceptual_roughness: 0.95,
            ..default()
        })
    };
    let grass = paint(0.25, 0.42, 0.18);
    let stone = paint(0.45, 0.45, 0.48);
    let plaster = paint(0.78, 0.7, 0.55);
    let roof = paint(0.45, 0.18, 0.12);
    let bark = paint(0.3, 0.2, 0.12);
    let planks = paint(0.6, 0.36, 0.16);

    commands.spawn((
        Ground,
        Mesh3d(meshes.add(ground_mesh())),
        MeshMaterial3d(grass),
        RigidBody::Static,
        Collider::half_space(Vec3::Y),
    ));
    for side in 0..4 {
        let turn = Quat::from_rotation_y(side as f32 * TAU / 4.0);
        commands.spawn((
            Transform::from_translation(turn * Vec3::new(0.0, 10.0, HALF_SIZE)).with_rotation(turn),
            RigidBody::Static,
            Collider::cuboid(HALF_SIZE * 2.0, 20.0, 1.0),
        ));
    }

    commands.spawn((
        Mesh3d(meshes.add(Cylinder::new(1.4, 1.0))),
        MeshMaterial3d(stone),
        Transform::from_xyz(0.0, 0.5, 0.0),
        RigidBody::Static,
        Collider::cylinder(1.4, 1.0),
    ));

    // Nhà 6 x 5 m, tường cao 3 m; cửa ở mặt -Z rộng 1.6 m, cao 2.4 m.
    let parts = [
        (
            Vec3::new(6.0, 3.0, 0.2),
            Vec3::new(0.0, 1.5, 2.4),
            0.0,
            &plaster,
        ),
        (
            Vec3::new(0.2, 3.0, 4.6),
            Vec3::new(-2.9, 1.5, 0.0),
            0.0,
            &plaster,
        ),
        (
            Vec3::new(0.2, 3.0, 4.6),
            Vec3::new(2.9, 1.5, 0.0),
            0.0,
            &plaster,
        ),
        (
            Vec3::new(2.2, 3.0, 0.2),
            Vec3::new(-1.9, 1.5, -2.4),
            0.0,
            &plaster,
        ),
        (
            Vec3::new(2.2, 3.0, 0.2),
            Vec3::new(1.9, 1.5, -2.4),
            0.0,
            &plaster,
        ),
        (
            Vec3::new(1.6, 0.6, 0.2),
            Vec3::new(0.0, 2.7, -2.4),
            0.0,
            &plaster,
        ),
        (
            Vec3::new(4.0, 0.2, 5.8),
            Vec3::new(-1.7, 3.95, 0.0),
            0.55,
            &roof,
        ),
        (
            Vec3::new(4.0, 0.2, 5.8),
            Vec3::new(1.7, 3.95, 0.0),
            -0.55,
            &roof,
        ),
    ]
    .map(|(size, offset, tilt, material)| {
        (
            meshes.add(Cuboid::from_size(size)),
            size,
            Transform::from_translation(offset).with_rotation(Quat::from_rotation_z(tilt)),
            material,
        )
    });
    let door = meshes.add(Cuboid::new(1.6, 2.4, 0.15));
    // Đầu hồi bịt khoảng trống dưới mái.
    let gable = meshes.add(Extrusion::new(
        Triangle2d::new(
            Vec2::new(-3.0, 0.0),
            Vec2::new(3.0, 0.0),
            Vec2::new(0.0, 1.85),
        ),
        0.2,
    ));
    for i in 0..HOUSES {
        commands
            .spawn((house_transform(i), Visibility::default(), RigidBody::Static))
            .with_children(|house| {
                for (mesh, size, transform, material) in &parts {
                    house.spawn((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d((*material).clone()),
                        *transform,
                        Collider::cuboid(size.x, size.y, size.z),
                    ));
                }
                for z in [-2.4, 2.4] {
                    house.spawn((
                        Mesh3d(gable.clone()),
                        MeshMaterial3d(plaster.clone()),
                        Transform::from_xyz(0.0, 3.0, z),
                    ));
                }
                house.spawn((
                    Door {
                        house: i,
                        health: DOOR_HEALTH,
                    },
                    Mesh3d(door.clone()),
                    MeshMaterial3d(planks.clone()),
                    Transform::from_xyz(0.0, 1.2, -2.4),
                    Visibility::default(),
                    Collider::cuboid(1.6, 2.4, 0.15),
                    CollisionLayers::new(Layer::Door, Layer::Wolf),
                ));
            });
    }

    for i in 0..4 {
        let angle = (i as f32 + 0.5) * TAU / 4.0;
        commands.spawn((
            Mesh3d(meshes.add(Cylinder::new(0.08, 2.2))),
            MeshMaterial3d(bark.clone()),
            Transform::from_xyz(angle.sin() * 11.0, 1.1, angle.cos() * 11.0),
        ));
        commands.spawn((
            Torch,
            PointLight {
                color: Color::srgb(1.0, 0.6, 0.25),
                range: 14.0,
                ..default()
            },
            Mesh3d(meshes.add(Sphere::new(0.14))),
            MeshMaterial3d(materials.add(StandardMaterial {
                emissive: LinearRgba::rgb(6.0, 2.0, 0.4),
                ..default()
            })),
            Transform::from_xyz(angle.sin() * 11.0, 2.3, angle.cos() * 11.0),
        ));
    }

    for i in 0..TREES {
        let at = tree_spot(i);
        commands.spawn((
            Transform::from_xyz(at.x, 1.5, at.y),
            RigidBody::Static,
            Collider::cylinder(0.3, 3.0),
        ));
    }
}

/// Lưới mặt đất với các mảng sáng tối rộng, để ô texture lặp lại không lộ ra.
fn ground_mesh() -> Mesh {
    let mesh = Plane3d::default()
        .mesh()
        .size(GROUND_SIZE, GROUND_SIZE)
        .subdivisions(99)
        .build();
    let shades: Vec<_> = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(points)) => points
            .iter()
            .map(|[x, _, z]| {
                let wide = (x * 0.13 + (z * 0.07).sin() * 2.0).sin();
                let small = (z * 0.21 + (x * 0.17).cos() * 1.7).sin();
                let light = 1.0 + 0.13 * wide + 0.09 * small;
                [light * (1.0 + 0.08 * small), light, light * 0.95, 1.0]
            })
            .collect(),
        _ => return mesh,
    };
    mesh.with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, shades)
}
