//! Chu kỳ Ngày → Hoàng hôn → Đêm → Bình minh, cùng mặt trời, mặt trăng và màu trời.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy_replicon::prelude::*;

use crate::{
    net::{Mode, Server},
    round::{Round, Stage},
    settings::{Panel, Quality, Settings},
};
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    light::{NotShadowCaster, NotShadowReceiver},
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    prelude::*,
    text::FontFeatureTag,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Day,
    Dusk,
    Night,
    Dawn,
}

/// Pha, thời lượng (giây), góc mặt trời lúc bắt đầu và kết thúc pha (độ; 0 = mọc, 180 = lặn).
const PHASES: [(Phase, f32, f32, f32); 4] = [
    (Phase::Day, 90.0, 15.0, 165.0),
    (Phase::Dusk, 90.0, 165.0, 190.0),
    (Phase::Night, 128.0, 190.0, 350.0),
    (Phase::Dawn, 15.0, 350.0, 375.0),
];
pub const CYCLE: f32 = 323.0;
/// Đầu đêm và đầu bình minh mọi màn hình tối đen chừng này giây, không ai làm được gì.
pub const BLACKOUT: f32 = 3.0;
/// Giây thứ mấy của màn đen thì đổi chỗ và đổi hình. Trễ hơn lúc bắt đầu tối để máy có mạng chậm cũng đã
/// đen hẳn, và để người đang nhảy kịp chạm đất.
const RESHUFFLE: f32 = 1.0;
/// Rồi sói còn bị giữ chân chừng này giây cho dân chạy.
const HEAD_START: f32 = 5.0;
/// Giữ T để tua khi chơi một mình. Ban ngày và bình minh không có gì xảy ra nên chỉ cần tua đồng
/// hồ; lúc khác phải tua cả thế giới, nếu không người bị truy nã luôn thoát vì chẳng ai chạy kịp.
const SKIP_CLOCK: f32 = 30.0;
const SPEED_UP_WORLD: f32 = 5.0;

/// Số giây đã trôi qua kể từ đầu ngày thứ nhất.
#[derive(Resource, Default)]
pub struct Clock(pub f32);

struct Now {
    day: u32,
    phase: Phase,
    elapsed: f32,
    remaining: f32,
    sun_angle: f32,
}

impl Clock {
    pub fn phase(&self) -> Phase {
        self.now().phase
    }

    pub fn day(&self) -> u32 {
        self.now().day
    }

    /// Số giây đã trôi trong pha hiện tại.
    pub fn elapsed(&self) -> f32 {
        self.now().elapsed
    }

    pub fn remaining(&self) -> f32 {
        self.now().remaining
    }

    pub fn blackout(&self) -> bool {
        matches!(self.phase(), Phase::Night | Phase::Dawn) && self.elapsed() < BLACKOUT
    }

    /// Nửa sau của màn đen, khi mọi người đã đổi chỗ và đổi hình.
    pub fn reshuffled(&self) -> bool {
        self.blackout() && self.elapsed() >= RESHUFFLE
    }

    /// Sói đang hiện hình, từ giữa màn đen đầu đêm tới giữa màn đen đầu bình minh.
    pub fn wolves_out(&self) -> bool {
        match self.phase() {
            Phase::Night => self.elapsed() >= RESHUFFLE,
            Phase::Dawn => self.elapsed() < RESHUFFLE,
            Phase::Day | Phase::Dusk => false,
        }
    }

    /// Hết màn đen, còn bao nhiêu giây nữa sói mới được săn.
    pub fn head_start(&self) -> Option<f32> {
        let left = BLACKOUT + HEAD_START - self.elapsed();
        (self.phase() == Phase::Night && !self.blackout() && left > 0.0).then_some(left)
    }

    /// Tua tới khi pha hiện tại chỉ còn `seconds` giây, không bao giờ lùi.
    pub fn hurry(&mut self, seconds: f32) {
        self.0 += (self.now().remaining - seconds).max(0.0);
    }

    fn now(&self) -> Now {
        // Chủ phòng có thể gửi NaN hoặc số khổng lồ, không được làm sập máy khách.
        let sane = (0.0..1e6).contains(&self.0);
        let time = if sane { self.0 } else { 0.0 };
        let day = (time / CYCLE) as u32 + 1;
        let mut t = time % CYCLE;
        for (phase, length, from, to) in PHASES {
            if t < length {
                return Now {
                    day,
                    phase,
                    elapsed: t,
                    remaining: length - t,
                    sun_angle: from.lerp(to, t / length).to_radians(),
                };
            }
            t -= length;
        }
        unreachable!("CYCLE phải bằng tổng thời lượng các pha")
    }
}

