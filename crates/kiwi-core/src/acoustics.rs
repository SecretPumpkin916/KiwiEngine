// Copyright (C) 2026 SecretPumpkin
// SPDX-License-Identifier: LicenseRef-RSL-1.0
// Licensed under the Reciprocal Source License (RSL) v1.0.
// Full terms in the LICENSE file at the project root.
// This is a source-available license, not an OSI-approved open source license.

//! # Acoustics
//!
//! What a wall does to a sound. Not "is there a wall in the way" — that is a
//! question with a yes/no answer, and sound does not give yes/no answers. Two
//! numbers come out of this module instead:
//!
//! * **How much gets through.** A wall is not a switch. A wall you cross
//!   edge-on for 40 px takes less than one you go straight through for 300 px,
//!   and a small crate is not a wall at all because the sound goes *around* it.
//! * **How much of the top comes off.** A wall is a low-pass filter, because
//!   high frequencies are short and get absorbed where low ones bend past the
//!   edges. That is the whole reason a thud through a door sounds like a thud
//!   through a door and not like a quieter thud.
//!
//! ## The two effects, and why both are here
//!
//! **Occlusion** is the direct path: how much solid material the straight line
//! from source to ear crosses.
//!
//! **Diffraction** is the way round: sound is a wave, so it spreads from the
//! edge of an obstacle and fills the shadow behind it, weakest at the middle of
//! the shadow and strongest near the edge. The textbook measure is the Fresnel
//! number `N = 2δ/λ`, and the textbook insertion loss is
//! `10·log10(3 + 20N)`. Both need a wavelength, and a Kiwi world has pixels, so
//! this module uses a *representative* wavelength and keeps the shape of the
//! formula: what matters to a game is that walking out from behind a wall gets
//! you your high frequencies back gradually, rather than a click at the edge.
//!
//! `δ` is the *detour*: the shortest path from source to ear that touches the
//! obstacle, minus the straight-line distance. A 300 px wall across the room
//! makes δ ≈ 250 px; a 32 px crate beside you makes δ ≈ 4 px. Same geometry
//! code, wildly different sound.
//!
//! Everything here is pure arithmetic on `Aabb`s, so it is testable without a
//! window, and the same three functions are reimplemented in the HTML, Godot
//! and LÖVE backends so all four targets hear the same world.

use crate::physics::Aabb;

/// The thickness at which a wall is "half solid" (px). A 48 px wall passes half
/// of what a wall with no thickness would; a 300 px wall passes almost nothing.
/// This is not a physical constant, it is the scale of a Kiwi room.
pub const THICKNESS: f32 = 48.0;

/// The detour at which going round an obstacle stops being cheap (px). Small
/// objects (crates, posts) sit well under it and are transparent to sound;
/// room-sized walls sit well over it.
pub const BEND: f32 = 220.0;

/// A representative wavelength for diffraction (px). Air at 20 °C moves sound
/// at 343 m/s; at 260 px per metre and ~500 Hz, one wavelength is ~178 px.
/// Low frequencies have a longer wavelength and bend further, which is exactly
/// why the low end survives a wall.
pub const WAVELENGTH: f32 = 180.0;

/// What a wall did to a sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Muffled {
    /// Fraction of the sound that reaches the ear, 0..1. Multiply by distance
    /// attenuation; this is the wall's share only.
    pub through: f32,
    /// How much of the high end is gone, 0..1. 0 is a clear line of sight,
    /// 1 is a sound coming through a thick wall.
    pub dull: f32,
}

impl Muffled {
    pub const CLEAR: Muffled = Muffled {
        through: 1.0,
        dull: 0.0,
    };
}

pub use crate::material::Material;

/// A box, and what it is made of. The geometry is an `Aabb` because that is what
/// the solver uses; the material is here because only sound cares.
#[derive(Clone, Copy, Debug)]
pub struct Wall {
    pub at: Aabb,
    pub material: Material,
}

impl Wall {
    pub fn new(at: Aabb, material: Material) -> Self {
        Self { at, material }
    }

    /// A wall of the default material, which is what a level without any
    /// `stone:` in it is made of.
    pub fn plain(at: Aabb) -> Self {
        Self {
            at,
            material: Material::Wood,
        }
    }
}

impl From<Aabb> for Wall {
    fn from(at: Aabb) -> Self {
        Wall::plain(at)
    }
}

/// Everything a listener hears between `from` and `to`.
///
/// One pass over the walls: the solid angle each one covers on the direct path
/// accumulates (1 - Π(1 - sᵢ), so two half-walls are three-quarters, not one
/// and a bit), and the smallest detour decides how much diffraction gives back.
pub fn between(from: [f32; 3], to: [f32; 3], walls: &[Wall]) -> Muffled {
    let length = dist(from, to);
    if length < 1e-3 {
        return Muffled::CLEAR;
    }

    // How much of the straight path is inside solid material, as a probability.
    let mut solid = 0.0f32;
    // And how much of the top it takes, which is not the same number: glass is
    // opaque enough to see and transparent enough to hear through.
    let mut thick = 0.0f32;
    // The cheapest way round anything in the way.
    let mut detour = f32::INFINITY;

    for wall in walls {
        let Some((t0, t1)) = wall.at.crossing(from, to) else {
            continue;
        };
        let inside = (t1 - t0) * length;
        // `inside / (inside + THICKNESS)` is the fraction of a wall of that
        // thickness you effectively walked through. Thin walls land near 0,
        // thick ones near 1, and it never reaches either.
        let share = inside / (inside + THICKNESS);
        let blocked = (share * wall.material.opacity()).min(0.98);
        solid = 1.0 - (1.0 - solid) * (1.0 - blocked);
        let absorbed = (share * wall.material.absorption()).min(0.98);
        thick = 1.0 - (1.0 - thick) * (1.0 - absorbed);

        for corner in wall.at.corners() {
            let around = dist(from, corner) + dist(corner, to) - length;
            detour = detour.min(around.max(0.0));
        }
    }

    if solid <= 1e-4 {
        return Muffled::CLEAR;
    }

    // Fresnel: the further round the sound has to travel, the less of it gets
    // there. `bend` is 1 for a sound that barely has to deviate and 0 for one
    // that would have to cross the room.
    let bend = 1.0 / (1.0 + (detour.max(0.0) / BEND).powi(2));

    // Diffraction hands back the part that goes round; occlusion keeps the
    // rest. A wall with no way round (detour → ∞) passes `1 - solid`.
    let through = (1.0 - solid) + solid * bend;

    // Highs go first. A sound that can bend round the obstacle keeps more of its
    // top than one coming through the middle of a wall.
    let dull = (thick * (1.0 - 0.55 * bend)).clamp(0.0, 1.0);

    Muffled {
        through: through.clamp(0.0, 1.0),
        dull,
    }
}

