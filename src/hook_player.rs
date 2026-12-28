//! The friend's body as a second player. The game knows two sorts of player:
//! the one at this PC, and one who plays from elsewhere. That one has no
//! controls, camera or tasks of their own here, but the city takes them for a
//! player. The game's own change of characters shows how one is made.

use super::*;

/// `fn(person, control, why)`: whose person this is, told to all their parts.
pub(super) const CONTROL: usize = 0x1DD_5FA0;
/// `fn(person, player part)` and `fn(entity id)`.
pub(super) const ATTACH: usize = 0x5A8_7A70;
pub(super) const DETACH: usize = 0x576_B3D0;
/// `fn(memory)`: makes a player part. `fn(part, 1)`: ends it, and gives its
/// memory back.
pub(super) const MAKE_PART: usize = 0x3CB_18C0;
pub(super) const END_PART: usize = 0x3CB_2460;
/// `fn(pool, memory)`: before a place of a pool is used.
pub(super) const POOL_USE: usize = 0x4_C030;
/// Who is signed in, and `fn(part + NAMES, that)`.
pub(super) const SIGNED_IN: usize = 0x38_8470;
pub(super) const NAME_PART: usize = 0x5CA_D3E0;
const NAMES: usize = 0xA0;
/// `fn(person) -> their record with the police`, made now if there is none.
pub(super) const POLICE_PART: usize = 0x2DB_3830;
/// `fn(entity id) -> player part`, for either sort of player.
pub(super) const PLAYER_PART: usize = 0x4DA_6540;
/// `fn(entity id) -> bool`: the player at this PC.
pub(super) const AT_THIS_PC: usize = 0x4DA_28F0;
/// The same for either sort. Both ask in the same way.
pub(super) const EITHER_PLAYER: usize = 0x4E2_38F0;
/// Where people ask for the player of this PC and either would do: whether
/// somebody may come up to them, and whether they jump out of a car's way. The
/// last is about who hurts somebody: without it the shots of the second player
/// go without all that makes a player's shots stronger.
const ASKS: [usize; 3] = [0x26E_58B2, 0x3BB_1C23, 0x128_F8C2];

/// `fn(from, to, keep tasks, ..) -> bool`: we become somebody else.
pub(super) const CHANGE: usize = 0x1EB_A830;
/// `fn(entity)`: ends it. `fn(person, .., .., ..)`: out of the world.
pub(super) const END: usize = 0x136_3E10;
pub(super) const LEAVE: usize = 0x24A_5B10;
/// `fn(watched, person)`: has somebody watch the player of this PC, if they
/// are near. The three below are what it is made of: whether they can watch,
/// `fn(watched, person, player) -> bool` whether it is time to, and
/// `fn(watched, entity id, player)`.
pub(super) const WATCH: usize = 0x1E_DC50;
pub(super) const CAN_WATCH: usize = 0x4ED_A060;
pub(super) const MAY_WATCH: usize = 0x1E_DCB0;
pub(super) const DO_WATCH: usize = 0x1E_EA50;

pub(super) static OWN_CHANGE: AtomicUsize = AtomicUsize::new(0);
pub(super) static OWN_END: AtomicUsize = AtomicUsize::new(0);
pub(super) static OWN_LEAVE: AtomicUsize = AtomicUsize::new(0);
pub(super) static OWN_WATCH: AtomicUsize = AtomicUsize::new(0);

/// Room for 33 players.
const PLAYERS: usize = 0x99A_AFF8;
/// Which parts everybody has: how many there can be, and where the list is.
const PARTS_EACH: usize = 0xABB_EECC;
const PARTS: usize = 0xABB_EED8;
const NO_PART: u16 = 0xFFFF;
/// What the game reads of every player without looking whether it is there.
const NEEDED: [usize; 7] = [0x12, 0x20, 0x25, 0x2C, 0x32, 0x35, 0x46];

/// A player, and one who plays from elsewhere.
const ELSEWHERE: u8 = 3;
const NOBODY: u8 = 0;

/// Lets those ask for either player. Without a second one nothing changes.
///
/// # Safety
/// `base` is where the game is, and it is the game `mismatch` found.
pub(super) unsafe fn ask_for_either(base: usize) -> Result<(), String> {
    for at in ASKS {
        let to = |f: usize| (f as i64 - (at as i64 + 5)) as i32;
        let call = (base + at) as *mut u8;
        let mut old = 0u32;
        unsafe {
            let there = (call.read(), call.add(1).cast::<i32>().read_unaligned());
            if there != (0xE8, to(AT_THIS_PC)) {
                return Err(format!("{at:x} asks for something else"));
            }
            if VirtualProtect(call as _, 5, EXECUTE_READWRITE, &mut old) == 0 {
                return Err(format!("game code: {}", std::io::Error::last_os_error()));
            }
            // In one store: none of these numbers is on two cache lines.
            call.add(1).cast::<i32>().write_unaligned(to(EITHER_PLAYER));
            VirtualProtect(call as _, 5, old, &mut old);
            FlushInstructionCache(GetCurrentProcess(), call as _, 5);
        }
    }
    Ok(())
}

