//! The menu and the map do not stop the game while the two are together: the
//! other one's street froze whenever somebody looked something up.
//!
//! The game marks each of its screens that is to stop it, and asks one
//! function for the mark. Without the mark the screen opens and the world goes
//! on behind it. Whoever looks at such a screen stands still or lets the car
//! roll out, and nothing harms them.
//!
//! It stops as before when it loads a place, in a scene of the story, and for
//! whoever flies or falls: nobody could catch them. Photo mode and scripts have
//! other ways to stop it, which stay.

use super::*;
use crate::car::place_of;
use std::time::{Duration, Instant};

/// `fn(screen)`: gets it a mark if it is one that stops the game.
pub(super) const STOPS: usize = 0x5EA_9A80;
pub(super) const STOPS_BEGIN: usize = 5;
pub(super) static OWN_STOPS: AtomicUsize = AtomicUsize::new(0);

/// In a screen: its name, and the bit for one that stops the game.
const NAME: usize = 0x18;
const HOW: usize = 0x1D;
const STOPS_IT: u8 = 4;

/// In what is known of a model: that it is a vehicle, and what kind.
const MODEL_IS: usize = 0x99;
const VEHICLE_MODEL: u8 = 5;
const VEHICLE_KIND: usize = 0x1DC;

/// Until when the game may go on behind a screen, 0 for not now, and why not:
/// a place in `WHY`.
static MAY: AtomicU64 = AtomicU64::new(0);
static WHY_NOT: AtomicU8 = AtomicU8::new(0);
/// Until when the friend is there.
static TOGETHER: AtomicU64 = AtomicU64::new(0);
/// Both end by themselves when nobody says so any more.
const LASTS: u64 = 1000;

const WHY: [&str; 6] = [
    "nobody else is here",
    "a place is loaded",
    "a scene plays",
    "nobody is played",
    "we fall",
    "we fly",
];

/// The screens the game goes on behind.
static OPEN: Mutex<Vec<(u32, Instant)>> = Mutex::new(Vec::new());
/// Our person and the car they drive while there is one, else 0.
static SPARED: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];

/// Metres a second up or down that are no longer stairs or a slope, and what is
/// still standing.
const FALLS: f32 = 4.0;
const STANDS: f32 = 0.2;
/// So many frames of it: at the top of a jump one is still for a moment.
const FRAMES: u32 = 8;
/// How hard a car brakes, how far it rolls at the least and the most, and how
/// often it is told so.
const BRAKES: f32 = 10.0;
const ROLLS: [f32; 2] = [3.0, 80.0];
const AGAIN: Duration = Duration::from_millis(1000);
const HALTS: u8 = 2;

/// What we did to ourselves for the time of the screen.
struct Held {
    since: Option<Instant>,
    /// Our person, who stands still.
    person: Option<Handle>,
    /// Our car, which was told to stop.
    car: Option<(Handle, Instant)>,
    /// Who we were in the last frame, where, and when.
    last: Option<(usize, [f32; 3], Instant)>,
    quiet: u32,
}

static HELD: Mutex<Held> = Mutex::new(Held {
    since: None,
    person: None,
    car: None,
    last: None,
    quiet: 0,
});

/// The friend is there, or not. To be said in each frame.
pub fn together(yes: bool) {
    let until = if yes { clock() + LASTS } else { 0 };
    TOGETHER.store(until, Ordering::Release);
}

/// Nothing harms our person and our car now: we look at a screen, and the world
/// goes on. Any thread may ask.
pub(super) fn spares(victim: *const u8) -> bool {
    !victim.is_null()
        && SPARED
            .iter()
            .any(|one| one.load(Ordering::Acquire) == victim as usize)
}

/// In place of `STOPS`.
pub(super) unsafe extern "system" fn stops(screen: *mut u8) {
    // SAFETY: the game's own screen, which it opens right now.
    let name = (!screen.is_null() && unsafe { screen.add(HOW).read() } & STOPS_IT != 0)
        .then(|| unsafe { screen.add(NAME).cast::<u32>().read() });
    if let Some(name) = name {
        if MAY.load(Ordering::Acquire) > clock() && !waits_for_loading() {
            let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
            open.retain(|o| o.0 != name);
            open.push((name, Instant::now()));
            drop(open);
            crate::say(&format!("menu {name:#x}: open, the world goes on"));
            return;
        }
        if TOGETHER.load(Ordering::Acquire) > clock() {
            let why = usize::from(WHY_NOT.load(Ordering::Acquire));
            let why = WHY.get(why).copied().unwrap_or_default();
            crate::say(&format!("menu {name:#x}: open, the game stops: {why}"));
        }
    }
    type Own = unsafe extern "system" fn(*mut u8);
    let own = OWN_STOPS.load(Ordering::Acquire);
    // SAFETY: what stood there before, with what it was given.
    unsafe { std::mem::transmute::<usize, Own>(own)(screen) }
}

/// Whether whoever drives this may be left alone for a while: cars, bikes and
/// boats, and nothing that flies. Kinds nobody knows count as flying.
///
/// # Safety
/// `vehicle` is a living one of this frame. See `set_clock`.
unsafe fn stays_down(vehicle: *const u8) -> bool {
    type Info = unsafe extern "system" fn(u64, *mut u32, u32) -> *const u8;
    unsafe {
        let _lock = ScriptLock::take();
        let model = game::<Info>(MODEL_INFO)(entity_model(vehicle), std::ptr::null_mut(), 0);
        !model.is_null()
            && model.add(MODEL_IS).read() & 7 == VEHICLE_MODEL
            && matches!(
                model.add(VEHICLE_KIND).cast::<u32>().read(),
                0 | 7 | 8 | 9 | 10 | 11
            )
    }
}

