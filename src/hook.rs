//! Finds the game in this process and takes two places in it: the function
//! every entity's bones go through on their way to the picture, and the step
//! of a frame that runs the scripts.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub const TIMESTAMP: u32 = 1_794_606_036;
const IMAGE_SIZE: u32 = 0xB06_D000;

/// `fn(drawable, flags)`: null does nothing, without flag 2 `PREPARE` comes
/// first, then `COPY`. Reached by three callers.
const HAND_OVER: usize = 0x4E3_4640;
const PREPARE: usize = 0x4E3_4670;
const COPY: usize = 0x3_4470;
/// `fn(entity id) -> bool`: the person is a player.
const IS_PLAYER: usize = 0x4E5_2860;
/// `fn(entity id) -> vehicle`: null for a person who is in none.
const VEHICLE: usize = 0x4DD_7510;

/// The step of a frame that runs the scripts: only a jump to `SCRIPTS_BODY`.
const SCRIPTS: usize = 0xB1_AE00;
const SCRIPTS_BODY: usize = 0xB1_AE10;
/// `fn(lock)` and the lock script functions hold while they work.
/// Not checked: larp puts its own `LOCK` there.
const LOCK: usize = 0x4B40;
const UNLOCK: usize = 0x4D9_DAB0;
const SCRIPT_LOCK: usize = 0xAAD_44E0;
/// Script functions, all `fn(call)`.
const SET_CLOCK_TIME: usize = 0x3CD_69A0;
const START_PLAYER_TELEPORT: usize = 0x450_9330;
const UPDATE_PLAYER_TELEPORT: usize = 0x450_AC70;
/// `fn(person, x, y, z, flags, .., .., heading)`: what a listed move of a
/// person ends in. The heading is in radians.
const PLACE: usize = 0x59B_F440;
/// Without this flag `PLACE` leaves the heading alone.
const TURN: u32 = 0x40;
/// Set by the game for moves of 20 metres and more.
const FAR: u32 = 2;

/// `fn(name) -> definition`: one of the game's lasting characters, whose
/// character is at `CHARACTER_AT`, whose body in turn is at `BODY_AT`.
const DEFINITION: usize = 0x4FC_D1C0;
const CHARACTER_AT: usize = 0x180;
const BODY_AT: usize = 0x38;
/// `fn(body) -> person`: null while they are not in the world.
const PERSON_OF: usize = 0x4FD_EC90;
/// `fn(character, 1)`: has them brought into the world.
const BRING: usize = 0x16C_3F40;
/// `fn(player 0) -> name` of who is played.
const PLAYED: usize = 0x20F_4D80;
/// `fn() -> bool`: the story lets the player have the other character.
const AVAILABLE: usize = 0x43E_FC20;
/// What the script function for changing characters does: tell the rest of the
/// game with an event, then `fn(switcher, name, .., .., .., task)`. Scripts
/// mostly pass 1, 1, 0; the task is only for a script that waits.
const SWITCH: usize = 0x284_AA10;
const SWITCHER: usize = 0x550_6990;
const NEWS: usize = 0x5CC_9AC0;
const NEWS_END: usize = 0x529_F910;
const NEWS_DESK: usize = 0xAB7_F658;
/// `fn(person, out, 2)`: the 16 bytes scripts know a person by.
const HANDLE: usize = 0x2A_6520;
/// Script functions, `(handle, on)`.
const SET_INVINCIBLE: usize = 0x3C1_4370;
/// They no longer react to what happens around them.
const SET_CALM: usize = 0x4BD_5CB0;
const HOURS: usize = 0x3CE_3130;
const MINUTES: usize = 0x3CE_3120;
const SECONDS: usize = 0x3CE_3100;
/// `fn()`: sets up the game's saves, once, before it looks at any.
const SAVES: usize = 0x28D_4690;
const SAVES_CODE: [u8; 8] = [0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF8, 0x29, 0x74];

/// The names of the two main characters, as the game's numbers.
pub const JASON: u32 = 0x072B_3FF4;
pub const LUCIA: u32 = 0xD058_819F;

