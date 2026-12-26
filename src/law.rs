//! How much the police want each of us. Whoever does something is wanted for
//! it, and so is the other one if they were with them.

use std::time::{Duration, Instant};

/// Together is this close, in metres, now or this long ago.
pub const WITH: f32 = 40.0;
const JUST_NOW: Duration = Duration::from_secs(10);
/// The game needs a moment to raise somebody's stars.
const RAISES: Duration = Duration::from_secs(5);
const AGAIN: Duration = Duration::from_secs(1);

/// What the game keeps for somebody.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Record {
    pub stars: u8,
    pub score: i32,
}

/// Both of us now, as the host's game has it.
#[derive(Clone, Copy)]
pub struct Both {
    /// Which bodies these are.
    pub who: [u32; 2],
    pub ours: Record,
    /// `None`: the game keeps none for the friend's body.
    pub friend: Option<Record>,
    pub alive: [bool; 2],
    pub near: bool,
    /// A mission runs. Many fail when somebody is wanted: the records are its.
    pub mission: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Ours(u8),
    Friend(u8),
}

#[derive(Default)]
pub struct Law {
    last: Option<([u32; 2], i32, i32)>,
    near: Option<Instant>,
    /// Who gets what the other one has: ours to the friend or theirs to us.
    shares: Option<(bool, Instant)>,
    asked: Option<Instant>,
    /// What the friend has through us without a record of their own.
    lent: u8,
}

impl Law {
    /// How many stars the friend has, and what to change.
    pub fn step(&mut self, both: &Both, now: Instant) -> (u8, Option<Act>) {
        let theirs = both.friend.unwrap_or_default();
        let scores = (both.ours.score, theirs.score);
        let last = self.last.replace((both.who, scores.0, scores.1));
        let same = last.is_some_and(|l| l.0 == both.who);
        if both.near {
            self.near = Some(now);
        } else if !same {
            self.near = None;
        }
        let Some((_, ours_before, theirs_before)) = last.filter(|l| l.0 == both.who) else {
            // Somebody else now: what they have is no news.
            (self.shares, self.lent) = (None, 0);
            return (theirs.stars, None);
        };
        let with = self.near.is_some_and(|n| now - n < JUST_NOW);
        self.shares = self.shares.filter(|s| now - s.1 < RAISES);
        if with && both.alive == [true; 2] {
            let rose = [scores.0 > ours_before, scores.1 > theirs_before];
            // What we raise ourselves is not something they did.
            match self.shares {
                Some((from_us, _)) if rose[usize::from(!from_us)] => {
                    self.shares = Some((from_us, now));
                }
                None if rose[0] => self.shares = Some((true, now)),
                None if rose[1] => self.shares = Some((false, now)),
                _ => {}
            }
        } else {
            self.shares = None;
        }
        let own = both.friend.is_some() && !both.mission;
        let mut act = None;
        match self.shares {
            Some((true, _)) if own && theirs.stars < both.ours.stars => {
                act = Some(Act::Friend(both.ours.stars));
            }
            Some((true, _)) if !own => self.lent = self.lent.max(both.ours.stars),
            Some((false, _)) if !both.mission && both.ours.stars < theirs.stars => {
                act = Some(Act::Ours(theirs.stars));
            }
            _ => {}
        }
        if !both.alive[1] {
            self.lent = 0;
            if own && theirs.stars > 0 {
                act = Some(Act::Friend(0));
            }
        }
        self.lent = self.lent.min(both.ours.stars);
        let act = act.filter(|_| self.asked.is_none_or(|a| now - a >= AGAIN));
        if act.is_some() {
            self.asked = Some(now);
        }
        (theirs.stars.max(self.lent), act)
    }
}
