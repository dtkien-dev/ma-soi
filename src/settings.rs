//! Cài đặt của máy này: đồ họa, âm lượng, chuột; bảng chỉnh và file lưu.

use std::{
    fmt::Debug,
    fs,
    num::NonZeroU8,
    path::{Path, PathBuf},
    time::Duration,
};

use bevy::{
    audio::Volume,
    camera::{Hdr, RenderTarget},
    light::{CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap},
    post_process::bloom::{Bloom, BloomPrefilter},
    prelude::*,
    render::render_resource::TextureFormat,
    window::{
        CursorGrabMode, CursorOptions, MonitorSelection, PresentMode, PrimaryWindow, WindowMode,
    },
    winit::{UpdateMode, WinitSettings},
};

use crate::{
    clock::{font, title},
    guide::open_book,
    hud::{Menu, button},
    net::{Mode, News},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Light,
    Medium,
    High,
}

/// Các nấc của từng mục; bấm vào mục thì sang nấc kế tiếp.
const QUALITIES: [Quality; 3] = [Quality::Light, Quality::Medium, Quality::High];
const FRAME_LIMITS: [u8; 3] = [30, 60, 0];
const VOLUMES: [u8; 5] = [0, 25, 50, 75, 100];
const MOUSE_SPEEDS: [u8; 5] = [50, 75, 100, 150, 200];
const SCREENS: [bool; 2] = [false, true];
const GUIDES: [bool; 2] = [true, false];
const BLOOD: [bool; 2] = [false, true];

/// Mức Nhẹ vẽ thế giới tối đa chừng này dòng rồi phóng to; chữ vẫn vẽ ở độ phân giải thật.
/// Không dùng scale factor của cửa sổ vì nó chỉ thu nhỏ chữ, số điểm ảnh phải vẽ không đổi.
const LIGHT_LINES: u32 = 720;

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Settings {
    pub quality: Quality,
    /// Khung hình mỗi giây, 0 là không giới hạn.
    frame_limit: u8,
    /// Phần trăm.
    volume: u8,
    /// Phần trăm so với độ nhạy gốc.
    pub mouse_speed: u8,
    fullscreen: bool,
    /// Có hiện lời hướng dẫn và nhắc phím khi chơi không.
    pub guide: bool,
    /// Máu nâu xám, không bóng, không loang. Cỡ và độ sáng không đổi vì máu là manh mối.
    pub less_blood: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            quality: Quality::Medium,
            frame_limit: 60,
            volume: 100,
            mouse_speed: 100,
            fullscreen: false,
            guide: true,
            less_blood: false,
        }
    }
}

impl Settings {
    /// Thiếu file, sai chữ hay giá trị lạ thì mục đó giữ mặc định.
    pub fn load(file: &Path) -> Self {
        let mut settings = Self::default();
        let text = fs::read_to_string(file).unwrap_or_default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match key {
                "quality" => read(&QUALITIES, value, &mut settings.quality),
                "frame_limit" => read(&FRAME_LIMITS, value, &mut settings.frame_limit),
                "volume" => read(&VOLUMES, value, &mut settings.volume),
                "mouse_speed" => read(&MOUSE_SPEEDS, value, &mut settings.mouse_speed),
                "fullscreen" => read(&SCREENS, value, &mut settings.fullscreen),
                "guide" => read(&GUIDES, value, &mut settings.guide),
                "less_blood" => read(&BLOOD, value, &mut settings.less_blood),
                _ => {}
            }
        }
        settings
    }

    /// `main` gọi trước khi mở cửa sổ, vì macOS có lúc bỏ qua lệnh toàn màn hình khi cửa sổ vừa hiện.
    pub fn apply_to(&self, window: &mut Window) {
        window.present_mode = if self.frame_limit == 0 {
            PresentMode::AutoNoVsync
        } else {
            PresentMode::AutoVsync
        };
        window.mode = if self.fullscreen {
            WindowMode::BorderlessFullscreen(MonitorSelection::Current)
        } else {
            WindowMode::Windowed
        };
    }

    fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(
            file,
            format!(
                "quality={:?}\nframe_limit={}\nvolume={}\nmouse_speed={}\nfullscreen={}\nguide={}\nless_blood={}\n",
                self.quality,
                self.frame_limit,
                self.volume,
                self.mouse_speed,
                self.fullscreen,
                self.guide,
                self.less_blood
            ),
        )
    }
}