/// The other main character, `None` for anyone else.
pub fn other_than(name: u32) -> Option<u32> {
    match name {
        JASON => Some(LUCIA),
        LUCIA => Some(JASON),
        _ => None,
    }
}

/// The start of each function, so that another build is left alone.
const EXPECTED: [(usize, &[u8]); 25] = [
    (SAVES, &SAVES_CODE),
    (
        HAND_OVER,
        &[
            0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x85, 0xC9, 0x75, 0x06, 0x48, 0x83, 0xC4, 0x20,
            0x5E, 0xC3, 0xF6, 0xC2, 0x02, 0x75, 0x0B, 0x48, 0x89, 0xCE, 0xE8, 0x13, 0, 0, 0, 0x48,
            0x89, 0xF1, 0x48, 0x83, 0xC4, 0x20, 0x5E, 0xE9, 0x06, 0xFE, 0x1F, 0xFB,
        ],
    ),
    (SCRIPTS, &[0xe9, 0x0b, 0x00, 0x00, 0x00, 0xcc, 0xcc, 0xcc]),
    (
        SCRIPTS_BODY,
        &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x48, 0x8d, 0x0d],
    ),
    (
        SET_CLOCK_TIME,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x36, 0x48, 0x8d, 0x3d, 0x2a, 0xdb, 0xdf, 0x06,
        ],
    ),
    (
        START_PLAYER_TELEPORT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x58, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xcf, 0x78,
            0x70, 0x48, 0x8d, 0x35, 0x9a, 0xb1, 0x5c, 0x06,
        ],
    ),
    (
        UPDATE_PLAYER_TELEPORT,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x31, 0x48, 0x8d, 0x3d, 0x5a, 0x98, 0x5c, 0x06,
        ],
    ),
    (
        PLACE,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81,
            0xEC, 0xE8, 0, 0, 0, 0xC5, 0x78, 0x29, 0x9C, 0x24,
        ],
    ),
    (
        IS_PLAYER,
        &[
            0x89, 0xC8, 0x25, 0, 0, 0x3E, 0, 0x3D, 0, 0, 0x06, 0, 0x75, 0x1E, 0x81, 0xE1,
        ],
    ),
    (
        VEHICLE,
        &[
            0x48, 0x83, 0xEC, 0x28, 0xE8, 0x27, 0, 0, 0, 0x48, 0x85, 0xC0, 0x74, 0x0F, 0xF6, 0x40,
            0x10, 0x20, 0x74, 0x09, 0x48, 0x8B, 0x80, 0x98,
        ],
    ),
    (
        DEFINITION,
        &[
            0x56, 0x44, 0x8b, 0x05, 0xf8, 0x3b, 0x8e, 0x02, 0x45, 0x85, 0xc0, 0x0f, 0x84, 0x95,
            0x00, 0x00, 0x00,
        ],
    ),
    (
        PERSON_OF,
        &[
            0x48, 0x85, 0xc9, 0x74, 0x5f, 0x8b, 0x91, 0xb0, 0x01, 0x00, 0x00, 0x48, 0x81, 0xfa,
            0xff, 0xff, 0x01, 0x00,
        ],
    ),
    (
        BRING,
        &[
            0x88, 0x91, 0xd9, 0x00, 0x00, 0x00, 0x48, 0x8b, 0x41, 0x48, 0x48, 0x85, 0xc0, 0x0f,
            0x84, 0x0d, 0x00, 0x00, 0x00,
        ],
    ),
    (
        SWITCH,
        &[
            0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83,
            0xec, 0x28,
        ],
    ),
    (
        SWITCHER,
        &[
            0xb8, 0x58, 0x01, 0x00, 0x00, 0x48, 0x03, 0x05, 0x0c, 0x4e, 0x44, 0x05, 0xc3,
        ],
    ),
    (
        PLAYED,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0xe8, 0xa6, 0xb5, 0x3b, 0xfe, 0x31, 0xf6, 0x48, 0x85,
            0xc0, 0x74, 0x16,
        ],
    ),
    (
        AVAILABLE,
        &[
            0x48, 0x8b, 0x05, 0x81, 0xbb, 0x55, 0x06, 0x48, 0x85, 0xc0, 0x74, 0x07, 0x8a, 0x80,
            0x3c, 0x01, 0x00, 0x00,
        ],
    ),
    (
        HANDLE,
        &[
            0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x38, 0xc5, 0xf8, 0x57, 0xc0, 0x48,
            0x89, 0xd6,
        ],
    ),
    (
        SET_INVINCIBLE,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48, 0x8d, 0x3d, 0x5a, 0x01, 0xec, 0x06,
        ],
    ),
    (
        SET_CALM,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78,
            0x39, 0x48, 0x8d, 0x3d, 0x1a, 0xe8, 0xef, 0x05,
        ],
    ),
    (
        NEWS,
        &[
            0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x89, 0xd6, 0x48, 0x89, 0xcf, 0xe8, 0x00, 0x61,
            0x73, 0xff,
        ],
    ),
    (
        NEWS_END,
        &[
            0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8d, 0x05, 0x64, 0x9f, 0xf6, 0x00, 0x48, 0x89,
            0xce, 0x48, 0x89, 0x01,
        ],
    ),
    (HOURS, &[0x8b, 0x05, 0x9a, 0x9c, 0xe7, 0x06, 0xc3]),
    (MINUTES, &[0x8b, 0x05, 0xae, 0x9c, 0xe7, 0x06, 0xc3]),
    (SECONDS, &[0x8b, 0x05, 0xd2, 0x9c, 0xe7, 0x06, 0xc3]),
];

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn K32EnumProcessModules(
        process: *mut c_void,
        out: *mut usize,
        bytes: u32,
        needed: *mut u32,
    ) -> i32;
    fn VirtualAlloc(at: *const c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
    fn VirtualProtect(at: *const c_void, size: usize, protect: u32, old: *mut u32) -> i32;
    fn FlushInstructionCache(process: *mut c_void, at: *const c_void, size: usize) -> i32;
}

