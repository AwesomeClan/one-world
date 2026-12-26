//! The game's own effect for changing characters: a sweep to someone near, or
//! up into the sky and down again. The change itself comes in the middle.

use std::time::{Duration, Instant};

/// A sweep that did not get to the change.
const SWEEP: Duration = Duration::from_secs(8);
/// The same for the sky, as the game's scripts have it.
const SKY: Duration = Duration::from_secs(16);
/// The game did not start it at all.
const REFUSED: Duration = Duration::from_secs(1);
/// High enough for the change, as the game's scripts have it.
const UP: i32 = 10;

/// How far the game is with it.
#[derive(Clone, Copy, Default, Debug)]
pub struct View {
    pub going: bool,
    pub swept: i32,
    pub up: i32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    /// The other one is played from here on.
    Change(u32),
    /// The camera may come down.
    Down,
    /// Ends the effect at once.
    Stop,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Sweep(u32),
    Sky(u32),
    End,
}

#[derive(Default)]
pub struct Effect(Option<(Stage, Instant)>);

impl Effect {
    pub fn busy(&self) -> bool {
        self.0.is_some()
    }

    /// The game was told to start it.
    pub fn begin(&mut self, name: u32, near: bool, now: Instant) {
        let stage = if near {
            Stage::Sweep(name)
        } else {
            Stage::Sky(name)
        };
        self.0 = Some((stage, now));
    }

    /// One frame. Whatever the game does, the change comes, and only once.
    pub fn step(&mut self, view: View, now: Instant) -> Vec<Act> {
        let Some((stage, since)) = self.0 else {
            return Vec::new();
        };
        let gone = now.saturating_duration_since(since);
        let (name, ready, most) = match stage {
            Stage::Sweep(name) => (name, view.swept >= 1, SWEEP),
            Stage::Sky(name) => (name, view.up >= UP, SKY),
            Stage::End => {
                if !view.going {
                    self.0 = None;
                } else if gone >= SKY {
                    self.0 = None;
                    return vec![Act::Stop];
                }
                return Vec::new();
            }
        };
        if view.going && ready {
            self.0 = Some((Stage::End, now));
            return match stage {
                Stage::Sky(_) => vec![Act::Change(name), Act::Down],
                _ => vec![Act::Change(name)],
            };
        }
        if gone >= most || !view.going && gone >= REFUSED {
            self.0 = None;
            return if view.going {
                vec![Act::Stop, Act::Change(name)]
            } else {
                vec![Act::Change(name)]
            };
        }
        Vec::new()
    }
}
