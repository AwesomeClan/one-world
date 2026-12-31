//! Whether a car can be opened. The game throws dice for each car as soon as
//! somebody drives it, and each of the two games did so by itself: a car that
//! was open for one was locked for the other, who had to break the window or
//! was told that they need the key.

use super::*;
use crate::car::{LOCKED, WIRED};

/// `fn(entity id) -> part`: the doors of a car and their lock.
pub(super) const DOORS_OF: usize = 0x4EB_3780;
/// `SET_VEHICLE_DOORS_LOCKED(car, how)`.
pub(super) const SET_LOCK: usize = 0x4A9_2FE0;
const LOCK_AT: usize = 0xF4C;
/// In what the engine does: it starts only once the wires are joined.
const NEEDS_WIRES: u32 = 0x2000;
const WHICH_BIT: u32 = 13;
/// What the game calls when one of those changes, and with what.
const TELLS: usize = 0x30;
const TELLS_WHOM: usize = 0x18;
const TELLS_TOO: usize = 0x28;
/// Of the game's locks these keep nobody out: open, never locked, only for who
/// sits in it already, only the doors shut, no passengers, and each door by
/// itself.
const OPEN: [u8; 6] = [0, 1, 4, 6, 9, 11];
const UNLOCKED: u64 = 1;

unsafe fn engine_of(vehicle: *const u8) -> *mut u8 {
    unsafe {
        let number = vehicle.add(0x9C).cast::<u32>().read();
        game::<unsafe extern "system" fn(u32) -> *mut u8>(ENGINE_OF)(number)
    }
}

/// How it is locked, 0 when anybody can open it, and whether it has to be
/// started by its wires.
///
/// # Safety
/// `vehicle` is a living car of this frame. See `set_clock`.
pub unsafe fn locks(vehicle: *const u8) -> u8 {
    unsafe {
        let _lock = ScriptLock::take();
        let number = vehicle.add(0x9C).cast::<u32>().read();
        let doors = game::<unsafe extern "system" fn(u32) -> *const u8>(DOORS_OF)(number);
        if doors.is_null() {
            return 0;
        }
        let how = doors.add(LOCK_AT).cast::<u32>().read();
        let how = u8::try_from(how).unwrap_or(0) & LOCKED;
        let how = if OPEN.contains(&how) { 0 } else { how };
        let engine = engine_of(vehicle);
        let wires =
            !engine.is_null() && engine.add(0x10).cast::<u32>().read_unaligned() & NEEDS_WIRES != 0;
        how | if wires { WIRED } else { 0 }
    }
}

/// # Safety
/// `vehicle` is the living car of this frame that the handle stands for. See
/// `set_clock`.
pub unsafe fn set_locks([a, b]: Handle, vehicle: *const u8, to: u8) {
    unsafe {
        let now = locks(vehicle);
        if now & LOCKED != to & LOCKED {
            let how = match to & LOCKED {
                0 => UNLOCKED,
                how => how.into(),
            };
            call(SET_LOCK, &mut [a, b, how]);
        }
        let _lock = ScriptLock::take();
        let engine = engine_of(vehicle);
        if engine.is_null() {
            return;
        }
        // After the lock: some of those ask for the wires by themselves.
        let does = engine.add(0x10).cast::<u32>();
        let was = does.read_unaligned();
        let wires = to & WIRED != 0;
        if (was & NEEDS_WIRES != 0) == wires {
            return;
        }
        does.write_unaligned(was ^ NEEDS_WIRES);
        let word = |at: usize| engine.add(at).cast::<usize>().read();
        if (word(TELLS_WHOM) != 0 || word(TELLS_TOO) != 0) && word(TELLS) != 0 {
            type Tells = unsafe extern "system" fn(*mut u8, u32);
            std::mem::transmute::<usize, Tells>(word(TELLS))(engine.add(TELLS_WHOM), WHICH_BIT);
        }
    }
}

