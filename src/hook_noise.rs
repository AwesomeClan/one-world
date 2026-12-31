//! Fires on the ground and the sounds scripts play, like the alarm of a bank.

use super::*;
use crate::noise::Sound;

/// The fires: where the list is, its marks for places in use, and how many
/// places; how long one is and where it says that it burns. The second list is
/// for what burns itself.
struct Fires {
    list: usize,
    used: usize,
    count: usize,
    size: usize,
    burns: Option<usize>,
}
const FIRES: [Fires; 2] = [
    Fires {
        list: 0xAB8_3ED0,
        used: 0xAB8_3ED8,
        count: 0xAB8_3EF0,
        size: 0x250,
        burns: Some(0x124),
    },
    Fires {
        list: 0xAB8_3F00,
        used: 0xAB8_3F08,
        count: 0xAB8_3F20,
        size: 0x130,
        burns: None,
    },
];
const FIRE_PLACE: usize = 0x20;
/// More than the game ever has.
const MOST_FIRES: usize = 4096;
/// `fn(how)`: a new fire. The scripts' own way to it needs a script.
pub(super) const NEW_FIRE: usize = 0x3A1_1DD0;
/// `STOP_FIRE_IN_RANGE`: the place, metres.
pub(super) const NO_FIRE: usize = 0x3C1_74E0;

/// The sounds: where the list is, how many and how long; in each its name, the
/// set it is from with that one's name, and how it plays.
const SOUNDS: usize = 0xAA4_E820;
const SOUND: usize = 0xA0;
const MOST_SOUNDS: usize = 100;
const SOUND_NAME: usize = 0x10;
const SOUND_SET: usize = 0x18;
const SOUND_HOW: usize = 0x40;
/// `fn(number) -> bool`, as scripts ask it (0x4BF2080): whether it plays now.
/// Its marks in the list stay after the end, until the script gives it back.
pub(super) const PLAYS: usize = 0x4C0_E980;
/// Of how it plays: at a place, on something, or for the player alone.
const AT_PLACE: u32 = 0;
const ON_ENTITY: u32 = 1;
/// `fn(name, how) -> number` of a set of sounds, asked for; `fn(number)` helps
/// it to load; `fn(number) -> bool` whether it has.
pub(super) const GET_SET: usize = 0x4C0_EA10;
pub(super) const LOAD_SET: usize = 0x5E9_0050;
pub(super) const HAS_SET: usize = 0x5E9_0090;
pub(super) const END_SET: usize = 0x214_6870;
/// `fn(set, name, first) -> number`, `fn(number, how)`, `fn(number, fade)` and
/// `fn(number)`: a sound made, played, stopped and given back.
pub(super) const NEW_SOUND: usize = 0x4C0_E9C0;
pub(super) const PLAY_SOUND: usize = 0x586_24F0;
pub(super) const STOP_SOUND: usize = 0x4C0_E790;
pub(super) const END_SOUND: usize = 0x5E9_0000;

/// One that plays: its place in the game's list, and what it is on, null for a
/// place.
pub struct Sounding {
    pub at: u32,
    pub sound: Sound,
    pub on: *const u8,
}

fn word(at: usize) -> usize {
    unsafe { ((BASE.load(Ordering::Acquire) + at) as *const usize).read() }
}

/// Where it burns here, and whether that is on the ground: what burns itself,
/// like a car, is told in another way.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn fires(near: impl Fn([f32; 3]) -> bool) -> Vec<([f32; 3], bool)> {
    let mut out = Vec::new();
    let _lock = unsafe { ScriptLock::take() };
    for fires in &FIRES {
        let (list, used) = (word(fires.list), word(fires.used));
        let count = word(fires.count);
        if list == 0 || used == 0 || count > MOST_FIRES {
            continue;
        }
        for i in 0..count {
            unsafe {
                let marks = (used as *const u32).add(i / 32).read();
                let fire = (list as *const u8).add(i * fires.size);
                if marks >> (i % 32) & 1 == 0
                    || fires.burns.is_some_and(|at| fire.add(at).read() & 1 == 0)
                {
                    continue;
                }
                let place = fire.add(FIRE_PLACE).cast::<[f32; 3]>().read();
                if place.iter().all(|v| v.is_finite()) && near(place) {
                    out.push((place, fires.burns.is_some()));
                }
            }
        }
    }
    out
}

/// Lights one, the way the game's scripts do: how long and how large are theirs.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn light(place: [f32; 3]) -> bool {
    #[repr(C, align(16))]
    struct How {
        place: [f32; 4],
        on: usize,
        kind: i32,
        first: [f32; 2],
        seconds: f32,
        weapon: u32,
        rest: f32,
        size: f32,
        flags: u32,
    }
    const _: () = assert!(std::mem::offset_of!(How, flags) == 0x34);
    let [x, y, z] = place;
    let mut how = How {
        place: [x, y, z, 0.0],
        on: 0,
        kind: -1,
        first: [0.0, 1.0],
        seconds: 60.0,
        weapon: 0,
        rest: -1.0,
        size: 5.0,
        flags: 0,
    };
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(*mut How) -> i32>(NEW_FIRE)(&mut how) != -1
    }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn put_out([x, y, z]: [f32; 3], round: f32) {
    let [x, y, z, round] = [x, y, z, round].map(|v| u64::from(v.to_bits()));
    unsafe { call(NO_FIRE, &mut [x | y << 32, z, round]) };
}

