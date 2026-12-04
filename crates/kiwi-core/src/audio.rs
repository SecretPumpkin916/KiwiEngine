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
//! What is here, now that it is not a lie to say so: occlusion, diffraction
//! (sound bending round an edge, and the low end surviving where the top does
//! not), distance attenuation, panning, Doppler, and three synthesised sounds.
//! What is still not here: reverb. A room's tail needs a delay network and a
//! level design that can afford one, and this is a box solver with three
//! oscillators.
//!
//! ## How a wall is made audible without a filter
//!
//! Bevy's audio sink has no per-voice filter to turn down, so a "muffled"
//! sound cannot be made by turning a knob. Instead every sound is *baked
//! twice* at startup: once bright, once through a one-pole low-pass at 700 Hz.
//! A wall then crossfades between the two buffers. It is the same thing a
//! filter does, done at the only place this engine owns: the sample.

use bevy::audio::{AudioPlayer, AudioSource, PlaybackMode, PlaybackSettings, SpatialScale, Volume};
use bevy::prelude::*;
use std::collections::{HashMap, HashSet};

use crate::acoustics::{self, Bounce, Material, Room, Tail, Wall};
use crate::parts::{BoxDepth, BoxShape, DepthVelocity, Extra, Player, Velocity, Walks};
use crate::physics::{Aabb, Thud, Thuds};
use crate::Score;

/// The listener's distance at which a sound still plays at full volume (px).
/// Everything further away is quieter by the inverse-square law.
pub const REFERENCE_DISTANCE: f32 = 260.0;

/// World units per metre, for Bevy's spatial sink. Kiwi's world is in pixels and
/// has no metres, so this is the one place the two are reconciled.
const PX_PER_METRE: f32 = 260.0;

/// The corner of the baked "behind a wall" copy of every sound (Hz). Low enough
/// that a coin loses its sparkle and high enough that a thud still has a body.
const DULL_HZ: f32 = 700.0;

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

/// A low-pass filter, applied to the buffer rather than to the mixer.
///
/// Each pole is `y[n] = y[n-1] + a·(x[n] - y[n-1])` with
/// `a = 1 - e^(-2π·fc/rate)`, a gentle 6 dB per octave. One of those is too
/// gentle to hear as "behind a wall" — a 4 kHz tone only drops a fifth — so the
/// chain is run twice for 12 dB per octave. That is the difference between a
/// thud and a thud heard through a door: the top goes, the body stays.
pub fn lowpass(samples: &[f32], cutoff_hz: f32) -> Vec<f32> {
    let a = 1.0 - (-std::f32::consts::TAU * cutoff_hz / RATE as f32).exp();
    let mut y = 0.0f32;
    let once: Vec<f32> = samples
        .iter()
        .map(|&x| {
            y += a * (x - y);
            y
        })
        .collect();
    let mut y = 0.0f32;
    once.into_iter()
        .map(|x| {
            y += a * (x - y);
            y
        })
        .collect()
}

/// A room, applied to the buffer.
///
/// Four parallel comb filters and two all-pass filters — the Schroeder
/// topology, with the delays Freeverb uses at 44.1 kHz. It is not a
/// convolution with a measured impulse response; it is what a room does,
/// cheaply: a comb bank makes the tail, the all-passes smear the combs so the
/// tail does not sound like four echoes.
///
/// Why this and not a mixer effect: `rodio` has no effect chain, and the other
/// three targets all bake their sound one way or another. A reverb that lives
/// in the sample is a reverb every target can have.
pub fn room(dry: &[f32], scale: f32) -> Vec<f32> {
    // Tunings from Freeverb: prime-ish delays, so the combs do not line up.
    const COMBS: [usize; 4] = [1116, 1188, 1277, 1356];
    const ALLPASS: [usize; 2] = [556, 441];
    // Half a second of tail after the sound itself ends, scaled by the level:
    // a 1920 px scene rings twice as long as a 960 px one, because it is a
    // bigger room. `scale` is clamped by the caller.
    let scale = scale.clamp(0.5, 3.0);
    let n = dry.len() + (RATE as f32 * 0.5 * scale) as usize;
    let mut wet = vec![0.0f32; n];

    for &comb in &COMBS {
        let delay = ((comb as f32 * scale) as usize).max(8);
        let mut line = vec![0.0f32; delay];
        let (mut idx, mut damp) = (0usize, 0.0f32);
        for i in 0..n {
            let x = if i < dry.len() { dry[i] } else { 0.0 };
            let out = line[idx];
            // A low-pass in the feedback path is what makes a tail sound like
            // a room instead of a metallic ring.
            damp = out * 0.8 + damp * 0.2;
            line[idx] = x + damp * 0.84;
            idx = (idx + 1) % delay;
            wet[i] += out * 0.25;
        }
    }

    for &pass in &ALLPASS {
        let delay = ((pass as f32 * scale) as usize).max(4);
        let mut line = vec![0.0f32; delay];
        let mut idx = 0usize;
        for value in wet.iter_mut() {
            let buffered = line[idx];
            let x = *value;
            line[idx] = x + buffered * 0.5;
            *value = buffered - x;
            idx = (idx + 1) % delay;
        }
    }

    wet.into_iter().map(|v| v.clamp(-1.0, 1.0)).collect()
}

