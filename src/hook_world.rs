//! What the world itself is asked for: what the game wants to start and which
//! of it runs, named characters, bodies that were searched, tills.

use super::*;
use crate::common;

/// Makes 64 bits of the 16 bytes that name something to start.
pub(super) const KEY_OF: usize = 0x525_8940;
/// All there is to start by those bits, and what of it runs now: how many
/// groups, then where they are. Each group has 16 marks and 16 pairs.
const STARTS: usize = 0xA92_2C08;
const RUNNING: usize = 0xA92_2D08;
/// Not 0 once both can be used.
const STARTS_READY: usize = 0xA92_2D68;
const GROUP: usize = 0x110;
const PAIR: usize = 16;
/// Set in the mark of a free place.
const FREE_PLACE: u8 = 0x80;
const MOST_GROUPS: usize = 1 << 16;

/// Of something to start: its name, what sort of thing it is, how it starts,
/// where, and which sort of its sort.
const START_NAME: usize = 0x10;
const START_KIND: usize = 0x1C;
const START_HOW: usize = 0x20;
const START_PLACE: usize = 0x30;
const START_SORT: usize = 0x60;

/// Of a running script: 1 once the game's own starter noted what of its list
/// the script was started for, and the 16 bytes that name it there.
const FOR_WHAT: usize = 0x398;
const WHAT_ID: usize = 0x410;

/// The named character with this body, by the number of the body.
pub(super) const CHARACTER_BY: usize = 0x6A_FD10;
/// What a named character is, which begins with the name.
const CHARACTER_IS: usize = 0x50;
/// Also what scripts hide a clerk with.
pub(super) const SEEN: usize = 0x3C1_4F80;
pub(super) const SET_LOOTED: usize = 0x3C1_3A60;
/// Of any entity: the lowest bit says that there is nothing left to take.
const LOOTED: usize = 0xEE;
pub(super) const STORE_WRITE: usize = 0x446_A160;
const TILL: u32 = 0x4DA0_B18B;
const SAFE: u32 = 0x5678_D12F;
const CASE: u32 = 0x9B9C_F860;
/// `(store, kind, which, person, what)`: somebody does this to a part of a
/// store. Nobody is all right, too.
pub(super) const STORE_ACT: usize = 0x446_A780;
/// Turns a whole case into a smashed one, which may set off the alarm.
const SMASH: u32 = 0xAD3C_A73D;
/// `(store, people)`: these people rob this store now.
pub(super) const STORE_ROB: usize = 0x446_A640;
/// A part of a store by its kind and place in the list.
pub(super) const STORE_PART: usize = 0x55_D640;
const CASES: u32 = 0xB;
const SAFES: u32 = 1;
/// The stores by their numbers, 16 bytes each, and how many there are.
const STORES: usize = 0xAB7_6980;
const STORES_MANY: usize = 0xAB7_6988;
/// Of a case: 0 whole, 1 smashed, 2 nothing left in it.
const CASE_STATE: usize = 0xC0;
/// `(person, how long, whom to look at, .., ..)`.
pub(super) const HANDS_UP: usize = 0x44C_6A30;

/// Something the game can start by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Start {
    /// The same in both games.
    pub key: u64,
    pub name: u32,
    pub kind: u32,
    pub sort: u32,
    /// 1: as soon as the player is near, and asked for again and again.
    pub how: u8,
    pub place: [f32; 3],
}

/// Like the game's own look, but it also ends when there is no such thing.
unsafe fn look_up(list: usize, key: u64) -> *const u8 {
    unsafe {
        let Some((groups, first)) = groups(list) else {
            return std::ptr::null();
        };
        let mark = key as u8 & 0x7F;
        let mut at = (key as u32 >> 7) as usize & (groups - 1);
        for _ in 0..groups {
            let group = first.add(at * GROUP);
            let marks = group.cast::<[u8; 16]>().read_unaligned();
            for (i, _) in marks.iter().enumerate().filter(|m| *m.1 == mark) {
                let pair = group.add(16 + i * PAIR);
                if pair.cast::<u64>().read() == key {
                    return pair.add(8).cast::<*const u8>().read();
                }
            }
            if marks.iter().any(|m| m & FREE_PLACE != 0) {
                break;
            }
            at = (at + 1) & (groups - 1);
        }
        std::ptr::null()
    }
}

