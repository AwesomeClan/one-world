//! The dented shape of cars. The game keeps a few hundred points for each car;
//! whoever dents one tells how far each point has moved, and the other game
//! moves the same points.

use crate::fight::Event;
use crate::hook;
use crate::link::Link;
use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

const LOOK: Duration = Duration::from_millis(250);
/// After a car's new dents were told it rests, twice as long each time up to
/// here: a long scrape along a wall is a few messages, not one for each look, and
/// two games that dent the same car can't keep each other busy.
const LONGEST: Duration = Duration::from_secs(8);
/// This long without new dents, and it is told at once again.
const CALM: Duration = Duration::from_secs(12);
/// Cars looked at in one frame, and all that are known.
const LOOKS: usize = 3;
const MOST: usize = 128;
/// Points of a car: more than any has.
pub const MOST_POINTS: usize = 4096;
/// Points in one message, so that hits need not wait behind them.
pub const MOST_MOVES: usize = 200;
/// Metres: less is not worth a word.
const FINE: f32 = 0.004;
/// Metres that the game may move a point by itself once a car was put right: it
/// works on every shape that changed, and never leaves it quite as it was. Put
/// right again each time, that went on for as long as the car was there.
const CLEAR: f32 = 0.03;
/// How often a car is put back that got other dents here than the friend told
/// of, until there is news of it.
const TRIES: u8 = 2;
/// Metres that one step of a message stands for, at least and at most.
const STEPS: [f32; 2] = [0.002, 0.05];

type Moved = [f32; 3];

/// Some points of one car.
#[derive(Clone, Debug, PartialEq)]
pub struct Dent {
    /// All that the car has: another number is another car.
    pub points: u16,
    pub first: u16,
    /// Metres.
    pub step: f32,
    /// How many points further on, and how far it is from where it belongs.
    pub moves: Vec<(u8, [i8; 3])>,
}

impl Dent {
    pub fn is_good(&self) -> bool {
        let last = self.first as usize + self.moves.iter().map(|m| m.0 as usize).sum::<usize>();
        (1..=MOST_POINTS).contains(&self.points.into())
            && last < self.points.into()
            && (STEPS[0]..=STEPS[1]).contains(&self.step)
            && (1..=MOST_MOVES).contains(&self.moves.len())
    }

    fn each(&self) -> impl Iterator<Item = (usize, Moved)> {
        let mut at = usize::from(self.first);
        self.moves.iter().map(move |(on, by)| {
            at += usize::from(*on);
            (at, by.map(|v| f32::from(v) * self.step))
        })
    }

    /// The points of `from` on, as far as they fit in one message.
    fn of(points: &[Moved], which: &[usize]) -> Option<Dent> {
        let mut last = *which.first()?;
        let mut dent = Dent {
            points: points.len() as u16,
            first: last as u16,
            step: 0.0,
            moves: Vec::new(),
        };
        let fits = |i: &&usize| {
            let on = u8::try_from(**i - last);
            last = **i;
            on.is_ok()
        };
        let which: Vec<usize> = which
            .iter()
            .take(MOST_MOVES)
            .take_while(fits)
            .copied()
            .collect();
        let most = which
            .iter()
            .flat_map(|i| points[*i])
            .fold(0.0f32, |m, v| m.max(v.abs()));
        dent.step = (most / 127.0).clamp(STEPS[0], STEPS[1]);
        let mut last = which[0];
        for i in which {
            let by = points[i].map(|v| (v / dent.step).round() as i8);
            dent.moves.push(((i - last) as u8, by));
            last = i;
        }
        Some(dent)
    }
}

fn differs(a: Moved, b: Moved) -> bool {
    apart(a, b, FINE)
}

fn apart(a: Moved, b: Moved, most: f32) -> bool {
    // A long way is told in bigger steps.
    let most = a.iter().fold(most, |m, v| m.max(v.abs() / 100.0));
    (0..3).any(|i| (a[i] - b[i]).abs() > most)
}

/// What the game has for one car: which piece of memory, how often that was
/// dented, and its points; `None` for a car that never was dented.
pub type Now = Option<([usize; 2], Vec<Moved>)>;