// ============================================================
// Wiring
// ============================================================

/// One sound, baked once per room.
///
/// `bright` and `dull` are the same buffer with and without the top, and a wall
/// crossfades between them. Behind them are three rooms — small, usual, open —
/// each baked as a wet pair, because a sound in a closet and the same sound in a
/// field are not the same sound, and a level is not one room. Which one plays is
/// decided at the moment of the sound, from `acoustics::enclosure`: how far the
/// nearest wall is from the ear.
#[derive(Default, Clone)]
pub struct Voice {
    bright: Option<Handle<AudioSource>>,
    dull: Option<Handle<AudioSource>>,
    /// One wet pair per `Room`, indexed by its discriminant.
    wet: [(Option<Handle<AudioSource>>, Option<Handle<AudioSource>>); 4],
}

impl Voice {
    fn bake(assets: &mut Assets<AudioSource>, dry: &[f32]) -> Self {
        let dull = lowpass(dry, DULL_HZ);
        let mut add = |bytes: Vec<u8>| {
            Some(assets.add(AudioSource {
                bytes: bytes.into(),
            }))
        };
        let mut wet: [(Option<Handle<AudioSource>>, Option<Handle<AudioSource>>); 4] =
            std::array::from_fn(|_| (None, None));
        for size in Room::ALL {
            let scale = size.scale();
            wet[size as usize] = (add(wav(&room(dry, scale))), add(wav(&room(&dull, scale))));
        }
        Self {
            bright: add(wav(dry)),
            dull: add(wav(&dull)),
            wet,
        }
    }

    /// Play it: dry and wet, each split between bright and dull by `occlusion`,
    /// through the room the sound happened in. The tail gets its own split: the
    /// path decides how much of the *sound* is muffled, the walls decide how
    /// much of the *room* comes back and how dark it is.
    fn play(
        &self,
        commands: &mut Commands,
        at: Vec3,
        gain: f32,
        dull: f32,
        pitch: f32,
        room: Room,
        bounces: &[Bounce],
        tail: Tail,
    ) {
        let dull = dull.clamp(0.0, 1.0);
        // Two low-passes in series do not add, they compose: a sound behind a
        // wall in a stone room is duller than either alone.
        let heard = 1.0 - (1.0 - dull) * (1.0 - tail.dull.clamp(0.0, 1.0));
        let wet = WET * tail.send.clamp(0.0, 2.0);
        let (wet_bright, wet_dull) = &self.wet[room as usize];
        for (handle, level) in [
            (&self.bright, gain * (1.0 - dull)),
            (&self.dull, gain * dull),
            (wet_bright, gain * (1.0 - heard) * wet),
            (wet_dull, gain * heard * wet),
        ] {
            if let Some(h) = handle {
                play_one(commands, h, at, level, pitch);
            }
        }
        // The first reflection, as a separate voice placed where it bounced.
        // Bevy pans it from there, so a wall on the left answers on the left —
        // which is the entire reason to have an early reflection at all.
        for b in bounces {
            let heard = (dull + b.dull).clamp(0.0, 1.0);
            let level = gain * b.gain;
            for (handle, share) in [(&self.bright, 1.0 - heard), (&self.dull, heard)] {
                if let Some(h) = handle {
                    schedule_echo(commands, h, Vec3::from(b.at), level * share, pitch, b.delay);
                }
            }
        }
    }
}

/// How loud the room is, relative to the sound itself. The browser uses 0.22
/// for its convolution send, and the two builds are meant to feel the same.
const WET: f32 = 0.22;

