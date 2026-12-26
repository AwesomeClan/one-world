//! Traffic lights. Every junction goes through its phases by a clock and an
//! offset of its own. The host tells where in that round its junctions are,
//! and the other game moves the offset of the same junction until it is there
//! too: the lamps and everybody who drives go by that.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::fight::Event;
use crate::hook;
use crate::link::Link;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// The junction's place in the road map, the same in both games.
    pub node: u32,
    /// How long a round takes and where in it this is, in milliseconds.
    pub round: u32,
    pub at: u32,
    /// What a script or the police want of it.
    pub held: Option<Held>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub how: [u8; 4],
    pub ways: u16,
    /// In milliseconds, 0 for until it is let go.
    pub left: u32,
}

/// Rounds are never longer, in milliseconds.
pub const LONGEST: u32 = 3_600_000;
const LOOKS: Duration = Duration::from_secs(1);
/// Told again after this long, even if nothing happened.
const AGAIN: Duration = Duration::from_secs(10);
/// Not heard of for longer: ours goes on by itself.
const FORGOTTEN: Duration = Duration::from_secs(30);
/// What is as good as the same, in milliseconds.
const SAME: u32 = 250;
/// So many in one look; the others come with the next.
const MOST: usize = 40;

impl Light {
    /// The same one some time later.
    fn later(self, passed: Duration) -> Light {
        let passed = passed.as_millis() as u64;
        let at = (u64::from(self.at) + passed) % u64::from(self.round.max(1));
        let held = match self.held {
            Some(held) if held.left != 0 => match u64::from(held.left).saturating_sub(passed) {
                0 => None,
                left => Some(Held {
                    left: left as u32,
                    ..held
                }),
            },
            held => held,
        };
        Light {
            at: at as u32,
            held,
            ..self
        }
    }

    /// Whether two of the same junction go together.
    pub fn is_like(&self, other: &Light) -> bool {
        let off = self.at.abs_diff(other.at);
        let held = match (self.held, other.held) {
            (Some(a), Some(b)) => {
                (a.how, a.ways, a.left == 0) == (b.how, b.ways, b.left == 0)
                    && a.left.abs_diff(b.left) < 4 * SAME
            }
            (a, b) => a.is_none() && b.is_none(),
        };
        held && off.min(self.round.abs_diff(off)) < SAME
    }
}

#[derive(Default)]
pub struct Lights {
    looked: Option<Instant>,
    /// What was told, or heard, and when.
    known: HashMap<u32, (Light, Instant)>,
}

impl Lights {
    fn looks(&mut self, now: Instant) -> bool {
        let looks = self.looked.is_none_or(|at| now - at >= LOOKS);
        if looks {
            self.looked = Some(now);
        }
        looks
    }

    /// What the friend has to know of the host's.
    pub fn news(&mut self, all: &[Light], now: Instant) -> Vec<Light> {
        self.known
            .retain(|node, _| all.iter().any(|l| l.node == *node));
        let known = &self.known;
        let new = all.iter().filter(|light| {
            known.get(&light.node).is_none_or(|(told, at)| {
                let passed = now - *at;
                passed >= AGAIN || !told.later(passed).is_like(light)
            })
        });
        let new: Vec<_> = new.copied().take(MOST).collect();
        self.known.extend(new.iter().map(|l| (l.node, (*l, now))));
        new
    }

    pub fn heard(&mut self, light: Light, now: Instant) {
        self.known.insert(light.node, (light, now));
        self.looked = None;
    }

    /// How ours have to be, those that are not.
    pub fn wrong(&mut self, all: &[Light], now: Instant) -> Vec<Light> {
        self.known.retain(|_, (_, at)| now - *at < FORGOTTEN);
        let wrong = all.iter().filter_map(|own| {
            let (told, at) = self.known.get(&own.node)?;
            let to = told.later(now - *at);
            (to.round == own.round && !to.is_like(own)).then_some(to)
        });
        wrong.collect()
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn tell(&mut self, link: &Link) {
        let now = Instant::now();
        if self.looks(now) {
            let all = unsafe { hook::lights() };
            let news = self.news(&all, now);
            news.into_iter().for_each(|l| link.tell(&Event::Light(l)));
        }
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn step(&mut self) {
        let now = Instant::now();
        if self.looks(now) {
            let all = unsafe { hook::lights() };
            let wrong = self.wrong(&all, now);
            wrong.iter().for_each(|l| unsafe { hook::set_light(l) });
        }
    }
}
