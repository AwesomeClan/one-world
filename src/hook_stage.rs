//! Which things in the world the missions put there: the game notes for each
//! which script it belongs to.

use super::*;
use crate::car::{place_of, turn_of};

/// In what a thread has, see `hook_tiny::THREAD`: what the game knows a script
/// by when it asks whose a thing is (`DOES_ENTITY_BELONG_TO_THIS_SCRIPT`).
const OWNER: usize = 0x378;
/// In the list of functions of the part of a thing that says so.
const WHOSE: usize = 0x38;
const THINGS: usize = 4;

/// A thing of a mission as it stands here now.
pub struct Found {
    /// The game's number for it, which no other one gets for long.
    pub number: u32,
    pub at: *const u8,
    pub handle: Handle,
    pub model: u64,
    pub place: [f32; 3],
    pub turn: [f32; 4],
    /// The car it is fastened to, null for none.
    pub on: *const u8,
    /// Somebody can lift it, and carry it this way. 0 for no.
    pub carry: u32,
}

unsafe fn owner(entity: *const u8) -> usize {
    type Find = unsafe extern "system" fn(*const u8, u32) -> *const u8;
    type Whose = unsafe extern "system" fn(*const u8) -> usize;
    unsafe {
        let kind = (BASE.load(Ordering::Acquire) + SCRIPT_PART_KIND) as *const u32;
        let part = game::<Find>(SCRIPT_PART)(entity.add(0x10), kind.read());
        if part.is_null() {
            return 0;
        }
        let part = part.add(8);
        let list = part.cast::<*const Whose>().read();
        list.byte_add(WHOSE).read()(part)
    }
}

/// What the missions that run are known by, see `owner`.
unsafe fn mission_owners() -> Vec<usize> {
    type Thread = unsafe extern "system" fn(u32) -> *const u8;
    let threads: Vec<u32> = missions()
        .iter()
        .filter(|k| k.is_mission())
        .map(|k| k.thread)
        .collect();
    unsafe {
        let _lock = ScriptLock::take();
        threads
            .into_iter()
            .map(|t| game::<Thread>(hook_tiny::THREAD)(t))
            .filter(|t| !t.is_null())
            .map(|t| t.add(OWNER).cast::<usize>().read())
            .filter(|o| *o != 0)
            .collect()
    }
}

/// Whether one of the missions that run put this there.
///
/// # Safety
/// `thing` is a living thing of this frame. See `set_clock`.
pub unsafe fn of_mission(thing: *const u8) -> bool {
    unsafe {
        let owners = mission_owners();
        let _lock = ScriptLock::take();
        !owners.is_empty() && owners.contains(&owner(thing))
    }
}

/// The car that something sticks to, `None` when it does not.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn car_under(thing: Handle) -> Option<*const u8> {
    type Holder = unsafe extern "system" fn(u32) -> *const u8;
    unsafe {
        let thing = object(thing);
        if thing.is_null() {
            return None;
        }
        let _lock = ScriptLock::take();
        let on = game::<Holder>(FASTENED)(number_of(thing));
        let car = !on.is_null() && crate::crowd::is_car(number_of(on));
        car.then_some(on)
    }
}

/// All visible ones of the missions that run, and how many near ones other
/// scripts have. `known` are told already: they stay when a mission no longer
/// cares for them. `None` when there is nothing to look for.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn mission_things(
    near: impl Fn([f32; 3]) -> bool,
    known: &[u32],
) -> Option<(Vec<Found>, usize)> {
    type Holder = unsafe extern "system" fn(u32) -> *const u8;
    unsafe {
        let owners = mission_owners();
        let _lock = ScriptLock::take();
        if owners.is_empty() && known.is_empty() {
            return None;
        }
        let (mut out, mut others) = (Vec::new(), 0);
        for (number, thing) in everyone(THINGS) {
            let its = matrix(thing);
            if !visible(thing) || !near(place_of(&its)) {
                continue;
            }
            match owner(thing) {
                _ if known.contains(&number) => {}
                0 => continue,
                who if !owners.contains(&who) => {
                    others += 1;
                    continue;
                }
                _ => {}
            }
            let on = game::<Holder>(FASTENED)(number);
            let kind = match on.is_null() {
                true => 0,
                false => on.add(0x9C).cast::<u32>().read(),
            };
            // What somebody has on them is told with them.
            if crate::crowd::is_person(kind) {
                continue;
            }
            let model = entity_model(thing);
            if model == 0 {
                continue;
            }
            out.push(Found {
                number,
                at: thing,
                handle: handle(thing),
                model,
                place: place_of(&its),
                turn: turn_of(&its),
                on: match crate::crowd::is_car(kind) {
                    true => on,
                    false => std::ptr::null(),
                },
                carry: match on.is_null() {
                    true => carry_way(thing),
                    false => 0,
                },
            });
        }
        Some((out, others))
    }
}

/// One of this game's own that stands there already, none of `not`.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn same_there(
    model: u64,
    place: [f32; 3],
    reach: f32,
    not: &[*const u8],
) -> Option<*const u8> {
    unsafe {
        let _lock = ScriptLock::take();
        let all = everyone(THINGS).into_iter().map(|t| t.1);
        all.filter(|t| visible(*t) && !not.contains(t))
            .map(|t| (apart(place_of(&matrix(t)), place), t))
            .filter(|t| t.0 < reach && entity_model(t.1) == model)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|t| t.1)
    }
}