/// The body that is a player now, its number and its player part.
static BODY: AtomicUsize = AtomicUsize::new(0);
static NUMBER: AtomicU32 = AtomicU32::new(0);
static PART: AtomicUsize = AtomicUsize::new(0);

/// The body that is the second player now, 0 for none.
pub fn second() -> usize {
    BODY.load(Ordering::Acquire)
}

/// Like the game's own pools: the next free place counts up in the upper half
/// whenever it changes, so that two threads never take the same.
#[repr(C)]
struct Pool {
    first: usize,
    size: u32,
    _a: u32,
    used: AtomicU32,
    _b: u32,
    pages: usize,
    free: AtomicU64,
    places: *const AtomicU32,
    taken: u32,
}

/// A new player part that belongs to nobody. It has to get somebody before the
/// game goes on: it asks all of them every frame whose they are.
unsafe fn new_part() -> Option<usize> {
    const PLACE: u64 = 0x1_FFFF;
    const MOST: u64 = 33;
    unsafe {
        let base = BASE.load(Ordering::Acquire);
        let pool = ((base + PLAYERS) as *const *const Pool).read();
        let pool = pool.as_ref().filter(|p| p.first != 0)?;
        let mut free = pool.free.load(Ordering::Acquire);
        let place = loop {
            let place = free & 0xFFFF_FFFF;
            if place >= MOST {
                return None;
            }
            let next = (*pool.places.add(place as usize)).load(Ordering::Acquire);
            let next = u64::from(next) & PLACE | free & !0xFFFF_FFFF;
            let done = pool
                .free
                .compare_exchange(free, next, Ordering::AcqRel, Ordering::Acquire);
            match done {
                Ok(_) => break place as usize,
                Err(now) => free = now,
            }
        };
        pool.used.fetch_add(1, Ordering::AcqRel);
        (*pool.places.add(place)).fetch_or(pool.taken, Ordering::AcqRel);
        let part = pool.first + place * pool.size as usize;
        if pool.pages != 0 {
            game::<unsafe extern "system" fn(*const Pool, usize)>(POOL_USE)(pool, part);
        }
        game::<unsafe extern "system" fn(usize) -> usize>(MAKE_PART)(part);
        let who = game::<unsafe extern "system" fn() -> usize>(SIGNED_IN)();
        game::<unsafe extern "system" fn(usize, usize)>(NAME_PART)(part + NAMES, who);
        Some(part)
    }
}

unsafe fn end_part(part: usize) {
    unsafe { game::<unsafe extern "system" fn(usize, i32) -> usize>(END_PART)(part, 1) };
}

unsafe fn control(person: *const u8, to: u8) {
    type Control = unsafe extern "system" fn(*const u8, *const u8, u32);
    unsafe { game::<Control>(CONTROL)(person, &to, 0) };
}

unsafe fn part_of(id: u32) -> usize {
    unsafe { game::<unsafe extern "system" fn(u32) -> usize>(PLAYER_PART)(id) }
}

/// The first part that is missing.
unsafe fn missing(id: u32) -> Option<usize> {
    unsafe {
        let base = BASE.load(Ordering::Acquire);
        let each = ((base + PARTS_EACH) as *const u32).read() as usize;
        let list = ((base + PARTS) as *const *const u16).read();
        let row = (id & 0x1_FFFF) as usize * each;
        let there = |part: usize| list.add(row + part).read() != NO_PART;
        NEEDED.into_iter().find(|part| !there(*part))
    }
}

/// Makes this body the second player.
///
/// # Safety
/// `person` is a living person of this frame. See `set_clock`.
pub unsafe fn make_second(person: *const u8) -> Result<(), String> {
    unsafe {
        end_second();
        let _lock = ScriptLock::take();
        let id = person.add(0x9C).cast::<u32>().read();
        if !crate::crowd::is_person(id) {
            return Err("not a person".into());
        }
        if game::<unsafe extern "system" fn(u32) -> u8>(IS_PLAYER)(id) != 0 {
            return Err("a player already".into());
        }
        if let Some(part) = missing(id) {
            return Err(format!("the body has no part {part:x}"));
        }
        let part = new_part().ok_or("the game has no room for another player")?;
        control(person, ELSEWHERE);
        game::<unsafe extern "system" fn(*const u8, usize)>(ATTACH)(person, part);
        if part_of(id) != part {
            control(person, NOBODY);
            end_part(part);
            return Err("the game did not take it".into());
        }
        NUMBER.store(id, Ordering::Relaxed);
        PART.store(part, Ordering::Relaxed);
        BODY.store(person as usize, Ordering::Release);
        // Stars of their own, which people in the street have no room for.
        game::<unsafe extern "system" fn(*const u8) -> usize>(POLICE_PART)(person);
        Ok(())
    }
}

