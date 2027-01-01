//! Phím, chuột và camera góc nhìn thứ 3 của người ngồi trước máy này.

use avian3d::prelude::*;
use bevy::{
    input::mouse::AccumulatedMouseMotion,
    prelude::*,
    render::view::{ColorGrading, ColorGradingGlobal, ColorGradingSection},
    window::{CursorGrabMode, CursorOptions},
};

use crate::{
    avatar::{Avatar, Layer, NOWHERE, Pose},
    houses::Hinge,
    net::{Input, Mode, Order, Server, You},
    round::SLOTS,
    settings::{Panel, Settings, panel_closed},
    village::Door,
};

const MOUSE_SENSITIVITY: f32 = 0.003;
const CAMERA_DISTANCE: f32 = 5.0;
const CAMERA_RADIUS: f32 = 0.2;
/// Camera lùi ra lại nhanh cỡ nào (1/giây).
const CAMERA_EASE: f32 = 8.0;
/// Camera gần hơn mức này thì ẩn nhân vật, nếu không sẽ nhìn từ bên trong đầu.
const HIDE_PLAYER_DISTANCE: f32 = 1.0;
/// Người đang theo vừa chết thì camera còn ở lại chừng này giây để thấy họ ngã.
const MOURN: f32 = 2.0;
/// Điểm camera nhìn vào, tính từ tâm nhân vật.
const HEAD: Vec3 = Vec3::new(0.0, 0.7, 0.0);

const DIGITS: [KeyCode; SLOTS as usize] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
];

#[derive(Component)]
pub struct OrbitCamera {
    pub yaw: f32,
    pub pitch: f32,
}

/// Người mà camera đang theo: chính mình, hoặc ai đó còn sống khi đã chết.
#[derive(Resource, Default)]
pub struct Watching(pub u8);

pub fn plugin(app: &mut App) {
    app.init_resource::<Watching>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (act, grab_mouse.run_if(panel_closed), turn_camera, watch)
                .chain()
                .before(Server::Think)
                .run_if(|mode: Res<Mode>| *mode != Mode::Menu),
        )
        .add_systems(PostUpdate, follow.before(TransformSystems::Propagate));
}

fn setup(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        SpatialListener::new(0.3),
        // Màu và độ xa của sương do `clock.rs` chỉnh theo giờ.
        DistanceFog::default(),
        ColorGrading {
            global: ColorGradingGlobal {
                post_saturation: 1.04,
                ..default()
            },
            midtones: ColorGradingSection {
                contrast: 1.05,
                ..default()
            },
            ..default()
        },
        // Góc nhìn toàn cảnh ngôi làng phía sau menu.
        Transform::from_xyz(-26.0, 16.0, 30.0).looking_at(Vec3::ZERO, Vec3::Y),
        OrbitCamera {
            yaw: 0.0,
            pitch: -0.3,
        },
    ));
}

pub fn grab_mouse(
    mut cursor: Single<&mut CursorOptions>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    if mouse.just_pressed(MouseButton::Left) {
        cursor.visible = false;
        cursor.grab_mode = CursorGrabMode::Locked;
    }
    if keys.just_pressed(KeyCode::Escape) {
        cursor.visible = true;
        cursor.grab_mode = CursorGrabMode::None;
    }
}

fn turn_camera(
    cursor: Single<&CursorOptions>,
    motion: Res<AccumulatedMouseMotion>,
    settings: Res<Settings>,
    mut camera: Single<&mut OrbitCamera>,
) {
    if cursor.grab_mode == CursorGrabMode::None {
        return;
    }
    let turn = motion.delta * MOUSE_SENSITIVITY * f32::from(settings.mouse_speed) / 100.0;
    camera.yaw -= turn.x;
    camera.pitch = (camera.pitch - turn.y).clamp(-1.3, 0.6);
}