/// The first reflection off a wall: where it bounced, how late, how loud.
///
/// A single early reflection is most of what makes a room sound like a room
/// rather than like a sound in your ear — the tail is diffuse, but the first
/// echo has a direction, and your ears use it. This is the image-source method
/// at first order: mirror the source across a wall, and the straight line from
/// the ear to the mirror is the path the reflected sound actually took.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounce {
    /// Where on the surface it bounced, in world space. Playing the echo from
    /// here is what gives it a direction.
    pub at: [f32; 3],
    /// How much later than the direct sound, in seconds.
    pub delay: f32,
    /// How loud, relative to the direct sound at the same distance. Always
    /// below 1: a reflection never adds energy.
    pub gain: f32,
    /// How much of the top the bounce took, 0..1.
    pub dull: f32,
    /// How many surfaces the sound touched on the way here. A voice budget
    /// limits how many are played; this says which kind of path each one is.
    pub order: usize,
}

/// Sound travels at 2400 px/s here, the same number the Doppler uses. It is not
/// the speed of sound (~89 000 px/s at this scale) because a game wants an echo
/// you can *hear* as a separate event, and 20 ms of delay is not that.
pub const ECHO_SPEED: f32 = 2400.0;

/// The loudest first reflection, if there is a wall close enough to make one.
///
/// Every wall is mirrored across its four vertical faces, and the shortest
/// surviving path wins — the earliest reflection is the one you hear as a
/// distinct event; later ones belong to the tail.
pub fn echo(ear: [f32; 3], src: [f32; 3], walls: &[Wall]) -> Option<Bounce> {
    echoes(ear, src, walls, 1).pop()
}

/// How many surfaces a higher-order bounce may be built from: the nearest to
/// the source. Permutations grow factorially — five walls give sixty ordered
/// triples and sixty-four face choices each — so the cap is part of the model,
/// and the far ones only ever put their long bounce into the tail anyway.
const NEAR_WALLS: usize = 5;

/// The latest a higher-order reflection can arrive and still be heard as an
/// early reflection rather than as reverb. Longer than the first-order window
/// because the path is longer by construction: a bounce around the room is not
/// a step to the side.
const LATE: f32 = 0.5;

/// The deepest early-reflection path. This is not a voice count: one first-order
/// reflection may use every available voice, while three are tried only when
/// the first two orders left a slot open.
pub const MAX_ORDER: usize = 3;

/// Three bounces are sixty ordered triples at five walls, against twelve at
/// four. The extra wall is rarely worth a third of the frame's echo budget.
const NEAR_TRIPLE: usize = 4;

/// The surfaces a sound can bounce off: every box except the one it is inside.
///
/// A thing does not reflect off itself. The source sits inside its own box, so
/// that box is not a wall — otherwise every landing would bounce off the crate
/// that made it, at a delay of nothing.
fn surfaces(src: [f32; 3], walls: &[Wall]) -> Vec<Wall> {
    walls
        .iter()
        .copied()
        .filter(|w| gap_at(w.at, src) > 1.0)
        .collect()
}

/// Distance from a point to a box, zero inside. Used to pick which walls are
/// close enough to be worth pairing up.
fn gap_at(at: Aabb, p: [f32; 3]) -> f32 {
    let mut d = 0.0f32;
    for i in 0..3 {
        let lo = at.c[i] - at.h[i];
        let hi = at.c[i] + at.h[i];
        let out = (lo - p[i]).max(p[i] - hi).max(0.0);
        d += out * out;
    }
    d.sqrt()
}

/// Up to `max` early reflections, lower orders first.
///
/// One bounce per surface, which is not the same as one bounce in the room: a
/// corridor answers from both walls, and a corner answers twice. Second- and
/// third-order paths fill whatever slots the first reflections leave, and never
/// displace one. It is still not a ray tracer: only the nearest few walls are
/// enumerated, and a path through a wall that did not take part is dropped
/// rather than bent round it.
pub fn echoes(ear: [f32; 3], src: [f32; 3], walls: &[Wall], max: usize) -> Vec<Bounce> {
    let direct = distance(ear, src);
    if direct < 1.0 || max == 0 {
        return Vec::new();
    }
    let walls = surfaces(src, walls);
    if walls.is_empty() {
        return Vec::new();
    }
    let mut found = first_order(ear, src, &walls);
    found.sort_by(|a, b| b.gain.total_cmp(&a.gain));
    found.truncate(max);
    // The tail of the early field: longer paths, and only the slots nobody
    // took. In a room with three walls answering there is no room left, which
    // is right — three first reflections already carry more energy than a
    // fourth arriving late.
    for order in 2..=MAX_ORDER {
        if found.len() == max {
            break;
        }
        found.extend(higher_order(ear, src, &walls, max - found.len(), order));
    }
    found
}

fn first_order(ear: [f32; 3], src: [f32; 3], walls: &[Wall]) -> Vec<Bounce> {
    let direct = distance(ear, src);
    let mut found: Vec<Bounce> = Vec::new();
    for wall in walls {
        // One candidate per wall: its two faces, whichever answers louder. Two
        // bounces off opposite faces of the same 20 px slab is not a corner.
        let mut best: Option<Bounce> = None;
        for axis in [0, 2] {
            for side in [-1.0f32, 1.0] {
                let face = wall.at.c[axis] + side * wall.at.h[axis];
                let mut mirror = src;
                mirror[axis] = 2.0 * face - src[axis];
                let Some((t0, _)) = wall.at.crossing(ear, mirror) else {
                    continue;
                };
                let path = distance(ear, mirror);
                if path <= direct + 1.0 {
                    continue;
                }
                let delay = (path - direct) / ECHO_SPEED;
                // Too soon to be heard as separate, or too far behind to be an
                // early reflection rather than part of the tail.
                if !(0.004..=0.28).contains(&delay) {
                    continue;
                }
                // The reflection crosses the wall once, so it loses whatever
                // that material takes; and it spreads over the longer path.
                let absorb = 0.18 * wall.material.absorption();
                let gain = 0.5 * (direct / path) * (1.0 - absorb).clamp(0.0, 1.0);
                if gain < 0.02 {
                    continue;
                }
                // The *near* face, not the middle of the wall: a 10 px wall's
                // two faces are 10 px apart, and a bounce that happened on the
                // far side of it would be placed inside the wall.
                let at = [
                    ear[0] + (mirror[0] - ear[0]) * t0,
                    ear[1] + (mirror[1] - ear[1]) * t0,
                    ear[2] + (mirror[2] - ear[2]) * t0,
                ];
                let candidate = Bounce {
                    at,
                    delay,
                    gain,
                    dull: (absorb * 2.0).clamp(0.0, 0.6),
                    order: 1,
                };
                if best.is_none_or(|b| candidate.gain > b.gain) {
                    best = Some(candidate);
                }
            }
        }
        if let Some(b) = best {
            found.push(b);
        }
    }
    found
}