const COMMIT_RESERVE: u32 = 0x3000;
const READWRITE: u32 = 0x04;
const EXECUTE_READ: u32 = 0x20;
const EXECUTE_READWRITE: u32 = 0x40;

static BASE: AtomicUsize = AtomicUsize::new(0);

/// The game's image, once it is loaded.
pub fn find_game() -> Option<usize> {
    let mut modules = [0usize; 1024];
    let mut needed = 0u32;
    let bytes = size_of_val(&modules) as u32;
    // SAFETY: the buffer and its size match.
    if unsafe {
        K32EnumProcessModules(
            GetCurrentProcess(),
            modules.as_mut_ptr(),
            bytes,
            &mut needed,
        )
    } == 0
    {
        return None;
    }
    let count = (needed as usize / size_of::<usize>()).min(modules.len());
    modules[..count].iter().copied().find(|&base| {
        // SAFETY: a loaded module starts with its headers.
        unsafe {
            let pe = base + (base as *const u8).add(0x3C).cast::<u32>().read_unaligned() as usize;
            let stamp = ((pe + 8) as *const u32).read_unaligned();
            let size = ((pe + 0x50) as *const u32).read_unaligned();
            stamp == TIMESTAMP && size == IMAGE_SIZE
        }
    })
}

/// The first function whose code is not the expected one.
pub fn mismatch(base: usize) -> Option<usize> {
    EXPECTED.iter().find_map(|(rva, code)| {
        // SAFETY: inside the image found by `find_game`.
        let found = unsafe { std::slice::from_raw_parts((base + rva) as *const u8, code.len()) };
        (found != *code).then_some(*rva)
    })
}

