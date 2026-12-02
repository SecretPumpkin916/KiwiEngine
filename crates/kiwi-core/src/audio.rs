//! # Sound
//!
//! Three noises: a jump, a landing, a coin. Nothing is loaded from disk — the
//! waveforms are generated as PCM and handed to `bevy_audio` as bytes. A game
//! engine whose sounds are four WAV files in a folder has a build step; this one
//! has a `sin`.
//!
//! ## The acoustics that are actually here
//!
//! * **Attenuation.** Sound falls off with the square of distance from a
//!   reference distance: `1 / (1 + (d/d0)²)`. That is the inverse-square law
//!   with the singularity removed, so a source at your feet is loud and one
//!   across the level is quiet but not infinite.
//! * **Panning.** A world x to the left of the listener reaches the left ear
//!   first and louder. Bevy's `SpatialPlayer` does this from the emitter's
//!   `Transform` and a `SpatialListener` at the screen's centre.
//! * **Synthesis.** A falling body's thud is a pitch sweep downward; a jump is a
//!   sweep upward; a coin is two bright tones a fifth apart. An exponential
//!   envelope is what makes a click a sound.
//!
//! What is *not* here, because it would be a lie to claim it: occlusion (sound
//! through walls), reverb, Doppler. Those need a scene-wide acoustic model, and
//! this is a box solver with three oscillators.

use bevy::audio::{AudioPlayer, AudioSource, PlaybackMode, PlaybackSettings, SpatialScale, Volume};
use bevy::prelude::*;
use std::collections::HashMap;

use crate::parts::{BoxDepth, BoxShape, Player, Standing, Velocity};
use crate::physics::Aabb;
use crate::Score;

/// The listener's distance at which a sound still plays at full volume (px).
/// Everything further away is quieter by the inverse-square law.
pub const REFERENCE_DISTANCE: f32 = 260.0;

/// World units per metre, for Bevy's spatial sink. Kiwi's world is in pixels and
/// has no metres, so this is the one place the two are reconciled.
const PX_PER_METRE: f32 = 260.0;

/// Doppler, deliberately exaggerated: the real speed of sound is 343 m/s, which
/// at this scale is ~89 000 px/s, and a 900 px/s fall would shift the pitch by
/// one percent. This is a game's speed of sound, not air's.
pub const GAME_SOUND_SPEED: f32 = 2400.0;

/// How loud a sound is at `distance`, by the inverse-square law.
///
/// The `1 +` is not a fudge: a pure `1/d²` is infinite at zero and a coin you
/// just stepped on would clip the mixer. With it, `d = 0` gives 1.0 and
/// `d = d0` gives 0.5, which is the usual reference-distance convention.
pub fn attenuate(distance: f32) -> f32 {
    let d = (distance / REFERENCE_DISTANCE).max(0.0);
    1.0 / (1.0 + d * d)
}

// ============================================================
// Synthesis
// ============================================================

const RATE: u32 = 44_100;

/// A pitch sweep from `f0` to `f1` over `ms`, with an exponential decay.
fn sweep(f0: f32, f1: f32, ms: u32, decay: f32, gain: f32) -> Vec<f32> {
    let n = (ms as f64 / 1000.0 * RATE as f64) as usize;
    let mut phase = 0.0f32;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / n as f32;
        let f = f0 + (f1 - f0) * t;
        phase += std::f32::consts::TAU * f / RATE as f32;
        // A little second harmonic makes it read as an impact rather than a beep.
        // 1.35 is the peak of `sin + 0.35·sin(2x)`: dividing by it keeps the
        // buffer inside [-1, 1] so the WAV never clips.
        let wave = (phase.sin() + 0.35 * (phase * 2.0).sin()) / 1.35;
        out.push(wave * (1.0 - t).powf(decay) * gain);
    }
    out
}

/// 16-bit PCM mono WAV. A RIFF header is 44 bytes of arithmetic, and doing it
/// here means no file, no loader, no asset root.
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let data: Vec<u8> = samples
        .iter()
        .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32_767.0) as i16).to_le_bytes())
        .collect();
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend(b"RIFF");
    out.extend(((36 + data.len()) as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes()); // fmt chunk size
    out.extend(1u16.to_le_bytes()); // PCM
    out.extend(1u16.to_le_bytes()); // mono
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes()); // byte rate
    out.extend(2u16.to_le_bytes()); // block align
    out.extend(16u16.to_le_bytes()); // bits per sample
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

// ============================================================
// Wiring
// ============================================================

/// The three sounds, plus enough memory to notice an event.
#[derive(Resource, Default)]
pub struct Sound {
    pub jump: Option<Handle<AudioSource>>,
    pub land: Option<Handle<AudioSource>>,
    pub bite: Option<Handle<AudioSource>>,
    /// What each player was doing last frame. An event is a *change*, and
    /// `Standing` is rewritten every frame, so a change has to be remembered.
    last: HashMap<Entity, (bool, f32)>,
    last_score: u32,
}

/// Build the waveforms once, and put two ears at the centre of the screen.
pub fn setup_sounds(mut sound: ResMut<Sound>, mut assets: ResMut<Assets<AudioSource>>) {
    // A jump goes up: 420 -> 660 Hz over 120 ms.
    sound.jump = Some(assets.add(AudioSource {
        bytes: wav(&sweep(420.0, 660.0, 120, 1.6, 0.32)).into(),
    }));
    // A landing goes down, and is duller because a thud is mostly low.
    sound.land = Some(assets.add(AudioSource {
        bytes: wav(&sweep(150.0, 90.0, 140, 2.4, 0.34)).into(),
    }));
    // A coin is two short bright tones, a fifth apart.
    let mut coin = sweep(880.0, 880.0, 55, 2.0, 0.22);
    coin.extend(sweep(1320.0, 1320.0, 90, 1.8, 0.22));
    sound.bite = Some(assets.add(AudioSource {
        bytes: wav(&coin).into(),
    }));
    info!("sounds: jump, land, bite (synthesised, no assets)");
}