fn read<T: Copy + Debug>(steps: &[T], text: &str, value: &mut T) {
    if let Some(step) = steps.iter().find(|step| format!("{step:?}") == text.trim()) {
        *value = *step;
    }
}

fn next<T: Copy + PartialEq>(steps: &[T], value: &mut T) {
    let now = steps.iter().position(|step| step == value);
    *value = steps[now.map_or(0, |now| (now + 1) % steps.len())];
}

/// Nơi lưu. Chỉ `main` đặt, nên test không bao giờ chạm file thật của người dùng.
#[derive(Resource)]
pub struct SettingsFile(pub PathBuf);

/// Bảng nào nên mở. Bảng thật chỉ hiện hay mất ở cuối khung hình, để cú bấm "Đóng" vẫn được tính
/// là bấm vào bảng chứ không khóa chuột.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub enum Open {
    #[default]
    Nothing,
    Settings,
    /// Trang của bảng Hướng dẫn chơi.
    Guide(usize),
}

/// Mã thoát báo cho `main` mở lại game ở menu.
// shortcut: về menu bằng cách mở lại cả game nên mất vài giây; muốn nhanh hơn thì phải tự dọn từng
// trạng thái của ván và kết nối.
pub const BACK_TO_MENU: AppExit = AppExit::Error(NonZeroU8::MAX);

#[derive(Component)]
pub struct Panel;
#[derive(Component, Clone, Copy, Debug, PartialEq)]
enum Item {
    Quality,
    FrameLimit,
    Volume,
    MouseSpeed,
    Fullscreen,
    Guide,
    Blood,
    HowTo,
    Close,
    Leave,
}
/// Camera và tấm hình phóng to thế giới ở mức Nhẹ.
#[derive(Component)]
struct Upscale;

pub fn plugin(app: &mut App) {
    app.init_resource::<Settings>()
        .init_resource::<Open>()
        .init_resource::<UiScale>()
        .add_systems(
            Update,
            (
                escape.before(crate::player::grab_mouse),
                guide_key.run_if(|mode: Res<Mode>| *mode != Mode::Menu),
                label_panel,
                (apply_graphics, apply_volume).run_if(resource_changed::<Settings>),
                scale_ui,
                limit_resolution.run_if(resource_exists::<Assets<Image>>),
            ),
        )
        .add_systems(Last, show_panel.run_if(resource_changed::<Open>));
}

pub fn panel_closed(panel: Query<(), With<Panel>>) -> bool {
    panel.is_empty()
}

/// Esc lần đầu thả chuột; khi chuột đã thả thì mở hoặc đóng bảng.
fn escape(keys: Res<ButtonInput<KeyCode>>, cursor: Single<&CursorOptions>, mut open: ResMut<Open>) {
    if keys.just_pressed(KeyCode::Escape) && cursor.grab_mode == CursorGrabMode::None {
        *open = if *open == Open::Nothing {
            Open::Settings
        } else {
            Open::Nothing
        };
    }
}

fn guide_key(keys: Res<ButtonInput<KeyCode>>, mut commands: Commands) {
    if keys.just_pressed(KeyCode::KeyH) {
        commands.queue(|world: &mut World| {
            choose(world, Item::Guide);
            let text = if world.resource::<Settings>().guide {
                "Đã bật hướng dẫn."
            } else {
                "Đã tắt hướng dẫn. Bấm H để bật lại."
            };
            // `News` ghi thẳng, không qua `ToClients`, nên chỉ hiện trên máy này.
            world.write_message(News(text.into()));
        });
    }
}