/// A page the five-byte jump at `from` can reach.
fn page_near(from: usize) -> Option<*mut u8> {
    const STEP: usize = 0x1_0000;
    let start = from & !(STEP - 1);
    (1..0x7000usize)
        .flat_map(|i| [start.checked_sub(i * STEP), start.checked_add(i * STEP)])
        .flatten()
        .find_map(|at| {
            // SAFETY: asks for a free page; null when the place is taken.
            let page = unsafe { VirtualAlloc(at as _, 4096, COMMIT_RESERVE, READWRITE) };
            (!page.is_null()).then_some(page.cast())
        })
}

/// In place of `HAND_OVER`.
pub type Drawn = unsafe extern "system" fn(*const u8, u8);
/// In place of `SCRIPTS`.
pub type Scripts = unsafe extern "system" fn();

fn jump_to(to: usize) -> Vec<u8> {
    let mut code = vec![0xFF, 0x25, 0, 0, 0, 0];
    code.extend(to.to_le_bytes());
    code
}

/// Takes the places.
pub fn install(base: usize, drawn: Drawn, scripts: Scripts, saves: Scripts) -> Result<(), String> {
    let page = page_near(base + HAND_OVER).ok_or("no free memory near the game's code")?;
    // SAFETY: `page` is ours and large enough for the two jumps.
    unsafe {
        for (i, to) in [drawn as usize, scripts as usize, saves as usize]
            .into_iter()
            .enumerate()
        {
            let code = jump_to(to);
            std::ptr::copy_nonoverlapping(code.as_ptr(), page.add(i * 64), code.len());
        }
        let mut old = 0u32;
        if VirtualProtect(page as _, 4096, EXECUTE_READ, &mut old) == 0 {
            return Err(format!("stubs: {}", std::io::Error::last_os_error()));
        }
        BASE.store(base, Ordering::Release);
        redirect(base + HAND_OVER, page as usize)?;
        redirect(base + SCRIPTS, page as usize + 64)?;
        redirect(base + SAVES, page as usize + 128)
    }
}

/// The game's own set-up of its saves, which gets its place back.
///
/// # Safety
/// Called by the function in place of `SAVES`.
pub unsafe fn saves() {
    let at = BASE.load(Ordering::Acquire) + SAVES;
    let mut old = 0u32;
    unsafe {
        if VirtualProtect(at as _, 8, EXECUTE_READWRITE, &mut old) != 0 {
            let code = u64::from_le_bytes(SAVES_CODE);
            (*(at as *const AtomicU64)).store(code, Ordering::SeqCst);
            VirtualProtect(at as _, 8, old, &mut old);
            FlushInstructionCache(GetCurrentProcess(), at as _, 8);
        }
        // Still our own jump would call us forever.
        if (at as *const [u8; 8]).read() == SAVES_CODE {
            game::<Scripts>(SAVES)();
        }
    }
}

/// Who is played, 0 for nobody.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn played() -> u32 {
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(u8) -> u32>(PLAYED)(0)
    }
}

/// # Safety
/// `at` is the start of a function on 16 bytes, so its first eight are
/// replaced in one store and no thread sees half a jump.
unsafe fn redirect(at: usize, to: usize) -> Result<(), String> {
    let distance =
        i32::try_from(to as isize - (at as isize + 5)).map_err(|_| "stub too far away")?;
    let mut old = 0u32;
    unsafe {
        let mut code = (at as *const [u8; 8]).read();
        code[0] = 0xE9;
        code[1..5].copy_from_slice(&distance.to_le_bytes());
        if VirtualProtect(at as _, 8, EXECUTE_READWRITE, &mut old) == 0 {
            return Err(format!("game code: {}", std::io::Error::last_os_error()));
        }
        (*(at as *const AtomicU64)).store(u64::from_le_bytes(code), Ordering::SeqCst);
        VirtualProtect(at as _, 8, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as _, 8);
    }
    Ok(())
}

/// The game's own scripts for this frame.
///
/// # Safety
/// Called once by the function in place of `SCRIPTS`.
pub unsafe fn scripts() {
    unsafe { game::<Scripts>(SCRIPTS_BODY)() }
}