unsafe fn groups(list: usize) -> Option<(usize, *const u8)> {
    unsafe {
        let base = BASE.load(Ordering::Acquire);
        if ((base + STARTS_READY) as *const u32).read_volatile() == 0 {
            return None;
        }
        let groups = ((base + list) as *const u32).read_volatile() as usize;
        let first = ((base + list + 8) as *const *const u8).read_volatile();
        let sane = groups.is_power_of_two() && groups <= MOST_GROUPS && !first.is_null();
        sane.then_some((groups, first))
    }
}

unsafe fn start_of(key: u64) -> Option<Start> {
    unsafe {
        let what = look_up(STARTS, key);
        if what.is_null() {
            return None;
        }
        let number = |at: usize| what.add(at).cast::<u32>().read();
        let place = what.add(START_PLACE).cast::<[f32; 3]>().read();
        let good = place.iter().all(|v| v.abs() < 30_000.0);
        Some(Start {
            key,
            name: number(START_NAME),
            kind: number(START_KIND),
            sort: number(START_SORT),
            how: what.add(START_HOW).read(),
            place: if good { place } else { [0.0; 3] },
        })
    }
}

/// The one of the list that these 16 bytes name.
unsafe fn start_named(id: [u8; 16]) -> Option<Start> {
    type KeyOf = unsafe extern "system" fn(*const Id, *mut u64) -> *mut u64;
    #[repr(C, align(16))]
    struct Id([u8; 16]);
    unsafe {
        let mut key = 0;
        game::<KeyOf>(KEY_OF)(&Id(id), &mut key);
        start_of(key)
    }
}

/// Whether the game may start this now.
///
/// # Safety
/// `wish` is what the game gave the function in place of `MISSION`.
pub(super) unsafe fn may_start(wish: *const c_void) -> bool {
    if !common::sorts() || wish.is_null() {
        return true;
    }
    let start = unsafe { start_named(wish.cast::<[u8; 16]>().read_unaligned()) };
    common::may_start(start.as_ref())
}

/// What a running script is and what it was started for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Script {
    pub name: u32,
    /// The game's starter noted something of its list for it.
    pub noted: bool,
    pub start: Option<Start>,
}

/// `None` when there is no such script, or no longer.
///
/// # Safety
/// See `set_clock`.
pub(super) unsafe fn script_of(thread: u32) -> Option<Script> {
    unsafe {
        let _lock = ScriptLock::take();
        let find = game::<unsafe extern "system" fn(u32) -> *const u8>(hook_tiny::THREAD);
        let script = find(thread);
        if script.is_null() {
            return None;
        }
        let noted = script.add(FOR_WHAT).read() == 1;
        let id = script.add(WHAT_ID).cast::<[u8; 16]>().read_unaligned();
        Some(Script {
            name: script.add(hook_tiny::SCRIPT_NAME).cast::<u32>().read(),
            noted,
            start: if noted { start_named(id) } else { None },
        })
    }
}

/// What was started and is not over, of the sorts that are asked for.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn running(wanted: impl Fn(&Start) -> bool) -> Vec<Start> {
    unsafe {
        let Some((groups, first)) = groups(RUNNING) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for group in (0..groups).map(|at| first.add(at * GROUP)) {
            let marks = group.cast::<[u8; 16]>().read_unaligned();
            for (i, _) in marks.iter().enumerate().filter(|m| m.1 & FREE_PLACE == 0) {
                let key = group.add(16 + i * PAIR).cast::<u64>().read();
                out.extend(start_of(key).filter(|s| wanted(s)));
            }
        }
        out
    }
}

/// The name of the named character with this body, `None` for anybody else.
///
/// # Safety
/// `person` is a person of this frame. See `set_clock`.
pub unsafe fn name_of(person: *const u8) -> Option<u32> {
    unsafe {
        let _lock = ScriptLock::take();
        let number = person.add(0x9C).cast::<u32>().read();
        let who = game::<unsafe extern "system" fn(u32) -> *const u8>(CHARACTER_BY)(number);
        if who.is_null() {
            return None;
        }
        let what = who.add(CHARACTER_IS).cast::<*const u32>().read();
        (!what.is_null())
            .then(|| what.read())
            .filter(|name| *name != 0)
    }
}

/// Whether they are a clerk: with a name of their own, in or at a shop.
///
/// # Safety
/// `person` is a person of this frame. See `set_clock`.
pub unsafe fn serves(person: *const u8) -> bool {
    const AT_WORK: f32 = 20.0;
    unsafe {
        name_of(person).is_some_and(|name| ![JASON, LUCIA].contains(&name))
            && store_near(crate::car::place_of(&matrix(person)), AT_WORK).is_some()
    }
}