#[derive(Component)]
struct Sun;
/// Chỉ là đèn; hình mặt trăng nằm thấp hơn để nhìn thấy được khi chơi.
#[derive(Component)]
struct Moon;
#[derive(Component)]
struct Hud;

pub fn plugin(app: &mut App) {
    app.init_resource::<Clock>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                tick.in_set(Server::Think),
                follow_server.run_if(in_state(ClientState::Connected)),
                (update_sky, update_hud).after(tick),
            ),
        );
}

pub fn font(size: f32) -> TextFont {
    TextFont {
        // Font hệ thống lo ký tự mà Alegreya thiếu (♥) và cả khi thiếu file font.
        font: FontSource::families("Alegreya Sans, sans-serif"),
        font_size: FontSize::Px(size),
        // Chữ số mặc định của Alegreya cao thấp không đều, đồng hồ đếm trông bị nhảy.
        font_features: [FontFeatureTag::LINING_FIGURES].into(),
        ..default()
    }
}

/// Chữ lớn: tên game, tên bảng, thông báo giữa màn hình.
pub fn title(size: f32) -> TextFont {
    TextFont {
        font: FontSource::families("Grenze Gotisch, Alegreya Sans, sans-serif"),
        weight: FontWeight::SEMIBOLD,
        ..font(size)
    }
}

/// Bán kính vòm trời, xa hơn mép đất.
const SKY: f32 = 900.0;
const STARS: u32 = 1100;
const STAR_SIDES: u32 = 6;
/// Bán kính mặt trăng (độ).
const MOON: f32 = 5.4;
/// Đồi xa: bán kính và chiều cao (m).
const HILLS: [(f32, f32); 2] = [(150.0, 20.0), (230.0, 38.0)];
/// Sương thấp cách tâm làng chừng này (m). Luôn ngoài hàng rào, để không che người hay vết máu.
const MIST: [f32; 3] = [74.5, 68.5, 62.5];

/// Vật liệu của các lớp trời; chỉ đổi màu và độ trong nên không cần shader riêng.
#[derive(Resource)]
struct Sky {
    haze: Handle<StandardMaterial>,
    sun: Handle<StandardMaterial>,
    moon: Handle<StandardMaterial>,
    stars: Handle<StandardMaterial>,
    hills: [Handle<StandardMaterial>; 2],
    mist: Handle<StandardMaterial>,
}

/// Màu trời và ánh sáng, chỉ phụ thuộc độ cao mặt trời nên không bao giờ nhảy giữa hai pha.
struct Look {
    daylight: f32,
    /// Mạnh nhất khi mặt trời sát chân trời.
    glow: f32,
    night: f32,
    zenith: LinearRgba,
    horizon: LinearRgba,
}

impl Look {
    fn at(height: f32) -> Self {
        let daylight = ((height + 0.15) / 0.45).clamp(0.0, 1.0);
        let glow = (1.0 - height.abs() / 0.35).max(0.0);
        let blend = |night: Color, day: Color, dusk: Color| {
            night.mix(&day, daylight).mix(&dusk, glow * 0.75).into()
        };
        Self {
            daylight,
            glow,
            night: ((-0.08 - height) / 0.2).clamp(0.0, 1.0),
            zenith: blend(
                Color::srgb(0.02, 0.03, 0.09),
                Color::srgb(0.2, 0.47, 0.82),
                Color::srgb(0.25, 0.25, 0.45),
            ),
            horizon: blend(
                Color::srgb(0.07, 0.1, 0.2),
                Color::srgb(0.66, 0.82, 0.93),
                Color::srgb(0.95, 0.52, 0.3),
            ),
        }
    }
}

/// Chỏm cầu quanh trục +Z, mỗi vòng là (góc lệch trục tính bằng độ, độ đục).
fn cap(rings: &[(f32, f32)]) -> Mesh {
    const SIDES: u32 = 48;
    let (mut points, mut colors, mut indices) = (vec![], vec![], vec![]);
    for (ring, &(angle, alpha)) in (0..).zip(rings) {
        for side in 0..SIDES {
            let around = Quat::from_rotation_z(side as f32 * TAU / SIDES as f32);
            let tilt = Quat::from_rotation_x(angle.to_radians());
            points.push(around * tilt * Vec3::Z * SKY);
            colors.push([1.0, 1.0, 1.0, alpha]);
            if ring > 0 {
                let (here, next) = (ring * SIDES + side, ring * SIDES + (side + 1) % SIDES);
                let (below, below_next) = (here - SIDES, next - SIDES);
                indices.extend([below, here, next, below, next, below_next]);
            }
        }
    }
    sky_mesh(points, colors, indices)
}

