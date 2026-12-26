//! Typing in the chat. While it is open, and only then, every key goes to the
//! chat and none to the game: a hook takes them on a thread of its own.

use crate::chat::Typed;
use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

type Handle = *mut c_void;

#[repr(C)]
struct Stroke {
    key: u32,
    scan: u32,
    flags: u32,
    time: u32,
    more: usize,
}

#[repr(C)]
struct Message {
    window: Handle,
    what: u32,
    a: usize,
    b: isize,
    time: u32,
    at: [i32; 2],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SetWindowsHookExW(
        kind: i32,
        call: unsafe extern "system" fn(i32, usize, isize) -> isize,
        module: Handle,
        thread: u32,
    ) -> Handle;
    fn UnhookWindowsHookEx(hook: Handle) -> i32;
    fn CallNextHookEx(hook: Handle, code: i32, a: usize, b: isize) -> isize;
    fn PeekMessageW(to: *mut Message, window: Handle, from: u32, until: u32, take: u32) -> i32;
    fn MsgWaitForMultipleObjects(
        count: u32,
        what: *const Handle,
        all: i32,
        time: u32,
        wake: u32,
    ) -> u32;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetKeyState(key: i32) -> i16;
    fn GetForegroundWindow() -> Handle;
    fn GetWindowThreadProcessId(window: Handle, process: *mut u32) -> u32;
    fn GetKeyboardLayout(thread: u32) -> Handle;
    fn ToUnicodeEx(
        key: u32,
        scan: u32,
        state: *const [u8; 256],
        to: *mut u16,
        most: i32,
        flags: u32,
        layout: Handle,
    ) -> i32;
}

const BACK: u32 = 0x08;
const TAB: u32 = 0x09;
const ENTER: u32 = 0x0D;
const CAPS: u32 = 0x14;
const ESCAPE: u32 = 0x1B;
const LEFT_ALT: u32 = 0xA4;
const RIGHT_ALT: u32 = 0xA5;
const HELD: u8 = 0x80;

/// What one stroke comes to.
#[derive(Debug, Default, PartialEq)]
pub struct Stroked {
    /// The game and Windows hear of it as well.
    pub pass: bool,
    pub typed: Vec<Typed>,
}

/// The keyboard, as far as it was heard while the chat is open.
pub struct Keys {
    state: [u8; 256],
    /// Went down before, so the game has to hear them go up.
    before: HashSet<u32>,
    /// Went down here: the game hears nothing of them.
    taken: HashSet<u32>,
}

/// Left and right ones also count as the one key they are.
fn both(key: u32) -> Option<usize> {
    match key {
        0xA0 | 0xA1 => Some(0x10),
        0xA2 | 0xA3 => Some(0x11),
        LEFT_ALT | RIGHT_ALT => Some(0x12),
        _ => None,
    }
}

impl Keys {
    /// `down`: whether a key is held now.
    pub fn new(down: impl Fn(u32) -> bool, caps: bool) -> Keys {
        let before: HashSet<u32> = (0x08..0xFF).filter(|k| down(*k)).collect();
        let mut state = [0; 256];
        for key in &before {
            state[*key as usize] = HELD;
        }
        state[CAPS as usize] |= u8::from(caps);
        Keys {
            state,
            before,
            taken: HashSet::new(),
        }
    }

    /// Nothing is held any more that the game must not hear of.
    pub fn is_free(&self) -> bool {
        self.taken.is_empty()
    }

    fn held(&self, key: u32) -> bool {
        self.state[key as usize] & HELD != 0
    }

    /// `letters`: what the keyboard makes of a key with others held.
    pub fn stroke(
        &mut self,
        key: u32,
        down: bool,
        open: bool,
        letters: impl FnOnce(&[u8; 256]) -> Vec<char>,
    ) -> Stroked {
        let pass = Stroked {
            pass: true,
            typed: Vec::new(),
        };
        if key >= 0xFF && key != 0xE7 {
            return pass;
        }
        let at = key as usize;
        self.state[at] = self.state[at] & !HELD | if down { HELD } else { 0 };
        if let Some(one) = both(key) {
            let other = (0xA0..=0xA5).any(|k| both(k) == Some(one) && self.held(k));
            self.state[one] = if other { HELD } else { 0 };
        }
        if !down {
            let ours = self.taken.remove(&key);
            self.before.remove(&key);
            return if ours { Stroked::default() } else { pass };
        }
        if self.before.contains(&key) {
            // Held since before, like the key that opened the chat.
            return Stroked::default();
        }
        let again = self.taken.contains(&key);
        if !open {
            return if again { Stroked::default() } else { pass };
        }
        // Alt and the Windows key are for Windows, but the right Alt writes
        // letters on many keyboards. The F keys are for larp and the mod.
        let windows = matches!(key, 0x5B | 0x5C | LEFT_ALT | 0x70..=0x87 | 0xAD..=0xB3);
        let menu = self.held(LEFT_ALT) || self.held(0x5B) || self.held(0x5C);
        if windows || menu {
            return pass;
        }
        self.taken.insert(key);
        let typed = match key {
            BACK => vec![Typed::Back],
            ENTER if !again => vec![Typed::Send],
            ESCAPE if !again => vec![Typed::Close],
            CAPS if !again => {
                self.state[CAPS as usize] ^= 1;
                Vec::new()
            }
            ENTER | ESCAPE | CAPS | TAB | 0x10..=0x12 | 0xA0..=0xA5 => Vec::new(),
            _ => letters(&self.state)
                .into_iter()
                .filter(|c| !c.is_control())
                .map(Typed::Letter)
                .collect(),
        };
        Stroked { pass: false, typed }
    }
}

