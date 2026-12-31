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
    let mut out = Vec::new();
    unsafe {
        all_scenes(|own, one| {
            // As the game asks whether one runs (0x4EDA480).
            let state = one.add(0x43C).cast::<u32>().read_volatile();
            if state.wrapping_sub(6) < 4 {
                out.push(Plays {
                    name: one.add(0x5C).cast::<u32>().read(),
                    own,
                    seconds: one.add(0x460).cast::<f32>().read_volatile(),
                });
            }
        });
    }
    out
}

/// A scene of its own, made and played as the scripts do it. All of these take
/// its number first, in 64 bits.
pub(super) const SCENE_LOAD: usize = 0x19A_B8D0;
pub(super) const SCENE_LOADED: usize = 0x4BF_D720;
pub(super) const SCENE_START: usize = 0x4BF_E420;
/// `fn(scene, .., .., also one that has not started)`.
pub(super) const SCENE_ABORT: usize = 0x4BF_E4E0;
pub(super) const SCENE_PAUSE: usize = 0x4BF_EEF0;
pub(super) const SCENE_RATE: usize = 0x4BF_EFC0;
/// `fn(scene, place, turn, order of the turns)`.
pub(super) const SCENE_PUT: usize = 0x4BF_F300;
pub(super) const SCENE_PLACE: usize = 0x4BF_F410;
/// `fn(scene, role, who, how)`.
pub(super) const SCENE_GIVE: usize = 0x4BF_FB60;
/// `fn(holder)` prepares what `fn(holder, wishes, ..)` puts the new scene's
/// number into.
pub(super) const SCENE_HOLDER: usize = 0x316_2910;
pub(super) const SCENE_MAKE: usize = 0x179_D200;
/// Scenes nobody keeps are thrown away by the game.
pub(super) const SCENE_KEEP: usize = 0x52_2570;
pub(super) const SCENE_LET_GO: usize = 0xD8_5F50;
/// `fn(lock)` for one scene, to read, and its end.
pub(super) const SCENE_READ: usize = 0x4ED_A510;
pub(super) const SCENE_READ_DONE: usize = 0x4ED_A530;
const SCENE_LOCKS: usize = 0xAB7_3240;
/// Which way round the three turns of a place are: only has to be the same when
/// asked for and when set.
const SCENE_TURNS: i32 = 2;

/// Kinds of parts a scene has.
const PERSON_PART: i32 = 2;
const CAR_PART: i32 = 3;
const THING_PART: i32 = 4;
const CAMERA_PART: i32 = 6;

/// Somebody or something that has a part in a scene of this game.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Role {
    pub role: u32,
    /// Their number, as in the rest of the mod.
    pub who: u32,
    /// What the script said about it.
    pub how: u8,
    /// A script gave it to them.
    pub given: bool,
}

/// What it takes to have a scene of this game in the other one, too.
#[derive(Clone, PartialEq, Debug)]
pub struct Made {
    pub name: u32,
    pub flags: u64,
    pub list: u32,
    pub place: [f32; 3],
    pub turn: [f32; 3],
}

/// How a scene stands.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stands {
    pub state: u32,
    pub seconds: f32,
}

impl Stands {
    pub fn runs(self) -> bool {
        self.state.wrapping_sub(6) < 4
    }
}

/// Every scene that can be used, `each` sees its number and where it is.
unsafe fn all_scenes(mut each: impl FnMut(u32, *const u8)) {
    const MOST_GROUPS: usize = 64;
    let base = BASE.load(Ordering::Acquire);
    unsafe {
        let all = ((base + SCENES) as *const *const u8).read();
        if all.is_null() {
            return;
        }
        let lock = (base + SCENES_LOCK) as *mut u32;
        let mut guard = 0usize;
        game::<unsafe extern "system" fn(*mut usize, *mut u32)>(READ_LOCK)(&mut guard, lock);
        let groups = (all.add(8).cast::<u32>().read() as usize).min(MOST_GROUPS);
        let list = all.add(0x10).cast::<*const u8>().read();
        for group in (0..groups).filter(|_| !list.is_null()) {
            let group = list.add(group * GROUP);
            // A free place has the highest bit.
            for i in (0..16).filter(|i| group.add(*i).read() & 0x80 == 0) {
                let one = group.add(0x18 + i * 16).cast::<*const u8>().read();
                if !one.is_null() && one.add(0x49).read() & 0x18 == 0 {
                    each(group.add(0x10 + i * 16).cast::<u32>().read(), one);
                }
            }
        }
        game::<unsafe extern "system" fn(*mut u32)>(READ_DONE)(lock);
    }
}

