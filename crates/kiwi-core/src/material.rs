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

    /// The impact speed, in px/s, at which a wall of this material gives way.
    ///
    /// A window is not a wall: 320 px/s is a crate dropped from waist height, so
    /// glass breaks almost whenever something hits it. Stone takes a real fall,
    /// and steel takes a fall off a cliff. This is a *speed*, not a force,
    /// because the solver already measures speed and a mass-scaled number would
    /// make a feather and an anvil different kinds of event.
    pub fn toughness(self) -> f32 {
        match self {
            Material::Wood => 760.0,
            Material::Stone => 1300.0,
            Material::Glass => 320.0,
            Material::Metal => 1900.0,
        }
    }

    /// Does a surface of this material give way under this impact?
    ///
    /// One line, but it is the whole rule, and all four targets read it: a
    /// window shatters when a crate is dropped on it, a wooden ledge splinters
    /// under a hard fall, a stone ledge survives one, and steel survives all but
    /// a cliff.
    pub fn gives_way(self, impact: f32) -> bool {
        impact >= self.toughness()
    }

    /// What a footstep on it sounds like.
    ///
    /// A step is a small landing, not a different event: same material, same
    /// body, less of both. Shorter and higher than `impact` because the thing
    /// that lands is a foot and not a crate, so the note moves up while the
    /// length moves down.
    pub fn step(self) -> Impact {
        match self {
            Material::Wood => Impact {
                from: 210.0,
                to: 120.0,
                ms: 70,
                decay: 3.0,
                level: 0.30,
            },
            Material::Stone => Impact {
                from: 160.0,
                to: 90.0,
                ms: 60,
                decay: 3.4,
                level: 0.28,
            },
            Material::Glass => Impact {
                from: 1800.0,
                to: 1400.0,
                ms: 45,
                decay: 2.8,
                level: 0.16,
            },
            Material::Metal => Impact {
                from: 900.0,
                to: 800.0,
                ms: 130,
                decay: 1.8,
                level: 0.22,
            },
        }
    }

    /// What a knock into a *side* of it sounds like.
    ///
    /// A landing and a knock are the same body arriving at the same surface,
    /// but not the same event: a foot or a crate comes down on a broad face and
    /// the whole thing answers, while a sideways hit touches an edge and is
    /// over at once. So a knock is shorter, higher and quieter than `impact`,
    /// with the same four materials in the same order — stone dead, glass
    /// bright, metal ringing.
    pub fn knock(self) -> Impact {
        match self {
            Material::Wood => Impact {
                from: 320.0,
                to: 170.0,
                ms: 55,
                decay: 3.2,
                level: 0.30,
            },
            Material::Stone => Impact {
                from: 240.0,
                to: 130.0,
                ms: 45,
                decay: 3.6,
                level: 0.28,
            },
            Material::Glass => Impact {
                from: 2100.0,
                to: 1600.0,
                ms: 35,
                decay: 2.6,
                level: 0.18,
            },
            Material::Metal => Impact {
                from: 1100.0,
                to: 980.0,
                ms: 120,
                decay: 1.4,
                level: 0.24,
            },
        }
    }

    /// What it sounds like when it *fails* — not when it is hit.
    ///
    /// Every one of these is longer and dirtier than the landing of the same
    /// material, because a wall coming apart is not a knock: wood splinters on
    /// the way down, stone crumbles, glass scatters its top end, metal buckles
    /// and rings.
    pub fn crack(self) -> Impact {
        match self {
            Material::Wood => Impact {
                from: 520.0,
                to: 180.0,
                ms: 220,
                decay: 1.8,
                level: 0.46,
            },
            Material::Stone => Impact {
                from: 180.0,
                to: 70.0,
                ms: 280,
                decay: 2.6,
                level: 0.50,
            },
            Material::Glass => Impact {
                from: 2600.0,
                to: 1500.0,
                ms: 340,
                decay: 1.5,
                level: 0.42,
            },
            Material::Metal => Impact {
                from: 380.0,
                to: 260.0,
                ms: 460,
                decay: 1.0,
                level: 0.46,
            },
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
    fn a_window_breaks_before_a_wall_does() {
        // The order is the point: everything breaks glass, only a hard fall
        // breaks stone, and steel is for things you are not meant to get past.
        assert!(Material::Glass.toughness() < Material::Wood.toughness());
        assert!(Material::Wood.toughness() < Material::Stone.toughness());
        assert!(Material::Stone.toughness() < Material::Metal.toughness());
        // And a landing that is merely audible is not a landing that breaks a
        // stone wall: 900 px/s is a hard fall, and stone survives it.
        assert!(Material::Stone.toughness() > 900.0);
        assert!(Material::Glass.toughness() < 400.0);

        // The rule itself, in one place: `gives_way` is what all four targets
        // read, so it is worth one line of test rather than none.
        assert!(Material::Glass.gives_way(400.0));
        assert!(!Material::Glass.gives_way(200.0));
        assert!(!Material::Stone.gives_way(900.0));
        assert!(Material::Stone.gives_way(1400.0));
        assert!(!Material::Wood.gives_way(700.0));

        // A step is the same event smaller: higher and shorter than a landing
        // on the same material, and never the same numbers.
        for m in Material::ALL {
            assert!(
                m.step().from > m.impact().from,
                "{m:?} stepped lower than it landed"
            );
            assert!(
                m.step().ms < m.impact().ms,
                "{m:?} took as long to step as to land"
            );
            assert!(m.step().level < m.impact().level);
        }

        // Breaking sounds unlike being hit: longer, and a different note.
        for m in Material::ALL {
            let hit = m.impact();
            let crack = m.crack();
            assert!(crack.ms > hit.ms, "{m:?} cracked as briefly as it knocked");
            assert_ne!(crack, hit);
        }
        assert!(Material::Glass.crack().from > Material::Stone.crack().from * 5.0);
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