/// One car as both games are to have it.
#[derive(Default)]
pub struct Shape {
    agreed: Vec<Moved>,
    /// What this game had when it was last put right.
    shown: Vec<Moved>,
    seen: [usize; 2],
    /// Points that changed here and did not fit in the last message.
    waits: Vec<usize>,
    /// Points the friend told of that are not in this game yet.
    told: BTreeSet<usize>,
    due: bool,
    /// It was put right after the last look: the game may still work on it.
    fresh: bool,
    /// How often it was put back since the friend last told of it.
    tries: u8,
}

/// What a look at one car leads to.
#[derive(Debug, Default, PartialEq)]
pub struct Work {
    pub tell: Option<Dent>,
    pub set: Option<Vec<Moved>>,
}

impl Shape {
    pub fn heard(&mut self, dent: &Dent) {
        if self.agreed.len() != dent.points.into() {
            self.begin(dent.points.into());
        }
        for (i, by) in dent.each() {
            self.agreed[i] = by;
            self.told.insert(i);
        }
        self.tries = 0;
        self.due = true;
    }

    /// Another car, or the first word of this one.
    fn begin(&mut self, points: usize) {
        self.agreed = vec![[0.0; 3]; points];
        self.shown = self.agreed.clone();
        self.told.clear();
    }

    /// `mine`: the car is this game's; `ours`: something here may have dented
    /// it all the same.
    ///
    /// A car is made like the friend's once. After that only the points they
    /// tell of are moved, and what the game itself makes of them stays.
    pub fn look(&mut self, now: Now, mine: bool, ours: bool) -> Work {
        let (seen, now) = now.unwrap_or_else(|| ([0; 2], vec![[0.0; 3]; self.agreed.len()]));
        if seen == self.seen && !self.due {
            return Work::default();
        }
        if now.len() != self.agreed.len() {
            self.begin(now.len());
        }
        // Another piece of memory: it was made anew here, which is no news.
        let anew = seen[0] != self.seen[0];
        let fresh = std::mem::take(&mut self.fresh) && !anew;
        let ours = mine || ours && !anew;
        let least = if fresh { CLEAR } else { FINE };
        let news: Vec<usize> = match ours {
            true => (0..now.len())
                .filter(|i| apart(now[*i], self.shown[*i], least))
                .collect(),
            false => Vec::new(),
        };
        let tell = Dent::of(&now, &news);
        let sent = tell.as_ref().map_or(0, |t| t.moves.len());
        for i in &news[..sent] {
            self.agreed[*i] = now[*i];
        }
        // What is still to be told stays as it is here.
        self.waits = news[sent..].to_vec();
        self.due = !self.waits.is_empty();
        let mut to = now.clone();
        let mut set = false;
        // Dented here by nobody since the last look: it is put back, but not for
        // ever. Many small steps of the game's own stay until there is news.
        let heard = !self.told.is_empty();
        let back = !ours && !anew && self.tries < TRIES;
        let mut off = false;
        for i in (0..now.len()).filter(|i| news.binary_search(i).is_err()) {
            if anew || self.told.contains(&i) {
                set |= differs(self.agreed[i], now[i]);
                to[i] = self.agreed[i];
            } else if back
                && apart(self.agreed[i], now[i], CLEAR)
                && (heard || apart(self.shown[i], now[i], CLEAR))
            {
                off = true;
                to[i] = self.agreed[i];
            }
        }
        self.tries += u8::from(off);
        self.told.clear();
        self.keep(&now);
        self.seen = seen;
        let set = (set || off).then_some(to);
        Work { tell, set }
    }

    /// Some of it did not fit in the last message.
    fn has_more(&self) -> bool {
        !self.waits.is_empty()
    }

    fn keep(&mut self, now: &[Moved]) {
        for i in (0..now.len()).filter(|i| !self.waits.contains(i)) {
            self.shown[i] = now[i];
        }
    }

    /// The car was made to look like `to`; without `seen` it can't be yet.
    pub fn done(&mut self, to: &[Moved], seen: Option<[usize; 2]>) {
        match seen {
            Some(seen) => {
                self.keep(to);
                self.seen = seen;
                self.fresh = true;
            }
            // Nothing of it is in this game yet.
            None => {
                let missing = |i: &usize| differs(to[*i], self.shown[*i]);
                self.told = (0..to.len()).filter(missing).collect();
                self.due = true;
            }
        }
    }
}

