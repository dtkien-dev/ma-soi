// Không mở cửa sổ dòng lệnh kèm theo trên Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use bevy_replicon_renet::RepliconRenetPlugins;

use settings::{Settings, SettingsFile};

mod avatar;
mod bots;
mod clock;
mod combat;
mod houses;
mod hud;
mod nature;
mod net;
mod player;
mod round;
mod settings;
mod sound;
#[cfg(test)]
mod tests;
mod village;

fn main() {
    let file = bevy::platform::dirs::preferences_dir()
        .map(|folder| folder.join("ma-soi").join("settings.txt"));
    let settings = file.as_deref().map(Settings::load).unwrap_or_default();
    let mut window = Window {
        title: "Ma Sói".into(),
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
    .run();
}

/// Toàn bộ luật chơi, dùng chung cho game thật và test.
fn game(app: &mut App) {
    app.add_plugins((
        PhysicsPlugins::default(),
        net::plugin,
        avatar::plugin,
        clock::plugin,
        village::plugin,
        houses::plugin,
        nature::plugin,
        combat::plugin,
        bots::plugin,
        round::plugin,
        player::plugin,
        hud::plugin,
        sound::plugin,
        settings::plugin,
    ));
}