/// Once in each frame, whatever else is going on: whether a screen may leave
/// the game running, and what becomes of us while one is open.
///
/// # Safety
/// In place of the game's scripts step.
pub unsafe fn step() {
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    let me = unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(u8) -> *const u8>(PLAYER)(0)
    };
    let me = (!me.is_null() && !unsafe { dead(me) }).then_some(me);
    let vehicle = me.map_or(std::ptr::null(), |me| unsafe {
        vehicle_of(me.add(0x9C).cast::<u32>().read())
    });
    let drives = me.is_some_and(|me| {
        !vehicle.is_null() && unsafe { seat_of(me) } == i32::from(crate::car::WHEEL)
    });
    let speed = held.speed(me.map(|me| if vehicle.is_null() { me } else { vehicle }));

    let why = if TOGETHER.load(Ordering::Acquire) <= clock() {
        Some(0)
    } else if waits_for_loading() {
        Some(1)
    } else if unsafe { hook_scenes::picture() } == hook_scenes::Picture::Story
        || crate::scenes::watches()
    {
        Some(2)
    } else if let Some(me) = me {
        let falls = || {
            speed.is_some_and(|s| s[1].abs() > FALLS)
                || unsafe { hook_hands::hangs(me) }
                || unsafe { is_limp(handle(me)) }
        };
        if vehicle.is_null() {
            falls().then_some(4)
        } else {
            (drives && !unsafe { stays_down(vehicle) }).then_some(5)
        }
    } else {
        Some(3)
    };
    WHY_NOT.store(why.unwrap_or_default(), Ordering::Release);
    let until = if why.is_none() { clock() + LASTS } else { 0 };
    MAY.store(until, Ordering::Release);

    let known = OPEN.lock().unwrap_or_else(PoisonError::into_inner).clone();
    if known.is_empty() && held.since.is_none() {
        return;
    }
    // Asked without our own lock: whoever opens one may hold the game's.
    let shut: Vec<_> = known
        .iter()
        .filter(|one| !unsafe { hook_screens::is_open(one.0) })
        .collect();
    let open = {
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|one| !shut.contains(&one));
        !open.is_empty()
    };
    let spared = |one: *const u8, yes: bool| if yes { one as usize } else { 0 };
    let us = me.unwrap_or(std::ptr::null());
    SPARED[0].store(spared(us, open), Ordering::Release);
    SPARED[1].store(spared(vehicle, open && drives), Ordering::Release);
    unsafe {
        held.stand(me.filter(|_| open && vehicle.is_null()));
        held.brake((open && drives).then_some(vehicle), speed);
    }
    match (open, held.since) {
        (true, None) => held.since = Some(Instant::now()),
        (false, Some(since)) => {
            crate::say(&format!(
                "menu: shut after {:.1} s, the world went on",
                since.elapsed().as_secs_f32()
            ));
            held.since = None;
        }
        _ => {}
    }
}

impl Held {
    /// Metres a second over the ground and upwards since the last frame.
    fn speed(&mut self, who: Option<*const u8>) -> Option<[f32; 2]> {
        let now = who.map(|w| {
            // SAFETY: a living one of this frame.
            let place = place_of(&unsafe { matrix(w) });
            (w as usize, place, Instant::now())
        });
        let was = std::mem::replace(&mut self.last, now);
        let ((a, from, then), (b, to, now)) = (was?, now?);
        let long = (now - then).as_secs_f32();
        let speed = (a == b && long > 0.0).then(|| {
            let flat = (to[0] - from[0]).hypot(to[1] - from[1]);
            [flat / long, (to[2] - from[2]) / long]
        });
        self.quiet = match speed {
            Some([_, up]) if up.abs() < STANDS => self.quiet.saturating_add(1),
            _ => 0,
        };
        speed
    }

    /// Our person stands still, or goes on. Not in a jump: they would hang in
    /// the air.
    ///
    /// # Safety
    /// `who` is a living person of this frame. See `set_clock`.
    unsafe fn stand(&mut self, who: Option<*const u8>) {
        let who = who.map(|w| unsafe { handle(w) });
        if let Some(was) = self.person
            && who != Some(was)
        {
            unsafe { freeze(was, false) };
            self.person = None;
        }
        if let Some(who) = who.filter(|w| *w != Handle::default())
            && self.person.is_none()
            && self.quiet >= FRAMES
        {
            unsafe { freeze(who, true) };
            self.person = Some(who);
        }
    }

    /// Our car rolls out, or is ours again.
    ///
    /// # Safety
    /// `car` is a living one of this frame. See `set_clock`.
    unsafe fn brake(&mut self, car: Option<*const u8>, speed: Option<[f32; 2]>) {
        let car = car.map(|c| unsafe { handle(c) });
        if let Some((was, _)) = self.car
            && car != Some(was)
        {
            if !unsafe { vehicle(was) }.is_null() {
                unsafe { hook_locks::halt(was, None) };
            }
            self.car = None;
        }
        if let Some(car) = car.filter(|c| *c != Handle::default())
            && self.car.is_none_or(|(_, told)| told.elapsed() >= AGAIN)
        {
            let fast = speed.map_or(0.0, |s| s[0]);
            let rolls = (fast * fast / (2.0 * BRAKES)).clamp(ROLLS[0], ROLLS[1]);
            unsafe { hook_locks::halt(car, Some((rolls, HALTS))) };
            self.car = Some((car, Instant::now()));
        }
    }
}
