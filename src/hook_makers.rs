//! One street for both. While the guest sees the host's street, their own game
//! made people and cars all the same, some hundred a minute with every density
//! at nothing, and `street` took them away again a moment later. Here they are
//! not made to begin with.
//!
//! The game orders everybody in three places, and each of them may say no by
//! itself: a model that is not there. Only those are told no who were seen to
//! look at the answer, and only for what is there to fill the street. What a
//! script, a shop or the mod wants is made as before, and `street` still takes
//! away what comes some other way.

use super::*;
use crate::skeleton::metres;
use std::collections::HashMap;
use std::time::Instant;

/// `fn(done, failed, still wanted, who, how, more) -> number`.
pub(super) const PERSON: usize = 0xC4_FF40;
pub(super) const PERSON_BEGIN: usize = 6;
/// `fn(done, failed, car, still wanted) -> number`: `ORDER_SEND`.
pub(super) const CAR: usize = ORDER_SEND;
pub(super) const CAR_BEGIN: usize = 7;
/// `fn(some orders that go together, car) -> which of them`.
pub(super) const CAR_OF_SOME: usize = 0x12B_9DE0;
pub(super) const CAR_OF_SOME_BEGIN: usize = 6;
/// What all three say when there will be none.
const NOBODY: u32 = u32::MAX;

/// In an order: what it is made for, in the numbers of `made_for`, and where
/// somebody is to stand.
const PERSON_FOR: usize = 4;
const PERSON_AT: usize = 0x40;
const CAR_FOR: usize = 0x638;

/// Where the game goes on after it asked. These all look for `NOBODY`.
const PEOPLE_FOR_STREETS: [usize; 5] = [0x197_91D0, 0x1C8_C977, 0x75_EF9A, 0x3B5_E54C, 0x3B5_8C2D];
const CARS_FOR_STREETS: [usize; 10] = [
    0x57_2888, 0x10F_7C8C, 0x1D0_9FA4, 0x310_BB08, 0x4A6_AF64, 0x30F_F909, 0x79_1F06, 0x128_B396,
    0x3BE_DAEA, 0x8A_CD83,
];
const SOME_FOR_STREETS: [usize; 15] = [
    0x12B_9D28, 0x12B_9A7D, 0x310_BC9C, 0x310_BDDE, 0x311_C214, 0x311_BF35, 0x311_C146, 0x3B5_E684,
    0x10F_9711, 0x10F_99CD, 0x1BB_38A9, 0x30F_F74D, 0x4A6_A6BE, 0x10F_7F2A, 0x1A1_E962,
];

pub(super) static OWN_PERSON: AtomicUsize = AtomicUsize::new(0);
pub(super) static OWN_CAR: AtomicUsize = AtomicUsize::new(0);
pub(super) static OWN_CAR_OF_SOME: AtomicUsize = AtomicUsize::new(0);

/// Until when the street is the host's, in thousandths of a second, 0 for never.
static THEIRS: AtomicU32 = AtomicU32::new(0);
/// It ends by itself when nobody says so any more.
const LASTS: u32 = 2000;

/// The ground in squares this wide: whether there is a shop at one.
const SQUARE: f32 = 10.0;
/// Whoever is to stand this close to a shop is made: a clerk has to be there.
const AT_SHOP: f32 = 25.0;
/// Shops do not move, but not all of the map is there at once.
const KNOWN_FOR: std::time::Duration = std::time::Duration::from_secs(60);
const MOST_SQUARES: usize = 512;
/// So many squares are looked at in one of our steps.
const LOOKS: usize = 4;

type Square = [i32; 3];

#[derive(Default)]
struct Ground {
    known: HashMap<Square, (bool, Instant)>,
    asked: Vec<Square>,
}

static GROUND: Mutex<Option<Ground>> = Mutex::new(None);

/// For the log.
#[derive(Default)]
struct Told {
    people: u32,
    cars: u32,
    /// Made all the same: where the game asked, and how often.
    made: Vec<(usize, u32)>,
}

static TOLD: Mutex<Told> = Mutex::new(Told {
    people: 0,
    cars: 0,
    made: Vec::new(),
});
const MOST_TOLD: usize = 8;

fn locked<T>(what: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> u32 {
    static SINCE: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    (SINCE.get_or_init(Instant::now).elapsed().as_millis() as u32).max(1)
}

/// Whether the street is the host's. In every one of our steps in which it is.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn host_fills_streets(theirs: bool) {
    if !theirs {
        THEIRS.store(0, Ordering::Release);
        return;
    }
    THEIRS.store(now().wrapping_add(LASTS).max(1), Ordering::Release);
    let asked: Vec<Square> = {
        let mut ground = locked(&GROUND);
        let asked = &mut ground.get_or_insert_default().asked;
        let many = asked.len().min(LOOKS);
        asked.drain(..many).collect()
    };
    for square in asked {
        let middle = square.map(|v| (v as f32 + 0.5) * SQUARE);
        let shop = unsafe { store_near(middle, AT_SHOP) }.is_some();
        let mut ground = locked(&GROUND);
        let ground = ground.get_or_insert_default();
        if ground.known.len() >= MOST_SQUARES {
            ground.known.clear();
        }
        ground.known.insert(square, (shop, Instant::now()));
    }
}