/// Higher-order reflections by the image-source method.
///
/// `path` lists the surfaces in travel order, source to ear. Mirror the source
/// across them in reverse (last first); the line from the ear to that multiply
/// mirrored point crosses every surface where the sound bounced. Each crossing
/// is then checked against the face that produced it, and every segment is
/// checked against the walls that did not take part. This is the same algorithm
/// for two bounces and for three, rather than three hand-written special cases.
///
/// Only the nearest `NEAR_WALLS` surfaces are enumerated, without revisiting a
/// surface on one path. Higher orders are increasingly expensive, so `MAX_ORDER`
/// is deliberately small and they only run when the earlier orders left voice
/// slots unused.
fn higher_order(
    ear: [f32; 3],
    src: [f32; 3],
    walls: &[Wall],
    max: usize,
    order: usize,
) -> Vec<Bounce> {
    if max == 0 || order < 2 || walls.len() < order {
        return Vec::new();
    }
    let mut near: Vec<usize> = (0..walls.len()).collect();
    near.sort_by(|&a, &b| gap_at(walls[a].at, src).total_cmp(&gap_at(walls[b].at, src)));
    near.truncate(if order == 3 { NEAR_TRIPLE } else { NEAR_WALLS });
    let mut chosen: Vec<usize> = Vec::with_capacity(order);
    let mut used = vec![false; walls.len()];
    let mut found = Vec::new();
    enumerate(
        ear,
        src,
        walls,
        &near,
        order,
        &mut chosen,
        &mut used,
        &mut found,
    );
    found.sort_by(|a, b| b.gain.total_cmp(&a.gain));
    found.truncate(max);
    found
}

fn enumerate(
    ear: [f32; 3],
    src: [f32; 3],
    walls: &[Wall],
    near: &[usize],
    order: usize,
    chosen: &mut Vec<usize>,
    used: &mut [bool],
    found: &mut Vec<Bounce>,
) {
    if chosen.len() == order {
        check_path(ear, src, walls, chosen, found);
        return;
    }
    for &i in near {
        if used[i] {
            continue;
        }
        used[i] = true;
        chosen.push(i);
        enumerate(ear, src, walls, near, order, chosen, used, found);
        chosen.pop();
        used[i] = false;
    }
}

fn check_path(
    ear: [f32; 3],
    src: [f32; 3],
    walls: &[Wall],
    chosen: &[usize],
    found: &mut Vec<Bounce>,
) {
    // Four vertical faces per wall. A small base-four counter enumerates them
    // without a separate recursive helper for each path.
    for mut code in 0..4usize.pow(chosen.len() as u32) {
        let mut faces = Vec::with_capacity(chosen.len());
        for _ in chosen {
            faces.push([(0usize, -1.0f32), (0, 1.0), (2, -1.0), (2, 1.0)][code & 3]);
            code >>= 2;
        }
        let mut image = src;
        for (step, &i) in chosen.iter().rev().enumerate() {
            let (axis, side) = faces[step];
            let face = walls[i].at.c[axis] + side * walls[i].at.h[axis];
            image[axis] = 2.0 * face - image[axis];
        }

        // Walk the unfolded path from the ear back to the source. The image of
        // the next leg changes after every bounce; using that image is what
        // makes the crossings agree instead of being chosen independently.
        let mut segments = Vec::with_capacity(chosen.len() + 1);
        let mut points = Vec::with_capacity(chosen.len());
        let mut from = ear;
        let mut unfolded = image;
        let mut path = 0.0;
        let mut valid = true;
        for (step, &i) in chosen.iter().enumerate() {
            let wall = walls[i];
            let Some((t, _)) = wall.at.crossing(from, unfolded) else {
                valid = false;
                break;
            };
            let at = lerp(from, unfolded, t);
            let (axis, side) = faces[chosen.len() - 1 - step];
            let face = wall.at.c[axis] + side * wall.at.h[axis];
            if (at[axis] - face).abs() > 1.5 {
                valid = false;
                break;
            }
            path += distance(from, at);
            segments.push((from, at));
            points.push(at);
            from = at;
            if step + 1 < chosen.len() {
                let (axis, side) = faces[chosen.len() - 1 - step];
                let face = walls[i].at.c[axis] + side * walls[i].at.h[axis];
                unfolded[axis] = 2.0 * face - unfolded[axis];
            }
        }
        if !valid {
            continue;
        }
        path += distance(from, src);
        segments.push((from, src));
        let direct = distance(ear, src);
        let delay = (path - direct) / ECHO_SPEED;
        if !(0.004..=LATE).contains(&delay) || blocked(walls, &segments, chosen) {
            continue;
        }
        let mut loss = 0.5f32.powi((chosen.len() - 1) as i32);
        let mut dull = 0.0;
        for &i in chosen {
            loss *= reflect(walls[i].material);
            dull += absorb(walls[i].material) * 4.0;
        }
        let gain = loss * direct / path;
        // Higher orders are details of the early field, below the first-order
        // floor on purpose: the diffuse tail already carries this energy.
        if gain < 0.008 {
            continue;
        }
        found.push(Bounce {
            // The last surface before the ear gives the echo its direction.
            at: points[0],
            delay,
            gain,
            dull: dull.clamp(0.0, if chosen.len() == 2 { 0.75 } else { 0.85 }),
            order: chosen.len(),
        });
    }
}

fn lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn absorb(m: Material) -> f32 {
    0.18 * m.absorption()
}

fn reflect(m: Material) -> f32 {
    (1.0 - absorb(m)).clamp(0.0, 1.0)
}

/// Does any wall other than the two that did the bouncing stand across one of
/// these segments? `walls` is already free of the box the source is inside, so
/// the last segment is allowed to end there.
fn blocked(walls: &[Wall], segments: &[([f32; 3], [f32; 3])], used: &[usize]) -> bool {
    walls
        .iter()
        .enumerate()
        .any(|(i, w)| !used.contains(&i) && segments.iter().any(|&(a, b)| w.at.blocks(a, b)))
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Which room a sound happened in.
///
/// Not where it is — *what shape it is enclosed by*. A closet and a hall differ
/// in size, but a corridor and a hall of the same width differ in *shape*, and a
/// room that is 80 px wide and 600 px long does not sound like a cupboard: the
/// tail has somewhere to go. So there are four, and the fourth is the one that
/// needs looking in more than one direction to find.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    /// Walls under ~120 px away on every side: a closet, the inside of a crate.
    Closet = 0,
    /// One long sightline and walls near on the others: a corridor, a trench.
    Corridor = 1,
    /// The usual case: a room about a screen across.
    Room = 2,
    /// Nothing within ~280 px in any direction: a field, the middle of nothing.
    Open = 3,
}

