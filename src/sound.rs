//! Âm thanh, tổng hợp bằng công thức lúc khởi động nên không cần file nào.

use std::{collections::HashMap, f32::consts::TAU};

use bevy::{
    audio::{SpatialScale, Volume},
    prelude::*,
};
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};

const RATE: u32 = 22_050;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Noise {
    Howl,
    Growl,
    Bite,
    Punch,
    Hurt,
    Knock,
    Break,
    Clang,
    Bell,
    Horn,
    Gun,
    Fire,
    Splash,
    Ghost,
    Rooster,
    Win,
}

/// Tiếng động server báo cho mọi máy; không có vị trí thì nghe to như nhau ở mọi nơi.
#[derive(Message, Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Sound {
    pub noise: Noise,
    pub at: Option<Vec3>,
}

impl Noise {
    const ALL: [Noise; 16] = [
        Noise::Howl,
        Noise::Growl,
        Noise::Bite,
        Noise::Punch,
        Noise::Hurt,
        Noise::Knock,
        Noise::Break,
        Noise::Clang,
        Noise::Bell,
        Noise::Horn,
        Noise::Gun,
        Noise::Fire,
        Noise::Splash,
        Noise::Ghost,
        Noise::Rooster,
        Noise::Win,
    ];

    pub fn at(self, at: Vec3) -> ToClients<Sound> {
        self.send(Some(at))
    }

    pub fn everywhere(self) -> ToClients<Sound> {
        self.send(None)
    }

    fn send(self, at: Option<Vec3>) -> ToClients<Sound> {
        ToClients {
            targets: SendTargets::All,
            message: Sound { noise: self, at },
        }
    }

    fn seconds(self) -> f32 {
        match self {
            Noise::Howl => 2.6,
            Noise::Bell | Noise::Win => 2.0,
            Noise::Horn | Noise::Ghost => 1.5,
            Noise::Rooster => 1.3,
            Noise::Splash => 1.0,
            Noise::Growl | Noise::Break | Noise::Clang | Noise::Gun | Noise::Fire => 0.6,
            Noise::Bite | Noise::Punch | Noise::Hurt | Noise::Knock => 0.25,
        }
    }

    /// Biên độ tại giây `t`. `phase` tích lũy theo tần số trả về ở phần tử đầu.
    fn wave(self, t: f32) -> (f32, f32, f32) {
        // (tần số, tỉ lệ nhiễu trắng, độ to)
        let life = t / self.seconds();
        let fade = 1.0 - life;
        match self {
            Noise::Howl => {
                let rise = (life * 5.0).min(1.0);
                let vibrato = (t * 34.0).sin() * 8.0;
                (
                    260.0 + 230.0 * rise - 160.0 * life * life + vibrato,
                    0.02,
                    0.6 * rise * fade.sqrt(),
                )
            }
            Noise::Growl => (75.0 + (t * 160.0).sin() * 22.0, 0.35, 0.7 * fade),
            Noise::Bite => (170.0 - 380.0 * t, 0.6, fade),
            Noise::Punch => (130.0 - 300.0 * t, 0.3, 0.6 * fade * fade),
            Noise::Hurt => (300.0 - 700.0 * t, 0.1, 0.5 * fade),
            Noise::Knock => (110.0, 0.25, fade * fade * fade),
            Noise::Break => (80.0, 0.8, fade * fade),
            Noise::Clang => (1250.0 + (t * 900.0).sin() * 300.0, 0.05, 0.5 * fade * fade),
            Noise::Bell => (620.0, 0.0, 0.6 * fade * fade),
            Noise::Horn => (
                if life < 0.3 { 196.0 } else { 294.0 },
                0.03,
                0.6 * (life * 12.0).min(1.0) * fade.sqrt(),
            ),
            Noise::Gun => (60.0, 0.9, fade * fade * fade),
            Noise::Fire => (120.0, 0.85, 0.5 * (life * 6.0).min(1.0) * fade),
            // Ba đợt vốc nước, cao độ lên xuống như bọt sủi.
            Noise::Splash => (
                520.0 + (t * 75.0).sin() * 260.0,
                0.7,
                0.8 * (1.0 - (life * 3.0).fract()) * fade.sqrt(),
            ),
            Noise::Ghost => (
                420.0 + (t * 11.0).sin() * 60.0,
                0.05,
                0.4 * (life * 4.0).min(1.0) * fade,
            ),
            Noise::Rooster => {
                let pitch = [620.0, 780.0, 700.0, 960.0, 760.0][(life * 4.99) as usize];
                (pitch + (t * 60.0).sin() * 25.0, 0.08, 0.4 * fade.sqrt())
            }
            Noise::Win => {
                let pitch = [392.0, 494.0, 587.0, 784.0][((life * 5.0) as usize).min(3)];
                (pitch, 0.0, 0.5 * fade.sqrt())
            }
        }
    }
}