static KEYS: Mutex<Option<Keys>> = Mutex::new(None);
static RUNS: AtomicBool = AtomicBool::new(false);

fn game_in_front() -> bool {
    let mut process = 0u32;
    // SAFETY: plain queries.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut process);
    }
    process == std::process::id()
}

unsafe fn letters(stroke: &Stroke, state: &[u8; 256]) -> Vec<char> {
    let mut out = [0u16; 8];
    // SAFETY: the room is as long as said.
    let count = unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
        let layout = GetKeyboardLayout(thread);
        ToUnicodeEx(
            stroke.key,
            stroke.scan,
            state,
            out.as_mut_ptr(),
            8,
            0,
            layout,
        )
    };
    // Less than none: an accent that waits for its letter.
    let units = out[..count.clamp(0, 8) as usize].iter().copied();
    char::decode_utf16(units).flatten().collect()
}

unsafe extern "system" fn heard(code: i32, what: usize, at: isize) -> isize {
    const DOWN: usize = 0x100;
    const SYSTEM_DOWN: usize = 0x104;
    let next = || unsafe { CallNextHookEx(std::ptr::null_mut(), code, what, at) };
    if code < 0 || !game_in_front() {
        return next();
    }
    let work = || {
        // SAFETY: Windows hands over a stroke with this code.
        let stroke = unsafe { &*(at as *const Stroke) };
        let down = matches!(what, DOWN | SYSTEM_DOWN);
        let mut keys = KEYS.lock().unwrap_or_else(PoisonError::into_inner);
        let keys = keys.as_mut()?;
        let open = crate::talk_open();
        let done = keys.stroke(stroke.key, down, open, |state| unsafe {
            letters(stroke, state)
        });
        done.typed.into_iter().for_each(crate::talk_key);
        Some(done.pass)
    };
    // A panic must not go through Windows.
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) {
        Ok(Some(false)) => 1,
        _ => next(),
    }
}

/// Takes the keys until the chat is closed. False when they can't be taken.
pub fn start(module: usize) -> bool {
    if RUNS.swap(true, Ordering::AcqRel) {
        return true;
    }
    let (tell, told) = std::sync::mpsc::channel();
    let work = move || {
        const KEYBOARD: i32 = 13;
        const ALL: u32 = 0x4FF;
        // SAFETY: plain queries, and a hook that this thread serves and ends.
        unsafe {
            let caps = GetKeyState(CAPS as i32) & 1 != 0;
            let keys = Keys::new(|k| GetAsyncKeyState(k as i32) < 0, caps);
            *KEYS.lock().unwrap_or_else(PoisonError::into_inner) = Some(keys);
            let hook = SetWindowsHookExW(KEYBOARD, heard, module as Handle, 0);
            let _ = tell.send(!hook.is_null());
            let mut closed: Option<Instant> = None;
            while !hook.is_null() {
                MsgWaitForMultipleObjects(0, std::ptr::null(), 0, 50, ALL);
                let mut message = std::mem::zeroed::<Message>();
                while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, 1) != 0 {}
                if !game_in_front() {
                    crate::talk_key(Typed::Close);
                    break;
                }
                if crate::talk_open() {
                    closed = None;
                    continue;
                }
                // Until the key that closed it is up again.
                let since = *closed.get_or_insert_with(Instant::now);
                let free = (KEYS.lock().unwrap_or_else(PoisonError::into_inner).as_ref())
                    .is_none_or(Keys::is_free);
                if free || since.elapsed() > Duration::from_secs(3) {
                    break;
                }
            }
            if !hook.is_null() {
                UnhookWindowsHookEx(hook);
            }
        }
        RUNS.store(false, Ordering::Release);
    };
    let started = std::thread::Builder::new().spawn(work).is_ok();
    if !started {
        RUNS.store(false, Ordering::Release);
    }
    started && told.recv_timeout(Duration::from_secs(1)) == Ok(true)
}