// Chạy trước grab_mouse, để cú bấm dùng để khóa chuột không thành đòn đánh.
fn act(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    cursor: Single<&CursorOptions>,
    camera: Single<&OrbitCamera>,
    you: Res<You>,
    watching: Res<Watching>,
    panel: Query<(), With<Panel>>,
    mut latest: Local<Vec2>,
    mut inputs: MessageWriter<Input>,
    mut orders: MessageWriter<Order>,
) {
    // Đang đọc bảng thì coi như không bấm gì. Vẫn phải gửi `Input`, nếu không server giữ hướng cũ và
    // nhân vật đi mãi.
    let none = ButtonInput::default();
    let keys = if panel.is_empty() { &*keys } else { &none };
    // Đổi hướng nhanh thì hai phím ngược nhau chồng lên nhau một lúc. Phím bấm sau thắng, nếu để
    // chúng triệt tiêu thì nhân vật đứng khựng lại.
    let axis = |latest: &mut f32, positive, negative| {
        if keys.just_pressed(positive) {
            *latest = 1.0;
        } else if keys.just_pressed(negative) {
            *latest = -1.0;
        }
        match (keys.pressed(positive), keys.pressed(negative)) {
            (true, true) => *latest,
            (positive, negative) => f32::from(positive) - f32::from(negative),
        }
    };
    let steer = Vec3::new(
        axis(&mut latest.x, KeyCode::KeyD, KeyCode::KeyA),
        0.0,
        axis(&mut latest.y, KeyCode::KeyS, KeyCode::KeyW),
    );
    inputs.write(Input {
        direction: (Quat::from_rotation_y(camera.yaw) * steer.normalize_or_zero()).xz(),
        run: keys.pressed(KeyCode::ShiftLeft),
        jump: keys.pressed(KeyCode::Space),
    });

    if mouse.just_pressed(MouseButton::Left)
        && cursor.grab_mode != CursorGrabMode::None
        && you.slot.is_some()
    {
        orders.write(Order::Strike(camera.yaw));
    }
    if keys.just_pressed(KeyCode::KeyQ) {
        orders.write(if you.slot.is_some() {
            Order::Skill(camera.yaw)
        } else {
            Order::Haunt(watching.0)
        });
    }
    if keys.just_pressed(KeyCode::KeyE) {
        orders.write(Order::Tool(camera.yaw));
    }
    if keys.just_pressed(KeyCode::KeyR) {
        orders.write(Order::Poison(camera.yaw));
    }
    if keys.just_pressed(KeyCode::Enter) {
        orders.write(Order::Ready);
    }
    for (slot, key) in DIGITS.into_iter().enumerate() {
        if keys.just_pressed(key) {
            orders.write(Order::Vote(slot as u8));
        }
    }
}

/// Theo chính mình; đã chết thì theo người còn sống, bấm chuột để đổi người.
fn watch(
    time: Res<Time>,
    // Bắt đầu từ 0 để người vào phòng giữa ván thấy ngay một người còn sống.
    mut mourning: Local<f32>,
    you: Res<You>,
    mouse: Res<ButtonInput<MouseButton>>,
    avatars: Query<&Avatar>,
    panel: Query<(), With<Panel>>,
    mut watching: ResMut<Watching>,
) {
    if let Some(slot) = you.slot {
        watching.0 = slot;
        *mourning = MOURN;
        return;
    }
    let alive = |slot: u8| avatars.iter().any(|avatar| avatar.0 == slot);
    let clicked = mouse.just_pressed(MouseButton::Left) && panel.is_empty();
    if alive(watching.0) {
        *mourning = MOURN;
    } else {
        *mourning -= time.delta_secs();
    }
    if clicked || *mourning <= 0.0 {
        let next = (1..=SLOTS)
            .map(|step| (watching.0 + step) % SLOTS)
            .find(|&slot| alive(slot));
        watching.0 = next.unwrap_or(watching.0);
    }
}

fn follow(
    time: Res<Time>,
    mut shown: Local<f32>,
    // Chỗ cuối cùng còn thấy người đang theo. Người đó bị giấu hoặc đã ngã thì camera ở lại đó.
    mut last: Local<Option<Vec3>>,
    physics: SpatialQuery,
    watching: Res<Watching>,
    doors: Query<(Entity, &Door)>,
    hinges: Query<&Hinge>,
    // Người đang bị giấu thì không có `Pose`, hoặc còn `Pose` mặc định nếu máy này chưa từng thấy họ.
    mut avatars: Query<(&Avatar, &Pose, &Transform, &mut Visibility)>,
    mut camera: Single<(&OrbitCamera, &mut Transform), Without<Avatar>>,
) {
    let (orbit, transform) = &mut *camera;
    let mut target = None;
    for (avatar, pose, body, mut visibility) in &mut avatars {
        if avatar.0 == watching.0 {
            if pose.at == NOWHERE {
                continue;
            }
            *last = Some(body.translation);
            target = Some(visibility);
        } else {
            visibility.set_if_neq(Visibility::Inherited);
        }
    }
    let Some(at) = *last else { return };
    let rotation = Quat::from_euler(EulerRot::YXZ, orbit.yaw, orbit.pitch, 0.0);
    let head = at + HEAD;
    let back = Dir3::new_unchecked((rotation * Vec3::Z).normalize());
    let ajar = doors
        .iter()
        .filter(|(_, door)| hinges.iter().any(|hinge| hinge.ajar(door.house)))
        .map(|(entity, _)| entity);
    // Kéo camera lại gần khi có tường chắn phía sau.
    let distance = physics
        .cast_shape(
            &Collider::sphere(CAMERA_RADIUS),
            head,
            Quat::IDENTITY,
            back,
            &ShapeCastConfig::from_max_distance(CAMERA_DISTANCE),
            &SpatialQueryFilter::from_mask([Layer::World, Layer::Door])
                .with_excluded_entities(ajar),
        )
        .map_or(CAMERA_DISTANCE, |hit| hit.distance);
    // Hết bị chắn thì lùi ra từ từ, nếu không mỗi lần đi ngang gốc cây hình lại nhảy mấy mét.
    *shown += (distance - *shown) * (1.0 - (-CAMERA_EASE * time.delta_secs()).exp());
    *shown = shown.min(distance);
    let distance = *shown;
    if let Some(mut visibility) = target {
        visibility.set_if_neq(if distance < HIDE_PLAYER_DISTANCE {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
    **transform = Transform::from_translation(head + back * distance).with_rotation(rotation);
}