impl Room {
    pub const ALL: [Room; 4] = [Room::Closet, Room::Corridor, Room::Room, Room::Open];

    /// The multiplier the reverb's delays and tail are baked at.
    pub fn scale(self) -> f32 {
        match self {
            Room::Closet => 0.5,
            // A corridor is *longer* than a room but narrower: the tail runs
            // away down it, so the delays stretch even though the near wall is
            // close. That is the difference this variant exists to make.
            Room::Corridor => 1.6,
            Room::Room => 1.0,
            Room::Open => 2.0,
        }
    }
}

/// How far the sound can get in four horizontal directions: `(nearest, farthest)`.
///
/// One number cannot tell a cupboard from a corridor. A cupboard has a near wall
/// in *every* direction; a corridor has a near wall to the sides and a long way
/// to go along its length. So the room is measured by looking both ways down
/// each axis, and the pair of numbers is what decides the shape.
pub fn aperture(ear: [f32; 3], walls: &[Wall]) -> (f32, f32) {
    let mut near = OPEN;
    let mut far = 0.0f32;
    for dir in [
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ] {
        let reach = free_path(ear, dir, walls);
        near = near.min(reach);
        far = far.max(reach);
    }
    (near, far)
}

/// How far a ray from `ear` in `dir` travels before it meets a wall, capped at
/// `OPEN`. A wall with no depth in that direction is not in the way, which is
/// why the segment test is used rather than a plane intersect: this is the same
/// geometry the solver and the occlusion code use.
pub fn free_path(ear: [f32; 3], dir: [f32; 3], walls: &[Wall]) -> f32 {
    facing(ear, dir, walls).map_or(OPEN, |(d, _)| d)
}

/// The nearest wall along a horizontal ray, and what it is made of.
///
/// The distance alone is enough to size a room; it is not enough to *colour*
/// one. A stone room and a glass room of the same size have the same walls in
/// the same places, and the only thing that tells your ears which one you are
/// standing in is what those walls give back.
fn facing(ear: [f32; 3], dir: [f32; 3], walls: &[Wall]) -> Option<(f32, Material)> {
    facing_in(ear, dir, walls, true)
}

/// The same ray, but free to meet a surface *above or below* the ear as well as
/// beside it. That is what a ceiling and a floor need: the height test below is
/// there for horizontal rays, where the floor runs the length of the level and
/// would otherwise end every one of them 20 px away.
fn facing_in(
    ear: [f32; 3],
    dir: [f32; 3],
    walls: &[Wall],
    same_height: bool,
) -> Option<(f32, Material)> {
    let far = [
        ear[0] + dir[0] * OPEN,
        ear[1] + dir[1] * OPEN,
        ear[2] + dir[2] * OPEN,
    ];
    let mut best: Option<(f32, Material)> = None;
    for wall in walls {
        // Only walls at ear height: the floor runs the length of the level and
        // would otherwise turn every ray into a 20 px dead end.
        let (floor, ceiling) = (wall.at.c[1] - wall.at.h[1], wall.at.c[1] + wall.at.h[1]);
        if same_height && (ear[1] < floor || ear[1] > ceiling) {
            continue;
        }
        if let Some((t0, _)) = wall.at.crossing(ear, far) {
            let d = (t0.clamp(0.0, 1.0) * OPEN).min(OPEN);
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, wall.material));
            }
        }
    }
    best
}

/// What the room does to the tail — as opposed to what one wall does to the
/// direct sound.
///
/// `Room` says how *long* the tail is; this says how much of it comes back and
/// how dark it is, from the four surfaces the listener is actually standing
/// between. A glass room gives the tail back and keeps its top; a stone room
/// swallows most of it and returns what is left low. Until this existed, the
/// two were the same room: same tail, same colour, different walls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tail {
    /// Multiplier on the wet send. 1 is the reference room; glass is above it,
    /// stone below.
    pub send: f32,
    /// How much of the top the room takes off the tail, 0..1, on the same scale
    /// as `Muffled::dull`.
    pub dull: f32,
}

/// How dark a material makes a tail, 0..1. Not the same number as its
/// absorption: a wall that eats 1.2 eats *everything* compared to glass at 0.3,
/// but a room of metal does not sound twice as dead as a room of wood, so the
/// curve is compressed to what an ear would call a difference.
fn colour(m: Material) -> f32 {
    ((m.absorption() - 0.2) / 1.6).clamp(0.0, 1.0)
}

/// The tail the room will give back to a sound heard here.
pub fn tail(ear: [f32; 3], walls: &[Wall]) -> Tail {
    let mut weight = 0.0f32;
    let mut dark = 0.0f32;
    // Six surfaces, not four: a room has a floor and a ceiling, and a glass one
    // of either sounds different from a stone one. The horizontal rays keep the
    // height test (the floor would end every one of them); the vertical rays
    // exist for the floor and the ceiling, so they must not.
    for (dir, same_height) in [
        ([1.0, 0.0, 0.0], true),
        ([-1.0, 0.0, 0.0], true),
        ([0.0, 0.0, 1.0], true),
        ([0.0, 0.0, -1.0], true),
        ([0.0, 1.0, 0.0], false),
        ([0.0, -1.0, 0.0], false),
    ] {
        let Some((d, m)) = facing_in(ear, dir, walls, same_height) else {
            continue;
        };
        // Near surfaces shape the room you are in; a wall across the field is
        // in the tail already, through `Room`'s longer scale.
        let w = 1.0 / (1.0 + (d / 220.0).powi(2));
        weight += w;
        dark += w * colour(m);
    }
    if weight < 1e-3 {
        // Nothing to come back from. A field does not ring, and the little it
        // does return is the air's, not a wall's.
        return Tail {
            send: 0.45,
            dull: 0.3,
        };
    }
    let dark = dark / weight;
    // How enclosed the listener is, on the same 0..1 scale: four near walls
    // answer more of the tail than one wall across the field, and a wall you
    // stand beside more than one you can only see.
    let enclosed = weight / (weight + 1.0);
    Tail {
        send: (0.55 + 0.75 * (1.0 - dark)) * (0.6 + 0.4 * enclosed),
        dull: dark,
    }
}

