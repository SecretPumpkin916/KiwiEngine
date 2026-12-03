// Copyright (C) 2026 SecretPumpkin
// SPDX-License-Identifier: LicenseRef-RSL-1.0
// Licensed under the Reciprocal Source License (RSL) v1.0.
// Full terms in the LICENSE file at the project root.
// This is a source-available license, not an OSI-approved open source license.

//! # Materials
//!
//! A box has no material — it is a box. But a crate, a stone ledge, a window and
//! a steel beam are not the same obstacle, and a level where everything behaves
//! identically reads as geometry rather than as a place.
//!
//! Four materials, four numbers each, and the numbers are *not* one number
//! reused: something can be heavy and quiet (stone), light and bright (glass),
//! or springy and loud (metal). That separation is what lets a window pass a
//! voice and a door not, and lets a steel plate throw a crate back while a
//! wooden one just stops it.
//!
//! * `opacity` — how much of a sound's path it blocks, relative to wood.
//! * `absorption` — how much of the treble it takes. Glass takes almost none.
//! * `friction` — how quickly a box sliding on it stops, relative to wood.
//! * `restitution` — how much of an impact comes back.
//!
//! The material is chosen by plain fields (`stone: true`), the same way `mass:`
//! and `spins:` work, so the language did not grow a word for it.

/// What a box is made of. Wood is the default, because a crate is wood.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Material {
    #[default]
    Wood,
    Stone,
    Glass,
    Metal,
}

/// How a material sounds when something hits it.
///
/// A landing is not one sound with the volume turned down: a stone floor answers
/// with a short, low knock, a steel plate rings, a window ticks. Those are
/// different waveforms, not different gains, so each material gets its own
/// synthesised thud — the same no-assets rule as every other sound here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impact {
    /// Frequency it starts at, Hz.
    pub from: f32,
    /// Frequency it falls to over the length of the sound.
    pub to: f32,
    /// How long it lasts, ms.
    pub ms: u32,
    /// Decay exponent: higher is a shorter, deader knock.
    pub decay: f32,
    /// Peak level, before distance and occlusion.
    pub level: f32,
}

impl Material {
    pub const ALL: [Material; 4] = [
        Material::Wood,
        Material::Stone,
        Material::Glass,
        Material::Metal,
    ];

    /// What this material sounds like when hit.
    pub fn impact(self) -> Impact {
        match self {
            // Wood: the sound the engine already had. A dull knock that falls.
            Material::Wood => Impact {
                from: 150.0,
                to: 90.0,
                ms: 140,
                decay: 2.4,
                level: 0.34,
            },
            // Stone: lower, shorter, deader. It is the floor, and floors do not
            // ring.
            Material::Stone => Impact {
                from: 105.0,
                to: 58.0,
                ms: 110,
                decay: 3.0,
                level: 0.30,
            },
            // Glass: a bright tick with almost no body.
            Material::Glass => Impact {
                from: 1400.0,
                to: 1050.0,
                ms: 80,
                decay: 2.2,
                level: 0.20,
            },
            // Metal: higher than wood and slow to decay — a plate rings.
            Material::Metal => Impact {
                from: 620.0,
                to: 540.0,
                ms: 300,
                decay: 0.9,
                level: 0.26,
            },
        }
    }

    /// How much of the straight path this material blocks, relative to wood.
    pub fn opacity(self) -> f32 {
        match self {
            Material::Wood => 1.0,
            Material::Stone => 1.6,
            Material::Glass => 0.35,
            Material::Metal => 2.2,
        }
    }

    /// How much of the *top* it takes. A different number from `opacity` on
    /// purpose: glass blocks some sound and almost none of the treble, which is
    /// exactly why you hear a voice through a window and not through a door.
    pub fn absorption(self) -> f32 {
        match self {
            Material::Wood => 1.0,
            Material::Stone => 1.05,
            Material::Glass => 0.3,
            Material::Metal => 1.2,
        }
    }

    /// How quickly something sliding on it stops, relative to wood.
    ///
    /// A crate on stone scrubs to a halt; the same crate on glass keeps going,
    /// which is a level-design tool and not only a texture.
    pub fn friction(self) -> f32 {
        match self {
            Material::Wood => 1.0,
            Material::Stone => 1.7,
            Material::Glass => 0.3,
            Material::Metal => 0.6,
        }
    }

    /// How much of an impact comes back.
    ///
    /// Wood barely bounces, stone not at all, glass a little, metal a lot. A
    /// crate dropped on a steel plate is a different event from one dropped on
    /// a stone floor, and the solver can afford to know that.
    pub fn restitution(self) -> f32 {
        match self {
            Material::Wood => 0.12,
            Material::Stone => 0.03,
            Material::Glass => 0.25,
            Material::Metal => 0.55,
        }
    }

    /// What a script said, in the order that wins when it says two things.
    /// `stone: true` and `glass: true` on one box is a mistake, and metal beats
    /// stone beats glass beats wood is as defensible as any rule for a mistake.
    pub fn of(stone: bool, glass: bool, metal: bool) -> Material {
        if metal {
            Material::Metal
        } else if stone {
            Material::Stone
        } else if glass {
            Material::Glass
        } else {
            Material::Wood
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_materials_are_ordered_the_way_they_feel() {
        // Sound: metal is the worst wall, glass the best.
        assert!(Material::Metal.opacity() > Material::Stone.opacity());
        assert!(Material::Stone.opacity() > Material::Wood.opacity());
        assert!(Material::Wood.opacity() > Material::Glass.opacity());

        // Treble: glass is the only one that stays clear.
        assert!(Material::Glass.absorption() < Material::Wood.absorption());

        // Physics: stone is the grippiest, glass the slickest, metal the
        // bounciest.
        assert!(Material::Stone.friction() > Material::Wood.friction());
        assert!(Material::Glass.friction() < Material::Metal.friction());
        assert!(Material::Metal.restitution() > Material::Glass.restitution());
        assert!(Material::Stone.restitution() < Material::Wood.restitution());
    }

    #[test]
    fn every_material_answers_with_its_own_impact() {
        let wood = Material::Wood.impact();
        let stone = Material::Stone.impact();
        let glass = Material::Glass.impact();
        let metal = Material::Metal.impact();

        // Stone is the lowest and the shortest; glass the highest and the
        // briefest; metal rings longest.
        assert!(stone.from < wood.from);
        assert!(stone.ms < wood.ms);
        assert!(glass.from > wood.from * 5.0);
        assert!(glass.ms < wood.ms);
        assert!(metal.ms > wood.ms * 2);

        // None of them is the same sound as another, which is the point.
        let all = [wood, stone, glass, metal];
        for i in 0..all.len() {
            for j in (i + 1)..all.len() {
                assert_ne!(all[i], all[j], "two materials share an impact");
            }
        }
    }

    #[test]
    fn a_material_is_chosen_by_what_the_script_said() {
        assert_eq!(Material::of(false, false, false), Material::Wood);
        assert_eq!(Material::of(true, false, false), Material::Stone);
        assert_eq!(Material::of(false, true, false), Material::Glass);
        assert_eq!(Material::of(false, false, true), Material::Metal);
        // Two claims on one box is a mistake; metal wins, then stone, then glass.
        assert_eq!(Material::of(true, true, true), Material::Metal);
        assert_eq!(Material::of(true, true, false), Material::Stone);
    }
}
