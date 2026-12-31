//! What an engine sounds like. The game works it out from the engine of the
//! car: how fast it turns, how hard it pulls, the pedals and the gear. In our
//! game nobody presses the pedals of the friend's car, so whoever rode along
//! heard an engine that idles. Now the driver tells what theirs does, and the
//! sound here is made from that.

use super::*;
use crate::car::Motor;

/// `fn(engine sound, what it is made from)`: both sorts of engine sound ask
/// here, once in each of their steps.
pub(super) const MOTOR: usize = 0x83_E8E0;
/// `fn(sound of a car) -> car`.
pub(super) const SOUNDS_OF: usize = 0x4DA_3240;

pub(super) static OWN_MOTOR: AtomicUsize = AtomicUsize::new(0);

/// The car we drive and the one the friend drives, 0 without one.
static OURS: AtomicUsize = AtomicUsize::new(0);
static THEIRS: AtomicUsize = AtomicUsize::new(0);
static HEARD: Mutex<Heard> = Mutex::new(Heard {
    ours: None,
    theirs: None,
    shown: None,
    counts: Counts {
        steps: 0,
        here: 0.0,
        there: 0.0,
        cars: 0,
    },
    street: Vec::new(),
});

/// Told for so long after the last time.
const LASTS: Duration = Duration::from_millis(400);
/// From one word of the friend to the next it slides, over this long.
const SLIDES: f32 = 0.03;

struct Heard {
    ours: Option<(Instant, Motor)>,
    theirs: Option<(Instant, Motor)>,
    /// What was heard last.
    shown: Option<(Instant, Motor)>,
    /// The same of the cars around, in either game.
    counts: Counts,
    street: Vec<Street>,
}

/// A car of the street near the players.
struct Street {
    car: usize,
    /// In the host's game what its engine does, in the guest's what it is to do.
    does: Option<(Instant, Motor)>,
    /// In the guest's what was heard last, `None` in the host's.
    shown: Option<(Instant, Motor)>,
    /// It is one of the host's that our game shows.
    copy: bool,
}

/// The engines of so many cars of the street are told at once.
pub const MOST_LOUD: usize = 10;
/// Whether there are any in `Heard::street`.
static STREET: AtomicBool = AtomicBool::new(false);
static STREET_COUNTS: Mutex<Counts> = Mutex::new(Counts {
    steps: 0,
    here: 0.0,
    there: 0.0,
    cars: 0,
});

/// How often the friend's numbers were heard, and how fast the engine would
/// have turned here by itself, from 0 to 1, and how fast it did.
#[derive(Clone, Copy, Default)]
pub struct Counts {
    pub steps: u32,
    pub here: f32,
    pub there: f32,
    /// The most cars at once.
    pub cars: usize,
}

fn heard() -> MutexGuard<'static, Heard> {
    HEARD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Our car and the friend's in this frame, and what the friend's engine does.
/// Tells what ours does.
pub fn motors(ours: usize, theirs: usize, told: Option<Motor>) -> Option<Motor> {
    let now = Instant::now();
    let mut all = heard();
    if OURS.swap(ours, Ordering::AcqRel) != ours {
        all.ours = None;
    }
    if THEIRS.swap(theirs, Ordering::AcqRel) != theirs {
        (all.theirs, all.shown) = (None, None);
    }
    if let Some(told) = told.filter(|_| theirs != 0) {
        all.theirs = Some((now, told));
    }
    all.ours
        .filter(|o| ours != 0 && now - o.0 < LASTS)
        .map(|o| o.1)
}

/// The host's side: these are near enough to be heard. Tells what each does.
pub fn street_does(cars: &[usize]) -> Vec<(usize, Motor)> {
    let now = Instant::now();
    let mut all = heard();
    all.street.retain(|s| !s.copy && cars.contains(&s.car));
    for car in cars {
        if !all.street.iter().any(|s| s.car == *car) {
            all.street.push(Street {
                car: *car,
                does: None,
                shown: None,
                copy: false,
            });
        }
    }
    STREET.store(!all.street.is_empty(), Ordering::Release);
    let does = all.street.iter().filter_map(|s| {
        let does = s.does.filter(|d| now - d.0 < LASTS)?;
        Some((s.car, does.1))
    });
    does.collect()
}