/// Reads a scene while nobody changes it.
unsafe fn reading<T>(one: *const u8, read: impl FnOnce() -> T) -> T {
    unsafe {
        let which = isize::from(one.add(0xE24).cast::<i8>().read());
        let locks = (BASE.load(Ordering::Acquire) + SCENE_LOCKS) as *mut u8;
        let lock = locks.offset(which * 0x28);
        game::<unsafe extern "system" fn(*mut u8)>(SCENE_READ)(lock);
        let out = read();
        game::<unsafe extern "system" fn(*mut u8)>(SCENE_READ_DONE)(lock);
        out
    }
}

/// Its parts: the name of each, what kind it is, and what stands for it.
unsafe fn parts_of(one: *const u8) -> Vec<(u32, i32, *const u8)> {
    const MOST_GROUPS: usize = 16;
    let mut out = Vec::new();
    unsafe {
        let groups = (one.add(0x4D0).cast::<u32>().read() as usize).min(MOST_GROUPS);
        let list = one.add(0x4E0).cast::<*const u8>().read();
        for group in (0..groups).filter(|_| !list.is_null()) {
            let group = list.add(group * GROUP);
            for i in (0..16).filter(|i| group.add(*i).read() & 0x80 == 0) {
                let part = group.add(0x18 + i * 16).cast::<*const u8>().read();
                if part.is_null() {
                    continue;
                }
                type Kind = unsafe extern "system" fn(*const u8) -> i32;
                let ways = part.cast::<*const u8>().read();
                let kind = ways.add(0x30).cast::<Kind>().read()(part);
                out.push((group.add(0x10 + i * 16).cast::<u32>().read(), kind, part));
            }
        }
    }
    out
}

/// How this scene stands, `None` when there is none any more.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn stands(own: u32) -> Option<Stands> {
    let mut found = None;
    unsafe {
        all_scenes(|number, one| {
            if number == own {
                found = Some(Stands {
                    state: one.add(0x43C).cast::<u32>().read_volatile(),
                    seconds: one.add(0x460).cast::<f32>().read_volatile(),
                });
            }
        });
    }
    found
}

/// The running scene of a script that has a camera of its own: its number here
/// and how far it is. `last` stays the one while it runs. The one with the most
/// parts, should there be more.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn with_camera(last: Option<u32>) -> Option<(u32, f32)> {
    if let Some(own) = last
        && let Some(is) = unsafe { stands(own) }.filter(|s| s.runs())
    {
        return Some((own, is.seconds));
    }
    let mut run = Vec::new();
    unsafe {
        all_scenes(|own, one| {
            let state = one.add(0x43C).cast::<u32>().read_volatile();
            // Made by a script, and not by the game for itself.
            let script = one.add(0x78).cast::<i32>().read() == 1;
            if script && state.wrapping_sub(6) < 4 {
                run.push((own, one, one.add(0x460).cast::<f32>().read_volatile()));
            }
        });
        let count = |one| {
            let parts = reading(one, || parts_of(one));
            let films = parts.iter().any(|p| p.1 == CAMERA_PART);
            films.then_some(parts.len())
        };
        run.into_iter()
            .filter_map(|(own, one, at)| Some((count(one)?, own, at)))
            .max_by_key(|r| r.0)
            .map(|(_, own, at)| (own, at))
    }
}

/// What the other game needs to have this scene, too. `Err` says why it can not.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn describe(own: u32) -> Result<(Made, Vec<Role>), &'static str> {
    const NOBODY: u32 = 0x1_FFFF;
    const MOST_GROUPS: usize = 8;
    /// One part a script gave to somebody, and sixteen of them.
    const GIVEN: usize = 0x158;
    const GIVEN_GROUP: usize = 0x1590;
    let mut found = std::ptr::null();
    unsafe {
        let _lock = ScriptLock::take();
        all_scenes(|number, one| {
            if number == own {
                found = one;
            }
        });
        let one: *const u8 = found;
        if one.is_null() {
            return Err("it is gone");
        }
        let (mut made, parts, on_something) = reading(one, || {
            let mut parts: Vec<Role> = Vec::new();
            let groups = (one.add(0x998).cast::<u32>().read() as usize).min(MOST_GROUPS);
            let list = one.add(0x9A0).cast::<*const u8>().read();
            for group in (0..groups).filter(|_| !list.is_null()) {
                let group = list.add(group * GIVEN_GROUP);
                for i in (0..16).filter(|i| group.add(*i).read() & 0x80 == 0) {
                    let at = group.add(i * GIVEN);
                    parts.push(Role {
                        role: at.add(0x10).cast::<u32>().read(),
                        who: at.add(0x160).cast::<u32>().read(),
                        how: at.add(0x1C).read(),
                        given: true,
                    });
                }
            }
            for (role, kind, part) in parts_of(one) {
                let whole = [PERSON_PART, CAR_PART, THING_PART].contains(&kind);
                if whole && !parts.iter().any(|p| p.role == role) {
                    let who = part.add(0x110).cast::<u32>().read();
                    parts.push(Role {
                        role,
                        who,
                        how: 0,
                        given: false,
                    });
                }
            }
            parts.retain(|p| p.role != 0 && p.who & NOBODY != NOBODY);
            let made = Made {
                name: one.add(0x5C).cast::<u32>().read(),
                flags: one.add(0x80).cast::<u64>().read(),
                list: one.add(0x9A8).cast::<u32>().read(),
                place: [0.0; 3],
                turn: [0.0; 3],
            };
            // It moves along with somebody or something.
            let on = one.add(0xA60).cast::<u32>().read() & NOBODY != NOBODY;
            (made, parts, on)
        });
        if on_something {
            return Err("it hangs on something that moves");
        }
        let (mut place, mut turn) = ([0f32; 4], [0f32; 4]);
        type Place = unsafe extern "system" fn(u64, *mut f32, *mut f32, i32);
        game::<Place>(SCENE_PLACE)(
            own.into(),
            place.as_mut_ptr(),
            turn.as_mut_ptr(),
            SCENE_TURNS,
        );
        made.place = [place[0], place[1], place[2]];
        made.turn = [turn[0], turn[1], turn[2]];
        let good = made.place.iter().all(|v| v.abs() < 30_000.0)
            && made.place != [0.0; 3]
            && made.turn.iter().all(|v| v.abs() < 10.0);
        good.then_some((made, parts)).ok_or("it is nowhere")
    }
}

