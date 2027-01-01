//! Ngôi làng: giếng ở giữa, nhà xếp vòng tròn, rừng bao quanh. Hình của nhà cửa ở `houses.rs`, của cây
//! cỏ ở `nature.rs`; ở đây chỉ có va chạm và các khối trơn hiện ra khi thiếu file hình.

use std::f32::consts::{PI, TAU};

use avian3d::prelude::*;
use bevy::{
    light::NotShadowCaster, mesh::VertexAttributeValues, platform::collections::HashMap, prelude::*,
};
use bevy_replicon::prelude::*;

use crate::{
    avatar::{Avatar, Form, Layer, villager_layers},
    clock::{Clock, Phase},
    combat::Intent,
    houses::{Hinge, Model, Plain, Shown, Smoke, smoke_mesh},
    nature::Canopy,
    net::{News, Server, authority},
    round::{Human, Role, Round, Stage, tell},
};

pub const HOUSES: usize = 8;
pub const HOUSE_RING: f32 = 20.0;
/// Bốn ngọn đuốc quanh giếng.
const TORCH_RING: f32 = 11.0;
pub const DOOR_HEALTH: u8 = 3;
/// Sâu hơn mức này (trong hệ của nhà) thì thân người không còn chạm cánh cửa.
const PAST_DOOR: f32 = -1.98;
/// Giây giữa hai lần nhắc cùng một người rằng cửa không ra được.
const DOOR_NOTICE: f32 = 20.0;
pub const TREES: u32 = 90;
/// Ba cách bày trong nhà và các cách bày ngoài sân; vị trí từng món nằm sẵn trong file hình.
const ROOMS: [&str; 3] = ["Room1", "Room2", "Room3"];
const YARDS: [&str; HOUSES] = [
    "YardStall",
    "YardFence",
    "YardBarrels",
    "YardBench",
    "YardBarrels",
    "YardFence",
    "YardWagon",
    "YardBench",
];
/// Miệng ống khói trong hệ của nhà.
const CHIMNEY: Vec3 = Vec3::new(1.4, 7.28, 1.0);
const CROWS: [Option<Vec3>; HOUSES] = [
    Some(Vec3::new(0.0, 6.5, -1.6)),
    None,
    Some(Vec3::new(0.0, 6.5, -0.4)),
    None,
    None,
    Some(Vec3::new(0.0, 6.5, 1.8)),
    Some(Vec3::new(0.0, 6.5, -2.2)),
    Some(Vec3::new(0.0, 6.5, 0.6)),
];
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
            keep_inside
                .run_if(authority)
                .after(Server::Think)
                .before(Server::Act),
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

/// Đủ gần giếng (bán kính 1,4 m) để với tay xuống nước.
pub fn at_well(point: Vec2) -> bool {
    point.length() < 3.0
}

/// Nửa cạnh ô vuông để chọn chỗ thả người, và cũng là bán kính bãi trống: bia mộ cách giếng 27 m, gốc
/// cây gần nhất 30 m.
pub const CLEARING: f32 = 25.0;