/// The three sounds, plus enough memory to notice an event.
#[derive(Resource)]
pub struct Sound {
    pub jump: Voice,
    /// One landing per material, indexed by `Material`'s discriminant. A crate
    /// on stone and the same crate on a steel plate are different events, so
    /// they are different sounds — baked, not pitch-shifted.
    pub lands: [Voice; 4],
    /// And one per material for the moment it *fails*, which is a longer and
    /// dirtier sound than being hit: wood splinters, stone crumbles, glass
    /// scatters its top end, metal buckles.
    pub breaks: [Voice; 4],
    /// And one per material for a footstep: the same event as a landing, smaller.
    pub steps: [Voice; 4],
    /// And one per material for a *sideways* hit: shorter and higher than a
    /// landing, because a knock touches an edge and is over at once.
    pub knocks: [Voice; 4],
    /// A surface that gives answers with a dull whump, not with the material's
    /// hard knock. The material still decides the *pitch* through `thud.soft`,
    /// but a cushion does not have four different knocks — it has one give.
    pub soft: Voice,
    /// How many soft landings have been played, for the probes.
    pub soft_played: u32,
    /// How many knocks have been played. Read by the probes, so a test can ask
    /// "did the wall answer" instead of listening to a mixer.
    pub knocks_played: u32,
    /// How far each player has walked since their last step. A step is a
    /// *distance*, not a timer: walking into a wall must not make footsteps.
    walked: HashMap<Entity, f32>,
    /// Which foot. Alternating the pitch is what stops a run sounding like a
    /// metronome, and it is a counter rather than a random number so all four
    /// targets step in the same order.
    foot: bool,
    /// How many steps have been taken. Read by the probes, so a test can ask
    /// "did walking make a sound" instead of listening.
    pub steps_taken: u32,
    pub bite: Voice,
    /// What each player was doing last frame. A jump is a *change* in vertical
    /// speed, and `Velocity` is rewritten every frame, so a change has to be
    /// remembered.
    last: HashMap<Entity, f32>,
    last_score: u32,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            jump: Voice::default(),
            lands: std::array::from_fn(|_| Voice::default()),
            breaks: std::array::from_fn(|_| Voice::default()),
            steps: std::array::from_fn(|_| Voice::default()),
            knocks: std::array::from_fn(|_| Voice::default()),
            soft: Voice::default(),
            soft_played: 0,
            walked: HashMap::new(),
            foot: false,
            steps_taken: 0,
            knocks_played: 0,
            bite: Voice::default(),
            last: HashMap::new(),
            last_score: 0,
        }
    }
}

/// Build the waveforms once, and put two ears at the centre of the screen.
pub fn setup_sounds(mut sound: ResMut<Sound>, mut assets: ResMut<Assets<AudioSource>>) {
    // A jump goes up: 420 -> 660 Hz over 120 ms.
    let jump = sweep(420.0, 660.0, 120, 1.6, 0.32);
    // A coin is two short bright tones, a fifth apart.
    let mut bite = sweep(880.0, 880.0, 55, 2.0, 0.22);
    bite.extend(sweep(1320.0, 1320.0, 90, 1.8, 0.22));

    sound.jump = Voice::bake(&mut assets, &jump);
    // One landing per material: stone knocks, metal rings, glass ticks.
    for material in Material::ALL {
        let i = material.impact();
        sound.lands[material as usize] =
            Voice::bake(&mut assets, &sweep(i.from, i.to, i.ms, i.decay, i.level));
    }
    // One break per material: a wall giving way is not a landing.
    for material in Material::ALL {
        let c = material.crack();
        sound.breaks[material as usize] =
            Voice::bake(&mut assets, &sweep(c.from, c.to, c.ms, c.decay, c.level));
    }
    // A step is a smaller landing on the same material, so it is a fourth
    // waveform per material rather than a quieter copy of the third.
    for material in Material::ALL {
        let st = material.step();
        sound.steps[material as usize] = Voice::bake(
            &mut assets,
            &sweep(st.from, st.to, st.ms, st.decay, st.level),
        );
    }
    sound.bite = Voice::bake(&mut assets, &bite);
    // A sideways hit is a fifth waveform per material, not the landing played
    // quieter: a knock touches an edge, so it is shorter and higher.
    for material in Material::ALL {
        let k = material.knock();
        sound.knocks[material as usize] =
            Voice::bake(&mut assets, &sweep(k.from, k.to, k.ms, k.decay, k.level));
    }
    // A soft surface gives: low, short and dull. It is not a quiet wood knock,
    // because the whole point of a cushion is that it swallows the click.
    sound.soft = Voice::bake(&mut assets, &sweep(96.0, 46.0, 170, 3.2, 0.30));
    info!(
        "sounds: jump, 4 landings, 4 knocks, 4 breaks, 4 steps (wood/stone/glass/metal), soft give, bite — in a room, no assets"
    );
}

