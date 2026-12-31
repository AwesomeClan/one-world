//! What a shot needs besides its line: whether it was a silent one and by what,
//! and for a shot that is shown again the gun it comes from, so that it flashes
//! and smokes there.
//!
//! The game shows a shot of ours with a weapon it makes for just that shot
//! (0x3EB3A90). That one has a name only: nothing fitted to it, and no thing in
//! the world. Both are put in while our own shot runs on this thread.

use super::*;

/// `fn(wish, null) -> weapon`: makes one from what the wish says.
pub(super) const MAKE_WEAPON: usize = 0x101_70E0;
pub(super) const MAKE_WEAPON_BEGIN: usize = 7;
/// `fn(weapon, shot)`: flash, smoke and the empty case.
pub(super) const FLASH: usize = 0x117_E460;
pub(super) const FLASH_BEGIN: usize = 5;
/// `fn(weapon)`: looks up which of the thing's bones those come from.
pub(super) const FLASH_BONES: usize = 0x12E_10D0;
/// `fn(out, name)`: what can be fitted to a weapon, by its name.
pub(super) const FITTING: usize = 0x4B_F860;
/// `fn(count, list, name) -> part`: something a weapon can do.
pub(super) const ABLE: usize = 0x505_0850;
/// `fn(gun, on)`, for one frame.
pub(super) const LIGHT: usize = 0x4C1_6DA0;

pub(super) static OWN_MAKE_WEAPON: AtomicUsize = AtomicUsize::new(0);
pub(super) static OWN_FLASH: AtomicUsize = AtomicUsize::new(0);

/// Of a weapon: its kind, what is fitted to it, the thing it is in the world,
/// and whether people do not hear it.
const KIND: usize = 0x28;
const MODE: usize = 0x14;
const FITTED: usize = 0x44;
const THING: usize = 0x340;
const SILENT: usize = 0x11C8;
const SILENT_BIT: u8 = 8;
const NAME: usize = 0x20;
/// What a fitting changes, by name: this is the sound of a shot.
const OTHER_SOUND: u32 = 0xBB6D_65DE;
const FLASHLIGHT: u32 = 0x0A37_0096;
const MOST: usize = 40;

/// In `Shot::quiet`: silent, and nothing on the gun that makes it so.
pub const BY_ITSELF: u32 = 1;

#[derive(Clone, Copy)]
struct Again {
    quiet: u32,
    gun: *mut u8,
}

thread_local! {
    /// The shot that is shown again now.
    static AGAIN: Cell<Option<Again>> = const { Cell::new(None) };
}

/// `act` with what `make_weapon` and `flash` need. `gun` is a living thing of
/// this frame or null.
pub(super) fn again<T>(quiet: u32, gun: *const u8, act: impl FnOnce() -> T) -> T {
    let gun = gun.cast_mut();
    AGAIN.set(Some(Again { quiet, gun }));
    let out = act();
    AGAIN.set(None);
    out
}

/// Whether what it fires is a thing that flies, like a rocket: that one is
/// shown as a thing and its explosion is told, so its shot is not one more.
/// Asked the way the game does (0xE0A130).
pub(super) unsafe fn flies(weapon: *const u8) -> bool {
    unsafe {
        let ptr = |of: *const u8, at: usize| of.add(at).cast::<*const u8>().read();
        let kind = ptr(weapon, KIND);
        let all = if kind.is_null() {
            return false;
        } else {
            ptr(kind, 0x28)
        };
        if all.is_null() {
            return false;
        }
        let mode = weapon.add(MODE).cast::<u32>().read();
        let mut how = 0;
        if mode != u32::MAX && mode < all.add(0x118).cast::<u16>().read().into() {
            let one = ptr(ptr(all, 0x110), mode as usize * 8);
            if !one.is_null() {
                how = ptr(one, 0x10).add(0xE0).cast::<u32>().read();
            }
        }
        if how == 0 {
            how = ptr(all, 0x10).add(0x28).cast::<u32>().read();
        }
        matches!(how, 1 | 3)
    }
}

