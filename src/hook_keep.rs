//! Copies of people stand where the other game has them. This game moves its
//! people itself: out of a bench or a wall they stand in, with what they do, or
//! by hand from somewhere in its code. A copy was put back in the next frame, and
//! drawn beside its place until then, up to some metres.
//!
//! Everything that moves a person goes through one of these: their own step
//! (`STEP`), or the three functions of a thing for its place (`DOORS`). While a
//! copy is held, none of them takes it away. What moves it by less than
//! somebody would see is left alone: that is how feet find the ground.

use super::*;
use crate::skeleton::metres;
use std::time::Instant;

/// `fn(main part of a person)`: one step of somebody the simple way, without a
/// body of the physics. It writes the new place by itself.
pub(super) const STEP: usize = 0x3CA_1BE0;
pub(super) const STEP_BEGIN: usize = 6;
/// In that part: whose it is, and a flag for one step only. With it the game
/// does everything but move them.
const OF: usize = 8;
const STAYS: usize = 0x222;
const STAY: u8 = 2;

/// `fn(thing, matrix, .., .., ..)`, only for people; `fn(thing, place, .., ..,
/// ..)` for all things; and `fn(thing, heading)`, only for people.
pub(super) const WHOLE: usize = 0x506_E300;
pub(super) const WHOLE_BEGIN: usize = 5;
pub(super) const PLACE_ONLY: usize = 0x52A_E150;
pub(super) const PLACE_BEGIN: usize = 6;
pub(super) const HEADING_ONLY: usize = 0x1A3_A160;
pub(super) const HEADING_BEGIN: usize = 10;

pub(super) static OWN_STEP: AtomicUsize = AtomicUsize::new(0);
pub(super) static OWN_WHOLE: AtomicUsize = AtomicUsize::new(0);
pub(super) static OWN_PLACE: AtomicUsize = AtomicUsize::new(0);
pub(super) static OWN_HEADING: AtomicUsize = AtomicUsize::new(0);

/// So far this game may still move them: along the ground, up or down, and in
/// radians. The same as what `street` puts right.
pub const ASIDE: f32 = 0.05;
pub const HIGHER: f32 = 0.4;
pub const TURNED: f32 = 0.1;
/// Whoever was moved by their own step does without one for so long.
const STAYS_FOR: u32 = 10_000;

/// More than there can be copies, and a power of two.
const PLACES: usize = 256;
/// So many places after the first one are looked at.
const NEAR: usize = 8;

/// One copy. `frame` is written last and read first: a place that is just being
/// given away belongs to nobody.
struct Held {
    who: AtomicUsize,
    /// The number of its parts: somebody new may be made where another one was.
    id: AtomicU32,
    frame: AtomicU32,
    /// x, y, z and the heading.
    at: [AtomicU32; 4],
    /// They lie on something, their heading says nothing.
    leans: AtomicBool,
    /// Somebody wanted them elsewhere since they were put there.
    pushed: AtomicBool,
    /// Until when they get no step of their own, 0 for never.
    stays: AtomicU32,
}

static HELD: [Held; PLACES] = [const {
    Held {
        who: AtomicUsize::new(0),
        id: AtomicU32::new(0),
        frame: AtomicU32::new(0),
        at: [const { AtomicU32::new(0) }; 4],
        leans: AtomicBool::new(false),
        pushed: AtomicBool::new(false),
        stays: AtomicU32::new(0),
    }
}; PLACES];
/// Which of our steps it is, never 0. Nobody is held longer than to the next.
static FRAME: AtomicU32 = AtomicU32::new(1);
/// How many are held since then: most games have none, and ask all the time.
static MANY: AtomicU32 = AtomicU32::new(0);

/// For the log: refused, by whom, and how far they would have gone.
#[derive(Default)]
struct Kept {
    times: u32,
    steps: u32,
    most: f32,
    by: Vec<(usize, u32)>,
}

static KEPT: Mutex<Kept> = Mutex::new(Kept {
    times: 0,
    steps: 0,
    most: 0.0,
    by: Vec::new(),
});
/// So many different places in the game's code are told about.
const TOLD: usize = 6;

fn kept() -> std::sync::MutexGuard<'static, Kept> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A few thousandths of a second more or less don't matter here.
fn now() -> u32 {
    static SINCE: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    (SINCE.get_or_init(Instant::now).elapsed().as_millis() as u32).max(1)
}

fn first_place(who: usize) -> usize {
    // Things lie at least 16 bytes apart.
    (who >> 4).wrapping_mul(0x9E37_79B9) >> 7
}

