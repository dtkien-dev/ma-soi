//! Hình của nhà, cửa, giếng, đuốc và đồ vật. Tất cả chỉ là hình: va chạm nằm ở `village.rs`.

use std::{f32::consts::TAU, ops::RangeInclusive};

use avian3d::prelude::ColliderDisabled;
use bevy::{
    asset::RenderAssetUsages,
    gltf::{Gltf, GltfMaterial, GltfMesh},
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

use crate::{
    avatar::Form,
    nature,
    village::{DOOR_HEALTH, Door, at_doorstep},
};

/// Cửa mở áp gần sát mặt ngoài tường, nên không thành vật chắn trông đặc mà đi xuyên được.
const OPEN: f32 = -3.05;
/// Rad mỗi giây.
const SWING: f32 = 9.0;
/// Cánh cửa còn mở chừng này giây sau khi có người đi qua, để họ vào sâu rồi camera mới bị cửa chắn.
const LINGER: f32 = 0.6;
/// Mỗi cú vồ làm cánh cửa xệ thêm chừng này; hơn hai nấc là hở khe ở khung.
const SAG: f32 = 0.011;

/// Chỗ đặt mô hình có tên này trong file.
#[derive(Component)]
pub struct Model(pub &'static str);
/// Khối trơn, chỉ thấy khi chưa nạp xong hoặc thiếu file.
#[derive(Component)]
pub struct Plain;
/// Phần của cánh cửa chỉ hiện khi độ bền nằm trong khoảng này.
#[derive(Component)]
pub struct Shown(pub RangeInclusive<u8>);
#[derive(Component)]
pub struct Hinge {
    house: usize,
    angle: f32,
    linger: f32,
}

impl Hinge {
    pub fn new(house: usize) -> Self {
        Self {
            house,
            angle: OPEN,
            linger: 0.0,
        }
    }

    /// Cánh của nhà này đang hé, camera nhìn qua được.
    pub fn ajar(&self, house: usize) -> bool {
        self.house == house && self.angle < -0.1
    }
}

/// Khói bếp, chỉ ở trên mái.
#[derive(Component)]
pub struct Smoke;

#[derive(Resource)]
struct Houses {
    file: Handle<Gltf>,
    built: bool,
}

pub fn plugin(app: &mut App) {
    // Test chạy không có bộ nạp glTF.
    app.add_systems(Startup, load.run_if(resource_exists::<Assets<Gltf>>))
        .add_systems(
            Update,
            (
                build.run_if(resource_exists::<Houses>),
                swing,
                clear_view,
                drift,
            ),
        );
}

fn load(server: Res<AssetServer>, mut commands: Commands) {
    commands.insert_resource(Houses {
        file: server.load("village.glb"),
        built: false,
    });
}

fn build(
    mut houses: ResMut<Houses>,
    gltfs: Res<Assets<Gltf>>,
    shapes: Res<Assets<GltfMesh>>,
    paints: Res<Assets<GltfMaterial>>,
    places: Query<(Entity, &Model)>,
    plain: Query<Entity, With<Plain>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    if houses.built {
        return;
    }
    let Some(gltf) = gltfs.get(&houses.file) else {
        return;
    };
    houses.built = true;
    let looks = nature::looks(gltf, &paints, &mut images, &mut materials);
    for block in &plain {
        commands.entity(block).remove::<Mesh3d>();
    }
    for (place, model) in &places {
        let shape = gltf.named_meshes.get(model.0).and_then(|m| shapes.get(m));
        for part in shape.iter().flat_map(|shape| &shape.primitives) {
            let look = part.material.as_ref().and_then(|m| looks.get(&m.id()));
            let mut thing = commands.spawn((
                ChildOf(place),
                Mesh3d(part.mesh.clone()),
                MeshMaterial3d(look.cloned().unwrap_or_default()),
            ));
            // Đồ trong nhà vốn đã nằm trong bóng của mái.
            if model.0 == "Flame" || model.0.starts_with("Room") {
                thing.insert(NotShadowCaster);
            }
        }
    }
}

/// Cột khói xoắn, loe và tan dần khi lên cao.
pub fn smoke_mesh() -> Mesh {
    const RINGS: u32 = 12;
    const SIDES: u32 = 8;
    let (mut points, mut normals, mut colors, mut indices) = (vec![], vec![], vec![], vec![]);
    for ring in 0..=RINGS {
        let up = ring as f32 / RINGS as f32;
        let middle = Vec2::from_angle(up * 9.0) * 0.32 * up;
        let alpha = 0.3 * (1.0 - up) * (up * 5.0).min(1.0);
        for side in 0..SIDES {
            let out = Vec2::from_angle(side as f32 * TAU / SIDES as f32);
            let at = middle + out * (0.14 + 0.5 * up);
            points.push([at.x, up * 3.6 - 0.2, at.y]);
            normals.push([out.x, 0.0, out.y]);
            colors.push([0.55, 0.55, 0.58, alpha]);
            if ring > 0 {
                let (here, next) = (ring * SIDES + side, ring * SIDES + (side + 1) % SIDES);
                indices.extend([here, here - SIDES, next, next, here - SIDES, next - SIDES]);
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

/// Cột khói xoắn nên chỉ cần xoay là trông như đang bốc lên.
fn drift(time: Res<Time>, mut smoke: Query<&mut Transform, With<Smoke>>) {
    for mut column in &mut smoke {
        column.rotation = Quat::from_rotation_y(time.elapsed_secs() * 0.5);
    }
}

/// Chỉ là hình: cửa đóng vẫn mở cánh cho người đi vào, nhưng khối va chạm chặn sói thì không đổi.
fn swing(
    time: Res<Time>,
    avatars: Query<(&Form, &Transform), Without<Hinge>>,
    doors: Query<(&Door, Has<ColliderDisabled>)>,
    mut hinges: Query<(&mut Hinge, &mut Transform, &Children)>,
    mut parts: Query<(&Shown, &mut Visibility)>,
) {
    for (mut hinge, mut transform, children) in &mut hinges {
        let Some((door, open)) = doors.iter().find(|(door, _)| door.house == hinge.house) else {
            continue;
        };
        hinge.linger -= time.delta_secs();
        if avatars.iter().any(|(form, body)| {
            *form == Form::Human && at_doorstep(hinge.house, body.translation.xz())
        }) {
            hinge.linger = LINGER;
        }
        let wanted = if open || hinge.linger > 0.0 {
            OPEN
        } else {
            0.0
        };
        if hinge.angle != wanted {
            let step = SWING * time.delta_secs();
            hinge.angle += (wanted - hinge.angle).clamp(-step, step);
        }
        let sag = SAG * f32::from(DOOR_HEALTH.saturating_sub(door.health));
        let turn = Quat::from_rotation_y(hinge.angle) * Quat::from_rotation_z(sag);
        if transform.rotation != turn {
            transform.rotation = turn;
        }
        for &child in children {
            let Ok((health, mut visibility)) = parts.get_mut(child) else {
                continue;
            };
            visibility.set_if_neq(if health.0.contains(&door.health) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}

/// Ngước nhìn trong nhà thì camera hạ xuống sát sàn, đồ vật ở góc nhà sẽ che kín màn hình.
fn clear_view(
    camera: Single<&Transform, With<Camera3d>>,
    mut rooms: Query<(&Model, &GlobalTransform, &mut Visibility)>,
) {
    let eye = camera.translation;
    for (model, room, mut visibility) in &mut rooms {
        if !model.0.starts_with("Room") {
            continue;
        }
        let low = eye.y < 1.2 && eye.xz().distance(room.translation().xz()) < 3.8;
        visibility.set_if_neq(if low {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn furniture_steps_aside_only_for_a_low_camera_in_the_same_house() {
        let mut app = App::new();
        app.add_systems(Update, clear_view);
        let camera = app.world_mut().spawn(Camera3d::default()).id();
        let house = Vec3::new(0.0, 0.0, 20.0);
        let room = (Model("Room1"), GlobalTransform::from_translation(house));
        let room = app.world_mut().spawn((room, Visibility::default())).id();
        for (eye, expected) in [
            (house + Vec3::new(2.4, 0.5, 2.0), Visibility::Hidden),
            (house + Vec3::new(2.4, 1.7, 2.0), Visibility::Inherited),
            (house + Vec3::new(0.0, 0.5, -6.0), Visibility::Inherited),
        ] {
            *app.world_mut().get_mut(camera).unwrap() = Transform::from_translation(eye);
            app.update();
            assert_eq!(*app.world().get::<Visibility>(room).unwrap(), expected);
        }
    }
}
