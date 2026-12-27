//! Hình của nhà, cửa, giếng, đuốc và đồ vật. Tất cả chỉ là hình: va chạm nằm ở `village.rs`.

use std::ops::RangeInclusive;

use avian3d::prelude::ColliderDisabled;
use bevy::{
    gltf::{Gltf, GltfMaterial, GltfMesh},
    light::NotShadowCaster,
    prelude::*,
};

use crate::{
    nature,
    village::{DOOR_HEALTH, Door},
};

/// Cửa mở áp gần sát mặt ngoài tường, nên không thành vật chắn trông đặc mà đi xuyên được.
const OPEN: f32 = -3.05;
/// Rad mỗi giây.
const SWING: f32 = 9.0;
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
}

impl Hinge {
    pub fn new(house: usize) -> Self {
        Self { house, angle: OPEN }
    }
}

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
            (build.run_if(resource_exists::<Houses>), swing, clear_view),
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

fn swing(
    time: Res<Time>,
    doors: Query<(&Door, Has<ColliderDisabled>)>,
    mut hinges: Query<(&mut Hinge, &mut Transform, &Children)>,
    mut parts: Query<(&Shown, &mut Visibility)>,
) {
    for (mut hinge, mut transform, children) in &mut hinges {
        let Some((door, open)) = doors.iter().find(|(door, _)| door.house == hinge.house) else {
            continue;
        };
        let wanted = if open { OPEN } else { 0.0 };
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