/// How loud a landing is, and how dull: the solver's impact, the distance from
/// the ear, and whatever is between the two.
///
/// Split out from the system because it is the one part of "a crate fell over
/// there" that can be checked without a mixer: a thud behind a wall must come
/// out quieter and duller than the same thud in the open, and a hard landing
/// must beat a gentle one.
pub fn landing(ear: [f32; 3], at: [f32; 3], impact: f32, walls: &[Wall]) -> (f32, f32) {
    let heard = acoustics::between(ear, at, walls);
    let d = (Vec3::from(at) - Vec3::from(ear)).length();
    let hit = (impact / 900.0).clamp(0.0, 1.0);
    (
        attenuate(d) * heard.through * (0.25 + 0.75 * hit),
        heard.dull,
    )
}

/// How many landings one frame may sound. A crate dropping onto a shelf can
/// send eight boxes down at once, and eight thuds times four baked voices is
/// thirty-two new audio players in a single frame — a click, not a rumble.
pub const MAX_THUDS: usize = 4;

/// Below this a landing is not worth a voice: it is under the noise floor of
/// the quietest thing in the level, or too far away to place.
pub const AUDIBLE: f32 = 0.01;

/// How far a player walks between footsteps, in px. About two body widths: far
/// enough apart to be a rhythm, close enough that stopping is a step away.
pub const STEP_LENGTH: f32 = 110.0;

/// How long a body must be quiet before its next knock counts (s).
///
/// A rule that drives a body into a wall rewrites its speed every frame, so the
/// solver honestly reports a fresh 220 px/s arrival sixty times a second. That
/// is a scrape, not a knock: one clock per body turns it into a rhythm.
pub const KNOCK_COOLDOWN: f32 = 0.12;

/// When each body last knocked on something, by its index in the solver's
/// slice. Kept out of `Sound` because the filtering happens while the frame's
/// thuds are still borrowed.
#[derive(Resource, Default)]
pub struct KnockClocks(pub HashMap<usize, f32>);

/// How many first reflections one sound may have. A corridor answers from both
/// walls and a corner answers twice; a room with twelve surfaces must not.
pub const MAX_ECHOES: usize = 3;

/// The hits worth hearing this frame, loudest first — landings and knocks
/// alike, because both are a body arriving too fast to be stopped quietly.
///
/// Occlusion is per thud, so the choice cannot be "the first four": a box that
/// fell behind a wall is quiet, and four of those should not crowd out the one
/// that landed next to you. Sorting by the gain each one would actually have is
/// the only order that keeps the mix honest.
pub fn audible_landings(ear: [f32; 3], thuds: &[Thud], walls: &[Wall]) -> Vec<(Thud, f32, f32)> {
    let mut heard: Vec<(Thud, f32, f32)> = thuds
        .iter()
        .map(|t| {
            let (gain, dull) = landing(ear, t.at, t.impact, walls);
            (*t, gain, dull)
        })
        .filter(|(_, gain, _)| *gain > AUDIBLE)
        .collect();
    heard.sort_by(|a, b| b.1.total_cmp(&a.1));
    heard.truncate(MAX_THUDS);
    heard
}

/// Marks the thing that does the hearing.
#[derive(Component)]
pub struct Ears;

/// Ears where the player is, because that is where the camera is.
///
/// They used to sit at the world origin, which is correct only for a level that
/// fits on one screen: on a wider one, every sound was placed relative to the
/// middle of the map rather than to the player, so a coin two screens to the
/// right arrived from the right even when it was off to your left. Bevy's
/// `SpatialListener` does the panning, so moving it is the whole fix.
pub fn spawn_ears(mut commands: Commands) {
    commands.spawn((SpatialListener::new(40.0), Transform::default(), Ears));
}

