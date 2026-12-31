//! What is fitted to a car now. `hook::look` is what a car was made from; a
//! shop changes something else: a list of parts by name, and a new paint is one
//! of them.

use super::*;
use crate::fits::Fit;

/// `fn(car, name)`, both as scripts call them: fits a part of that name in
/// place of the one it replaces, and takes one off.
pub(super) const FIT: usize = 0x4A7_E390;
pub(super) const TAKE_OFF: usize = 0x4A8_CF40;
/// In the car's part `PAINT_OF`: how many and where the list is, and the two
/// lists of what is still to come on and off, each with its count.
const COUNT: usize = 0x304;
const LIST: usize = 0x308;
const ON_THE_WAY: [usize; 2] = [0x288, 0x290];
const HOW_MANY: usize = 0xC;
const NAME: usize = 0x20;

/// The names in order, `None` when that can't be said now.
///
/// # Safety
/// `vehicle` is a living car of this frame. See `set_clock`.
pub unsafe fn fitted(vehicle: *const u8) -> Option<Vec<u32>> {
    type Find = unsafe extern "system" fn(u32) -> *const u8;
    unsafe {
        let id = vehicle.add(0x9C).cast::<u32>().read();
        if !crate::crowd::is_car(id) {
            return None;
        }
        let _lock = ScriptLock::take();
        let part = game::<Find>(PAINT_OF)(id);
        if (part as usize) < 0x1_0000 {
            return None;
        }
        let waits = |at: usize| {
            let list = part.add(at).cast::<*const u8>().read();
            !list.is_null() && list.add(HOW_MANY).cast::<u32>().read() != 0
        };
        if ON_THE_WAY.into_iter().any(waits) {
            return None;
        }
        let count = part.add(COUNT).cast::<u32>().read() as usize;
        let list = part.add(LIST).cast::<*const *const u8>().read();
        if count == 0 || list.is_null() {
            return None;
        }
        if count > crate::wire::MOST_FITTED {
            // Once for each car, not every time it is looked at.
            static SAID: AtomicU32 = AtomicU32::new(0);
            if SAID.swap(id, Ordering::Relaxed) != id {
                crate::say(&format!("cars: {id:x} has {count} parts, too many to tell"));
            }
            return None;
        }
        let one = |i: usize| {
            let what = list.add(i).read();
            (!what.is_null()).then(|| what.add(NAME).cast::<u32>().read())
        };
        let mut all = (0..count).map(one).collect::<Option<Vec<u32>>>()?;
        all.retain(|n| *n != 0);
        all.sort_unstable();
        all.dedup();
        Some(all)
    }
}

/// What has to come on and what off to make the one the other.
pub fn news(from: &[u32], to: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let not = |a: &[u32], b: &[u32]| a.iter().filter(|n| !b.contains(n)).copied().collect();
    (not(to, from), not(from, to))
}

/// Makes a car as it is told. False when nothing was to do.
///
/// # Safety
/// See `fitted`.
pub unsafe fn fit([a, b]: Handle, vehicle: *const u8, to: &Fit) -> bool {
    let Some(now) = (unsafe { fitted(vehicle) }) else {
        return false;
    };
    let (on, off) = if to.all {
        news(&now, &to.on)
    } else {
        // Only what they changed: of the rest theirs knows nothing.
        let here = |n: &u32| now.contains(n);
        (
            to.on.iter().filter(|n| !here(n)).copied().collect(),
            to.off.iter().filter(|n| here(n)).copied().collect(),
        )
    };
    if on.is_empty() && off.is_empty() {
        return false;
    }
    crate::say(&format!(
        "cars: {:x} gets {on:x?} and loses {off:x?}, as {}",
        to.car,
        if to.all {
            "the friend's real one is"
        } else {
            "the friend changed it"
        }
    ));
    unsafe {
        for name in off {
            call(TAKE_OFF, &mut [a, b, name.into()]);
        }
        for name in on {
            call(FIT, &mut [a, b, name.into()]);
        }
    }
    true
}