/// Chỗ trống ngoài trời để thả người xuống: không chạm giếng, đuốc, nhà và đồ đạc quanh nhà.
pub fn open_ground(at: Vec2) -> bool {
    at.length() < CLEARING
        && !at_well(at)
        && at.abs().distance(Vec2::from_angle(TAU / 8.0) * TORCH_RING) > 1.0
        && (0..HOUSES).all(|house| {
            let local = to_house(house, at).abs();
            local.x > 4.2 || local.y > 4.0
        })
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

/// Đang đi qua cửa từ phía ngoài. Người bị cửa chặn ở phía trong đứng sâu hơn nên không tính.
pub fn at_doorstep(house: usize, point: Vec2) -> bool {
    let local = to_house(house, point);
    local.x.abs() < 0.9 && (-4.0..-2.2).contains(&local.y)
}

/// Đã vào hẳn bên trong, không tính người đứng ngoài sát cửa.
pub fn indoors(house: usize, point: Vec2) -> bool {
    in_house(house, point) && to_house(house, point).y > -2.4
}

/// Cửa đóng giữa màn đen đầu đêm, đúng lúc mọi người bị đưa ra ngoài nên không kẹp trúng ai, và được sửa lúc bình minh. Sói ở trong nhà thì mở cửa ra được.
fn update_doors(
    clock: Res<Clock>,
    mut commands: Commands,
    avatars: Query<(&Form, &Transform)>,
    doors: Query<(Entity, &Door, Has<ColliderDisabled>)>,
) {
    let night = clock.phase() == Phase::Night && clock.wolves_out();
    for (entity, door, open) in &doors {
        let wolf_inside = avatars
            .iter()
            .any(|(form, body)| *form == Form::Wolf && indoors(door.house, body.translation.xz()));
        let should_open = !night || door.health == 0 || wolf_inside;
        if should_open && !open {
            commands.entity(entity).insert(ColliderDisabled);
        } else if !should_open && open {
            commands.entity(entity).remove::<ColliderDisabled>();
        }
    }
}

/// Dân vào nhà đóng cửa lúc nào cũng được, nhưng vào rồi thì không ra được. Người còn chạm cánh cửa thì
/// chưa bật va chạm, nếu không cửa sẽ hất văng họ; chỉ bỏ phần đi ra trong hướng đi của họ.
fn keep_inside(
    clock: Res<Clock>,
    round: Single<&Round>,
    doors: Query<(&Door, Has<ColliderDisabled>)>,
    mut people: Query<(
        Entity,
        &Avatar,
        &Role,
        &Position,
        &mut Intent,
        Option<&Human>,
        &CollisionLayers,
    )>,
    mut told: Local<HashMap<u8, f32>>,
    mut news: MessageWriter<ToClients<News>>,
    mut commands: Commands,
) {
    // Ván mới đếm giờ lại từ đầu, ghế cũ có thể là người khác.
    if round.stage == Stage::Lobby {
        told.clear();
    }
    for (entity, avatar, role, at, mut intent, human, layers) in &mut people {
        // Sói luôn bị cửa chặn, và chỉ có hình người khi cửa mở nên không lộ gì.
        if *role == Role::Wolf {
            continue;
        }
        let at = at.xz();
        let shut = doors
            .iter()
            .filter(|(_, open)| !open)
            .map(|(door, _)| door.house)
            .find(|&house| indoors(house, at));
        let spot = shut.map(|house| to_house(house, at));
        // Đã bị cửa chặn thì cứ chặn tiếp, để đà chạy không đẩy họ lún qua mốc rồi lọt ra.
        let barred = *layers == villager_layers(true);
        let wanted = villager_layers(spot.is_some_and(|spot| barred || spot.y > PAST_DOOR));
        if *layers != wanted {
            commands.entity(entity).insert(wanted);
        }
        let (Some(house), Some(spot)) = (shut, spot) else {
            continue;
        };
        let out = from_house(house, Vec2::NEG_Y) - from_house(house, Vec2::ZERO);
        let leaving = intent.direction.dot(out);
        if leaving <= 0.0 || spot.x.abs() > 0.8 || spot.y > -1.8 {
            continue;
        }
        intent.direction -= out * leaving;
        let quiet = |last: &f32| (clock.0 - last).abs() > DOOR_NOTICE;
        if let Some(human) = human
            && leaving > 0.3
            && told.get(&avatar.0).is_none_or(quiet)
        {
            told.insert(avatar.0, clock.0);
            news.write(tell(
                human.0,
                "Cửa đã cài then, tới sáng mới ra được.".into(),
            ));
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
    mut torches: Query<(&mut PointLight, &mut Transform, &mut Visibility), With<Torch>>,
) {
    let lit = clock.phase() != Phase::Day;
    for (mut light, mut flame, mut visibility) in &mut torches {
        visibility.set_if_neq(if lit {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let beat = time.elapsed_secs() * 9.0 + flame.translation.x * 3.0;
        let flicker = beat.sin() * 0.12;
        light.intensity = if lit {
            250_000.0 * (1.0 + flicker)
        } else {
            0.0
        };
        // Hẹp hơn nữa thì giỏ sắt lòi ra khỏi lửa.
        let wide = 1.0 - flicker / 2.0;
        flame.scale = Vec3::new(wide, 1.0 + flicker * 2.0, wide);
        flame.rotation = Quat::from_rotation_y((beat * 0.37).sin());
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
        // Rào cọc nhọn áp ngay sau mặt trong của tường vô hình.
        for piece in 0..20 {
            let at = Vec3::new(piece as f32 * 6.0 - 57.0, 0.0, HALF_SIZE - 0.4);
            commands.spawn((
                Model("Palisade"),
                Transform::from_translation(turn * at).with_rotation(turn),
                Visibility::default(),
            ));
        }
    }

    // Gốc của hình giếng ở mặt đất, còn gốc của khối va chạm ở giữa thân.
    commands.spawn((Model("Well"), Transform::default(), Visibility::default()));
    commands.spawn((
        Plain,
        Mesh3d(meshes.add(Cylinder::new(1.4, 1.0))),
        MeshMaterial3d(stone),
        Transform::from_xyz(0.0, 0.5, 0.0),
        RigidBody::Static,
        Collider::cylinder(1.4, 1.0),
    ));
    commands.spawn((
        Model("WellRoof"),
        Canopy,
        Transform::default(),
        Visibility::default(),
    ));

    for (model, angle, radius) in [("Graves", 22.5_f32, 27.0), ("Scarecrow", 112.5, 33.0)] {
        // Quay mặt về phía giếng.
        let turn = Quat::from_rotation_y(angle.to_radians() + PI);
        commands.spawn((
            Model(model),
            Transform::from_translation(turn * Vec3::NEG_Z * radius).with_rotation(turn),
            Visibility::default(),
        ));
    }
    commands.spawn((
        Model("Crow"),
        Transform::from_xyz(0.0, 3.88, 0.3).with_rotation(Quat::from_rotation_y(0.7)),
        Visibility::default(),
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
        // Mái khớp mái ngói dốc 45 độ, để camera không chui qua ngói.
        (
            Vec3::new(5.0, 0.3, 6.2),
            Vec3::new(-1.73, 4.24, 0.0),
            0.78,
            &roof,
        ),
        (
            Vec3::new(5.0, 0.3, 6.2),
            Vec3::new(1.73, 4.24, 0.0),
            -0.78,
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
    let smoke = meshes.add(smoke_mesh());
    let smoke_paint = materials.add(StandardMaterial {
        perceptual_roughness: 1.0,
        reflectance: 0.0,
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        ..default()
    });
    let door = meshes.add(Cuboid::new(1.6, 2.4, 0.12));
    // Đầu hồi bịt khoảng trống dưới mái.
    let peak = Triangle2d::new(
        Vec2::new(-3.0, 0.0),
        Vec2::new(3.0, 0.0),
        Vec2::new(0.0, 2.95),
    );
    let gable = meshes.add(Extrusion::new(peak, 0.2));
    let gable_points = [-0.1, 0.1].map(|z| peak.vertices.map(|corner| corner.extend(z)));
    let gable_shape = Collider::convex_hull(gable_points.as_flattened())
        .expect("lăng trụ tam giác luôn có bao lồi");
    for i in 0..HOUSES {
        commands
            .spawn((
                Model("House"),
                house_transform(i),
                Visibility::default(),
                RigidBody::Static,
            ))
            .with_children(|house| {
                for model in [ROOMS[i % ROOMS.len()], YARDS[i]] {
                    house.spawn((Model(model), Transform::default(), Visibility::default()));
                }
                // Khói ở mọi nhà như nhau, nên không nói lên nhà nào có người.
                house.spawn((
                    Smoke,
                    Mesh3d(smoke.clone()),
                    MeshMaterial3d(smoke_paint.clone()),
                    NotShadowCaster,
                    Transform::from_translation(CHIMNEY),
                ));
                if let Some(at) = CROWS[i] {
                    house.spawn((
                        Model("Crow"),
                        Transform::from_translation(at)
                            .with_rotation(Quat::from_rotation_y(i as f32 * 2.1)),
                        Visibility::default(),
                    ));
                }
                for (mesh, size, transform, material) in &parts {
                    house.spawn((
                        Plain,
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d((*material).clone()),
                        *transform,
                        Collider::cuboid(size.x, size.y, size.z),
                    ));
                }
                for z in [-2.4, 2.4] {
                    house.spawn((
                        Plain,
                        Mesh3d(gable.clone()),
                        MeshMaterial3d(plaster.clone()),
                        Transform::from_xyz(0.0, 3.0, z),
                        gable_shape.clone(),
                    ));
                }
                house.spawn((
                    Door {
                        house: i,
                        health: DOOR_HEALTH,
                    },
                    Transform::from_xyz(0.0, 1.2, -2.4),
                    Collider::cuboid(1.6, 2.4, 0.15),
                    CollisionLayers::new(Layer::Door, [Layer::Wolf, Layer::Villager]),
                ));
                house
                    .spawn((
                        Hinge::new(i),
                        Transform::from_xyz(0.8, 0.0, -2.5),
                        Visibility::default(),
                    ))
                    .with_children(|hinge| {
                        for (model, health) in [
                            ("Door", 1..=u8::MAX),
                            ("Claw1", 1..=2),
                            ("Claw2", 1..=1),
                            ("Bar1", 4..=u8::MAX),
                            ("Bar2", 5..=u8::MAX),
                            ("DoorBroken", 0..=0),
                        ] {
                            hinge.spawn((
                                Model(model),
                                Shown(health),
                                Transform::default(),
                                Visibility::default(),
                            ));
                        }
                        hinge.spawn((
                            Plain,
                            Shown(1..=u8::MAX),
                            Mesh3d(door.clone()),
                            MeshMaterial3d(planks.clone()),
                            Transform::from_xyz(-0.8, 1.2, 0.06),
                        ));
                    });
            });
    }

    for i in 0..4 {
        let angle = (i as f32 + 0.5) * TAU / 4.0;
        let at = Vec3::new(angle.sin(), 0.0, angle.cos()) * TORCH_RING;
        commands.spawn((
            Model("Torch"),
            Transform::from_translation(at),
            Visibility::default(),
        ));
        commands.spawn((
            Plain,
            Mesh3d(meshes.add(Cylinder::new(0.08, 2.2))),
            MeshMaterial3d(bark.clone()),
            Transform::from_translation(at + Vec3::Y * 1.1),
        ));
        commands.spawn((
            Torch,
            Model("Flame"),
            Plain,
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
            Transform::from_translation(at + Vec3::Y * 2.3),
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