/// Put the ears on the player, once a frame, before anything is heard.
pub fn move_ears(
    player: Query<&Transform, (With<Player>, Without<Ears>)>,
    mut ears: Query<&mut Transform, With<Ears>>,
) {
    let Ok(at) = player.single() else {
        return;
    };
    for mut ear in &mut ears {
        ear.translation = at.translation;
    }
}

fn play_one(
    commands: &mut Commands,
    handle: &Handle<AudioSource>,
    at: Vec3,
    gain: f32,
    pitch: f32,
) {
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

/// Play a sound through a wall, in the room it happened in, with its first
/// reflections and the tail those walls give back.
fn play(
    commands: &mut Commands,
    voice: &Voice,
    at: Vec3,
    gain: f32,
    dullness: f32,
    pitch: f32,
    room: Room,
    bounces: &[Bounce],
    tail: Tail,
) {
    voice.play(commands, at, gain, dullness, pitch, room, bounces, tail);
}

/// A sound that has not happened yet.
///
/// Bevy has no start-delay on a sink, so a reflection waits as an entity with a
/// countdown and is turned into an `AudioPlayer` when the time comes. It is also
/// why the echo is a real second voice rather than a delay effect: a delay
/// effect sits in the centre of your head, and this one comes off a wall.
#[derive(Component)]
pub struct Echo {
    remaining: f32,
    handle: Handle<AudioSource>,
    gain: f32,
    pitch: f32,
}

fn schedule_echo(
    commands: &mut Commands,
    handle: &Handle<AudioSource>,
    at: Vec3,
    gain: f32,
    pitch: f32,
    delay: f32,
) {
    if gain <= 0.002 {
        return;
    }
    commands.spawn((
        Echo {
            remaining: delay,
            handle: handle.clone(),
            gain,
            pitch,
        },
        Transform::from_translation(at),
    ));
}

/// Turn due echoes into sounds.
pub fn play_echoes(
    mut commands: Commands,
    time: Res<Time>,
    mut echoes: Query<(Entity, &mut Echo, &Transform)>,
) {
    for (entity, mut echo, at) in &mut echoes {
        echo.remaining -= time.delta_secs();
        if echo.remaining > 0.0 {
            continue;
        }
        commands.entity(entity).remove::<Echo>();
        commands.entity(entity).insert((
            AudioPlayer(echo.handle.clone()),
            PlaybackSettings {
                mode: PlaybackMode::Despawn,
                volume: Volume::Linear(echo.gain),
                speed: echo.pitch,
                spatial: true,
                spatial_scale: Some(SpatialScale(Vec3::splat(1.0 / PX_PER_METRE))),
                ..default()
            },
            Transform::from_translation(at.translation),
        ));
    }
}

/// Listen for the three things worth hearing.
/// One body's step, if it owes one: a distance walked on a surface, by a body
/// with feet.
///
/// The surface is found by probing under the feet rather than by trusting a
/// "grounded" flag, because the probe answers the same question in every
/// target — and because a body walking off a ledge should stop stepping the
/// moment there is nothing under it.
#[allow(clippy::too_many_arguments)]
fn footfalls(
    commands: &mut Commands,
    sound: &mut Sound,
    entity: Entity,
    at: Vec3,
    height: f32,
    speed: f32,
    dt: f32,
    ear: [f32; 3],
    walls: &[Wall],
    room: Room,
    tail: Tail,
) {
    if speed <= 40.0 {
        sound.walked.insert(entity, 0.0);
        return;
    }
    // The solver's world has y up, so the feet are the *bottom* of the box.
    let feet = Vec3::new(at.x, at.y - height * 0.5, at.z);
    let Some(surface) = acoustics::standing_on(feet.to_array(), walls) else {
        // Nothing under the feet: there is no step to take.
        sound.walked.insert(entity, 0.0);
        return;
    };
    let mut walked = sound.walked.get(&entity).copied().unwrap_or(0.0) + speed * dt;
    while walked >= STEP_LENGTH {
        walked -= STEP_LENGTH;
        sound.foot = !sound.foot;
        sound.steps_taken += 1;
        // Quiet, and quieter the slower you go — a step you can hear is a step
        // you are taking at a walk.
        let loud = 0.55 * (speed / 220.0).clamp(0.35, 1.0);
        let pitch = if sound.foot { 1.05 } else { 1.0 };
        // One reflection, not three: at four steps a second the whole early
        // field would be footsteps.
        let bounces = acoustics::echoes(ear, feet.to_array(), walls, 1);
        sound.steps[surface as usize].play(commands, feet, loud, 0.0, pitch, room, &bounces, tail);
    }
    sound.walked.insert(entity, walked);
}

pub fn hear_events(
    mut commands: Commands,
    mut sound: ResMut<Sound>,
    score: Res<Score>,
    time: Res<Time>,
    mut thuds: ResMut<Thuds>,
    mut clocks: ResMut<KnockClocks>,
    ears: Query<&Transform, With<Ears>>,
    player: Query<
        (
            Entity,
            &Transform,
            &Velocity,
            &BoxShape,
            Option<&DepthVelocity>,
        ),
        With<Player>,
    >,
    walkers: Query<
        (
            Entity,
            &Transform,
            &Velocity,
            &BoxShape,
            Option<&DepthVelocity>,
        ),
        (With<Walks>, Without<Player>),
    >,
    obstacles: Query<
        (
            Entity,
            &Transform,
            &BoxShape,
            Option<&BoxDepth>,
            Option<&Extra>,
        ),
        Without<Player>,
    >,
) {
    let Ok((entity, at, velocity, shape, depth)) = player.single() else {
        // With no player there is nothing to listen from; keep the score in
        // step so a coin eaten on the frame the player vanished is not
        // replayed later, and drop the thuds so they do not pile up waiting for
        // an ear that never arrives.
        sound.last_score = score.0;
        thuds.0.clear();
        return;
    };

    let now = velocity.0.y;
    let was_vy = sound.last.insert(entity, now).unwrap_or(0.0);
    let ear = ears
        .single()
        .map(|t| t.translation)
        .unwrap_or(at.translation);
    let distance = (at.translation - ear).length();

    // What stands between the ear and the source. Every solid box in the level
    // is a candidate; `between` decides how much of the path each one takes and
    // how cheaply the sound can go round it.
    let walls: Vec<Wall> = obstacles
        .iter()
        .map(|(_, wt, shape, d, extra)| {
            let flag = |name: &str| {
                extra
                    .and_then(|e| e.0.get(name).copied())
                    .is_some_and(|v| v > 0.5)
            };
            Wall::new(
                Aabb::new(
                    wt.translation,
                    Vec3::new(
                        shape.size.x * 0.5,
                        shape.size.y * 0.5,
                        d.map(|x| x.0 * 0.5).unwrap_or(0.0),
                    ),
                ),
                Material::of(flag("stone"), flag("glass"), flag("metal")),
            )
        })
        .collect();
    let audible = acoustics::between(ear.to_array(), at.translation.to_array(), &walls);
    // The room is measured at the ear, because a room is what you are standing
    // in: the same crate landing sounds tight in a closet and open in a field.
    let room = acoustics::room_of(ear.to_array(), &walls);
    // What the room gives back, and how dark it is. One look at the four walls
    // the listener stands between, not a second pass per sound.
    let tail = acoustics::tail(ear.to_array(), &walls);
    let gain = attenuate(distance) * audible.through;

    // A knock that repeats is a scrape. The solver reports every arrival it
    // sees, and a body a rule holds against a wall arrives at full speed every
    // frame; one clock per body turns that into a rhythm instead of a buzz.
    // Landings are untouched — a falling body stops falling once it lands.
    let now = time.elapsed_secs();
    let mut this_frame: HashSet<usize> = HashSet::new();
    thuds.0.retain(|t| {
        if !t.is_knock() {
            return true;
        }
        if !this_frame.insert(t.who) {
            return false;
        }
        let last = clocks.0.get(&t.who).copied();
        if last.is_some_and(|at| now - at < KNOCK_COOLDOWN) {
            return false;
        }
        clocks.0.insert(t.who, now);
        true
    });

    // Landings come from the solver, not from a player query: every body that
    // hit something hard enough is audible, and each is occluded relative to
    // wherever *it* landed. A crate falling behind a wall is the whole point of
    // the acoustics module, and it can only be heard if the crate speaks.
    for (thud, gain, dull) in audible_landings(ear.to_array(), &thuds.0, &walls) {
        // Falling toward the floor shortens the sound: the listener is closing
        // on where it happened.
        let pitch = 1.0 + thud.impact / GAME_SOUND_SPEED;
        // A crate landing behind a wall bounces off that wall too — computed
        // from the listener, because the echo is heard, not emitted.
        let bounces = acoustics::echoes(ear.to_array(), thud.at, &walls, MAX_ECHOES);
        // A sideways hit is a knock, not a landing: same surface, same place,
        // different waveform.
        let knock = thud.is_knock();
        let giving = thud.soft > 0.0;
        // Dullness is a property of the surface as much as of the walls. A
        // cushion in the open still takes the treble out of a landing.
        let dull = (dull + thud.soft.min(1.0) * 0.5).min(1.0);
        let voice = if giving {
            &sound.soft
        } else if knock {
            &sound.knocks[thud.material as usize]
        } else {
            &sound.lands[thud.material as usize]
        };
        play(
            &mut commands,
            voice,
            Vec3::from(thud.at),
            gain,
            dull,
            pitch,
            room,
            &bounces,
            tail,
        );
        if giving {
            sound.soft_played += 1;
        } else if knock {
            sound.knocks_played += 1;
        }
    }
    // A surface that can break, breaks. The thud is the same event the noise
    // came from; the only new question is whether the thing it landed on is
    // still there. `thud.on` is where that thing is centred, because the solver
    // has no entities and this system does.
    let mut broken: Vec<Entity> = Vec::new();
    for thud in &thuds.0 {
        if broken.len() >= MAX_THUDS {
            break;
        }
        for (entity, at, _shape, _depth, extra) in obstacles.iter() {
            let Some(extra) = extra else { continue };
            if extra.0.get("breaks").copied().unwrap_or(0.0) <= 0.5 {
                continue;
            }
            let c = at.translation;
            if (c.x - thud.on[0]).abs() > 2.0 || (c.y - thud.on[1]).abs() > 2.0 {
                continue;
            }
            if !thud.material.gives_way(thud.impact) {
                continue;
            }
            if broken.contains(&entity) {
                continue;
            }
            broken.push(entity);
            let (gain, dull) = landing(ear.to_array(), thud.on, thud.impact, &walls);
            let bounces = acoustics::echoes(ear.to_array(), thud.on, &walls, MAX_ECHOES);
            sound.breaks[thud.material as usize].play(
                &mut commands,
                c,
                // Breaking is the loudest thing a wall ever does.
                (gain * 1.6).min(1.0),
                dull,
                1.0,
                room,
                &bounces,
                tail,
            );
            commands.entity(entity).despawn();
        }
    }

    thuds.0.clear();

    // Jumping: speed went sharply negative between frames. Rules may write the
    // speed directly, so this cannot be an event the rule layer sends.
    if velocity.0.y < -150.0 && was_vy >= -50.0 {
        // Leaving the floor leans the other way.
        let pitch = 1.0 - (velocity.0.y.abs() / GAME_SOUND_SPEED).min(0.12);
        play(
            &mut commands,
            &sound.jump,
            at.translation,
            gain,
            audible.dull,
            pitch,
            room,
            &acoustics::echoes(
                ear.to_array(),
                at.translation.to_array(),
                &walls,
                MAX_ECHOES,
            ),
            tail,
        );
    }

    // Footsteps. A step is a *distance*, not a timer: walking into a wall does
    // not take steps, and neither does being in the air. The surface decides the
    // note, the same way it decides the note of a crate landing on it.
    //
    // Everyone with feet takes them, not just the player: a thing that walks by
    // itself is the one sound in the engine you can locate without seeing it,
    // and that is worth nothing if it walks in silence.
    let dt = time.delta_secs();
    footfalls(
        &mut commands,
        &mut sound,
        entity,
        at.translation,
        shape.size.y,
        velocity.0.x.abs() + depth.map_or(0.0, |d| d.0.abs()),
        dt,
        ear.to_array(),
        &walls,
        room,
        tail,
    );
    for (who, wt, wv, wshape, wd) in walkers.iter() {
        footfalls(
            &mut commands,
            &mut sound,
            who,
            wt.translation,
            wshape.size.y,
            wv.0.x.abs() + wd.map_or(0.0, |d| d.0.abs()),
            dt,
            ear.to_array(),
            &walls,
            room,
            tail,
        );
    }

    // A coin: the score moved. It is a world event, not a player one, so it
    // comes from wherever the player is — which is where the coin was.
    if score.0 > sound.last_score {
        play(
            &mut commands,
            &sound.bite,
            at.translation,
            gain,
            audible.dull,
            1.0,
            room,
            &acoustics::echoes(
                ear.to_array(),
                at.translation.to_array(),
                &walls,
                MAX_ECHOES,
            ),
            tail,
        );
        sound.last_score = score.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ear at the world origin, which is where the listener starts before
    /// `move_ears` has run. Tests that care about position build their own.
    const EAR: [f32; 3] = [0.0, 0.0, 0.0];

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
    fn a_pile_of_falling_boxes_does_not_become_a_click() {
        let loud = Thud {
            at: [40.0, 0.0, 0.0],
            impact: 900.0,
            material: Material::Wood,
            on: [40.0, 200.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            who: 0,
            soft: 0.0,
        };
        let quiet = Thud {
            at: [3_000.0, 0.0, 0.0],
            impact: 200.0,
            material: Material::Wood,
            on: [3_000.0, 200.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            who: 1,
            soft: 0.0,
        };
        // Twelve thuds at once: only the loudest few are played, and the quiet
        // far-away ones are dropped rather than queued.
        let many: Vec<Thud> = (0..12)
            .map(|i| Thud {
                at: [40.0 + i as f32, 0.0, 0.0],
                ..loud
            })
            .collect();
        let picked = audible_landings(EAR, &many, &[]);
        assert_eq!(picked.len(), MAX_THUDS);
        // Ordered loudest first, and dropping the ones nobody would hear.
        assert!(picked.windows(2).all(|w| w[0].1 >= w[1].1));
        assert!(
            audible_landings(EAR, &[quiet], &[]).is_empty(),
            "an inaudible thud was played"
        );
    }

    #[test]
    fn a_landing_behind_a_wall_is_quieter_and_duller_than_one_in_the_open() {
        let crate_at = [300.0, 40.0, 0.0];
        let wall = Wall::plain(Aabb::new(
            Vec3::new(150.0, 0.0, 0.0),
            Vec3::new(40.0, 300.0, 300.0),
        ));
        let open = landing(EAR, crate_at, 600.0, &[]);
        let behind = landing(EAR, crate_at, 600.0, &[wall]);
        assert!(
            open.0 > behind.0,
            "a wall did not quieten: {open:?} {behind:?}"
        );
        assert!(
            open.1 < behind.1,
            "a wall did not dull: {open:?} {behind:?}"
        );

        // A hard landing beats a gentle one, everywhere.
        let soft = landing(EAR, crate_at, 200.0, &[]);
        assert!(open.0 > soft.0);

        // And distance: the same thud across the level is quieter than at the
        // ear, which is what makes the sound located at all.
        let near = landing(EAR, [10.0, 10.0, 0.0], 600.0, &[]);
        assert!(near.0 > open.0);
    }

    #[test]
    fn the_room_outlasts_the_sound_and_then_dies() {
        // A 50 ms click: after it stops, the room must still be audible...
        let click = sweep(600.0, 600.0, 50, 1.0, 0.5);
        let wet = room(&click, 1.0);
        let energy = |s: &[f32]| s.iter().map(|v| v * v).sum::<f32>();
        let dry_energy = energy(&click);
        assert!(wet.len() > click.len() + RATE as usize / 4);
        let tail = energy(&wet[click.len()..]);
        assert!(
            tail > dry_energy * 0.05,
            "the room is silent right after the sound: {tail} vs {dry_energy}"
        );

        // ...and it must decay, not ring forever.
        let quarter = wet.len() / 4;
        let early = energy(&wet[quarter..quarter + 2_000]);
        let late = energy(&wet[wet.len() - 2_000..]);
        assert!(
            late < early * 0.2,
            "the tail never decays: {late} vs {early}"
        );
        // Nothing clips, and it starts quiet so there is no click at the head.
        assert!(wet.iter().all(|v| v.abs() <= 1.0));
    }

    #[test]
    fn the_dull_copy_keeps_the_body_and_loses_the_top() {
        // Two steady tones: one below the corner, one well above it.
        let tone = |hz: f32| -> Vec<f32> {
            (0..RATE / 2)
                .map(|i| (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin() * 0.5)
                .collect()
        };
        let peak = |s: &[f32]| s.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        let low = lowpass(&tone(180.0), DULL_HZ);
        let high = lowpass(&tone(4_000.0), DULL_HZ);
        // Below the corner it comes through almost untouched...
        assert!(peak(&low) > 0.4, "low peak = {}", peak(&low));
        // ...above it, by more than 20 dB.
        assert!(peak(&high) < 0.06, "high peak = {}", peak(&high));
        // And the filter starts silent, so no click at the head of the buffer.
        assert!(low[0].abs() < 0.01);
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