/// The body is an ordinary one again.
///
/// # Safety
/// The body still is in the world: `LEAVE` and `END` see to that.
pub unsafe fn end_second() {
    // Without the script lock: the game may be in the middle of `LEAVE`, in a
    // thread that holds others.
    let person = BODY.swap(0, Ordering::AcqRel) as *const u8;
    if person.is_null() {
        return;
    }
    let (id, part) = (NUMBER.load(Ordering::Relaxed), PART.load(Ordering::Relaxed));
    unsafe {
        // Somebody else saw to it, then it is not ours to end.
        if person.add(0x9C).cast::<u32>().read() != id || part_of(id) != part {
            crate::say("second player: the game took the part away");
            return;
        }
        control(person, NOBODY);
        game::<unsafe extern "system" fn(u32)>(DETACH)(id);
        end_part(part);
    }
}

fn is_second(person: *const u8) -> bool {
    !person.is_null() && person as usize == second()
}

/// In place of `CHANGE`: whoever we become gets our own player part, and must
/// not have one.
pub(super) unsafe extern "system" fn change(
    from: *const u8,
    to: *const u8,
    keep: u8,
    more: u8,
) -> u8 {
    if is_second(from) || is_second(to) {
        unsafe { end_second() };
    }
    type Own = unsafe extern "system" fn(*const u8, *const u8, u8, u8) -> u8;
    let own = OWN_CHANGE.load(Ordering::Acquire);
    unsafe { std::mem::transmute::<usize, Own>(own)(from, to, keep, more) }
}

/// In place of `END`: a player goes another way than others, and the game would
/// lose their part.
pub(super) unsafe extern "system" fn end(entity: *const u8) -> usize {
    if is_second(entity) {
        unsafe { end_second() };
    }
    type Own = unsafe extern "system" fn(*const u8) -> usize;
    let own = OWN_END.load(Ordering::Acquire);
    unsafe { std::mem::transmute::<usize, Own>(own)(entity) }
}

/// In place of `LEAVE`.
pub(super) unsafe extern "system" fn leave(person: *const u8, a: u8, b: u8, part: *mut usize) {
    if is_second(person) {
        unsafe { end_second() };
    }
    type Own = unsafe extern "system" fn(*const u8, u8, u8, *mut usize);
    let own = OWN_LEAVE.load(Ordering::Acquire);
    unsafe { std::mem::transmute::<usize, Own>(own)(person, a, b, part) }
}

// Count attempts without writing logs or holding locks on the AI thread.
// Counts are cumulative and describe attempts, never proof of awareness.
static WATCH_COUNTS: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
pub(crate) fn watch_counts() -> [u32; 3] {
    std::array::from_fn(|i| WATCH_COUNTS[i].load(Ordering::Relaxed))
}
/// In place of `WATCH`: people watch both players. Each has room for four.
pub(super) unsafe extern "system" fn watch(watched: *mut u8, person: *const u8) {
    type Own = unsafe extern "system" fn(*mut u8, *const u8);
    let own = OWN_WATCH.load(Ordering::Acquire);
    unsafe { std::mem::transmute::<usize, Own>(own)(watched, person) };
    let friend = second() as *const u8;
    if friend.is_null() || friend == person {
        return;
    }
    type May = unsafe extern "system" fn(*mut u8, *const u8, *const u8) -> u8;
    unsafe {
        let id = person.add(0x9C).cast::<u32>().read();
        WATCH_COUNTS[0].fetch_add(1, Ordering::Relaxed);
        if game::<unsafe extern "system" fn(u32) -> u8>(CAN_WATCH)(id) == 0 {
            return;
        }
        WATCH_COUNTS[1].fetch_add(1, Ordering::Relaxed);
        if game::<May>(MAY_WATCH)(watched, person, friend) != 0 {
            WATCH_COUNTS[2].fetch_add(1, Ordering::Relaxed);
            game::<unsafe extern "system" fn(*mut u8, u32, *const u8)>(DO_WATCH)(
                watched, id, friend,
            );
        }
    }
}