/// `fn(car) -> bool`: whether its alarm wails.
pub(super) const WAILS: usize = 0x4EC_33C0;
/// `SET_VEHICLE_ALARM(car, on)`: whether it has one at all.
pub(super) const HAS_ALARM: usize = 0x4A9_1BA0;
/// `fn(car, thousandths of a second, starts a little later, ..)`: the game's
/// own list of alarms to set off, which it goes through in each frame.
pub(super) const SET_OFF: usize = 0x570_DE40;
/// `fn(car, says so)`: no longer.
pub(super) const SILENCE: usize = 0x1A5_7870;

/// # Safety
/// `vehicle` is a living car of this frame. See `set_clock`.
pub unsafe fn wails(vehicle: *const u8) -> bool {
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(*const u8) -> u8>(WAILS)(vehicle) != 0
    }
}

/// Sets the alarm of a car off, or ends it.
///
/// # Safety
/// See `set_locks`.
pub unsafe fn wail([a, b]: Handle, vehicle: *const u8, on: bool) {
    /// The game's own are never longer. The other game says when it is over.
    const LONGEST: u32 = 45_000;
    unsafe {
        if on {
            // The game takes the alarm away from a car once it was over.
            call(HAS_ALARM, &mut [a, b, 1]);
        }
        let _lock = ScriptLock::take();
        if on {
            type SetOff = unsafe extern "system" fn(*const u8, u32, u8, u8);
            game::<SetOff>(SET_OFF)(vehicle, LONGEST, 0, 0);
        } else {
            game::<unsafe extern "system" fn(*const u8, u8)>(SILENCE)(vehicle, 1);
        }
    }
}

/// `SET_VEHICLE_HAS_BEEN_OWNED_BY_PLAYER(car, on)`.
pub(super) const OWNED: usize = 0x4A9_35A0;
/// `BRING_VEHICLE_TO_HALT(car, metres, seconds, .., ..)`, and no longer.
pub(super) const HALT: usize = 0x4A7_F340;
pub(super) const NO_HALT: usize = 0x4A9_58C0;

/// One of the two had it before: it is open for both, and getting in is no theft
/// that somebody calls the police for.
///
/// # Safety
/// See `set_locks`.
pub unsafe fn for_both([a, b]: Handle, vehicle: *const u8) {
    unsafe {
        set_locks([a, b], vehicle, 0);
        call(OWNED, &mut [a, b, 1]);
    }
}

/// Its driver keeps it where it is for so many seconds, or does as they like.
///
/// # Safety
/// The car is alive in this frame. See `set_clock`.
pub unsafe fn halt([a, b]: Handle, seconds: Option<u8>) {
    /// Metres it may still roll: they come to it on foot, so it is slow.
    const ROLLS: f32 = 3.0;
    unsafe {
        match seconds {
            Some(s) => call(HALT, &mut [a, b, ROLLS.to_bits().into(), s.into(), 0, 0]),
            None => call(NO_HALT, &mut [a, b]),
        };
    }
}

/// The game switches the brake lamps by the pedal, and nobody presses one in a
/// copy: they went out as soon as they were lit. With this mark it leaves them
/// to us. It takes the mark away itself half a second after it switched them.
const LAMP_MARKS: usize = 0x62;
const BRAKES_LEFT: u8 = 2;

/// # Safety
/// `vehicle` is a living car of this frame. See `set_clock`.
pub unsafe fn brake_lamps_by_us(vehicle: *const u8, by_us: bool) {
    unsafe {
        let _lock = ScriptLock::take();
        let all = lamps_of(vehicle);
        if all.is_null() {
            return;
        }
        let marks = all.add(LAMP_MARKS);
        let was = marks.read();
        let is = if by_us {
            was | BRAKES_LEFT
        } else {
            was & !BRAKES_LEFT
        };
        if is != was {
            marks.write(is);
        }
    }
}