/// The guest's side: what the engines of the copies are to sound like.
pub fn street_sounds(cars: Vec<(usize, Motor)>) {
    let now = Instant::now();
    let mut all = heard();
    all.street
        .retain(|s| s.copy && cars.iter().any(|c| c.0 == s.car));
    for (car, does) in cars {
        let does = Some((now, does));
        match all.street.iter_mut().find(|s| s.car == car) {
            Some(known) => known.does = does,
            None => all.street.push(Street {
                car,
                does,
                shown: None,
                copy: true,
            }),
        }
    }
    STREET.store(!all.street.is_empty(), Ordering::Release);
    let mut counts = street_counts();
    counts.cars = counts.cars.max(all.street.len());
}

fn street_counts() -> MutexGuard<'static, Counts> {
    STREET_COUNTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The same as `motor_counts` for the cars of the street.
pub fn take_street_counts() -> Counts {
    std::mem::take(&mut street_counts())
}

/// What is heard now on the way from what was heard last to what it does.
fn slide(shown: &mut Option<(Instant, Motor)>, told: Motor, now: Instant) -> Motor {
    let next = match *shown {
        Some((when, last)) => {
            let part = 1.0 - (-(now - when).as_secs_f32() / SLIDES).exp();
            last.towards(&told, part)
        }
        None => told,
    };
    *shown = Some((now, next));
    next
}

/// Since the last time this was asked.
pub fn motor_counts() -> Counts {
    std::mem::take(&mut heard().counts)
}

/// In place of `MOTOR`.
pub(super) unsafe extern "system" fn motor(sound: *const u8, into: *mut u8) {
    type Own = unsafe extern "system" fn(*const u8, *mut u8);
    unsafe {
        let own = OWN_MOTOR.load(Ordering::Acquire);
        std::mem::transmute::<usize, Own>(own)(sound, into);
        let (ours, theirs) = (OURS.load(Ordering::Acquire), THEIRS.load(Ordering::Acquire));
        let street = STREET.load(Ordering::Acquire);
        if ours | theirs == 0 && !street || into.is_null() {
            return;
        }
        // The same way the game just went.
        let of = sound.add(0x10).cast::<*const u8>().read();
        let of = of.add(0x40).cast::<*const u8>().read();
        let car = game::<unsafe extern "system" fn(*const u8) -> usize>(SOUNDS_OF)(of);
        if car == 0 {
            return;
        }
        let now = Instant::now();
        if car == ours {
            let told = Motor::from_game(&into.cast::<[u8; Motor::ROOM]>().read_unaligned());
            heard().ours = told.map(|m| (now, m));
        } else if car == theirs {
            let mut all = heard();
            let Some((_, told)) = all.theirs.filter(|t| now - t.0 < LASTS) else {
                all.shown = None;
                return;
            };
            let shown = slide(&mut all.shown, told, now);
            let room = into.cast::<[u8; Motor::ROOM]>();
            let mut there = room.read_unaligned();
            all.counts.steps += 1;
            all.counts.here += Motor::from_game(&there).map_or(0.0, |m| m.turns);
            all.counts.there += shown.turns;
            shown.into_game(&mut there);
            room.write_unaligned(there);
        } else if street {
            let mut all = heard();
            let Some(one) = all.street.iter_mut().find(|s| s.car == car) else {
                return;
            };
            let room = into.cast::<[u8; Motor::ROOM]>();
            let mut there = room.read_unaligned();
            let own = Motor::from_game(&there);
            if !one.copy {
                one.does = own.map(|m| (now, m));
                return;
            }
            let Some((_, told)) = one.does.filter(|d| now - d.0 < LASTS) else {
                one.shown = None;
                return;
            };
            let shown = slide(&mut one.shown, told, now);
            drop(all);
            shown.into_game(&mut there);
            room.write_unaligned(there);
            let mut counts = street_counts();
            counts.steps += 1;
            counts.here += own.map_or(0.0, |m| m.turns);
            counts.there += shown.turns;
        }
    }
}