/// Whether they are in or right at a shop.
///
/// # Safety
/// `person` is a person of this frame. See `set_clock`.
pub unsafe fn shops(person: *const u8) -> bool {
    const INSIDE: f32 = 20.0;
    unsafe { store_near(crate::car::place_of(&matrix(person)), INSIDE).is_some() }
}

/// Shows somebody or not, as scripts do it. They stay where they are.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn show([a, b]: Handle, on: bool) {
    unsafe { call(SEEN, &mut [a, b, on.into(), 0]) };
}

/// Takes somebody out of the way whom the friend's game has in their place, or
/// gives them back. Not to be seen is not enough: they would still catch bullets
/// and looks, and shoot themselves.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn put_aside(who: Handle, on: bool) {
    unsafe {
        show(who, !on);
        super::protect(who, on);
        super::freeze(who, on);
        super::bump(who, !on);
        match on {
            true => super::stand_still(who),
            false => lower_hands(who),
        }
    }
}

/// Whether nothing is left to take from this body.
///
/// # Safety
/// `entity` is a living entity of this frame.
pub unsafe fn looted(entity: *const u8) -> bool {
    unsafe { entity.add(LOOTED).read() & 1 != 0 }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn set_looted([a, b]: Handle) {
    unsafe { call(SET_LOOTED, &mut [a, b, 1, 0]) };
}

/// Takes everything out of a till, the way the game's own scripts make one
/// that is empty. False when it is not there.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn empty_till(which: u32, till: u32) -> bool {
    #[repr(C, align(16))]
    struct About([u64; 16]);
    let kind = [0, 0, 0, u64::from(TILL)];
    let mut about = About([0; 16]);
    about.0[0] = kind.as_ptr() as u64;
    let to = about.0.as_mut_ptr() as u64;
    unsafe {
        if call(STORE_READ, &mut [which.into(), till.into(), to]) as u32 == 0 {
            return false;
        }
        // All, left and how many stacks; the flags behind stay as they are.
        let words = about.0.as_mut_ptr().cast::<u32>();
        for at in [2, 3, 6] {
            words.add(at).write(0);
        }
        let done = call(STORE_WRITE, &mut [which.into(), till.into(), to]) as u32 != 0;
        std::hint::black_box((&kind, &about));
        done
    }
}

/// What a store's part says of the things in it: taken, and still there.
unsafe fn in_part(which: u32, part: u32, what: u32) -> Option<[u32; 2]> {
    #[repr(C, align(16))]
    struct About([u64; 16]);
    let kind = [0, 0, 0, u64::from(what)];
    let mut about = About([0; 16]);
    about.0[0] = kind.as_ptr() as u64;
    let to = about.0.as_mut_ptr() as u64;
    let known = unsafe { call(STORE_READ, &mut [which.into(), part.into(), to]) } as u32 != 0;
    std::hint::black_box((&kind, &about));
    let word = |at: usize| (about.0[at / 8] >> (at % 8 * 8)) as u32;
    // A case tells how many things it had first, a safe what is there.
    let there = if what == CASE { 0x10 } else { 0x08 };
    known.then(|| [word(0x0C), word(there)])
}

/// A case or a safe of a store.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    /// Only of a case: 0 whole, 1 smashed, 2 nothing left in it.
    pub state: Option<i32>,
    pub taken: u32,
    pub there: u32,
}

/// The cases and the safes of a store, by their places in its lists.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn parts(store: &Store) -> [Vec<Part>; 2] {
    const MOST: u32 = 64;
    let [safes, _, cases] = store.has.map(|n| n.min(MOST));
    let part = |which: u32, kind: u32| unsafe {
        let state = (kind == CASES).then(|| case_state(store.which, which));
        let what = if kind == CASES { CASE } else { SAFE };
        let [taken, there] = in_part(store.which, which, what).unwrap_or_default();
        Part {
            state: state.flatten(),
            taken,
            there,
        }
    };
    [
        (0..cases).map(|i| part(i, CASES)).collect(),
        (0..safes).map(|i| part(i, SAFES)).collect(),
    ]
}

/// A case or a safe, null when there is no such one here.
unsafe fn part_of(store: u32, kind: u32, which: u32) -> *const u8 {
    type Find = unsafe extern "system" fn(*const u8, u32, u32) -> *const u8;
    unsafe {
        let base = BASE.load(Ordering::Acquire);
        let _lock = ScriptLock::take();
        let many = usize::from(((base + STORES_MANY) as *const u16).read());
        let list = ((base + STORES) as *const *const u8).read();
        if list.is_null() {
            return std::ptr::null();
        }
        let one = (0..many)
            .map(|i| list.add(i * 16))
            .find(|one| one.cast::<u32>().read() == store)
            .map_or(std::ptr::null(), |one| {
                one.add(8).cast::<*const u8>().read()
            });
        if one.is_null() {
            return one;
        }
        game::<Find>(STORE_PART)(one, kind, which)
    }
}

