//! The dented shape of cars. The game keeps a few hundred points for each car;
//! whoever dents one tells how far each point has moved, and the other game
//! moves the same points.

use crate::fight::Event;
use crate::hook;
use crate::link::Link;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const LOOK: Duration = Duration::from_millis(250);
/// Cars looked at in one frame, and all that are known.
const LOOKS: usize = 3;
const MOST: usize = 128;
/// Points of a car: more than any has.
pub const MOST_POINTS: usize = 4096;
/// Points in one message, so that hits need not wait behind them.
pub const MOST_MOVES: usize = 200;
/// Metres: less is not worth a word.
const FINE: f32 = 0.004;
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
    // A long way is told in bigger steps.
    let fine = a.iter().fold(FINE, |m, v| m.max(v.abs() / 100.0));
    (0..3).any(|i| (a[i] - b[i]).abs() > fine)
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
    due: bool,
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
            self.agreed = vec![[0.0; 3]; dent.points.into()];
            self.shown = self.agreed.clone();
        }
        for (i, by) in dent.each() {
            self.agreed[i] = by;
        }
        self.due = true;
    }

    /// `mine`: the car is this game's; `ours`: something here may have dented
    /// it all the same.
    pub fn look(&mut self, now: Now, mine: bool, ours: bool) -> Work {
        let (seen, now) = now.unwrap_or_else(|| ([0; 2], vec![[0.0; 3]; self.agreed.len()]));
        if seen == self.seen && !self.due {
            return Work::default();
        }
        if now.len() != self.agreed.len() {
            self.agreed = vec![[0.0; 3]; now.len()];
            self.shown = self.agreed.clone();
        }
        // Another piece of memory: it was made anew here, which is no news.
        let ours = mine || ours && seen[0] == self.seen[0];
        let news: Vec<usize> = match ours {
            true => (0..now.len())
                .filter(|i| differs(now[*i], self.shown[*i]))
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
        let mut to = self.agreed.clone();
        for i in &self.waits {
            to[*i] = now[*i];
        }
        let set = (0..now.len()).any(|i| differs(to[i], now[i])).then_some(to);
        self.keep(&now);
        self.seen = seen;
        Work { tell, set }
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
            }
            None => self.due = true,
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

#[derive(Default)]
pub struct Dented {
    cars: HashMap<u32, (Shape, Instant)>,
    looked: HashMap<u32, Instant>,
}

impl Dented {
    pub fn heard(&mut self, car: u32, dent: &Dent) {
        if self.cars.len() >= MOST && !self.cars.contains_key(&car) {
            let old = self.cars.iter().min_by_key(|c| c.1.1).map(|c| *c.0);
            old.map(|old| self.cars.remove(&old));
        }
        let known = self.cars.entry(car);
        let known = known.or_insert_with(|| (Shape::default(), Instant::now()));
        known.0.heard(dent);
        known.1 = Instant::now();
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
            let known = known.or_insert_with(|| (Shape::default(), now));
            known.1 = now;
            let work = known.0.look(points, car.mine, car.ours);
            if let Some(dent) = work.tell {
                link.tell(&Event::Dent(car.id, dent));
            }
            if let Some(to) = work.set {
                crate::say(&format!("dents: car {:08x} as the friend has it", car.id));
                known
                    .0
                    .done(&to, unsafe { hook::set_dents(car.vehicle, &to) });
            }
        }
    }
}
