//! The sounds a gun makes in somebody's hands: a magazine that goes out and in,
//! the bolt, a click when it is empty. The body that stands for a player in the
//! other game is only posed and has no gun of its own, so none of it is heard
//! there.
//!
//! The game knows a sound by the place in its sound data. That data is in a few
//! pieces, and the size of one is told along: whatever order they were loaded in
//! over there, the piece with that size is the same one.

use super::*;
use std::collections::VecDeque;
use std::time::Instant;

/// `fn(sounds of a person, out, what is asked for) -> out`: which sound it is
/// when a movement only says "what this weapon has for it".
pub(super) const WHICH: usize = 0x4F_BB70;
pub(super) const WHICH_BEGIN: usize = 6;
/// `fn(sounds of something, sound, keep, how) -> whether it plays`.
pub(super) const PLAY: usize = 0x4A_75B0;
pub(super) const PLAY_BEGIN: usize = 5;
/// `fn(sound, out)`: one of a set as what it stands for.
pub(super) const PLAIN: usize = 0x521_3EE0;
/// `fn(how)`: as it is when nobody wants anything special.
pub(super) const HOW: usize = 0x52B_3070;
/// Pointers to the kinds of data about sounds. The second one has the sounds.
const DATA: usize = 0x764_E3A0;
/// In it: the pieces, how many, how long one is, and in each how many bytes it
/// has and whether it is there.
const PIECES: usize = 0x58;
const MANY: usize = 0x60;
const PIECE: usize = 0xF8;
const BYTES: usize = 0x18;
const THERE: usize = 0xF1;

/// In the sounds of a person: whose they are.
const WHOSE: usize = 0xB0;
/// In what is asked for: how many words, and the first one. These two mean the
/// weapon in hand.
const WORDS: usize = 0xC;
const FIRST: usize = 0x10;
const OF_WEAPON: [u32; 3] = [0xDB2A_FC21, 0xE68A_4A98, 0x3525_E92A];
/// A weapon has sounds too, from here on; and where sounds say that they are
/// ready to play any.
const OF_IT: usize = 0x350;
const READY: usize = 0xA4;
/// In the list of functions of a thing: `fn(it, 1) -> its sounds`.
const SOUNDS_OF: usize = 0x168;

pub(super) static OWN_WHICH: AtomicUsize = AtomicUsize::new(0);
pub(super) static OWN_PLAY: AtomicUsize = AtomicUsize::new(0);

/// Which sound: where it is in its piece, and how many bytes that one has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Click {
    pub at: u32,
    pub size: u32,
}

/// One that was made here, and whether the weapon made it by itself.
#[derive(Clone, Copy, Debug)]
pub struct Made {
    pub click: Click,
    pub alone: bool,
    pub when: Instant,
}

static MADE: Mutex<VecDeque<Made>> = Mutex::new(VecDeque::new());
/// Who we are, and the sounds of the gun in our hand.
static US: AtomicU32 = AtomicU32::new(0);
static OUR_GUN: AtomicUsize = AtomicUsize::new(0);

const MOST: usize = 64;
/// The game may ask again for one that is not loaded yet.
const TWICE: std::time::Duration = std::time::Duration::from_millis(60);

/// The pieces of the data: how many, and where they are.
unsafe fn pieces() -> Option<(usize, *const u8)> {
    unsafe {
        let data = (BASE.load(Ordering::Acquire) + DATA) as *const *const u8;
        let data = data.add(1).read();
        if data.is_null() {
            return None;
        }
        let all = data.add(PIECES).cast::<*const u8>().read();
        let many = data.add(MANY).cast::<u16>().read();
        (!all.is_null()).then_some((many.into(), all))
    }
}

/// How many bytes this piece has, 0 when it is not there.
unsafe fn size_of(all: *const u8, piece: usize) -> u32 {
    unsafe {
        let piece = all.add(piece * PIECE);
        match piece.add(THERE).read() {
            1 => piece.add(BYTES).cast::<u32>().read(),
            _ => 0,
        }
    }
}

/// What the game calls a sound, in a way that the other game understands.
unsafe fn click(sound: u64) -> Option<Click> {
    unsafe {
        let mut plain = 0u64;
        game::<unsafe extern "system" fn(*const u64, *mut u64)>(PLAIN)(&sound, &mut plain);
        let word = plain as u32;
        // None, or one that means there is none.
        if word == 0 || word >= u32::MAX - 1 {
            return None;
        }
        let (many, all) = pieces()?;
        let (piece, at) = ((word >> 24) as usize, word & 0xFF_FFFF);
        let size = (piece < many).then(|| size_of(all, piece))?;
        (at < size).then_some(Click { at, size })
    }
}

/// The same the other way round, `None` when this game does not have it.
unsafe fn sound(click: Click) -> Option<u64> {
    let (many, all) = unsafe { pieces()? };
    let piece = (0..many.min(0xFF)).find(|p| unsafe { size_of(all, *p) } == click.size)?;
    let fits = click.at != 0 && click.at < click.size && click.at <= 0xFF_FFFF;
    fits.then_some((piece as u64) << 24 | u64::from(click.at) | 0xFFFF_FFFF << 32)
}