/// `None` when there is no such case here.
unsafe fn case_state(store: u32, which: u32) -> Option<i32> {
    unsafe {
        let case = part_of(store, CASES, which);
        (!case.is_null()).then(|| case.add(CASE_STATE).cast::<i32>().read())
    }
}

/// What lies in a case or a safe: the number of each thing, as `everyone` has
/// them, and whether it was taken. The first 64, a safe marks no more.
unsafe fn lying_in(part: *const u8, safe: bool) -> Vec<(u32, bool)> {
    const MOST: usize = 64;
    const THINGS: u32 = 4;
    // How many, and where: a list of things for a safe, of places for a case.
    let (many, list) = if safe { (0x10C, 0x110) } else { (0x11C, 0x120) };
    const SAFE_TAKEN: usize = 0x118;
    const THING: usize = 0x10;
    const TAKEN: usize = 0x18;
    unsafe {
        let many = (part.add(many).cast::<u32>().read() as usize).min(MOST);
        let list = part.add(list).cast::<*const u8>().read();
        if list.is_null() {
            return Vec::new();
        }
        let gone = part.add(SAFE_TAKEN).cast::<u64>().read();
        (0..many)
            .map(|i| {
                if safe {
                    let one = list.cast::<u32>().add(i).read();
                    let number = one & 0x1_FFFF | THINGS << 17 | (one >> 17 & 0x3FF) << 22;
                    return (number, gone >> i & 1 != 0);
                }
                let one = list.cast::<*const u8>().add(i).read();
                if one.is_null() {
                    return (0x1_FFFF, false);
                }
                let number = one.add(THING).cast::<u32>().read();
                (number, one.add(TAKEN).read() & 1 != 0)
            })
            .collect()
    }
}

/// Anything of the game's lists by its number, null when it is gone.
unsafe fn thing_by(number: u32) -> *const u8 {
    let (at, kind) = (number & 0x1_FFFF, (number >> 17 & 0x1F) as usize);
    // The game has no more kinds than this.
    if at == 0x1_FFFF || kind > 13 {
        return std::ptr::null();
    }
    unsafe {
        list_of(kind)
            .filter(|l| l.used(at) == Some(number >> 22))
            .map_or(std::ptr::null(), |l| l.first.add(at as usize * l.size))
    }
}

/// Which things were taken out of a case or a safe, a bit for each. `None`
/// when it is not here.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn taken_from(store: u32, safe: bool, which: u32) -> Option<u64> {
    unsafe {
        let part = part_of(store, if safe { SAFES } else { CASES }, which);
        if part.is_null() {
            return None;
        }
        let _lock = ScriptLock::take();
        let all = lying_in(part, safe);
        let taken = all.iter().enumerate().filter(|(_, one)| one.1);
        Some(taken.fold(0, |all, (i, _)| all | 1 << i))
    }
}

/// Takes one thing out of a case or a safe by nobody, the way the game does it
/// for a player: it is marked, and the alarm and the rest go on, but nobody gets
/// it. False when it did not work.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn take_from(store: u32, safe: bool, which: u32, thing: usize) -> bool {
    /// `(part, who, what, more things)`, the same place in the list of
    /// functions of both.
    type Take = unsafe extern "system" fn(*const u8, *const u8, *const u8, *const [u64; 2]);
    const TAKE: usize = 0x210;
    /// Of a case.
    const WHERE: usize = 0x2DD_F270;
    unsafe {
        let part = part_of(store, if safe { SAFES } else { CASES }, which);
        if part.is_null() {
            return false;
        }
        let one = |at: usize| lying_in(part, safe).get(at).copied();
        let Some((number, false)) = one(thing) else {
            return false;
        };
        let what = thing_by(number);
        if safe {
            mark_taken(part, thing);
            return one(thing).is_some_and(|t| t.1);
        }
        if what.is_null() || !is_intact(what) {
            return false;
        }
        let base = BASE.load(Ordering::Acquire);
        let at = part.cast::<*const u8>().read().add(TAKE);
        let at = at.cast::<usize>().read();
        // Anything else is not what was read in the game's code.
        if at != base + WHERE {
            return false;
        }
        let more = [0u64; 2];
        let whole = hook_catch::guarded(at - base, || {
            let _lock = ScriptLock::take();
            std::mem::transmute::<usize, Take>(at)(part, std::ptr::null(), what, &more);
        });
        whole && one(thing).is_some_and(|t| t.1)
    }
}