fn places(who: usize) -> impl Iterator<Item = &'static Held> {
    let first = first_place(who);
    (0..NEAR).map(move |i| &HELD[(first + i) % PLACES])
}

/// All of them may go again. At the beginning of each of our steps.
pub fn let_all_go() {
    MANY.store(0, Ordering::Release);
    let next = FRAME.load(Ordering::Relaxed).wrapping_add(1).max(1);
    FRAME.store(next, Ordering::Release);
}

/// This copy was put there just now and stays, until our next step.
///
/// # Safety
/// `person` is a living person of this frame.
pub unsafe fn hold(person: *const u8, [x, y, z]: [f32; 3], heading: f32, leans: bool) {
    let (who, frame) = (person as usize, FRAME.load(Ordering::Relaxed));
    let own = places(who).find(|h| h.who.load(Ordering::Relaxed) == who);
    // Another one's place is free when they are not held any more.
    let free = || places(who).find(|h| h.frame.load(Ordering::Relaxed) != frame);
    let Some(held) = own.or_else(free) else {
        return;
    };
    held.frame.store(0, Ordering::SeqCst);
    if held.who.swap(who, Ordering::SeqCst) != who {
        held.stays.store(0, Ordering::Relaxed);
    }
    held.id.store(unsafe { number(person) }, Ordering::Relaxed);
    for (to, value) in held.at.iter().zip([x, y, z, heading]) {
        to.store(value.to_bits(), Ordering::Relaxed);
    }
    held.leans.store(leans, Ordering::Relaxed);
    held.pushed.store(false, Ordering::Relaxed);
    held.frame.store(frame, Ordering::Release);
    MANY.fetch_add(1, Ordering::Release);
}

/// Whether something wanted this copy elsewhere since `hold`. Its body in the
/// physics may be there now, and has to be put back.
pub fn was_pushed(person: *const u8) -> bool {
    let who = person as usize;
    places(who)
        .any(|h| h.who.load(Ordering::Relaxed) == who && h.pushed.swap(false, Ordering::Relaxed))
}

unsafe fn number(thing: *const u8) -> u32 {
    unsafe { thing.add(0x9C).cast::<u32>().read() }
}

/// The mod's own steps may do everything. `thing` is a living thing or null.
unsafe fn held(thing: *const u8) -> Option<&'static Held> {
    if MANY.load(Ordering::Acquire) == 0 || thing.is_null() || BUSY.get() {
        return None;
    }
    let (who, frame) = (thing as usize, FRAME.load(Ordering::Acquire));
    places(who)
        .find(|h| h.frame.load(Ordering::Acquire) == frame && h.who.load(Ordering::SeqCst) == who)
        .filter(|h| h.id.load(Ordering::Relaxed) == unsafe { number(thing) })
}

impl Held {
    /// How far away that is, `None` when they may be moved there.
    fn away(&self, to: [f32; 3]) -> Option<f32> {
        let [x, y, z] = [0, 1, 2].map(|i| f32::from_bits(self.at[i].load(Ordering::Relaxed)));
        let far = (to[0] - x).hypot(to[1] - y);
        // Also when it is no number.
        let near = far < ASIDE && (to[2] - z).abs() < HIGHER;
        (!near).then(|| far.max((to[2] - z).abs()))
    }

    fn turned(&self, to: f32) -> bool {
        use std::f32::consts::{PI, TAU};
        let from = f32::from_bits(self.at[3].load(Ordering::Relaxed));
        let turn = (to - from + PI).rem_euclid(TAU) - PI;
        !self.leans.load(Ordering::Relaxed) && turn.abs() >= TURNED
    }

    fn refuse(&self, far: f32) {
        self.pushed.store(true, Ordering::Relaxed);
        let by = caller();
        let mut kept = kept();
        kept.times += 1;
        if far.is_finite() {
            kept.most = kept.most.max(far);
        }
        if let Some(known) = kept.by.iter_mut().find(|b| b.0 == by) {
            known.1 += 1;
        } else if kept.by.len() < TOLD {
            kept.by.push((by, 1));
        }
    }
}

/// Where in the game's code the function was called that one of ours stands in
/// for, 0 when it can't be said.
pub(super) fn caller() -> usize {
    const DEEP: usize = 8;
    let mut back = [0usize; DEEP];
    // SAFETY: writes no more than `DEEP` of them.
    let many = unsafe {
        RtlCaptureStackBackTrace(0, DEEP as u32, back.as_mut_ptr(), std::ptr::null_mut())
    };
    let base = BASE.load(Ordering::Acquire);
    back.iter()
        .take(many.into())
        .map(|at| at.wrapping_sub(base))
        .find(|at| *at < CODE_ENDS)
        .unwrap_or(0)
}

