// Không mở cửa sổ dòng lệnh kèm theo trên Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use bevy_replicon_renet::RepliconRenetPlugins;

mod avatar;
mod bots;
mod clock;
mod combat;
mod hud;
mod net;
mod player;
mod round;
mod sound;
#[cfg(test)]
mod tests;
mod village;

fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Ma Sói".into(),
                    ..default()
                }),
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
        combat::plugin,
        bots::plugin,
        round::plugin,
        player::plugin,
        hud::plugin,
        sound::plugin,
    ));
}
