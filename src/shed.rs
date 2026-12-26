//! Parts that came off cars: doors, bumpers, mirrors, wheels. Whose game the
//! car is tells what is gone; so does whoever broke one off. The other game
//! takes off the same.

use crate::dented::One;
use crate::fight::Event;
use crate::hook;
use crate::link::Link;
use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

const LOOK: Duration = Duration::from_millis(250);
/// Cars looked at in one frame, and all that are known.
const LOOKS: usize = 3;
const MOST: usize = 128;
/// The state of the car, with its windows, comes on another way: a car whose
/// windows are said to be whole would be mended again.
const LATER: Duration = Duration::from_millis(500);
/// What came off longer ago is gone, and doesn't fall off before one's eyes.
const FRESH: Duration = Duration::from_secs(3);
/// How often the same parts are taken off.
const TRIES: u8 = 3;
/// The game counts no more groups of one car.
pub const MOST_GROUPS: u8 = 169;

/// The groups of a car that are gone. A model has the same ones in both games.
pub type Off = BTreeSet<u8>;

/// One car as both games are to have it.
#[derive(Default)]
pub struct Shed {
    agreed: Off,
    /// What was gone here at the last look.
    shown: Off,
    /// The piece of memory it was then.
    seen: usize,
    heard: Option<Instant>,
    mend: bool,
    tries: u8,
}

/// What a look at one car leads to.
#[derive(Debug, Default, PartialEq)]
pub struct Work {
    /// These are gone; `true`: and all others are there again.
    pub tell: Option<(bool, Off)>,
    /// Make it whole, the rest follows later.
    pub mend: bool,
    pub take: Off,
    /// They fall off, else they are just gone.
    pub fall: bool,
}

impl Shed {
    pub fn heard(&mut self, anew: bool, off: &Off, now: Instant) {
        if anew {
            self.agreed.clear();
            self.mend = true;
        }
        self.agreed.extend(off);
        self.heard = Some(now);
        self.tries = 0;
    }

    /// `off`: what is gone here, `seen`: the memory it was read from. `mine`:
    /// the car is this game's; `ours`: something here may have broken it.
    pub fn look(&mut self, seen: usize, off: Off, mine: bool, ours: bool, now: Instant) -> Work {
        // Another piece of memory: it was made anew here, which is no news.
        let same = seen == self.seen;
        if !same {
            self.tries = 0;
        }
        self.seen = seen;
        let shown = std::mem::replace(&mut self.shown, off.clone());
        let mut work = Work::default();
        let mend = std::mem::take(&mut self.mend) && !mine;
        if mine
            && same
            && self
                .agreed
                .iter()
                .any(|g| shown.contains(g) && !off.contains(g))
        {
            self.agreed = off.clone();
            work.tell = Some((true, off));
            return work;
        }
        if mend && !off.is_subset(&self.agreed) {
            work.mend = true;
            return work;
        }
        let new =
            |g: &&u8| !self.agreed.contains(g) && (mine || ours && same && !shown.contains(g));
        let news: Off = off.iter().filter(new).copied().collect();
        if !news.is_empty() {
            self.agreed.extend(&news);
            work.tell = Some((false, news));
        }
        let since = self.heard.map(|t| now.saturating_duration_since(t));
        if self.tries < TRIES && since.is_none_or(|t| t >= LATER) {
            work.take = self.agreed.difference(&off).copied().collect();
        }
        if !work.take.is_empty() {
            work.fall = same && self.tries == 0 && since.is_some_and(|t| t < FRESH);
            self.tries += 1;
        }
        work
    }

    /// Parts were taken off, and now these are gone.
    pub fn done(&mut self, off: Off) {
        self.shown = off;
    }
}

#[derive(Default)]
pub struct Sheds {
    cars: HashMap<u32, (Shed, Instant)>,
    looked: HashMap<u32, Instant>,
}

impl Sheds {
    pub fn heard(&mut self, car: u32, anew: bool, off: &Off) {
        let now = Instant::now();
        self.known(car, now).heard(anew, off, now);
    }

    fn known(&mut self, car: u32, now: Instant) -> &mut Shed {
        if self.cars.len() >= MOST && !self.cars.contains_key(&car) {
            let old = self.cars.iter().min_by_key(|c| c.1.1).map(|c| *c.0);
            old.map(|old| self.cars.remove(&old));
        }
        let known = self.cars.entry(car);
        let known = known.or_insert_with(|| (Shed::default(), now));
        known.1 = now;
        &mut known.0
    }

    /// # Safety
    /// The cars are of this frame. See `hook::set_clock`.
    pub unsafe fn step(&mut self, link: &Link, cars: &[One]) {
        let now = Instant::now();
        self.looked.retain(|id, _| cars.iter().any(|c| c.id == *id));
        let mut due: Vec<_> = cars
            .iter()
            .map(|c| (self.looked.get(&c.id).copied(), c))
            .filter(|c| c.0.is_none_or(|t| now - t >= LOOK))
            .collect();
        due.sort_by_key(|c| c.0);
        for (_, car) in due.into_iter().take(LOOKS) {
            self.looked.insert(car.id, now);
            let Some((seen, off)) = (unsafe { hook::parts_gone(car.vehicle) }) else {
                continue;
            };
            if off.is_empty() && !self.cars.contains_key(&car.id) {
                continue;
            }
            let known = self.known(car.id, now);
            let work = known.look(seen, off, car.mine, car.ours, now);
            if work.mend {
                crate::say(&format!("parts: car {:08x} is whole again", car.id));
                unsafe { hook::mend(car.vehicle) };
            }
            if !work.take.is_empty() {
                // Before it is done: if the game stops there, the log tells.
                crate::say(&format!(
                    "parts: car {:08x} is to lose {:?}{}",
                    car.id,
                    work.take,
                    if work.fall { ", falling" } else { "" }
                ));
                unsafe { hook::shed(car.vehicle, &work.take, work.fall) };
                let left = unsafe { hook::parts_gone(car.vehicle) }.map(|p| p.1);
                let left = left.unwrap_or_default();
                crate::say(&format!(
                    "parts: car {:08x} loses {:?} as in the other game, still on {:?}",
                    car.id,
                    work.take,
                    work.take.difference(&left).collect::<Vec<_>>()
                ));
                known.done(left);
            }
            if let Some((anew, off)) = work.tell {
                crate::say(&format!(
                    "parts: car {:08x} {} {off:?}, told",
                    car.id,
                    if anew { "was mended, without" } else { "lost" }
                ));
                link.tell(&Event::Shed(car.id, anew, off));
            }
        }
    }
}