fn is_theirs() -> bool {
    let until = THEIRS.load(Ordering::Acquire);
    until != 0 && until.wrapping_sub(now()) as i32 > 0 && !BUSY.get()
}

/// Whether somebody who is to stand there may work in a shop. Where that is not
/// known yet it is asked in our next step, and until then nobody is made.
fn at_shop(place: [f32; 3]) -> bool {
    if place.iter().any(|v| !v.is_finite()) {
        return true;
    }
    let square = place.map(|v| (v / SQUARE).floor() as i32);
    let mut ground = locked(&GROUND);
    let ground = ground.get_or_insert_default();
    let known = ground.known.get(&square);
    if known.is_none_or(|k| k.1.elapsed() >= KNOWN_FOR)
        && ground.asked.len() < MOST_SQUARES
        && !ground.asked.contains(&square)
    {
        ground.asked.push(square);
    }
    known.is_some_and(|k| k.0)
}

/// The same numbers as in `by_chance`.
fn fills_street(made_for: u32) -> bool {
    (1..=5).contains(&made_for)
}

/// Whether it is not to be made. `may` are the places that take a no.
fn refused(may: &[usize], car: bool) -> bool {
    let by = hook_keep::caller();
    let mut told = locked(&TOLD);
    if !may.contains(&by) {
        if let Some(known) = told.made.iter_mut().find(|m| m.0 == by) {
            known.1 += 1;
        } else if told.made.len() < MOST_TOLD {
            told.made.push((by, 1));
        }
        return false;
    }
    match car {
        true => told.cars += 1,
        false => told.people += 1,
    }
    true
}

/// In place of `PERSON`.
pub(super) unsafe extern "system" fn person(
    done: *const u8,
    failed: *const u8,
    wanted: *const u8,
    who: *const u8,
    how: u64,
    more: *const u8,
) -> u32 {
    type Own = unsafe extern "system" fn(
        *const u8,
        *const u8,
        *const u8,
        *const u8,
        u64,
        *const u8,
    ) -> u32;
    unsafe {
        if is_theirs()
            && !who.is_null()
            && fills_street(who.add(PERSON_FOR).cast::<u32>().read())
            && !at_shop(metres(
                who.add(PERSON_AT).cast::<[f32; 4]>().read_unaligned(),
            ))
            && refused(&PEOPLE_FOR_STREETS, false)
        {
            return NOBODY;
        }
        let own: Own = std::mem::transmute(OWN_PERSON.load(Ordering::Acquire));
        own(done, failed, wanted, who, how, more)
    }
}

/// In place of `CAR`.
pub(super) unsafe extern "system" fn car(
    done: *const u8,
    failed: *const u8,
    order: *const u8,
    wanted: *const u8,
) -> u32 {
    type Own = unsafe extern "system" fn(*const u8, *const u8, *const u8, *const u8) -> u32;
    unsafe {
        if is_theirs()
            && !order.is_null()
            && fills_street(order.add(CAR_FOR).cast::<u32>().read())
            && refused(&CARS_FOR_STREETS, true)
        {
            return NOBODY;
        }
        let own: Own = std::mem::transmute(OWN_CAR.load(Ordering::Acquire));
        own(done, failed, order, wanted)
    }
}

/// In place of `CAR_OF_SOME`.
pub(super) unsafe extern "system" fn car_of_some(some: *const u8, order: *const u8) -> u32 {
    type Own = unsafe extern "system" fn(*const u8, *const u8) -> u32;
    unsafe {
        if is_theirs()
            && !order.is_null()
            && fills_street(order.add(CAR_FOR).cast::<u32>().read())
            && refused(&SOME_FOR_STREETS, true)
        {
            return NOBODY;
        }
        let own: Own = std::mem::transmute(OWN_CAR_OF_SOME.load(Ordering::Acquire));
        own(some, order)
    }
}

/// For the log, `None` when the game wanted nobody.
pub fn told_no() -> Option<String> {
    let told = std::mem::take(&mut *locked(&TOLD));
    (told.people + told.cars > 0 || !told.made.is_empty()).then(|| {
        let made: Vec<_> = told
            .made
            .iter()
            .map(|(by, times)| format!("{by:x} {times} times"))
            .collect();
        format!(
            "  the host fills the streets: {} people and {} cars of this game were not made; \
             made all the same by {}",
            told.people,
            told.cars,
            if made.is_empty() {
                "nobody".into()
            } else {
                made.join(", ")
            }
        )
    })
}
