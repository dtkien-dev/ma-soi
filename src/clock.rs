//! Chu kỳ Ngày → Hoàng hôn → Đêm → Bình minh, cùng mặt trời, mặt trăng và màu trời.

use bevy_replicon::prelude::*;

use crate::{
    net::{Mode, Server},
    round::{Round, Stage},
    settings::{Quality, Settings},
};
use bevy::{prelude::*, text::GenericFontFamily};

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
    (Phase::Night, 120.0, 190.0, 350.0),
    (Phase::Dawn, 15.0, 350.0, 375.0),
];
pub const CYCLE: f32 = 315.0;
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

    /// Tua tới khi pha hiện tại chỉ còn `seconds` giây, không bao giờ lùi.
    pub fn hurry(&mut self, seconds: f32) {
        self.0 += (self.now().remaining - seconds).max(0.0);
    }

    fn now(&self) -> Now {
        let day = (self.0 / CYCLE) as u32 + 1;
        let mut t = self.0 % CYCLE;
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
        font: FontSource::Generic(GenericFontFamily::SansSerif),
        font_size: FontSize::Px(size),
        ..default()
    }
}

fn setup(mut commands: Commands) {
    commands.spawn((Sun, DirectionalLight::default()));
    commands.spawn((
        Moon,
        DirectionalLight {
            color: Color::srgb(0.6, 0.7, 1.0),
            ..default()
        },
        Transform::from_xyz(-1.0, 2.0, 1.0).looking_at(Vec3::ZERO, Vec3::Y),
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
    mut world_time: ResMut<Time<Virtual>>,
    mut clock: ResMut<Clock>,
) {
    let playing = round.stage == Stage::Playing;
    let skipping = playing && *mode == Mode::Solo && keys.pressed(KeyCode::KeyT);
    let (clock_speed, world_speed) = match clock.phase() {
        _ if !skipping => (1.0, 1.0),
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
    mut sky: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
) {
    let angle = clock.now().sun_angle;
    let height = angle.sin();
    let daylight = ((height + 0.15) / 0.45).clamp(0.0, 1.0);
    // Mạnh nhất khi mặt trời sát chân trời.
    let glow = (1.0 - height.abs() / 0.35).max(0.0);

    let (transform, light) = &mut *sun;
    **transform = Transform::from_xyz(angle.cos(), height, 0.4).looking_at(Vec3::ZERO, Vec3::Y);
    light.illuminance = 10_000.0 * (height / 0.3).clamp(0.0, 1.0);
    light.color = Color::srgb(1.0, 0.95, 0.85).mix(&Color::srgb(1.0, 0.5, 0.25), glow);
    moon.illuminance = 1_500.0 * (1.0 - daylight);
    // Bevy vẫn tính bóng cho đèn đã tắt, tốn gấp đôi mà không thấy gì.
    let shadows = settings.quality != Quality::Light;
    light.shadow_maps_enabled = shadows && light.illuminance > 0.0;
    moon.shadow_maps_enabled = shadows && moon.illuminance > 0.0;

    sky.0 = Color::srgb(0.02, 0.03, 0.08)
        .mix(&Color::srgb(0.45, 0.7, 0.95), daylight)
        .mix(&Color::srgb(0.9, 0.45, 0.25), glow * 0.6);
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
    use super::*;

    #[test]
    fn phases_follow_each_other_and_wrap_to_the_next_day() {
        assert_eq!(PHASES.iter().map(|p| p.1).sum::<f32>(), CYCLE);
        for (t, day, phase, remaining) in [
            (0.0, 1, Phase::Day, 90.0),
            (89.0, 1, Phase::Day, 1.0),
            (90.0, 1, Phase::Dusk, 90.0),
            (180.0, 1, Phase::Night, 120.0),
            (300.0, 1, Phase::Dawn, 15.0),
            (315.0, 2, Phase::Day, 90.0),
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
    fn sun_never_jumps_between_phases() {
        for pair in PHASES.windows(2) {
            assert_eq!(pair[0].3, pair[1].2);
        }
        assert_eq!(PHASES[3].3 - 360.0, PHASES[0].2);
    }
}