/// Marks a thing in a safe as taken, and nothing else: the game's own function
/// needs somebody who takes it. With nobody it crashed, and the game stood still.
///
/// # Safety
/// `part` is a safe of this frame that has more than `thing` things.
unsafe fn mark_taken(part: *const u8, thing: usize) {
    const SAFE_TAKEN: usize = 0x118;
    if thing < 64 {
        let gone = unsafe { &*part.add(SAFE_TAKEN).cast::<std::sync::atomic::AtomicU64>() };
        gone.fetch_or(1 << thing, Ordering::Relaxed);
    }
}

/// A thing that the friend took and that still lies there goes away.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn clear_from(store: u32, safe: bool, which: u32, thing: usize) -> bool {
    const THINGS: u8 = 4;
    unsafe {
        let part = part_of(store, if safe { SAFES } else { CASES }, which);
        if part.is_null() {
            return false;
        }
        let Some((number, true)) = lying_in(part, safe).get(thing).copied() else {
            return false;
        };
        let what = thing_by(number);
        if what.is_null() || !is_intact(what) || what.add(0x30).read() != THINGS {
            return false;
        }
        hook_catch::guarded(REMOVE_OBJECT, || {
            let _lock = ScriptLock::take();
            game::<unsafe extern "system" fn(*const u8, u8)>(REMOVE_OBJECT)(what, 0);
        })
    }
}

/// Smashes a case that is whole, by nobody. Whether it is smashed now.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn smash(store: u32, which: u32) -> bool {
    unsafe {
        if case_state(store, which) == Some(0) {
            let act = &mut [store.into(), CASES.into(), which.into(), 0, 0, SMASH.into()];
            call(STORE_ACT, act);
        }
        case_state(store, which).is_some_and(|state| state > 0)
    }
}

/// Somebody robs this store, the way the scripts say so. With nobody named
/// everyone in it would be a robber.
///
/// # Safety
/// `who` is a living player's body, the store is here. See `set_clock`.
pub unsafe fn rob(store: u32, who: Handle) {
    /// A list as the scripts have them: how many, how far from one to the next,
    /// and the first from 0x28 on.
    #[repr(C, align(16))]
    struct List([u64; 8]);
    if who == Handle::default() {
        return;
    }
    let mut list = List([0; 8]);
    (list.0[1], list.0[2]) = (1, 16);
    (list.0[5], list.0[6]) = (who[0], who[1]);
    let at = list.0.as_mut_ptr() as u64;
    unsafe { call(STORE_ROB, &mut [store.into(), at]) };
    std::hint::black_box(&list);
}

/// Whether they hold up their hands because a script told them to.
///
/// # Safety
/// `person` is a living person of this frame.
pub unsafe fn hands_up(person: *const u8) -> bool {
    /// Its number in the list of what somebody does.
    const UP: u16 = 0;
    unsafe { doing(person) }.contains(&UP)
}

/// Until told otherwise, the way the scripts of the shops do it.
///
/// # Safety
/// A living person. See `set_clock`.
pub unsafe fn raise_hands([a, b]: Handle) {
    let ever = u64::from(u32::MAX);
    unsafe { call(HANDS_UP, &mut [a, b, ever, 0, 0, ever, 0]) };
}

/// Scared by the gun of somebody, the way most scripts do it: the game then
/// shows it itself. `raise_hands` was not to be seen on a clerk at work.
///
/// # Safety
/// Two different living people. See `set_clock`.
pub unsafe fn scare([a, b]: Handle, [x, y]: Handle) {
    const HANDS: u64 = 2;
    unsafe { call(0x44C_6CE0, &mut [a, b, x, y, HANDS, 0, 0, 0, 0, 0]) };
}

/// # Safety
/// See `raise_hands`.
pub unsafe fn lower_hands([a, b]: Handle) {
    unsafe { call(CLEAR_TASKS, &mut [a, b, 0, 0]) };
}

/// Whether a script here said that it is an event.
pub fn events_run() -> bool {
    !missions().is_empty()
}

/// The weapon in somebody's hand, if it is a thing of its own.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn in_hand(person: *const u8) -> Option<Handle> {
    unsafe {
        let gun = gun(spare_handle(person)?, 0);
        (gun[0] != 0 && !object(gun).is_null()).then_some(gun)
    }
}