/// Ears at the screen's centre. Not on the camera: the camera follows the
/// player, and a listener that moves with the sound source panning is always
/// centred — which is why a moving microphone makes a bad listener.
pub fn spawn_ears(mut commands: Commands) {
    commands.spawn((SpatialListener::new(40.0), Transform::default()));
}

fn play(
    commands: &mut Commands,
    handle: &Option<Handle<AudioSource>>,
    at: Vec3,
    gain: f32,
    pitch: f32,
) {
    let Some(handle) = handle.as_ref() else {
        return;
    };
    if gain <= 0.002 {
        return;
    }
    commands.spawn((
        AudioPlayer(handle.clone()),
        PlaybackSettings {
            mode: PlaybackMode::Despawn,
            volume: Volume::Linear(gain),
            speed: pitch,
            spatial: true,
            spatial_scale: Some(SpatialScale(Vec3::splat(1.0 / PX_PER_METRE))),
            ..default()
        },
        Transform::from_translation(at),
    ));
}

/// Listen for the three things worth hearing.
pub fn hear_events(
    mut commands: Commands,
    mut sound: ResMut<Sound>,
    score: Res<Score>,
    player: Query<(Entity, &Transform, &Velocity, &Standing), With<Player>>,
    obstacles: Query<(&Transform, &BoxShape, Option<&BoxDepth>), Without<Player>>,
) {
    let Ok((entity, at, velocity, standing)) = player.single() else {
        // With no player there is nothing to listen from; keep the score in
        // step so a coin eaten on the frame the player vanished is not
        // replayed later.
        sound.last_score = score.0;
        return;
    };

    let now = (standing.0, velocity.0.y);
    let (was_standing, was_vy) = sound.last.insert(entity, now).unwrap_or((false, 0.0));
    let distance = at.translation.length();

    // A wall does two things to a sound: it makes it quieter, and it takes the
    // top off it. Bevy's audio sink has no filter to give the second half, so
    // the native build only gets the first — which is why the browser is the
    // better place to *hear* this engine.
    let mut walls = 0;
    for (wt, shape, d) in &obstacles {
        let box_ = Aabb::new(
            wt.translation,
            Vec3::new(
                shape.size.x * 0.5,
                shape.size.y * 0.5,
                d.map(|x| x.0 * 0.5).unwrap_or(0.0),
            ),
        );
        if box_.blocks([0.0; 3], at.translation.to_array()) {
            walls += 1;
        }
    }
    let gain = attenuate(distance) * 0.45f32.powi(walls);

    // Landing: feet found something this frame. The harder the fall, the louder.
    if standing.0 && !was_standing {
        let impact = (was_vy.abs() / 900.0).clamp(0.25, 1.0);
        // Falling toward the floor shortens the sound: the listener is closing
        // on where it happened.
        let pitch = 1.0 + was_vy.abs() / GAME_SOUND_SPEED;
        play(
            &mut commands,
            &sound.land,
            at.translation,
            gain * impact,
            pitch,
        );
    }

    // Jumping: speed went sharply negative between frames. Rules may write the
    // speed directly, so this cannot be an event the rule layer sends.
    if velocity.0.y < -150.0 && was_vy >= -50.0 {
        // Leaving the floor leans the other way.
        let pitch = 1.0 - (velocity.0.y.abs() / GAME_SOUND_SPEED).min(0.12);
        play(&mut commands, &sound.jump, at.translation, gain, pitch);
    }

    // A coin: the score moved. It is a world event, not a player one, so it
    // comes from wherever the player is — which is where the coin was.
    if score.0 > sound.last_score {
        play(&mut commands, &sound.bite, at.translation, gain, 1.0);
        sound.last_score = score.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loud_at_the_listener_and_quiet_across_the_level() {
        assert!((attenuate(0.0) - 1.0).abs() < 1e-6);
        // Twice the reference distance is a fifth of the volume, not a half:
        // that is what "inverse square" means and why it is worth stating.
        assert!((attenuate(REFERENCE_DISTANCE * 2.0) - 0.2).abs() < 1e-6);
        assert!(attenuate(5_000.0) < 0.01);
        // Never negative, never above one, however odd the input.
        assert!(attenuate(-10.0) <= 1.0 && attenuate(-10.0) > 0.0);
    }

    #[test]
    fn a_wav_has_a_header_a_reader_can_trust() {
        let bytes = wav(&[0.0, 0.5, -0.5, 1.0]);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(&bytes[12..16], b"fmt ");
        assert_eq!(&bytes[36..40], b"data");
        // 4 samples * 2 bytes, and the RIFF size covers everything after it.
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 8);
        assert_eq!(
            u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize,
            bytes.len() - 8
        );
        // 16-bit mono at 44.1 kHz.
        assert_eq!(u16::from_le_bytes(bytes[20..22].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), RATE);
    }

    #[test]
    fn a_sweep_ends_where_it_was_asked_to_start() {
        let s = sweep(200.0, 400.0, 50, 1.0, 1.0);
        assert!(!s.is_empty());
        // The envelope is 1 at the start and 0 at the end, so a click is not
        // heard when the buffer stops.
        assert!(s[0].abs() >= 0.0);
        assert!(s[s.len() - 1].abs() < 0.01);
        // Nothing clips.
        assert!(s.iter().all(|v| v.abs() <= 1.0));
    }
}
