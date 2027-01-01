// Không mở cửa sổ dòng lệnh kèm theo trên Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::Command;

use avian3d::prelude::*;
use bevy::{ecs::system::NonSendMarker, prelude::*, window::PrimaryWindow, winit::WINIT_WINDOWS};
use bevy_replicon::prelude::*;
use bevy_replicon_renet::RepliconRenetPlugins;

use settings::{BACK_TO_MENU, Settings, SettingsFile};

mod avatar;
mod blood;
mod bots;
mod chat;
mod clock;
mod combat;
mod guide;
mod houses;
mod hud;
mod nature;
mod net;
mod player;
mod round;
mod settings;
mod sight;
mod sound;
#[cfg(test)]
mod tests;
mod tunnel;
mod village;

fn main() {
    let file = bevy::platform::dirs::preferences_dir()
        .map(|folder| folder.join("ma-soi").join("settings.txt"));
    let settings = file.as_deref().map(Settings::load).unwrap_or_default();
    let mut window = Window {
        title: "Ma Sói".into(),
        // Wayland tìm icon theo tên này, xem `icons/ma-soi.desktop`.
        name: Some("ma-soi".into()),
        ..default()
    };
    settings.apply_to(&mut window);

    let mut app = App::new();
    app.insert_resource(settings);
    if let Some(file) = file {
        app.insert_resource(SettingsFile(file));
    }
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(window),
            ..default()
        }),
        RepliconPlugins,
        RepliconRenetPlugins,
        game,
    ))
    .add_systems(Update, window_icon);
    // `run` trả về thì cửa sổ và cổng mạng đã đóng, mở bản mới không vướng bản cũ.
    if app.run() == BACK_TO_MENU
        && let Err(error) = std::env::current_exe().and_then(|game| Command::new(game).spawn())
    {
        eprintln!("Không mở lại được game: {error}");
    }
}

/// Chỉ có tác dụng trên Windows và Linux X11; macOS lấy icon từ .app.
fn window_icon(
    window: Single<Entity, With<PrimaryWindow>>,
    mut done: Local<bool>,
    // winit chỉ cho đổi icon từ luồng chính.
    _main: NonSendMarker,
) {
    if *done {
        return;
    }
    WINIT_WINDOWS.with_borrow(|windows| {
        if let Some(window) = windows.get_window(*window) {
            let pixels = include_bytes!("../icons/icon-64.rgba").to_vec();
            window.set_window_icon(winit::window::Icon::from_rgba(pixels, 64, 64).ok());
            *done = true;
        }
    });
}

/// Toàn bộ luật chơi, dùng chung cho game thật và test.
fn game(app: &mut App) {
    app.add_plugins((
        PhysicsPlugins::default(),
        (net::plugin, chat::plugin, sight::plugin),
        (avatar::plugin, blood::plugin),
        clock::plugin,
        village::plugin,
        houses::plugin,
        nature::plugin,
        combat::plugin,
        bots::plugin,
        round::plugin,
        player::plugin,
        hud::plugin,
        guide::plugin,
        sound::plugin,
        settings::plugin,
    ));
}