/// What is under your feet.
///
/// A step is made by the surface it lands on, so the engine has to know which
/// surface that is. The probe is deliberately shallow — a box whose top is
/// within ten pixels below the feet, and that spans the feet in x and z — because
/// anything deeper is a floor you are falling toward, not one you are standing
/// on. `None` means there is nothing to stand on here, and a step in mid-air
/// does not exist.
pub fn standing_on(feet: [f32; 3], walls: &[Wall]) -> Option<Material> {
    let mut best: Option<(f32, Material)> = None;
    for wall in walls {
        // Either edge of the box, whichever is nearer the feet. The solver's
        // world has y up and the generated ones draw y down, and a "top" that
        // knew which was which would be a bug in exactly one of the four
        // targets. A surface you are standing on is the one whose edge is at
        // your feet, and that is the same sentence in both conventions.
        let (low, high) = (wall.at.c[1] - wall.at.h[1], wall.at.c[1] + wall.at.h[1]);
        let edge = if (low - feet[1]).abs() < (high - feet[1]).abs() {
            low
        } else {
            high
        };
        let gap = (edge - feet[1]).abs();
        if gap > 10.0 {
            continue;
        }
        if (feet[0] - wall.at.c[0]).abs() > wall.at.h[0] + 1.0
            || (feet[2] - wall.at.c[2]).abs() > wall.at.h[2] + 1.0
        {
            continue;
        }
        // The nearest edge wins: standing on a crate that is on a floor is
        // standing on the crate.
        if best.is_none_or(|(g, _)| gap < g) {
            best = Some((gap, wall.material));
        }
    }
    best.map(|(_, m)| m)
}

/// The room shape from the two distances.
///
/// Corridor is tested first, and has to be: a corridor's *nearest* wall is very
/// near, and testing that first would call every hallway a cupboard. The ratio
/// is what matters — a long sightline at least three times the shortest one, and
/// long enough to be worth hearing.
pub fn room_of(ear: [f32; 3], walls: &[Wall]) -> Room {
    let (near, far) = aperture(ear, walls);
    // Both ways down each axis: how far it is *along* the axis, and how near the
    // nearest wall is *across* it. A corridor is the case where one of those is
    // open and the other is walled in on both sides — which a single number, or
    // a single wall, cannot express.
    let (x_open, x_near) = along(ear, 0, walls);
    let (z_open, z_near) = along(ear, 2, walls);
    let walled = |open: f32, near: f32| open > 300.0 && near < 150.0;

    if far < 120.0 {
        // Walled in on every side: a cupboard, the inside of a crate.
        Room::Closet
    } else if walled(x_open, z_near) || walled(z_open, x_near) {
        Room::Corridor
    } else if near < 280.0 {
        Room::Room
    } else {
        Room::Open
    }
}

/// `(how far you can go along the axis, how near the nearest wall across it)`.
fn along(ear: [f32; 3], axis: usize, walls: &[Wall]) -> (f32, f32) {
    let mut dir = [0.0f32; 3];
    dir[axis] = 1.0;
    let forward = free_path(ear, dir, walls);
    dir[axis] = -1.0;
    let back = free_path(ear, dir, walls);
    (forward.min(back), forward.max(back))
}

/// How far the nearest wall is from the ear, in px.
///
/// Two decisions, both about what a room *is*:
///
/// * **The plane you stand in.** The distance is measured in x and z only. A
///   floor is not a wall: in a side-on game the ground is twenty pixels under
///   your feet, and a 3D distance would call every level in the world a closet.
/// * **Only walls at your height.** A box whose vertical span does not include
///   the ear is the ground under you or a ledge above you, not the side of the
///   room. An empty level is `OPEN`, which is a field and not a mathematical
///   accident.
pub fn enclosure(ear: [f32; 3], walls: &[Wall]) -> f32 {
    aperture(ear, walls).0
}

/// The distance at which a level counts as open. Beyond this, one more wall
/// changes nothing that can be heard.
pub const OPEN: f32 = 600.0;