/// What scripts play in the world here.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn sounds() -> Vec<Sounding> {
    let mut out = Vec::new();
    unsafe {
        let _lock = ScriptLock::take();
        let first = (BASE.load(Ordering::Acquire) + SOUNDS) as *const u8;
        for i in 0..MOST_SOUNDS {
            let one = first.add(i * SOUND);
            let name = one.add(SOUND_NAME).cast::<u32>().read();
            let set = one.add(SOUND_SET).cast::<*const u8>().read();
            if name == 0
                || set.is_null()
                || game::<unsafe extern "system" fn(u32) -> u8>(PLAYS)(i as u32) == 0
            {
                continue;
            }
            let how = one.add(SOUND_HOW);
            let word = |at: usize| how.add(at).cast::<u32>().read();
            let on = how.add(8).cast::<*const u8>().read();
            let (place, on) = match word(0) {
                AT_PLACE => (how.add(0x10).cast::<[f32; 3]>().read(), std::ptr::null()),
                ON_ENTITY if !on.is_null() => (crate::car::place_of(&matrix(on)), on),
                _ => continue,
            };
            let sound = Sound {
                set: set.add(SOUND_NAME).cast::<u32>().read(),
                name,
                source: word(4),
                place,
                on: 0,
                ways: [
                    how.add(0x21).read(),
                    how.add(0x22).read(),
                    how.add(0x28).read(),
                ],
                more: word(0x24),
            };
            if sound.set != 0 && place.iter().all(|v| v.is_finite()) {
                let at = i as u32;
                out.push(Sounding { at, sound, on });
            }
        }
    }
    out
}

/// Asks for a set of sounds; `None` when no more fit.
///
/// # Safety
/// See `set_clock`. Give it back with `end_set`.
pub unsafe fn get_set(name: u32) -> Option<u32> {
    unsafe {
        let _lock = ScriptLock::take();
        let set = game::<unsafe extern "system" fn(u32, u32) -> u32>(GET_SET)(name, 0);
        (set < 40).then_some(set)
    }
}

/// Whether it can be played.
///
/// # Safety
/// `set` is from `get_set`.
pub unsafe fn has_set(set: u32) -> bool {
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(u32)>(LOAD_SET)(set);
        game::<unsafe extern "system" fn(u32) -> u8>(HAS_SET)(set) != 0
    }
}

/// # Safety
/// `set` is from `get_set`.
pub unsafe fn end_set(set: u32) {
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(u32)>(END_SET)(set);
    }
}

/// Plays one in the world. `on` is what it is on, null for a place.
///
/// # Safety
/// `set` is from `get_set` and there. See `set_clock`.
pub unsafe fn play(set: u32, sound: &Sound, on: *const u8) -> Option<u32> {
    type New = unsafe extern "system" fn(u32, u32, *const *const u8) -> u32;
    type Play = unsafe extern "system" fn(u32, *const *const u8);
    /// As a script's own object: what counts begins after the first word. The
    /// game reads the place in it 16 bytes at once, which crashes unless that
    /// beginning lies on a multiple of 16.
    #[repr(C, align(16))]
    struct Object {
        before: [u8; 8],
        own: [u8; 0x60],
    }
    const _: () = assert!((std::mem::offset_of!(Object, own) + 8).is_multiple_of(16));
    const EMPTY: Object = Object {
        before: [0; 8],
        own: [0; 0x60],
    };
    let mut first = EMPTY;
    let mut how = EMPTY;
    let mut put = |at: usize, bytes: &[u8]| how.own[at..at + bytes.len()].copy_from_slice(bytes);
    let kind = if on.is_null() { AT_PLACE } else { ON_ENTITY };
    put(0x08, &sound.source.to_le_bytes());
    if !on.is_null() {
        let [a, b] = unsafe { handle(on) };
        put(0x0C, &a.to_le_bytes());
        put(0x14, &b.to_le_bytes());
    }
    for (i, v) in sound.place.iter().enumerate() {
        put(0x28 + i * 4, &v.to_le_bytes());
    }
    put(0x38, &[sound.ways[1]]);
    put(0x3C, &sound.more.to_le_bytes());
    put(0x40, &[sound.ways[0]]);
    put(0x44, &kind.to_le_bytes());
    put(0x48, &[sound.ways[2]]);
    // One of its own, not another player's of the same name.
    first.own[0x18..0x1C].copy_from_slice(&2u32.to_le_bytes());
    unsafe {
        let _lock = ScriptLock::take();
        let made = game::<New>(NEW_SOUND)(set, sound.name, &first.own.as_ptr());
        if made as usize >= MOST_SOUNDS {
            return None;
        }
        game::<Play>(PLAY_SOUND)(made, &how.own.as_ptr());
        Some(made)
    }
}

/// From somewhere else now: the game takes the place from there in every frame.
///
/// # Safety
/// `sound` is from `play` for a place, and was not stopped yet.
pub unsafe fn move_sound(sound: u32, place: [f32; 3]) {
    unsafe {
        let _lock = ScriptLock::take();
        let first = (BASE.load(Ordering::Acquire) + SOUNDS) as *mut u8;
        let how = first.add(sound as usize * SOUND + SOUND_HOW);
        if how.cast::<u32>().read() == AT_PLACE {
            how.add(0x10).cast::<[f32; 3]>().write(place);
        }
    }
}

/// # Safety
/// `sound` is from `play` and was not stopped yet.
pub unsafe fn stop(sound: u32) {
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(u32, u32)>(STOP_SOUND)(sound, 0);
        game::<unsafe extern "system" fn(u32)>(END_SOUND)(sound);
    }
}
