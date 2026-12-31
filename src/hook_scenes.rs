//! Which of the game's own kinds of camera has the picture, and the animated
//! scenes of the story that run.
//!
//! The game has one object for each kind of camera and notes which of them has
//! the picture (`IS_GAMEPLAY_CAM_RENDERING` compares just that, 0x208DBE0).
//! Three of them belong to the scenes of the story: `anim_scene_director`,
//! `anim_scene_high_priority_director` and one more of the same kind.

use super::*;

/// The one that has the picture now.
const PICTURE: usize = 0x98C_14E8;
const PLAYERS: usize = 0x99F_ECE8;
const CINEMA: usize = 0x98C_1470;
const SWITCH: usize = 0x98C_1498;
const PHOTO: usize = 0x98C_14C8;
const STORY: [usize; 3] = [0x98C_14B0, 0x98C_14B8, 0x98C_14C0];

/// All animated scenes there are: how many groups of sixteen at +8, the groups
/// at +0x10. A group is sixteen marks, then number and scene for each.
const SCENES: usize = 0xA9E_CAC8;
const SCENES_LOCK: usize = 0x800_3018;
/// `fn(guard, lock)` lets others read too, and `fn(lock)` ends that.
pub(super) const READ_LOCK: usize = 0x34_7FD0;
pub(super) const READ_DONE: usize = 0x2C_59F0;
const GROUP: usize = 0x110;

/// Whose camera has the picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Picture {
    Player,
    Story,
    Script,
    Cinema,
    Switch,
    Photo,
    Other,
}

impl Picture {
    pub fn name(self) -> &'static str {
        match self {
            Picture::Player => "the player's",
            Picture::Story => "a scene of the story",
            Picture::Script => "a script",
            Picture::Cinema => "the cinema view",
            Picture::Switch => "the change of player",
            Picture::Photo => "the photo mode",
            Picture::Other => "another",
        }
    }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn picture() -> Picture {
    let base = BASE.load(Ordering::Acquire);
    let of = |rva: usize| unsafe { ((base + rva) as *const usize).read() };
    let now = of(PICTURE);
    if now == 0 {
        return Picture::Player;
    }
    match now {
        n if n == of(PLAYERS) => Picture::Player,
        n if STORY.iter().any(|s| of(*s) == n) => Picture::Story,
        n if n == of(DIRECTOR) => Picture::Script,
        n if n == of(CINEMA) => Picture::Cinema,
        n if n == of(SWITCH) => Picture::Switch,
        n if n == of(PHOTO) => Picture::Photo,
        _ => Picture::Other,
    }
}

/// An animated scene that plays now.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Plays {
    /// The number scripts make it by, the same in both games.
    pub name: u32,
    /// This one's own number in this game.
    pub own: u32,
    pub seconds: f32,
}

/// The scenes that play now.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn plays() -> Vec<Plays> {
    const MOST_GROUPS: usize = 64;
    let base = BASE.load(Ordering::Acquire);
    let mut out = Vec::new();
    unsafe {
        let all = ((base + SCENES) as *const *const u8).read();
        if all.is_null() {
            return out;
        }
        let lock = (base + SCENES_LOCK) as *mut u32;
        let mut guard = 0usize;
        game::<unsafe extern "system" fn(*mut usize, *mut u32)>(READ_LOCK)(&mut guard, lock);
        let groups = (all.add(8).cast::<u32>().read() as usize).min(MOST_GROUPS);
        let list = all.add(0x10).cast::<*const u8>().read();
        for group in (0..groups).filter(|_| !list.is_null()) {
            let group = list.add(group * GROUP);
            for i in 0..16 {
                // A free place has the highest bit.
                if group.add(i).read() & 0x80 != 0 {
                    continue;
                }
                let one = group.add(0x18 + i * 16).cast::<*const u8>().read();
                if one.is_null() || one.add(0x49).read() & 0x18 != 0 {
                    continue;
                }
                // As the game asks whether one runs (0x4EDA480).
                let state = one.add(0x43C).cast::<u32>().read_volatile();
                if state.wrapping_sub(6) < 4 {
                    out.push(Plays {
                        name: one.add(0x5C).cast::<u32>().read(),
                        own: group.add(0x10 + i * 16).cast::<u32>().read(),
                        seconds: one.add(0x460).cast::<f32>().read_volatile(),
                    });
                }
            }
        }
        game::<unsafe extern "system" fn(*mut u32)>(READ_DONE)(lock);
    }
    out
}