/// Insertion loss in decibels for a given detour, the textbook form, kept
/// because it is the honest statement of what the `bend` term approximates.
pub fn insertion_loss(detour: f32) -> f32 {
    let n = 2.0 * detour.max(0.0) / WAVELENGTH;
    // The `- 10·log10(3)` is the free-field term: with nothing in the way the
    // textbook formula still reports 4.8 dB, and an "extra loss" of 4.8 dB for
    // empty air would be a bug in a game.
    (10.0 * ((3.0 + 20.0 * n) / 3.0).log10()).max(0.0)
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::Vec3;

    /// A wall of the default material: the tests about geometry should not also
    /// be tests about wood.
    fn wall(c: (f32, f32, f32), h: (f32, f32, f32)) -> Wall {
        Wall::plain(Aabb::new(
            Vec3::new(c.0, c.1, c.2),
            Vec3::new(h.0, h.1, h.2),
        ))
    }

    fn made_of(c: (f32, f32, f32), h: (f32, f32, f32), material: Material) -> Wall {
        Wall::new(
            Aabb::new(Vec3::new(c.0, c.1, c.2), Vec3::new(h.0, h.1, h.2)),
            material,
        )
    }

    /// A listener at the origin and a sound 400 px to the right.
    const EAR: [f32; 3] = [0.0, 0.0, 0.0];
    const SRC: [f32; 3] = [400.0, 0.0, 0.0];

    #[test]
    fn nothing_in_the_way_is_clear() {
        let m = between(EAR, SRC, &[]);
        assert_eq!(m, Muffled::CLEAR);
        // A wall above the line hears nothing either — occlusion is geometry,
        // not a count of the walls in the level.
        let m = between(EAR, SRC, &[wall((200.0, 400.0, 0.0), (20.0, 20.0, 20.0))]);
        assert_eq!(m, Muffled::CLEAR);
    }

    #[test]
    fn a_wall_between_is_quieter_and_duller() {
        let m = between(EAR, SRC, &[wall((200.0, 0.0, 0.0), (20.0, 300.0, 300.0))]);
        assert!(m.through < 0.7, "through = {}", m.through);
        assert!(m.dull > 0.3, "dull = {}", m.dull);
        assert!(m.through > 0.0, "a wall never silences entirely");
    }

    #[test]
    fn a_thicker_wall_blocks_more_than_a_thin_one() {
        let thin = between(EAR, SRC, &[wall((200.0, 0.0, 0.0), (8.0, 300.0, 300.0))]);
        let thick = between(EAR, SRC, &[wall((200.0, 0.0, 0.0), (120.0, 300.0, 300.0))]);
        assert!(thick.through < thin.through);
        assert!(thick.dull > thin.dull);
        // Both are quieter than nothing, and neither is silent.
        assert!(thin.through < 1.0 && thick.through > 0.0);
    }

    #[test]
    fn sound_bends_around_a_small_object() {
        // A crate dead centre of the line: 40 px of wood in a 400 px path.
        let crate_ = between(EAR, SRC, &[wall((200.0, 0.0, 0.0), (20.0, 20.0, 20.0))]);
        let door = between(EAR, SRC, &[wall((200.0, 0.0, 0.0), (20.0, 300.0, 300.0))]);
        assert!(
            crate_.through > door.through + 0.15,
            "a crate is not a wall: {} vs {}",
            crate_.through,
            door.through
        );
        assert!(crate_.dull < door.dull);
    }

    #[test]
    fn a_near_edge_leaks_more_than_a_deep_shadow() {
        // Same wall, but the listener aims at its edge rather than its middle:
        // the detour is shorter, so more gets round.
        let deep = between(
            EAR,
            [400.0, 0.0, 0.0],
            &[wall((200.0, 0.0, 0.0), (20.0, 200.0, 10.0))],
        );
        let edge = between(
            EAR,
            [400.0, 180.0, 0.0],
            &[wall((200.0, 0.0, 0.0), (20.0, 200.0, 10.0))],
        );
        assert!(edge.through > deep.through);
        assert!(edge.dull <= deep.dull);
    }

    #[test]
    fn two_walls_are_worse_than_one_and_still_not_silent() {
        let one = between(EAR, SRC, &[wall((150.0, 0.0, 0.0), (20.0, 300.0, 300.0))]);
        let two = between(
            EAR,
            SRC,
            &[
                wall((150.0, 0.0, 0.0), (20.0, 300.0, 300.0)),
                wall((250.0, 0.0, 0.0), (20.0, 300.0, 300.0)),
            ],
        );
        assert!(two.through < one.through);
        assert!(two.through > 0.0);
        assert!(two.dull >= one.dull);
    }

    #[test]
    fn a_source_at_the_ear_is_never_odd() {
        let m = between([10.0, 10.0, 10.0], [10.0, 10.0, 10.0], &[]);
        assert_eq!(m, Muffled::CLEAR);
        // And nothing here can produce a gain above one or a negative.
        for m in [
            between(EAR, SRC, &[wall((200.0, 0.0, 0.0), (200.0, 400.0, 400.0))]),
            between(EAR, SRC, &[wall((200.0, 0.0, 0.0), (0.1, 0.1, 0.1))]),
        ] {
            assert!((0.0..=1.0).contains(&m.through));
            assert!((0.0..=1.0).contains(&m.dull));
        }
    }

    #[test]
    fn stone_is_not_a_crate_and_glass_is_not_a_door() {
        let c = (200.0, 0.0, 0.0);
        let h = (20.0, 300.0, 300.0);
        let wood = between(EAR, SRC, &[made_of(c, h, Material::Wood)]);
        let stone = between(EAR, SRC, &[made_of(c, h, Material::Stone)]);
        let glass = between(EAR, SRC, &[made_of(c, h, Material::Glass)]);
        let metal = between(EAR, SRC, &[made_of(c, h, Material::Metal)]);

        // Order, and the two extremes are what they should be: stone is worse
        // than wood, glass is much better, metal is worse than both.
        assert!(
            stone.through < wood.through,
            "stone {stone:?} vs wood {wood:?}"
        );
        assert!(
            glass.through > wood.through,
            "glass {glass:?} vs wood {wood:?}"
        );
        assert!(
            metal.through < stone.through,
            "metal {metal:?} vs stone {stone:?}"
        );

        // Glass blocks some sound and almost none of the top: that is the whole
        // difference between a window and a door, and it is why `dull` is not
        // derived from `through`.
        assert!(
            glass.dull < wood.dull * 0.6,
            "glass dulled too much: {glass:?}"
        );
        assert!(
            glass.through < 1.0,
            "glass was not a wall at all: {glass:?}"
        );
        // Stone takes slightly more of the top than wood, metal more still.
        assert!(stone.dull > wood.dull);
        assert!(metal.dull > stone.dull);
    }

    #[test]
    fn a_wall_beside_you_is_a_smaller_room_than_an_empty_field() {
        let ear = [0.0, 0.0, 0.0];
        // Nothing anywhere: open.
        assert_eq!(enclosure(ear, &[]), OPEN);
        assert_eq!(room_of(ear, &[]), Room::Open);

        // A lone wall 60 px away: the distance is to the *surface*, and it is
        // not a closet — three of the four directions still go to the horizon,
        // so the tail is a room's, measured to that wall.
        let close = wall((0.0, 0.0, 80.0), (100.0, 200.0, 20.0));
        assert!((enclosure(ear, &[close]) - 60.0).abs() < 1e-4);
        assert_eq!(room_of(ear, &[close]), Room::Room);

        // The same wall pushed out to 220 px: an ordinary room.
        let mid = wall((0.0, 0.0, 220.0), (100.0, 200.0, 20.0));
        assert_eq!(room_of(ear, &[mid]), Room::Room);

        // Inside a box, the distance is zero, not negative.
        let inside = wall((0.0, 0.0, 0.0), (50.0, 50.0, 50.0));
        assert_eq!(enclosure(ear, &[inside]), 0.0);
        assert_eq!(room_of(ear, &[inside]), Room::Closet);

        // And the nearest surface is what counts, not the last one examined.
        let far = wall((0.0, 0.0, 900.0), (100.0, 200.0, 20.0));
        assert!((enclosure(ear, &[far, close]) - 60.0).abs() < 1e-4);

        // The floor is not a wall, and a ledge above your head is not either:
        // a side-on level with a ground under it is not a closet.
        let ground = wall((0.0, 470.0, 0.0), (480.0, 35.0, 0.0));
        assert_eq!(enclosure(ear, &[ground]), OPEN);
        let overhead = wall((0.0, -200.0, 0.0), (480.0, 20.0, 0.0));
        assert_eq!(enclosure(ear, &[overhead]), OPEN);
    }

    #[test]
    fn a_reflection_comes_off_a_wall_and_never_from_nowhere() {
        let ear = [0.0, 0.0, 0.0];
        let src = [0.0, 0.0, -100.0];
        // Nothing to bounce off: no echo, rather than a fake one.
        assert!(echo(ear, src, &[]).is_none());

        // A wall 100 px away, facing the source: one bounce, late by the extra
        // path, quieter than the direct sound.
        let wall_ = wall((0.0, 0.0, 100.0), (200.0, 200.0, 10.0));
        let b = echo(ear, src, &[wall_]).expect("a wall 100 px away made no echo");
        // The wall is centred at 100 with a half-thickness of 10, so its near
        // face is at 90 — and that is where a sound bounces, not the middle.
        assert!((b.at[2] - 90.0).abs() < 1.0, "bounced at {:?}", b.at);
        assert!(b.delay > 0.0 && b.delay < 0.28);
        assert!(b.gain > 0.02 && b.gain < 0.6, "gain = {}", b.gain);

        // A nearer wall gives an earlier echo than a farther one.
        let near = wall((0.0, 0.0, 60.0), (200.0, 200.0, 10.0));
        let far = wall((0.0, 0.0, 200.0), (200.0, 200.0, 10.0));
        let bn = echo(ear, src, &[near]).unwrap();
        let bf = echo(ear, src, &[far]).unwrap();
        assert!(bn.delay < bf.delay, "{} vs {}", bn.delay, bf.delay);

        // Glass reflects less than stone, and takes less of the top.
        let glass = made_of((0.0, 0.0, 100.0), (200.0, 200.0, 10.0), Material::Glass);
        let stone = made_of((0.0, 0.0, 100.0), (200.0, 200.0, 10.0), Material::Stone);
        let bg = echo(ear, src, &[glass]).unwrap();
        let bs = echo(ear, src, &[stone]).unwrap();
        assert!(bg.gain > bs.gain);
        assert!(bg.dull < bs.dull);
    }

    #[test]
    fn a_corridor_answers_from_both_walls() {
        let ear = [0.0, 0.0, 0.0];
        let src = [0.0, 0.0, -20.0];
        let left = wall((0.0, 0.0, -120.0), (200.0, 200.0, 10.0));
        let right = wall((0.0, 0.0, 120.0), (200.0, 200.0, 10.0));

        // One echo would be a different room from two.
        let both = echoes(ear, src, &[left, right], 3);
        assert_eq!(both.len(), 3, "a corridor answered once: {both:?}");
        assert_eq!((both[0].order, both[1].order, both[2].order), (1, 1, 2));
        assert!(both.windows(2).all(|p| p[0].order <= p[1].order));
        assert!(
            both[0].at[2] < 0.0 && both[1].at[2] > 0.0,
            "both on one side"
        );
        assert!(both[0].gain >= both[1].gain, "not loudest first");

        // And the cap is respected: three walls with a budget of one is one.
        let third = wall((100.0, 0.0, 0.0), (10.0, 200.0, 200.0));
        assert_eq!(echoes(ear, src, &[left, right, third], 1).len(), 1);
        assert_eq!(echoes(ear, src, &[left, right, third], 0).len(), 0);
    }

    #[test]
    fn three_surfaces_can_answer_in_one_path() {
        let ear = [0.0, 0.0, 0.0];
        let src = [0.0, 0.0, -60.0];
        let walls = [
            wall((0.0, 0.0, -100.0), (240.0, 200.0, 10.0)),
            wall((0.0, 0.0, 100.0), (240.0, 200.0, 10.0)),
            wall((100.0, 0.0, 0.0), (10.0, 200.0, 200.0)),
        ];
        let found = higher_order(ear, src, &walls, 3, MAX_ORDER);
        assert!(found.iter().any(|b| b.order == MAX_ORDER), "{found:?}");
        for b in found {
            assert!(b.delay >= 0.004 && b.delay <= LATE);
            assert!(b.gain > 0.0 && b.gain < 0.1);
            assert!(walls.iter().any(|w| gap_at(w.at, b.at) < 2.0));
        }
    }

    #[test]
    fn a_corner_answers_a_third_time() {
        // Down a corridor rather than standing at its mouth: two answers come
        // off the near walls, and the third is the sound that went *across* —
        // off one wall, then off the other. That is a bounce the first-order
        // field cannot produce, and it is what a corner sounds like.
        let ear = [0.0, 0.0, 0.0];
        let src = [0.0, 0.0, -100.0];
        let left = wall((0.0, 0.0, -120.0), (200.0, 200.0, 10.0));
        let right = wall((0.0, 0.0, 120.0), (200.0, 200.0, 10.0));
        let b = echoes(ear, src, &[left, right], 3);
        assert_eq!(
            b.len(),
            3,
            "the corridor did not answer a third time: {b:?}"
        );

        // It comes after the first answer, it is quieter, and it is duller:
        // it was absorbed twice, not once.
        assert!(b[2].delay > b[0].delay, "{b:?}");
        assert!(b[2].gain < b[1].gain, "a late reflection was louder: {b:?}");
        assert!(b[2].dull > b[0].dull, "{b:?}");
        // And it bounced on a wall, not in the middle of the room.
        assert!((b[2].at[2].abs() - 110.0).abs() < 2.0, "{:?}", b[2].at);

        // Take the far wall away and the third answer goes with it: it was
        // always a bounce off *two* surfaces, not a longer look at one.
        let alone = echoes(ear, src, &[left], 3);
        assert_eq!(alone.len(), 1, "one wall answered twice: {alone:?}");
    }

    #[test]
    fn a_second_bounce_does_not_go_through_a_third_wall() {
        // Two walls close enough to pair up, and a slab between them that any
        // path between the two bouncing points would have to cross. A sound
        // does not make an echo by going through a wall, so nothing is made.
        let ear = [0.0, 0.0, 0.0];
        let src = [0.0, 0.0, -100.0];
        let left = wall((0.0, 0.0, -120.0), (200.0, 200.0, 10.0));
        let right = wall((0.0, 0.0, 120.0), (200.0, 200.0, 10.0));
        let screen = wall((0.0, 0.0, 0.0), (200.0, 200.0, 10.0));
        let b = echoes(ear, src, &[left, right, screen], 3);
        assert!(
            b.iter().all(|e| e.delay < 0.1),
            "an echo got through the screen: {b:?}"
        );
    }

    #[test]
    fn a_corridor_is_not_a_cupboard() {
        let ear = [0.0, 0.0, 0.0];
        // Two long walls either side, 80 px apart, running off both ways: the
        // near wall is 40 px away, but the sound can travel 600 px along it.
        let left = wall((0.0, 0.0, -60.0), (1200.0, 200.0, 20.0));
        let right = wall((0.0, 0.0, 60.0), (1200.0, 200.0, 20.0));
        let (near, far) = aperture(ear, &[left, right]);
        assert!((near - 40.0).abs() < 1.0, "near = {near}");
        assert!((far - OPEN).abs() < 1.0, "far = {far}");
        // The cupboard rule would call this a closet; the shape says corridor.
        assert_eq!(room_of(ear, &[left, right]), Room::Corridor);

        // The same near wall with a wall across the end: a cupboard, 80 px wide.
        let end = wall((0.0, 0.0, -200.0), (20.0, 200.0, 400.0));
        assert_eq!(room_of(ear, &[left, right, end]), Room::Closet);

        // A square room about 480 px across: ordinary, not a corridor, because
        // nothing is walled in across one axis while open along the other.
        let a = wall((0.0, 0.0, -250.0), (480.0, 200.0, 20.0));
        let b = wall((0.0, 0.0, 250.0), (480.0, 200.0, 20.0));
        assert_eq!(room_of(ear, &[a, b]), Room::Room);
    }

    #[test]
    fn the_four_rooms_are_actually_different_sizes() {
        // Closet < Room < Corridor < Open: a corridor's tail is longer than a
        // room's because it has somewhere to run, even though its wall is close.
        assert!(Room::Closet.scale() < Room::Room.scale());
        assert!(Room::Room.scale() < Room::Corridor.scale());
        assert!(Room::Corridor.scale() < Room::Open.scale());
        // The ordinary room is the reference, the one the tail was tuned for.
        assert_eq!(Room::Room.scale(), 1.0);
        assert_eq!(Room::ALL.len(), 4);
    }

    #[test]
    fn a_ceiling_and_a_floor_are_part_of_the_room() {
        // Four wood walls in the same places, a stone floor 60 px below the ear,
        // and one thing changed between the two rooms: what the ceiling is made
        // of. A room with a glass ceiling over it keeps more of the tail's top
        // than the same room with a stone one, and until this existed the two
        // baked the same buffer.
        let room = |ceiling: Material| {
            [
                made_of((200.0, 0.0, 0.0), (10.0, 200.0, 300.0), Material::Wood),
                made_of((-200.0, 0.0, 0.0), (10.0, 200.0, 300.0), Material::Wood),
                made_of((0.0, 0.0, 200.0), (300.0, 200.0, 10.0), Material::Wood),
                made_of((0.0, 0.0, -200.0), (300.0, 200.0, 10.0), Material::Wood),
                made_of((0.0, -60.0, 0.0), (400.0, 20.0, 400.0), Material::Stone),
                made_of((0.0, 160.0, 0.0), (400.0, 20.0, 400.0), ceiling),
            ]
        };
        let glass = tail([0.0, 0.0, 0.0], &room(Material::Glass));
        let stone = tail([0.0, 0.0, 0.0], &room(Material::Stone));
        assert!(
            glass.send > stone.send,
            "a glass ceiling did not give the tail back: {glass:?} {stone:?}"
        );
        assert!(
            glass.dull < stone.dull,
            "a stone ceiling did not colour the tail: {glass:?} {stone:?}"
        );

        // And a floor you are standing on counts as well: the same room with a
        // glass floor under it is brighter than one with a stone floor.
        let floor_of = |m: Material| {
            [
                made_of((0.0, -60.0, 0.0), (400.0, 20.0, 400.0), m),
                made_of((0.0, 160.0, 0.0), (400.0, 20.0, 400.0), Material::Wood),
            ]
        };
        let under_glass = tail([0.0, 0.0, 0.0], &floor_of(Material::Glass));
        let under_stone = tail([0.0, 0.0, 0.0], &floor_of(Material::Stone));
        assert!(
            under_glass.send > under_stone.send && under_glass.dull < under_stone.dull,
            "the floor did not colour the tail: {under_glass:?} {under_stone:?}"
        );
    }

    #[test]
    fn a_room_of_glass_gives_the_tail_back() {
        // Four walls, same places, same size — only the material differs. This
        // is the whole claim: the tail is made of the walls, not of the room's
        // dimensions.
        let room = |m: Material| {
            [
                made_of((200.0, 0.0, 0.0), (10.0, 200.0, 300.0), m),
                made_of((-200.0, 0.0, 0.0), (10.0, 200.0, 300.0), m),
                made_of((0.0, 0.0, 200.0), (300.0, 200.0, 10.0), m),
                made_of((0.0, 0.0, -200.0), (300.0, 200.0, 10.0), m),
            ]
        };
        let glass = tail([0.0, 0.0, 0.0], &room(Material::Glass));
        let wood = tail([0.0, 0.0, 0.0], &room(Material::Wood));
        let stone = tail([0.0, 0.0, 0.0], &room(Material::Stone));

        assert!(
            glass.send > wood.send && wood.send > stone.send,
            "the room did not give the tail back by material: {glass:?} {wood:?} {stone:?}"
        );
        assert!(
            glass.dull < wood.dull && wood.dull < stone.dull,
            "the tail was not coloured by the walls: {glass:?} {wood:?} {stone:?}"
        );

        // Nothing to come back from: a field is not a room, and it is not dark
        // either — it is quiet.
        let field = tail([0.0, 0.0, 0.0], &[]);
        assert!(field.send < wood.send, "{field:?}");
        assert!(field.dull < wood.dull, "{field:?}");

        // And proximity matters: the same wall 80 px away answers more of the
        // tail than one across the field, because more of the sound reaches it
        // while it is still loud.
        let close = tail(
            [0.0, 0.0, 0.0],
            &[wall((0.0, 0.0, -80.0), (400.0, 200.0, 10.0))],
        );
        let far = tail(
            [0.0, 0.0, 0.0],
            &[wall((0.0, 0.0, -500.0), (400.0, 200.0, 10.0))],
        );
        assert!(close.send > far.send, "{close:?} vs {far:?}");
    }

    #[test]
    fn a_step_is_made_by_what_is_under_the_feet() {
        let floor = made_of((0.0, 470.0, 0.0), (480.0, 30.0, 300.0), Material::Stone);
        let crate_ = wall((0.0, 430.0, 0.0), (40.0, 20.0, 40.0));
        // The floor's top is at 440 and the crate's at 410: feet rest on those.
        assert_eq!(
            standing_on([0.0, 440.0, 0.0], &[floor, crate_]),
            Some(Material::Stone)
        );
        // Standing on the crate that is on the floor: the crate, because it is
        // the higher top and the one you are actually touching.
        assert_eq!(
            standing_on([0.0, 410.0, 0.0], &[floor, crate_]),
            Some(Material::Wood)
        );
        // Beside the crate: the floor again.
        assert_eq!(
            standing_on([120.0, 440.0, 0.0], &[floor, crate_]),
            Some(Material::Stone)
        );
        // Nothing under you at all: no step, rather than a wood step from
        // nowhere.
        assert_eq!(standing_on([0.0, 200.0, 0.0], &[floor, crate_]), None);
        assert_eq!(standing_on([0.0, 440.0, 0.0], &[]), None);
    }

    #[test]
    fn the_textbook_loss_grows_with_the_detour() {
        assert_eq!(insertion_loss(0.0), 0.0);
        assert!(insertion_loss(50.0) > 0.0);
        assert!(insertion_loss(500.0) > insertion_loss(50.0));
    }
}