/// The game's code ends before this.
const CODE_ENDS: usize = 0x5F0_0000;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn RtlCaptureStackBackTrace(skip: u32, most: u32, to: *mut usize, hash: *mut u32) -> u16;
}

/// The place in a matrix or alone, as the game keeps it.
unsafe fn place_in(at: *const u8) -> [f32; 3] {
    metres(unsafe { at.cast::<[f32; 4]>().read_unaligned() })
}

/// In place of `STEP`.
pub(super) unsafe extern "system" fn step(part: *mut u8) {
    type Own = unsafe extern "system" fn(*mut u8);
    unsafe {
        let own: Own = std::mem::transmute(OWN_STEP.load(Ordering::Acquire));
        let whose = match MANY.load(Ordering::Acquire) {
            0 => 0,
            _ => part.add(OF).cast::<usize>().read() & !0xF,
        } as *const u8;
        let Some(held) = held(whose) else {
            return own(part);
        };
        let until = held.stays.load(Ordering::Relaxed);
        if until != 0 && (until.wrapping_sub(now()) as i32) > 0 {
            // The part belongs to this step while it runs.
            let flag = part.add(STAYS);
            let before = flag.read() & STAY;
            flag.write(flag.read() | STAY);
            own(part);
            flag.write(flag.read() & !STAY | before);
            return;
        }
        own(part);
        let Some(far) = held.away(place_in(whose.add(0x70))) else {
            return;
        };
        held.pushed.store(true, Ordering::Relaxed);
        held.stays
            .store(now().wrapping_add(STAYS_FOR).max(1), Ordering::Relaxed);
        let mut kept = kept();
        kept.steps += 1;
        if far.is_finite() {
            kept.most = kept.most.max(far);
        }
    }
}

/// In place of `WHOLE`.
pub(super) unsafe extern "system" fn whole(
    thing: *const u8,
    to: *const u8,
    a: u64,
    b: u64,
    c: u64,
) -> u64 {
    type Own = unsafe extern "system" fn(*const u8, *const u8, u64, u64, u64) -> u64;
    unsafe {
        if let Some(held) = held(thing)
            && !to.is_null()
        {
            let [y, x] = [4, 0x14].map(|at| to.add(at).cast::<f32>().read_unaligned());
            let far = held.away(place_in(to.add(0x30)));
            if far.is_some() || held.turned(y.atan2(x)) {
                held.refuse(far.unwrap_or(0.0));
                return 0;
            }
        }
        let own: Own = std::mem::transmute(OWN_WHOLE.load(Ordering::Acquire));
        own(thing, to, a, b, c)
    }
}

/// In place of `PLACE_ONLY`.
pub(super) unsafe extern "system" fn place_only(
    thing: *const u8,
    to: *const u8,
    a: u64,
    b: u64,
    c: u64,
) {
    type Own = unsafe extern "system" fn(*const u8, *const u8, u64, u64, u64);
    unsafe {
        if let Some(held) = held(thing)
            && !to.is_null()
            && let Some(far) = held.away(place_in(to))
        {
            held.refuse(far);
            return;
        }
        let own: Own = std::mem::transmute(OWN_PLACE.load(Ordering::Acquire));
        own(thing, to, a, b, c)
    }
}

/// In place of `HEADING_ONLY`.
pub(super) unsafe extern "system" fn heading_only(thing: *const u8, to: f32, a: u64, b: u64) {
    type Own = unsafe extern "system" fn(*const u8, f32, u64, u64);
    unsafe {
        if let Some(held) = held(thing)
            && held.turned(to)
        {
            held.refuse(0.0);
            return;
        }
        let own: Own = std::mem::transmute(OWN_HEADING.load(Ordering::Acquire));
        own(thing, to, a, b)
    }
}

/// For the log, `None` when nobody was moved.
pub fn kept_line() -> Option<String> {
    let kept = std::mem::take(&mut *kept());
    (kept.times + kept.steps > 0).then(|| {
        let by: Vec<_> = kept
            .by
            .iter()
            .map(|(at, times)| format!("{at:x} {times} times"))
            .collect();
        format!(
            "  people only shown here: kept in their place {} times, by their own step {} \
             times, at most {:.2} m; moved by {}",
            kept.times,
            kept.steps,
            kept.most,
            if by.is_empty() {
                "nobody else".into()
            } else {
                by.join(", ")
            }
        )
    })
}