fn stars() -> Mesh {
    let (mut points, mut colors, mut indices) = (vec![], vec![], vec![]);
    let random = |seed: f32| (seed.sin() * 43_758.547).fract().abs();
    for i in 0..STARS {
        let seed = i as f32;
        let height = random(seed + 0.3);
        let around = Quat::from_rotation_y(random(seed * 1.7 + 5.1) * TAU);
        let turn = around * Quat::from_rotation_x(-height.asin());
        // Lũy thừa để đa số là sao mờ, chỉ vài ngôi sáng hẳn.
        let bright = random(seed * 2.3 + 9.7).powi(4);
        let size = 1.5 + 2.6 * bright;
        // Từ ngả vàng tới ngả xanh.
        let tint = random(seed * 3.3 + 2.9);
        let (red, blue) = (1.0 - 0.25 * tint, 0.75 + 0.25 * tint);
        // Sáng ở tâm, tan dần ra mép nên trông tròn và mềm.
        let center = points.len() as u32;
        points.push(turn * Vec3::Z * SKY);
        colors.push([red, 0.93, blue, 0.45 + 0.55 * bright]);
        for side in 0..STAR_SIDES {
            let corner = Vec2::from_angle(side as f32 * TAU / STAR_SIDES as f32) * size;
            points.push(turn * corner.extend(SKY));
            colors.push([red, 0.93, blue, 0.0]);
            let next = (side + 1) % STAR_SIDES;
            indices.extend([center, center + 1 + side, center + 1 + next]);
        }
    }
    sky_mesh(points, colors, indices)
}

/// Trăng có vết lõm; phần quầng quanh nó để nguyên màu trắng.
fn moon_face() -> Mesh {
    let mut rings: Vec<_> = (0..=14).map(|i| (MOON * i as f32 / 14.0, 1.0)).collect();
    rings.extend(
        [
            (0.15, 0.1),
            (1.5, 0.07),
            (5.0, 0.035),
            (10.0, 0.012),
            (20.0, 0.0),
        ]
        .map(|(out, light)| (MOON + out, light)),
    );
    let mut face = cap(&rings);
    let points: Vec<Vec3> = match face.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(points)) => {
            points.iter().map(|&point| point.into()).collect()
        }
        _ => return face,
    };
    let random = |seed: f32| (seed.sin() * 43_758.547).fract().abs();
    let edge = SKY * MOON.to_radians().sin();
    if let Some(VertexAttributeValues::Float32x4(colors)) =
        face.attribute_mut(Mesh::ATTRIBUTE_COLOR)
    {
        for (color, point) in colors.iter_mut().zip(points) {
            let at = point.xy() / edge;
            if at.length() > 1.01 {
                continue;
            }
            let dark: f32 = (0..22)
                .map(|i| {
                    let seed = i as f32;
                    let spot = Vec2::from_angle(random(seed + 1.3) * TAU)
                        * random(seed * 1.9 + 4.1).sqrt()
                        * 0.85;
                    let size = 0.1 + 0.32 * random(seed * 3.1 + 2.7);
                    0.75 * (1.0 - at.distance(spot) / size).max(0.0)
                })
                .sum();
            let shade = 1.0 - dark.min(0.65);
            *color = [shade, shade, shade * 1.03, color[3]];
        }
    }
    face
}

/// Dải đứng khép kín quanh làng; `point` cho vị trí và độ đục theo góc và hàng.
fn band(rows: u32, point: impl Fn(f32, u32) -> (Vec3, f32)) -> Mesh {
    const SIDES: u32 = 160;
    let (mut points, mut colors, mut indices) = (vec![], vec![], vec![]);
    for row in 0..rows {
        for side in 0..SIDES {
            let (at, alpha) = point(side as f32 * TAU / SIDES as f32, row);
            points.push(at);
            colors.push([1.0, 1.0, 1.0, alpha]);
            if row > 0 {
                let (here, next) = (row * SIDES + side, row * SIDES + (side + 1) % SIDES);
                let (below, below_next) = (here - SIDES, next - SIDES);
                indices.extend([below, here, next, below, next, below_next]);
            }
        }
    }
    sky_mesh(points, colors, indices)
}

