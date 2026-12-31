//! What people have on them that is no gun of theirs: a phone, a cup, a bag, an
//! open parachute. The game fastens a thing to the person or, for a parachute,
//! the person to the thing.

use super::*;
use crate::car::place_of;
use std::collections::HashMap;

/// `fn(person)`: how far their parachute is, `NO_CHUTE` for none.
pub(super) const CHUTE: usize = 0x214_5540;
const NO_CHUTE: u32 = u32::MAX;
const THINGS: usize = 4;
/// An open parachute is that far above whoever hangs on it.
const REACH: f32 = 12.0;

/// What a thing is fastened to, null for nothing.
///
/// # Safety
/// `entity` is a living one of this frame. See `set_clock`.
unsafe fn holder(entity: *const u8) -> *const u8 {
    type Find = unsafe extern "system" fn(u32) -> *const u8;
    unsafe { game::<Find>(FASTENED)(entity.add(0x9C).cast::<u32>().read()) }
}

unsafe fn kind(entity: *const u8) -> usize {
    (unsafe { entity.add(0x9C).cast::<u32>().read() } >> 17 & 31) as usize
}

/// The visible things fastened to somebody, by whom they are fastened to.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn on_people(near: impl Fn([f32; 3]) -> bool) -> HashMap<usize, Vec<*const u8>> {
    let mut out: HashMap<usize, Vec<*const u8>> = HashMap::new();
    unsafe {
        let _lock = ScriptLock::take();
        for (_, thing) in everyone(THINGS) {
            if !visible(thing) || !near(place_of(&matrix(thing))) {
                continue;
            }
            let who = holder(thing);
            if !who.is_null() && crate::crowd::is_person(who.add(0x9C).cast::<u32>().read()) {
                out.entry(who as usize).or_default().push(thing);
            }
        }
    }
    out
}

/// Somebody has their parachute out.
///
/// # Safety
/// `person` is a living one of this frame. See `set_clock`.
pub(super) unsafe fn hangs(person: *const u8) -> bool {
    type Asks = unsafe extern "system" fn(*const u8) -> u32;
    unsafe {
        let _lock = ScriptLock::take();
        game::<Asks>(CHUTE)(person) != NO_CHUTE
    }
}

/// The same for our own body, and the parachute we hang on.
///
/// # Safety
/// `me` is a living person of this frame. See `set_clock`.
pub unsafe fn on_us(me: *const u8) -> Vec<Handle> {
    type Asks = unsafe extern "system" fn(*const u8) -> u32;
    static SAID: Mutex<u32> = Mutex::new(NO_CHUTE);
    unsafe {
        let _lock = ScriptLock::take();
        let here = place_of(&matrix(me));
        let on = on_people(|p| apart(p, here) < REACH);
        let mut all = on.get(&(me as usize)).cloned().unwrap_or_default();
        let chute = game::<Asks>(CHUTE)(me);
        if chute != NO_CHUTE {
            let over = holder(me);
            if !over.is_null() && kind(over) == THINGS && visible(over) {
                all.push(over);
            }
        }
        if std::mem::replace(
            &mut *SAID.lock().unwrap_or_else(PoisonError::into_inner),
            chute,
        ) != chute
        {
            let models: Vec<_> = all.iter().map(|t| model(handle(*t))).collect();
            crate::say(&format!(
                "things: our parachute is at {}, on us {models:x?}",
                chute as i32
            ));
        }
        all.into_iter().map(|t| handle(t)).collect()
    }
}
