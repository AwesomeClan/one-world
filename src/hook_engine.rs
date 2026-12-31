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
    },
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
    counts: Counts,
}

/// How often the friend's numbers were heard, and how fast the engine would
/// have turned here by itself, from 0 to 1, and how fast it did.
#[derive(Clone, Copy, Default)]
pub struct Counts {
    pub steps: u32,
    pub here: f32,
    pub there: f32,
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
        if ours | theirs == 0 || into.is_null() {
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
            let shown = match all.shown {
                Some((when, last)) => {
                    let part = 1.0 - (-(now - when).as_secs_f32() / SLIDES).exp();
                    last.towards(&told, part)
                }
                None => told,
            };
            all.shown = Some((now, shown));
            let room = into.cast::<[u8; Motor::ROOM]>();
            let mut there = room.read_unaligned();
            all.counts.steps += 1;
            all.counts.here += Motor::from_game(&there).map_or(0.0, |m| m.turns);
            all.counts.there += shown.turns;
            shown.into_game(&mut there);
            room.write_unaligned(there);
        }
    }
}