fn hills(radius: f32, height: f32) -> Mesh {
    band(2, |angle, row| {
        let wave = 0.62
            + 0.22 * (angle * 5.0 + radius).sin()
            + 0.13 * (angle * 11.0 + radius * 2.0).sin()
            + 0.05 * (angle * 43.0).sin();
        let y = if row == 0 { -2.0 } else { height * wave };
        (
            Vec3::new(angle.sin() * radius, y, angle.cos() * radius),
            1.0,
        )
    })
}

fn mist(distance: f32) -> Mesh {
    const ROWS: [(f32, f32); 5] = [(0.0, 0.3), (1.8, 0.5), (3.6, 0.42), (5.6, 0.18), (8.5, 0.0)];
    band(ROWS.len() as u32, |angle, row| {
        let (y, alpha) = ROWS[row as usize];
        let side = Vec2::from_angle(angle);
        // Bám theo hàng rào vuông.
        let at = side * distance / side.abs().max_element();
        let lift = (angle * 13.0 + distance).sin();
        let thick = 0.6 + 0.25 * lift + 0.15 * (angle * 29.0 + distance * 3.0).sin();
        let y = y * (1.0 + 0.25 * (angle * 7.0 + distance).sin());
        (Vec3::new(at.x, y, at.y), alpha * thick)
    })
}