fn show_panel(
    open: Res<Open>,
    panels: Query<Entity, With<Panel>>,
    mut menus: Query<&mut Visibility, With<Menu>>,
    mut commands: Commands,
) {
    for panel in &panels {
        commands.entity(panel).despawn();
    }
    for mut menu in &mut menus {
        *menu = if *open == Open::Nothing {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    match *open {
        Open::Nothing => return,
        Open::Guide(page) => return open_book(&mut commands, page),
        Open::Settings => {}
    }
    commands
        .spawn((
            Panel,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(6),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.02, 0.06, 0.6)),
            GlobalZIndex(1),
        ))
        .with_children(|panel| {
            panel.spawn((Text::new("Cài đặt"), title(56.0)));
            for item in [
                Item::Quality,
                Item::FrameLimit,
                Item::Volume,
                Item::MouseSpeed,
                Item::Fullscreen,
                Item::Guide,
                Item::Blood,
                Item::HowTo,
                Item::Close,
                Item::Leave,
            ] {
                panel
                    .spawn((item, button()))
                    .with_child((Text::default(), font(24.0)))
                    .observe(move |_: On<PointerClick>, mut commands: Commands| {
                        commands.queue(move |world: &mut World| choose(world, item));
                    });
            }
        });
}

fn choose(world: &mut World, item: Item) {
    if item == Item::Leave {
        world.write_message(if *world.resource::<Mode>() == Mode::Menu {
            AppExit::Success
        } else {
            BACK_TO_MENU
        });
        return;
    }
    let leave_for = match item {
        Item::Close => Some(Open::Nothing),
        Item::HowTo => Some(Open::Guide(0)),
        _ => None,
    };
    if let Some(open) = leave_for {
        world.insert_resource(open);
        return;
    }
    let mut settings = world.resource_mut::<Settings>();
    match item {
        Item::Quality => next(&QUALITIES, &mut settings.quality),
        Item::FrameLimit => next(&FRAME_LIMITS, &mut settings.frame_limit),
        Item::Volume => next(&VOLUMES, &mut settings.volume),
        Item::MouseSpeed => next(&MOUSE_SPEEDS, &mut settings.mouse_speed),
        Item::Fullscreen => next(&SCREENS, &mut settings.fullscreen),
        Item::Guide => next(&GUIDES, &mut settings.guide),
        Item::Blood => next(&BLOOD, &mut settings.less_blood),
        Item::HowTo | Item::Close | Item::Leave => {}
    }
    if let Some(file) = world.get_resource::<SettingsFile>()
        && let Err(error) = world.resource::<Settings>().save(&file.0)
    {
        warn!("Không lưu được cài đặt vào {}: {error}", file.0.display());
    }
}

fn label_panel(
    settings: Res<Settings>,
    mode: Res<Mode>,
    items: Query<(&Item, &Children)>,
    mut texts: Query<&mut Text>,
) {
    for (item, children) in &items {
        let label = match item {
            Item::Quality => format!(
                "Chất lượng: {}",
                match settings.quality {
                    Quality::Light => "Nhẹ",
                    Quality::Medium => "Vừa",
                    Quality::High => "Đẹp",
                }
            ),
            Item::FrameLimit if settings.frame_limit == 0 => "Khung hình: Không giới hạn".into(),
            Item::FrameLimit => format!("Khung hình: tối đa {} mỗi giây", settings.frame_limit),
            Item::Volume if settings.volume == 0 => "Âm lượng: Tắt tiếng".into(),
            Item::Volume => format!("Âm lượng: {}%", settings.volume),
            Item::MouseSpeed => format!("Độ nhạy chuột: {}%", settings.mouse_speed),
            Item::Fullscreen if settings.fullscreen => "Màn hình: Toàn màn hình".into(),
            Item::Fullscreen => "Màn hình: Cửa sổ".into(),
            Item::Guide if settings.guide => "Hướng dẫn: Bật (H)".into(),
            Item::Guide => "Hướng dẫn: Tắt (H)".into(),
            Item::Blood if settings.less_blood => "Máu: Giảm".into(),
            Item::Blood => "Máu: Đầy đủ".into(),
            Item::HowTo => "Xem cách chơi".into(),
            Item::Close => "Đóng (Esc)".into(),
            Item::Leave => match *mode {
                Mode::Menu => "Thoát game",
                Mode::Host => "Về menu chính (đóng phòng)",
                Mode::Solo | Mode::Join(_) => "Về menu chính",
            }
            .into(),
        };
        for &child in children {
            if let Ok(mut text) = texts.get_mut(child) {
                text.set_if_neq(Text(label.clone()));
            }
        }
    }
}