/// 0 for a loud one, `BY_ITSELF`, or the name of what makes it silent.
pub(super) unsafe fn quiet(weapon: *const u8) -> u32 {
    unsafe {
        if weapon.add(SILENT).read() & SILENT_BIT == 0 {
            return 0;
        }
        let count = weapon.add(FITTED).cast::<u32>().read() as usize;
        let list = weapon.add(FITTED + 4).cast::<*const *const u8>().read();
        for i in (0..count.min(MOST)).filter(|_| !list.is_null()) {
            let part = list.add(i).read();
            if part.is_null() {
                continue;
            }
            let what = part.add(0x10).cast::<*const u8>().read();
            if what.is_null() {
                continue;
            }
            let changes = what.add(0x14).cast::<u32>().read() as usize;
            let all = what.add(0x18).cast::<*const *const u8>().read();
            let sounds = |i: usize| {
                let one = all.add(i).read();
                !one.is_null() && one.add(8).cast::<u32>().read() == OTHER_SOUND
            };
            if !all.is_null() && (0..changes.min(64)).any(sounds) {
                return part.add(NAME).cast::<u32>().read().max(BY_ITSELF);
            }
        }
        BY_ITSELF
    }
}

/// In place of `MAKE_WEAPON`.
pub(super) unsafe extern "system" fn make_weapon(wish: *mut u8, other: usize) -> *mut u8 {
    type Own = unsafe extern "system" fn(*mut u8, usize) -> *mut u8;
    const COUNT: usize = 0x1C;
    const LIST: usize = 0x20;
    let own = OWN_MAKE_WEAPON.load(Ordering::Acquire);
    let quiet = AGAIN.get().map_or(0, |a| a.quiet);
    unsafe {
        let count = wish.add(COUNT).cast::<u32>();
        if quiet > BY_ITSELF && count.read() == 0 {
            let mut fitting = 0u64;
            game::<unsafe extern "system" fn(*mut u64, u32)>(FITTING)(&mut fitting, quiet);
            if fitting != 0 {
                wish.add(LIST).cast::<u64>().write(fitting);
                count.write(1);
            }
        }
        let made = std::mem::transmute::<usize, Own>(own)(wish, other);
        if quiet != 0 && !made.is_null() {
            let silent = made.add(SILENT);
            silent.write(silent.read() | SILENT_BIT);
        }
        made
    }
}

/// In place of `FLASH`.
pub(super) unsafe extern "system" fn flash(weapon: *mut u8, shot: *mut u8) {
    type Own = unsafe extern "system" fn(*mut u8, *mut u8);
    let own = OWN_FLASH.load(Ordering::Acquire);
    let gun = AGAIN.get().map_or(std::ptr::null_mut(), |a| a.gun);
    unsafe {
        let own = std::mem::transmute::<usize, Own>(own);
        let thing = weapon.add(THING).cast::<*mut u8>();
        if gun.is_null() || !thing.read().is_null() {
            return own(weapon, shot);
        }
        thing.write(gun);
        game::<unsafe extern "system" fn(*mut u8)>(FLASH_BONES)(weapon);
        own(weapon, shot);
        // The weapon is gone after this shot and must not take the thing along.
        thing.write(std::ptr::null_mut());
    }
}

/// The weapon that a thing is, null for other things.
unsafe fn weapon_of(gun: Handle) -> *const u8 {
    unsafe {
        let thing = object(gun);
        if thing.is_null() {
            return thing;
        }
        let number = thing.add(0x9C).cast::<u32>().read();
        game::<unsafe extern "system" fn(u32) -> *const u8>(WEAPON)(number)
    }
}

/// Whether the light on a gun is on.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn is_lit(gun: Handle) -> bool {
    type Able = unsafe extern "system" fn(u32, *const u8, u32) -> *const u8;
    unsafe {
        let _lock = ScriptLock::take();
        let weapon = weapon_of(gun);
        if weapon.is_null() {
            return false;
        }
        let count = weapon.add(0x754).cast::<u32>().read();
        let list = weapon.add(0x758).cast::<*const u8>().read();
        if count == 0 || count > MOST as u32 || list.is_null() {
            return false;
        }
        let light = game::<Able>(ABLE)(count, list, FLASHLIGHT);
        !light.is_null() && light.add(0x2C).read() & 4 != 0
    }
}

/// Turns the light on a real weapon on, for this frame.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn light([a, b]: Handle) {
    unsafe { call(LIGHT, &mut [a, b, 1]) };
}