/// Makes a scene in this game and has it loaded. Its number here.
///
/// # Safety
/// `parts` are living ones of this game. See `set_clock`.
pub unsafe fn make(to: &Made, parts: &[(u32, Handle, u8)]) -> Option<u32> {
    let mut holder = [0usize; 4];
    // The name, nothing, the flags, the list, and that no script owns it.
    let mut wishes = [u64::from(to.name), 0, to.flags, to.list.into(), 0, 0, 0, 0];
    unsafe {
        let _lock = ScriptLock::take();
        type Holder = unsafe extern "system" fn(*mut usize) -> *mut usize;
        type Make = unsafe extern "system" fn(*mut usize, *mut u64, u32);
        game::<Holder>(SCENE_HOLDER)(holder.as_mut_ptr());
        game::<Make>(SCENE_MAKE)(holder.as_mut_ptr(), wishes.as_mut_ptr(), 0);
        let own = holder[1] as u32;
        if own == 0 {
            return None;
        }
        game::<unsafe extern "system" fn(u32)>(SCENE_KEEP)(own);
        let four = |v: [f32; 3]| [v[0], v[1], v[2], 0.0];
        let (place, turn) = (four(to.place), four(to.turn));
        type Put = unsafe extern "system" fn(u64, *const f32, *const f32, i32);
        game::<Put>(SCENE_PUT)(own.into(), place.as_ptr(), turn.as_ptr(), SCENE_TURNS);
        type Give = unsafe extern "system" fn(u64, u32, *const Handle, u32) -> u32;
        for (role, who, how) in parts {
            game::<Give>(SCENE_GIVE)(own.into(), *role, who, u32::from(*how));
        }
        game::<unsafe extern "system" fn(u64)>(SCENE_LOAD)(own.into());
        Some(own)
    }
}

/// # Safety
/// `own` is from `make`. See `set_clock`. The same for the next four.
pub unsafe fn is_loaded(own: u32) -> bool {
    let _lock = unsafe { ScriptLock::take() };
    unsafe { game::<unsafe extern "system" fn(u64) -> u8>(SCENE_LOADED)(own.into()) != 0 }
}

/// # Safety
/// See `is_loaded`.
pub unsafe fn start(own: u32) {
    let _lock = unsafe { ScriptLock::take() };
    unsafe { game::<unsafe extern "system" fn(u64)>(SCENE_START)(own.into()) }
}

/// # Safety
/// See `is_loaded`.
pub unsafe fn set_paused(own: u32, on: bool) {
    let _lock = unsafe { ScriptLock::take() };
    unsafe { game::<unsafe extern "system" fn(u64, u32)>(SCENE_PAUSE)(own.into(), on.into()) }
}

/// # Safety
/// See `is_loaded`.
pub unsafe fn set_rate(own: u32, rate: f32) {
    let _lock = unsafe { ScriptLock::take() };
    unsafe { game::<unsafe extern "system" fn(u64, f32)>(SCENE_RATE)(own.into(), rate) }
}

/// Ends it if it still runs, and lets the game throw it away.
///
/// # Safety
/// See `is_loaded`. Not used any more after this.
pub unsafe fn end(own: u32) {
    let still = unsafe { stands(own) }.is_some_and(|s| s.state != 10);
    let _lock = unsafe { ScriptLock::take() };
    unsafe {
        if still {
            type Abort = unsafe extern "system" fn(u64, u32, u32, u32);
            game::<Abort>(SCENE_ABORT)(own.into(), 0, 0, 1);
        }
        game::<unsafe extern "system" fn(u32)>(SCENE_LET_GO)(own);
    }
}