fn note(made: Made) {
    let mut all = MADE.lock().unwrap_or_else(PoisonError::into_inner);
    let same = |m: &Made| m.click == made.click && made.when - m.when < TWICE;
    let twice = all.iter().rev().take(8).any(same);
    if !twice && all.len() < MOST {
        all.push_back(made);
    }
}

/// In place of `WHICH`.
pub(super) unsafe extern "system" fn which(
    sounds: *const u8,
    out: *mut u64,
    asked: *mut u8,
) -> *mut u64 {
    type Own = unsafe extern "system" fn(*const u8, *mut u64, *mut u8) -> *mut u64;
    let own = OWN_WHICH.load(Ordering::Acquire);
    unsafe {
        let own = std::mem::transmute::<usize, Own>(own);
        let us = US.load(Ordering::Relaxed);
        // Read before: the game goes along the words.
        let ours = if us != 0 && !sounds.is_null() && !asked.is_null() {
            let whose = sounds.add(WHOSE).cast::<*const u8>().read();
            let words = asked.add(WORDS).cast::<u32>().read();
            let weapon = words != 0 && OF_WEAPON.contains(&asked.add(FIRST).cast::<u32>().read());
            weapon && !whose.is_null() && number_of(whose) == us
        } else {
            false
        };
        let back = own(sounds, out, asked);
        if ours
            && !out.is_null()
            && let Some(click) = click(out.read())
        {
            note(Made {
                click,
                alone: false,
                when: Instant::now(),
            });
        }
        back
    }
}

/// In place of `PLAY`.
pub(super) unsafe extern "system" fn play(
    sounds: *const u8,
    sound: u64,
    keep: *mut u64,
    how: *mut u8,
) -> u64 {
    type Own = unsafe extern "system" fn(*const u8, u64, *mut u64, *mut u8) -> u64;
    let own = OWN_PLAY.load(Ordering::Acquire);
    unsafe {
        let back = std::mem::transmute::<usize, Own>(own)(sounds, sound, keep, how);
        // One that is kept may go on until the game ends it: not told.
        let gun = OUR_GUN.load(Ordering::Relaxed);
        if gun != 0
            && sounds as usize == gun
            && keep.is_null()
            && back as u8 != 0
            && let Some(click) = click(sound)
        {
            note(Made {
                click,
                alone: true,
                when: Instant::now(),
            });
        }
        back
    }
}

/// Whose sounds count from now on: ours, and those of the gun in our hand. 0
/// for nobody's.
///
/// # Safety
/// `gun` was looked up in this frame. See `set_clock`.
pub unsafe fn listen(us: u32, gun: Handle) {
    let weapon = match us {
        0 => std::ptr::null(),
        _ => unsafe { hook_fire::weapon_of(gun) },
    };
    let sounds = if weapon.is_null() {
        0
    } else {
        weapon as usize + OF_IT
    };
    OUR_GUN.store(sounds, Ordering::Relaxed);
    US.store(us, Ordering::Relaxed);
}

/// What was heard here and is at least so old. With a shot comes its own sound,
/// which is told in another way: that has to be known before.
pub fn take_clicks(old: std::time::Duration) -> Vec<Made> {
    let mut all = MADE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut out = Vec::new();
    while all.front().is_some_and(|m| m.when.elapsed() >= old) {
        out.extend(all.pop_front());
    }
    out
}

/// Lets it be heard at `place`, from the gun when that is a real one, else from
/// the body. False when this game can't.
///
/// # Safety
/// `body` and `gun` are of this frame, `gun` may be null. See `set_clock`.
pub unsafe fn play_click(body: *const u8, gun: *const u8, place: [f32; 3], made: Click) -> bool {
    type Of = unsafe extern "system" fn(*const u8, u32) -> *const u8;
    type Play = unsafe extern "system" fn(*const u8, u64, *mut u64, *mut u8) -> u64;
    type Weapon = unsafe extern "system" fn(u32) -> *const u8;
    /// More than the game has of it.
    #[repr(C, align(32))]
    struct Wish([u8; 0x600]);
    unsafe {
        let _lock = ScriptLock::take();
        let Some(sound) = sound(made) else {
            return false;
        };
        let ready = |s: &*const u8| !s.is_null() && s.add(READY).read() != 0;
        let gun = Some(gun).filter(|g| !g.is_null());
        let gun = gun.map(|g| game::<Weapon>(WEAPON)(number_of(g)));
        let gun = gun.filter(|w| !w.is_null()).map(|w| w.add(OF_IT));
        let from = gun.filter(ready).or_else(|| {
            let of = body.cast::<*const u8>().read().add(SOUNDS_OF);
            Some(of.cast::<Of>().read()(body, 1)).filter(ready)
        });
        let Some(from) = from else {
            return false;
        };
        let mut wish = Wish([0; 0x600]);
        let how = wish.0.as_mut_ptr();
        game::<unsafe extern "system" fn(*mut u8) -> *mut u8>(HOW)(how);
        how.cast::<[f32; 3]>().write(place);
        game::<Play>(PLAY)(from, sound, std::ptr::null_mut(), how) as u8 != 0
    }
}