/// A car of this frame: its number, and whether it is this game's own or may
/// have been dented by something here.
#[derive(Clone, Copy)]
pub struct One {
    pub id: u32,
    pub vehicle: *const u8,
    pub mine: bool,
    pub ours: bool,
}

struct Known {
    shape: Shape,
    /// When it was last heard of or looked at.
    when: Instant,
    turns: Turns,
    rest: Rest,
}

impl Known {
    fn new(when: Instant) -> Known {
        Known {
            shape: Shape::default(),
            when,
            turns: Turns::default(),
            rest: Rest::default(),
        }
    }
}

/// How long a car is left alone after its dents were told.
#[derive(Default)]
pub struct Rest {
    /// The last time, and how long from then on.
    last: Option<(Instant, Duration)>,
}

impl Rest {
    pub fn told(&mut self, now: Instant) {
        let next = self.last.filter(|(when, _)| now - *when < CALM);
        let next = next.map_or(LOOK * 4, |(_, long)| (long * 2).min(LONGEST));
        self.last = Some((now, next));
    }

    pub fn over(&self, now: Instant) -> bool {
        self.last.is_none_or(|(when, long)| now - when >= long)
    }
}

/// When a car may be dented once more. News of the friend's go in at once; a
/// car that can't be dented, or loses it again and again, waits longer each time.
#[derive(Default)]
pub struct Turns {
    count: u32,
    next: Option<Instant>,
}

impl Turns {
    pub fn news(&mut self) {
        *self = Turns::default();
    }

    /// It is not all there yet: that is no reason to wait for long.
    pub fn too_early(&mut self) {
        self.count = self.count.min(3);
    }

    /// Whether it may be now; if so, that was one.
    pub fn take(&mut self, now: Instant) -> bool {
        if self.next.is_some_and(|t| now < t) {
            return false;
        }
        self.count = (self.count + 1).min(7);
        self.next = Some(now + LOOK * (1 << self.count));
        true
    }
}

#[derive(Default)]
pub struct Dented {
    cars: HashMap<u32, Known>,
    looked: HashMap<u32, Instant>,
}

impl Dented {
    pub fn heard(&mut self, car: u32, dent: &Dent) {
        if self.cars.len() >= MOST && !self.cars.contains_key(&car) {
            let old = self.cars.iter().min_by_key(|c| c.1.when).map(|c| *c.0);
            old.map(|old| self.cars.remove(&old));
        }
        let now = Instant::now();
        let known = self.cars.entry(car).or_insert_with(|| Known::new(now));
        known.shape.heard(dent);
        known.turns.news();
        known.when = now;
        self.looked.remove(&car);
    }

    /// Nobody is there: who comes next hears of everything.
    pub fn clear(&mut self) {
        self.cars.clear();
        self.looked.clear();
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
            .filter(|c| self.cars.get(&c.1.id).is_none_or(|k| k.rest.over(now)))
            .collect();
        due.sort_by_key(|c| c.0);
        for (_, car) in due.into_iter().take(LOOKS) {
            self.looked.insert(car.id, now);
            let Some(points) = (unsafe { hook::dents(car.vehicle) }) else {
                continue;
            };
            if points.is_none() && !self.cars.contains_key(&car.id) {
                continue;
            }
            let known = self.cars.entry(car.id);
            let known = known.or_insert_with(|| Known::new(now));
            known.when = now;
            let work = known.shape.look(points, car.mine, car.ours);
            if let Some(dent) = work.tell {
                link.tell(&Event::Dent(car.id, dent));
                if !known.shape.has_more() {
                    known.rest.told(now);
                }
            }
            if let Some(to) = work.set {
                let turn = known.turns.take(now);
                let seen = turn.then(|| unsafe { hook::set_dents(car.vehicle, &to) });
                match &seen {
                    Some(Ok(_)) => {
                        crate::say(&format!("dents: car {:08x} as the friend has it", car.id));
                    }
                    Some(Err(why)) => {
                        known.turns.too_early();
                        crate::say(&format!("dents: car {:08x} can't be dented: {why}", car.id));
                    }
                    None => {}
                }
                let seen = seen.and_then(Result::ok);
                known.shape.done(&to, seen);
            }
        }
    }
}