#[derive(Resource)]
struct Library(HashMap<Noise, Handle<AudioSource>>);

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, synthesize)
        .add_systems(Update, play);
}

fn wav(noise: Noise) -> Vec<u8> {
    let count = (noise.seconds() * RATE as f32) as u32;
    let mut phase = 0.0_f32;
    let mut seed = 0x9E37_79B9_u32;
    let mut hiss = 0.0;
    let mut bytes = Vec::with_capacity(44 + count as usize * 2);
    bytes.extend(b"RIFF");
    bytes.extend((36 + count * 2).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16_u32.to_le_bytes());
    bytes.extend(1_u16.to_le_bytes()); // PCM
    bytes.extend(1_u16.to_le_bytes()); // một kênh
    bytes.extend(RATE.to_le_bytes());
    bytes.extend((RATE * 2).to_le_bytes());
    bytes.extend(2_u16.to_le_bytes());
    bytes.extend(16_u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend((count * 2).to_le_bytes());
    for i in 0..count {
        let (pitch, grit, loudness) = noise.wave(i as f32 / RATE as f32);
        phase = (phase + pitch / RATE as f32).fract();
        // Vài họa âm cho đỡ chói như tiếng bíp.
        let tone = (phase * TAU).sin() * 0.65
            + (phase * TAU * 2.0).sin() * 0.25
            + (phase * TAU * 3.0).sin() * 0.1;
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let white = (seed >> 16) as f32 / 32_768.0 - 1.0;
        hiss += (white - hiss) * 0.35;
        let sample = (tone * (1.0 - grit) + hiss * 1.6 * grit) * loudness;
        bytes.extend(((sample.clamp(-1.0, 1.0) * 26_000.0) as i16).to_le_bytes());
    }
    bytes
}

fn synthesize(mut commands: Commands, sources: Option<ResMut<Assets<AudioSource>>>) {
    let Some(mut sources) = sources else { return };
    commands.insert_resource(Library(
        Noise::ALL
            .into_iter()
            .map(|noise| {
                let source = AudioSource {
                    bytes: wav(noise).into(),
                };
                (noise, sources.add(source))
            })
            .collect(),
    ));
}

fn play(mut sounds: MessageReader<Sound>, library: Option<Res<Library>>, mut commands: Commands) {
    let Some(library) = library else { return };
    for sound in sounds.read() {
        let player = AudioPlayer(library.0[&sound.noise].clone());
        match sound.at {
            Some(at) => commands.spawn((
                player,
                Transform::from_translation(at),
                PlaybackSettings::DESPAWN
                    .with_spatial(true)
                    .with_spatial_scale(SpatialScale::new(0.15)),
            )),
            None => commands.spawn((
                player,
                PlaybackSettings::DESPAWN.with_volume(Volume::Linear(0.6)),
            )),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_noise_is_audible_and_has_a_valid_header() {
        for noise in Noise::ALL {
            let bytes = wav(noise);
            let size = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
            assert_eq!(size + 8, bytes.len());
            let loudest = bytes[44..]
                .chunks(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs())
                .max();
            assert!(loudest.unwrap() > 3_000, "{noise:?} quá nhỏ");
        }
    }
}