fn sky_mesh(points: Vec<Vec3>, colors: Vec<[f32; 4]>, indices: Vec<u32>) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut layer = |mesh: Mesh, order: f32| {
        let material = materials.add(StandardMaterial {
            unlit: true,
            fog_enabled: false,
            cull_mode: None,
            alpha_mode: AlphaMode::Blend,
            // Mọi lớp cùng tâm nên phải nói rõ lớp nào vẽ sau.
            depth_bias: order,
            ..default()
        });
        let layer = (
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            NotShadowCaster,
            NotShadowReceiver,
            NoFrustumCulling,
        );
        (layer, material)
    };
    // Nền trời là `ClearColor` (đỉnh trời); lớp này phủ màu chân trời, nhạt dần khi lên cao.
    let rise = [96, 90, 87, 84, 80, 75, 69, 62, 54, 44, 32, 18, 0];
    let haze = rise.map(|angle| {
        let up = 90.0 - angle as f32;
        (angle as f32, (-up.max(0.0) / 16.0).exp())
    });
    let (stars, stars_paint) = layer(stars(), 1.0);
    let (haze, haze_paint) = layer(cap(&haze), 2.0);
    let halo = |disc: f32, light: f32, reach: f32| {
        cap(&[
            (0.0, 1.0),
            (disc, 1.0),
            (disc + 0.15, light),
            (disc + reach * 0.1, light * 0.6),
            (disc + reach * 0.35, light * 0.22),
            // Tắt dần thật chậm, nếu không mép quầng hiện thành vòng tròn trên trời đêm.
            (disc + reach * 0.6, light * 0.06),
            (disc + reach, 0.0),
        ])
    };
    let (sun, sun_paint) = layer(halo(1.6, 0.04, 40.0), 3.0);
    let (moon, moon_paint) = layer(moon_face(), 4.0);
    let (mist, mist_paint) = {
        let mut all = mist(MIST[0]);
        for distance in &MIST[1..] {
            all.merge(&mist(*distance)).expect("cùng loại lưới");
        }
        // Vẽ sau các lớp trời.
        layer(all, 10.0)
    };
    let hills = HILLS.map(|(radius, height)| layer(hills(radius, height), 0.0));
    for (_, paint) in &hills {
        if let Some(mut paint) = materials.get_mut(paint) {
            paint.alpha_mode = AlphaMode::Opaque;
        }
    }
    commands.insert_resource(Sky {
        haze: haze_paint,
        sun: sun_paint,
        moon: moon_paint,
        stars: stars_paint,
        hills: hills.each_ref().map(|(_, paint)| paint.clone()),
        mist: mist_paint,
    });
    commands.spawn(mist);
    commands.spawn_batch(hills.map(|(hill, _)| hill));
    commands.spawn(stars);
    commands.spawn((
        haze,
        Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
    ));
    // Đèn quay lưng về phía +Z, nên chỏm cầu của nó nằm đúng chỗ ánh sáng phát ra.
    commands.spawn((Sun, sun, DirectionalLight::default()));
    commands.spawn((
        Moon,
        DirectionalLight {
            color: Color::srgb(0.6, 0.7, 1.0),
            ..default()
        },
        Transform::from_xyz(-1.0, 2.0, 1.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        moon,
        Transform::from_xyz(-1.0, 0.63, 1.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    commands.spawn((
        Hud,
        Text::default(),
        font(28.0),
        Node {
            position_type: PositionType::Absolute,
            top: px(16),
            left: px(20),
            ..default()
        },
    ));
}

fn tick(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mode: Res<Mode>,
    round: Single<&Round>,
    panel: Query<(), With<Panel>>,
    mut world_time: ResMut<Time<Virtual>>,
    mut clock: ResMut<Clock>,
) {
    let playing = round.stage == Stage::Playing;
    let skipping =
        playing && *mode == Mode::Solo && keys.pressed(KeyCode::KeyT) && panel.is_empty();
    let (clock_speed, world_speed) = match clock.phase() {
        _ if !skipping => (1.0, 1.0),
        // Tua cả đồng hồ thì có thể nhảy qua mất lúc đổi chỗ.
        _ if clock.blackout() => (1.0, SPEED_UP_WORLD),
        Phase::Day | Phase::Dawn => (SKIP_CLOCK, 1.0),
        Phase::Dusk | Phase::Night => (1.0, SPEED_UP_WORLD),
    };
    if world_time.relative_speed() != world_speed {
        world_time.set_relative_speed(world_speed);
    }
    if playing {
        clock.0 += time.delta_secs() * clock_speed;
    }
}

fn follow_server(round: Single<&Round>, mut clock: ResMut<Clock>) {
    clock.0 = round.clock;
}

fn update_sky(
    clock: Res<Clock>,
    settings: Res<Settings>,
    mut sun: Single<(&mut Transform, &mut DirectionalLight), (With<Sun>, Without<Moon>)>,
    mut moon: Single<&mut DirectionalLight, With<Moon>>,
    sky: Res<Sky>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut fogs: Query<&mut DistanceFog>,
    mut background: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
) {
    let angle = clock.now().sun_angle;
    let height = angle.sin();
    let Look {
        daylight,
        glow,
        night,
        zenith,
        horizon,
    } = Look::at(height);

    let (transform, light) = &mut *sun;
    **transform = Transform::from_xyz(angle.cos(), height, 0.4).looking_at(Vec3::ZERO, Vec3::Y);
    light.illuminance = 10_000.0 * (height / 0.3).clamp(0.0, 1.0);
    light.color = Color::srgb(1.0, 0.95, 0.85).mix(&Color::srgb(1.0, 0.5, 0.25), glow);
    moon.illuminance = 1_500.0 * (1.0 - daylight);
    // Bevy vẫn tính bóng cho đèn đã tắt, tốn gấp đôi mà không thấy gì.
    let shadows = settings.quality != Quality::Light;
    light.shadow_maps_enabled = shadows && light.illuminance > 0.0;
    moon.shadow_maps_enabled = shadows && moon.illuminance > 0.0;

    background.0 = zenith.into();
    // Ở mức Đẹp đã có quầng sáng thật, mặt trời chói như cũ sẽ làm trắng cả mảng trời.
    let blaze = if settings.quality == Quality::High {
        4.0
    } else {
        16.0
    };
    let sunshine = LinearRgba::from(light.color) * blaze;
    // Đồi tối hơn chân trời, sương sáng hơn một chút; cả hai đổi màu theo giờ.
    let hill = |fade: f32| {
        let k = 0.65.lerp(0.2, daylight) * fade;
        LinearRgba::rgb(
            horizon.red * k,
            horizon.green * k * 1.1,
            horizon.blue * k * 0.8,
        )
    };
    let haze = LinearRgba::rgb(0.09, 0.135, 0.27)
        .mix(&LinearRgba::rgb(0.75, 0.83, 0.85), daylight)
        .mix(&horizon, glow * 0.6);
    for (paint, color) in [
        (&sky.hills[0], hill(1.0)),
        (&sky.hills[1], hill(1.4)),
        (&sky.mist, haze),
        (&sky.haze, horizon),
        (&sky.sun, sunshine.with_alpha(1.0)),
        (&sky.moon, LinearRgba::rgb(2.2, 2.3, 2.5).with_alpha(night)),
        (&sky.stars, LinearRgba::WHITE.with_alpha(night)),
    ] {
        if let Some(mut paint) = materials.get_mut(paint) {
            paint.base_color = color.into();
        }
    }
    // Giống nhau ở mọi mức chất lượng để không ai nhìn xa hơn ai; đêm thì lùi ra ngoài tầm làng.
    for mut fog in &mut fogs {
        fog.color = horizon.into();
        fog.falloff = FogFalloff::Linear {
            start: 90.0.lerp(50.0, daylight),
            end: 290.0,
        };
    }
    ambient.color = Color::srgb(0.5, 0.6, 1.0).mix(&Color::WHITE, daylight);
    ambient.brightness = 250.0.lerp(500.0, daylight);
}

fn update_hud(clock: Res<Clock>, mode: Res<Mode>, mut hud: Single<&mut Text, With<Hud>>) {
    if *mode == Mode::Menu {
        return;
    }
    let now = clock.now();
    let name = match now.phase {
        Phase::Day => "Ban ngày",
        Phase::Dusk => "Hoàng hôn",
        Phase::Night => "Ban đêm",
        Phase::Dawn => "Bình minh",
    };
    let seconds = now.remaining.ceil() as u32;
    let text = format!(
        "Ngày {} · {name} · {}:{:02}",
        now.day,
        seconds / 60,
        seconds % 60
    );
    hud.set_if_neq(Text(text));
}

#[cfg(test)]
mod tests {
    use bevy::color::color_difference::EuclideanDistance;

    use super::*;

    #[test]
    fn phases_follow_each_other_and_wrap_to_the_next_day() {
        assert_eq!(PHASES.iter().map(|p| p.1).sum::<f32>(), CYCLE);
        for (t, day, phase, remaining) in [
            (0.0, 1, Phase::Day, 90.0),
            (89.0, 1, Phase::Day, 1.0),
            (90.0, 1, Phase::Dusk, 90.0),
            (180.0, 1, Phase::Night, 128.0),
            (308.0, 1, Phase::Dawn, 15.0),
            (323.0, 2, Phase::Day, 90.0),
        ] {
            let now = Clock(t).now();
            assert_eq!((now.day, now.phase, now.remaining), (day, phase, remaining));
        }
    }

    #[test]
    fn only_lights_that_shine_cast_shadows() {
        let mut app = App::new();
        app.init_resource::<Clock>()
            .init_resource::<Settings>()
            .init_resource::<ClearColor>()
            .init_resource::<GlobalAmbientLight>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_systems(Startup, setup)
            .add_systems(Update, update_sky);
        let mut shadows = |time, quality| {
            app.insert_resource(Clock(time));
            app.world_mut().resource_mut::<Settings>().quality = quality;
            app.update();
            let world = app.world_mut();
            let mut sun = world.query_filtered::<&DirectionalLight, With<Sun>>();
            let sun = sun.single(world).unwrap().shadow_maps_enabled;
            let mut moon = world.query_filtered::<&DirectionalLight, With<Moon>>();
            (sun, moon.single(world).unwrap().shadow_maps_enabled)
        };
        let (noon, midnight) = (45.0, 240.0);
        assert_eq!(shadows(noon, Quality::High), (true, false));
        assert_eq!(shadows(midnight, Quality::Medium), (false, true));
        assert_eq!(shadows(noon, Quality::Light), (false, false));
        assert_eq!(shadows(midnight, Quality::Light), (false, false));
    }

    #[test]
    fn mist_stays_outside_the_fence() {
        for distance in MIST {
            let mesh = mist(distance);
            let points = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap();
            for [x, _, z] in points.as_float3().unwrap() {
                assert!(x.abs().max(z.abs()) > 61.0);
            }
        }
    }

    #[test]
    fn sky_changes_smoothly_all_day() {
        let look = |time: f32| Look::at(Clock(time).now().sun_angle.sin());
        for step in 0..(CYCLE * 10.0) as u32 {
            let (now, next) = (look(step as f32 / 10.0), look((step + 1) as f32 / 10.0));
            for (a, b) in [(now.zenith, next.zenith), (now.horizon, next.horizon)] {
                assert!(a.distance(&b) < 0.02, "giây {}", step / 10);
            }
            assert!((now.night - next.night).abs() < 0.05);
        }
        let (noon, midnight) = (look(45.0), look(240.0));
        assert_eq!((noon.night, midnight.night), (0.0, 1.0));
    }

    #[test]
    fn sun_never_jumps_between_phases() {
        for pair in PHASES.windows(2) {
            assert_eq!(pair[0].3, pair[1].2);
        }
        assert_eq!(PHASES[3].3 - 360.0, PHASES[0].2);
    }
}
