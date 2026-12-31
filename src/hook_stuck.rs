//! Where the game stands when it does not go on any more. A crash leaves a
//! report, a game that hangs leaves nothing: with this the log says which code
//! its thread waits in, ours, the game's or the graphics'.

use super::hook_tiny::Stand;
use super::*;

/// The game's own thread, the one its scripts run in.
static GAME: AtomicU32 = AtomicU32::new(0);
/// How much of its stack is looked at, in numbers of 8 bytes.
const DEEP: usize = 4096;
/// So many places are named.
const TOLD: usize = 28;
/// The game's code ends before this.
const CODE_ENDS: usize = 0x5F0_0000;

/// Called by the game's own thread.
pub fn goes_on() {
    // SAFETY: a plain question.
    GAME.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
}

/// What the system knows about a place in memory.
struct About {
    /// Where what was loaded there begins.
    whole: usize,
    begin: usize,
    end: usize,
    runs: bool,
}

fn about(at: usize) -> Option<About> {
    const THERE: u32 = 0x1000;
    /// Code that can be read too.
    const RUNS: u32 = 0x20 | 0x40 | 0x80;
    /// Reading there is refused, or sets something off.
    const NOT_TO_READ: u32 = 0x101;
    let mut a = [0u64; 6];
    // SAFETY: a plain question, with room for the answer.
    if unsafe { VirtualQuery(at as _, &mut a, size_of_val(&a)) } == 0 {
        return None;
    }
    let (state, how) = (a[4] as u32, (a[4] >> 32) as u32);
    (state == THERE && how & NOT_TO_READ == 0).then_some(About {
        whole: a[1] as usize,
        begin: a[0] as usize,
        end: (a[0] + a[3]) as usize,
        runs: how & RUNS != 0,
    })
}

/// Whether a call ends with the last of these bytes.
fn is_call(before: [u8; 7]) -> bool {
    let [a, b, c, d, e, f, g] = before;
    // To a place that is written there, or that a number or memory says.
    c == 0xE8
        || f == 0xFF && matches!(g, 0xD0..=0xD7 | 0x10..=0x17)
        || e == 0xFF && (0x50..=0x57).contains(&f)
        || d == 0xFF && e == 0x54
        || b == 0xFF && (c == 0x15 || (0x90..=0x97).contains(&c))
        || a == 0xFF && b == 0x94
}

/// Whose code that is and how far into it, without any path.
fn name(at: usize, whole: usize) -> String {
    let base = BASE.load(Ordering::Acquire);
    if at.wrapping_sub(base) < CODE_ENDS {
        return format!("game+{:x}", at - base);
    }
    let mut path = [0u16; 512];
    // Not the usual question: that one waits for a lock which whoever hangs may
    // have.
    // SAFETY: writes no more than there is room.
    let long =
        unsafe { K32GetMappedFileNameW(GetCurrentProcess(), at as _, path.as_mut_ptr(), 512) };
    let path = String::from_utf16_lossy(&path[..(long as usize).min(512)]);
    let file = path.rsplit('\\').next().unwrap_or_default();
    let file = if file.is_empty() {
        "code of nobody"
    } else {
        file
    };
    format!("{file}+{:x}", at.wrapping_sub(whole))
}

/// Where the game's thread stands now, and who called whom before that, the
/// last first. Some of it may be left over from calls that are done.
pub fn stands() -> Option<String> {
    const STOP_AND_SEE: u32 = 2 | 8;
    /// Of what is told about a thread: which parts, its stack and its code.
    const PARTS: usize = 0x30;
    const STACK: usize = 0x98;
    const CODE: usize = 0xF8;

    let id = GAME.load(Ordering::Relaxed);
    // SAFETY: a plain question.
    if id == 0 || id == unsafe { GetCurrentThreadId() } {
        return None;
    }
    let mut stand = Stand([0; 1232]);
    stand.0[PARTS..PARTS + 4].copy_from_slice(&0x10_0001u32.to_le_bytes());
    let mut stack = vec![0usize; DEEP];
    let mut many = 0;
    let word = |stand: &Stand, at: usize| {
        let mut word = [0; 8];
        word.copy_from_slice(&stand.0[at..at + 8]);
        usize::from_le_bytes(word)
    };
    // SAFETY: the thread is let go on in every case. While it stands still
    // nothing here asks for memory or a lock: it may have that. Its stack is
    // read up to where the system says that it ends.
    let known = unsafe {
        let thread = OpenThread(STOP_AND_SEE, 0, id);
        if thread.is_null() {
            return None;
        }
        let stopped = SuspendThread(thread) != u32::MAX;
        let known = stopped && GetThreadContext(thread, &mut stand) != 0;
        let from = word(&stand, STACK);
        if known
            && from.is_multiple_of(8)
            && let Some(there) = about(from)
        {
            many = ((there.end - from) / 8).min(DEEP);
            std::ptr::copy_nonoverlapping(from as *const usize, stack.as_mut_ptr(), many);
        }
        if stopped {
            ResumeThread(thread);
        }
        CloseHandle(thread);
        known
    };
    if !known {
        return None;
    }
    let now = word(&stand, CODE);
    let mut out = vec![name(now, about(now).map_or(0, |a| a.whole))];
    for at in &stack[..many] {
        let Some(there) = about(*at).filter(|a| a.runs && *at >= a.begin + 7) else {
            continue;
        };
        // SAFETY: the 7 bytes before it are in the same stretch, which can be
        // read.
        let before = unsafe { (*at as *const u8).sub(7).cast::<[u8; 7]>().read() };
        if is_call(before) {
            out.push(name(*at, there.whole));
        }
        if out.len() >= TOLD {
            break;
        }
    }
    Some(out.join(" < "))
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
    fn OpenThread(may: u32, inherit: i32, id: u32) -> *mut c_void;
    fn SuspendThread(thread: *mut c_void) -> u32;
    fn ResumeThread(thread: *mut c_void) -> u32;
    fn GetThreadContext(thread: *mut c_void, to: *mut Stand) -> i32;
    fn CloseHandle(what: *mut c_void) -> i32;
    fn K32GetMappedFileNameW(
        program: *mut c_void,
        at: *const c_void,
        name: *mut u16,
        long: u32,
    ) -> u32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_are_known() {
        assert!(is_call([0x90, 0x90, 0xE8, 1, 2, 3, 4]));
        assert!(is_call([0x90, 0xFF, 0x15, 1, 2, 3, 4]));
        assert!(is_call([0x90, 0x90, 0x90, 0x90, 0x90, 0xFF, 0xD0]));
        assert!(is_call([0x90, 0x90, 0x90, 0x90, 0xFF, 0x50, 0x18]));
        assert!(!is_call([0x90; 7]));
    }
}