/// # Safety
/// `at` is a script function that reads no more than `args`.
unsafe fn call(at: usize, args: &mut [u64]) -> u64 {
    #[repr(C)]
    struct Call {
        args: *mut u64,
        back: *mut u64,
        kind: i32,
    }
    // The game writes at most a vector back.
    let mut back = [0u64; 4];
    let mut call = Call {
        args: args.as_mut_ptr(),
        back: back.as_mut_ptr(),
        kind: 0,
    };
    unsafe { game::<unsafe extern "system" fn(*mut Call)>(at)(&mut call) };
    back[0]
}

/// # Safety
/// Runs in place of `SCRIPTS`, like the two below.
pub unsafe fn set_clock(clock: u32) {
    let [h, m, s] = [clock / 3600, clock / 60 % 60, clock % 60].map(u64::from);
    unsafe { call(SET_CLOCK_TIME, &mut [h, m, s, 0]) };
}

/// Without the vehicle, onto the ground.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn start_teleport([x, y, z]: [f32; 3]) {
    let xy = u64::from(x.to_bits()) | u64::from(y.to_bits()) << 32;
    unsafe {
        call(
            START_PLAYER_TELEPORT,
            &mut [0, xy, z.to_bits().into(), 0, 0, 1, 0, 0, 0],
        )
    };
}

/// True once the player is there.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn teleported() -> bool {
    unsafe { call(UPDATE_PLAYER_TELEPORT, &mut [0, 0]) & 0xFF != 0 }
}

/// The game's lock for script functions.
struct ScriptLock;

impl ScriptLock {
    /// # Safety
    /// See `set_clock`.
    unsafe fn take() -> ScriptLock {
        type Lock = unsafe extern "system" fn(usize);
        unsafe { game::<Lock>(LOCK)(BASE.load(Ordering::Acquire) + SCRIPT_LOCK) };
        ScriptLock
    }
}

impl Drop for ScriptLock {
    fn drop(&mut self) {
        type Lock = unsafe extern "system" fn(usize);
        // SAFETY: taken in `take`.
        unsafe { game::<Lock>(UNLOCK)(BASE.load(Ordering::Acquire) + SCRIPT_LOCK) };
    }
}

/// What the mod has to know about the game in each frame.
#[derive(Clone, Copy)]
pub struct Facts {
    /// Who is played.
    pub played: u32,
    pub available: bool,
    /// Seconds of the day.
    pub clock: u32,
    /// The other main character, as the game keeps them.
    pub character: usize,
    /// Their body, 0 while they are not in the world.
    pub person: usize,
}

/// # Safety
/// See `set_clock`.
pub unsafe fn facts() -> Facts {
    type Number = unsafe extern "system" fn() -> u32;
    unsafe {
        let _lock = ScriptLock::take();
        let played = game::<unsafe extern "system" fn(u8) -> u32>(PLAYED)(0);
        let clock = [HOURS, MINUTES, SECONDS]
            .iter()
            .fold(0u32, |sum, at| sum * 60 + game::<Number>(*at)() % 60);
        let mut character = 0;
        let mut person = 0;
        if let Some(other) = other_than(played) {
            type Find = unsafe extern "system" fn(u32) -> *const u8;
            let definition = game::<Find>(DEFINITION)(other);
            if !definition.is_null() {
                character = definition.add(CHARACTER_AT).cast::<usize>().read();
            }
            if character != 0 {
                let body = ((character + BODY_AT) as *const *const u8).read();
                person = game::<unsafe extern "system" fn(*const u8) -> usize>(PERSON_OF)(body);
            }
        }
        Facts {
            played,
            available: game::<unsafe extern "system" fn() -> u8>(AVAILABLE)() != 0,
            clock: clock % 86_400,
            character,
            person,
        }
    }
}

/// Has the game bring a main character into the world.
///
/// # Safety
/// `character` is from this frame's `facts`. See `set_clock`.
pub unsafe fn bring(character: usize) {
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(usize, u8)>(BRING)(character, 1);
    }
}