fn apply_graphics(
    settings: Res<Settings>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    cameras: Query<Entity, With<Camera3d>>,
    mut shadows: Query<&mut CascadeShadowConfig>,
    mut commands: Commands,
) {
    for mut window in &mut windows {
        settings.apply_to(&mut window);
    }
    commands.insert_resource(if settings.frame_limit == 0 {
        WinitSettings::game()
    } else {
        // Chỉ đồng hồ mới đánh thức game, nếu không rê chuột sẽ vượt giới hạn.
        let mode = UpdateMode::Reactive {
            wait: Duration::from_secs_f64(1.0 / f64::from(settings.frame_limit)),
            react_to_device_events: false,
            react_to_user_events: false,
            react_to_window_events: false,
        };
        WinitSettings {
            focused_mode: mode,
            unfocused_mode: mode,
        }
    });

    let high = settings.quality == Quality::High;
    for camera in &cameras {
        let mut camera = commands.entity(camera);
        camera.insert(if settings.quality == Quality::Light {
            Msaa::Off
        } else {
            Msaa::Sample4
        });
        if high {
            camera.insert(glow());
        } else {
            camera.remove::<(Bloom, Hdr)>();
        }
    }
    commands.insert_resource(DirectionalLightShadowMap {
        size: if high { 2048 } else { 1024 },
    });
    // Mỗi tầng bóng là một lần vẽ lại cả làng, tốn hơn nhiều so với cỡ ảnh bóng. Bóng xa hơn 60 m
    // chỉ còn là vệt mờ ở rìa rừng.
    for mut config in &mut shadows {
        *config = CascadeShadowConfigBuilder {
            num_cascades: 2,
            maximum_distance: 60.0,
            ..default()
        }
        .build();
    }
}

/// Quầng quanh lửa, mắt sói và mặt trăng; ngưỡng cao để tường trắng và trời ban ngày không nhòe.
fn glow() -> Bloom {
    Bloom {
        intensity: 0.05,
        prefilter: BloomPrefilter {
            threshold: 1.2,
            threshold_softness: 0.2,
        },
        max_mip_dimension: 256,
        ..Bloom::OLD_SCHOOL
    }
}

fn apply_volume(
    settings: Res<Settings>,
    mut playing: Query<(
        &PlaybackSettings,
        Option<&mut AudioSink>,
        Option<&mut SpatialAudioSink>,
    )>,
    mut commands: Commands,
) {
    let volume = Volume::Linear(f32::from(settings.volume) / 100.0);
    commands.insert_resource(GlobalVolume::new(volume));
    // Âm lượng tổng chỉ áp dụng cho tiếng mới, tiếng đang phát phải chỉnh riêng.
    for (sound, flat, spatial) in &mut playing {
        if let Some(mut sink) = flat {
            sink.set_volume(sound.volume * volume);
        }
        if let Some(mut sink) = spatial {
            sink.set_volume(sound.volume * volume);
        }
    }
}