/// Changes who is played, as the game's scripts do it.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn switch(name: u32) {
    type Switch = unsafe extern "system" fn(usize, u32, u8, u8, u8, usize);
    type Post = unsafe extern "system" fn(*const c_void, *mut News, u32);
    /// The game has 0xB0 bytes for it.
    #[repr(C, align(32))]
    struct News([u8; 0x100]);
    unsafe {
        let _lock = ScriptLock::take();
        let switcher = game::<unsafe extern "system" fn() -> usize>(SWITCHER)();
        let desk = ((BASE.load(Ordering::Acquire) + NEWS_DESK) as *const *const *const Post).read();
        if switcher < 0x1_0000 || desk.is_null() {
            return;
        }
        let mut news = News([0; 0x100]);
        game::<unsafe extern "system" fn(*mut News, u32)>(NEWS)(&mut news, name);
        (*(*desk).add(1))(desk.cast(), &mut news, 0);
        game::<Switch>(SWITCH)(switcher, name, 1, 1, 0, 0);
        game::<unsafe extern "system" fn(*mut News)>(NEWS_END)(&mut news);
    }
}

/// What scripts know a person by. Stays safe to use when they are gone.
pub type Handle = [u64; 2];

/// # Safety
/// `person` is a living person. See `set_clock`.
pub unsafe fn handle(person: *const u8) -> Handle {
    let mut out = [0u64; 2];
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(*const u8, *mut Handle, u32)>(HANDLE)(person, &mut out, 2);
    }
    out
}

/// Nothing hurts them and nothing upsets them, or everything does again.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn protect([a, b]: Handle, on: bool) {
    unsafe {
        call(SET_INVINCIBLE, &mut [a, b, on.into(), 0]);
        call(SET_CALM, &mut [a, b, on.into(), 0]);
    }
}

/// Puts a person on foot somewhere, the way a script does it.
///
/// # Safety
/// `person` is a living person, and this runs in place of `SCRIPTS`.
pub unsafe fn place(person: *const u8, [x, y, z]: [f32; 3], heading: f32, far: bool) {
    type Place = unsafe extern "system" fn(*const u8, f32, f32, f32, u32, u8, u8, f32);
    let flags = if far { TURN | FAR } else { TURN };
    unsafe {
        let _lock = ScriptLock::take();
        game::<Place>(PLACE)(person, x, y, z, flags, 0, 1, heading);
    }
}

fn game<T: Copy>(rva: usize) -> T {
    assert_eq!(size_of::<T>(), size_of::<usize>());
    let at = BASE.load(Ordering::Acquire) + rva;
    // SAFETY: only used below, with the types of the functions checked by `mismatch`.
    unsafe { std::mem::transmute_copy(&at) }
}

/// The replaced `HAND_OVER`.
///
/// # Safety
/// The arguments are what the game passed.
pub unsafe fn draw(drawable: *const u8, flags: u8) {
    type Step = unsafe extern "system" fn(*const u8, u8);
    if drawable.is_null() {
        return;
    }
    unsafe {
        if flags & 2 == 0 {
            game::<Step>(PREPARE)(drawable, flags);
        }
        game::<Step>(COPY)(drawable, flags);
    }
}

/// The skeleton `COPY` reads.
///
/// # Safety
/// `drawable` is what the game passed and not null.
pub unsafe fn skeleton(drawable: *const u8) -> *const u8 {
    unsafe {
        let info = drawable.add(0x100).cast::<*const u8>().read();
        info.add(0x1A0).cast::<*const u8>().read()
    }
}

/// # Safety
/// `id` belongs to a living person.
pub unsafe fn is_player(id: u32) -> bool {
    unsafe { game::<unsafe extern "system" fn(u32) -> u8>(IS_PLAYER)(id) != 0 }
}

/// # Safety
/// `id` belongs to a living person.
pub unsafe fn in_vehicle(id: u32) -> bool {
    unsafe { !game::<unsafe extern "system" fn(u32) -> *const u8>(VEHICLE)(id).is_null() }
}