/// Chữ và bảng được dựng cho cửa sổ 1280 x 720; cửa sổ lớn hơn thì phóng theo, thấp hơn thì
/// thu nhỏ để không cắt mất nút cuối bảng.
fn scale_ui(
    window: Single<&Window, (With<PrimaryWindow>, Changed<Window>)>,
    mut scale: ResMut<UiScale>,
) {
    // Chặn dưới để cửa sổ thu về cao 0 không làm hỏng bố cục.
    let wanted = (window.height() / 720.0)
        .min((window.width() / 1280.0).max(1.0))
        .max(0.5);
    if scale.0 != wanted {
        scale.0 = wanted;
    }
}

fn limit_resolution(
    settings: Res<Settings>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut camera: Single<(Entity, &RenderTarget, &mut Projection), With<Camera3d>>,
    upscales: Query<Entity, With<Upscale>>,
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
) {
    let full = window.physical_size();
    let wanted = (settings.quality == Quality::Light && full.y > LIGHT_LINES)
        .then(|| UVec2::new((full.x * LIGHT_LINES / full.y).max(1), LIGHT_LINES));
    let (entity, target, projection) = &mut *camera;
    let now = target
        .as_image()
        .and_then(|image| images.get(image))
        .map(Image::size);
    if wanted == now {
        return;
    }
    // Bevy chỉ tính lại cỡ khung vẽ khi `Projection` đổi, nếu không chữ và chuột sẽ lệch.
    projection.set_changed();
    for upscale in &upscales {
        commands.entity(upscale).despawn();
    }
    let Some(size) = wanted else {
        commands.entity(*entity).insert(RenderTarget::default());
        return;
    };
    let image = images.add(Image::new_target_texture(
        size.x,
        size.y,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    commands
        .entity(*entity)
        .insert(RenderTarget::Image(image.clone().into()));
    commands.spawn((
        Upscale,
        Camera2d,
        Camera {
            order: 1,
            ..default()
        },
        Msaa::Off,
    ));
    commands.spawn((
        Upscale,
        ImageNode::new(image),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        GlobalZIndex(-1),
        Pickable::IGNORE,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// File tạm riêng cho từng test, tự xóa khi xong.
    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("ma-soi-test-{}-{name}", std::process::id()));
            Self(folder)
        }

        fn file(&self) -> PathBuf {
            self.0.join("settings.txt")
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn choices_survive_a_restart() {
        let temp = Temp::new("restart");
        let mut world = World::new();
        world.init_resource::<Settings>();
        world.insert_resource(SettingsFile(temp.file()));
        for item in [
            Item::Quality,
            Item::FrameLimit,
            Item::Volume,
            Item::MouseSpeed,
            Item::Fullscreen,
            Item::Guide,
            Item::Blood,
        ] {
            choose(&mut world, item);
        }
        let expected = Settings {
            quality: Quality::High,
            frame_limit: 0,
            volume: 0,
            mouse_speed: 150,
            fullscreen: true,
            guide: false,
            less_blood: true,
        };
        assert_eq!(*world.resource::<Settings>(), expected);
        assert_eq!(Settings::load(&temp.file()), expected);
    }

    #[test]
    fn leaving_quits_from_the_menu_and_restarts_from_a_round() {
        for (mode, expected) in [
            (Mode::Menu, AppExit::Success),
            (Mode::Solo, BACK_TO_MENU),
            (Mode::Host, BACK_TO_MENU),
        ] {
            let mut world = World::new();
            world.insert_resource(mode);
            world.init_resource::<Messages<AppExit>>();
            choose(&mut world, Item::Leave);
            let mut exits = world.resource_mut::<Messages<AppExit>>();
            assert_eq!(exits.drain().collect::<Vec<_>>(), [expected]);
        }
    }

    #[test]
    fn missing_or_broken_files_fall_back_to_defaults() {
        let temp = Temp::new("broken");
        assert_eq!(Settings::load(&temp.file()), Settings::default());
        fs::create_dir_all(&temp.0).unwrap();
        for bytes in [
            &b"\xff\xfe\x00rubbish"[..],
            b"",
            b"quality\n=\n==\nvolume=-1\nmouse_speed=0\nframe_limit=999999\nquality=Ultra",
        ] {
            fs::write(temp.file(), bytes).unwrap();
            assert_eq!(Settings::load(&temp.file()), Settings::default());
        }
        // Một dòng hỏng không làm mất các dòng còn tốt.
        fs::write(temp.file(), "volume=9000\r\nquality=Light\r\n").unwrap();
        let expected = Settings {
            quality: Quality::Light,
            ..default()
        };
        assert_eq!(Settings::load(&temp.file()), expected);
    }

    #[test]
    fn failing_to_save_still_applies_the_choice() {
        let temp = Temp::new("readonly");
        // Thư mục cha lại là một file nên không thể ghi vào trong.
        fs::write(&temp.0, "").unwrap();
        let mut world = World::new();
        world.init_resource::<Settings>();
        world.insert_resource(SettingsFile(temp.file()));
        choose(&mut world, Item::Quality);
        assert_eq!(world.resource::<Settings>().quality, Quality::High);
        fs::remove_file(&temp.0).unwrap();
    }

    #[test]
    fn only_high_quality_glows() {
        let mut app = App::new();
        app.init_resource::<Settings>()
            .add_systems(Update, apply_graphics);
        let camera = app.world_mut().spawn(Camera3d::default()).id();
        for quality in [
            Quality::High,
            Quality::Medium,
            Quality::High,
            Quality::Light,
        ] {
            app.world_mut().resource_mut::<Settings>().quality = quality;
            app.update();
            let camera = app.world().entity(camera);
            let high = quality == Quality::High;
            assert_eq!(camera.contains::<Bloom>(), high);
            // Còn sót `Hdr` thì mức Nhẹ và Vừa chậm đi mà không được gì.
            assert_eq!(camera.contains::<Hdr>(), high);
            let smooth = camera.get::<Msaa>() == Some(&Msaa::Sample4);
            assert_eq!(smooth, quality != Quality::Light);
        }
    }

    #[test]
    fn interface_grows_with_the_window_and_shrinks_only_when_it_is_short() {
        let mut app = App::new();
        app.init_resource::<UiScale>().add_systems(Update, scale_ui);
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        for (width, height, scale) in [
            (1280.0, 720.0, 1.0),
            (1920.0, 1080.0, 1.5),
            (2560.0, 1440.0, 2.0),
            (800.0, 600.0, 600.0 / 720.0),
            // Cửa sổ cao mà hẹp: bảng rộng nhất vẫn phải lọt.
            (1280.0, 1440.0, 1.0),
        ] {
            let mut window = app.world_mut().get_mut::<Window>(window).unwrap();
            window.resolution.set(width, height);
            app.update();
            assert_eq!(app.world().resource::<UiScale>().0, scale);
        }
    }

    #[test]
    fn light_quality_draws_a_smaller_world_and_others_restore_it() {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .init_resource::<Settings>()
            .add_systems(Update, limit_resolution);
        let window = Window {
            resolution: (2560, 1440).into(),
            ..default()
        };
        app.world_mut().spawn((window, PrimaryWindow));
        app.world_mut().spawn(Camera3d::default());
        for (quality, size, helpers) in [
            (Quality::Medium, None, 0),
            (Quality::Light, Some(UVec2::new(1280, 720)), 2),
            (Quality::High, None, 0),
        ] {
            app.world_mut().resource_mut::<Settings>().quality = quality;
            app.update();
            let world = app.world_mut();
            let mut cameras = world.query_filtered::<&RenderTarget, With<Camera3d>>();
            let image = cameras.single(world).unwrap().as_image().cloned();
            let images = world.resource::<Assets<Image>>();
            assert_eq!(image.map(|image| images.get(&image).unwrap().size()), size);
            let mut upscales = world.query::<&Upscale>();
            assert_eq!(upscales.iter(world).count(), helpers);
        }
    }
}
