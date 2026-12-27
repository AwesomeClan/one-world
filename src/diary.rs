//! The guest's log goes to the host while they play, so that what went wrong
//! can be seen on one PC. It goes over the same sealed connection as the rest,
//! without internet addresses and names of Windows users. A file
//! `one-world-no-log.txt` next to the mod keeps it at home, and the guest can
//! switch it on and off in the menu.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// What waits while nobody listens. The oldest goes first.
const MOST: usize = 512 * 1024;
const CUT: usize = 64 * 1024;
/// One message.
const PIECE: usize = 1000;
const RESEND: Duration = Duration::from_millis(250);
/// More than this of one evening is not kept.
const MOST_KEPT: usize = 64 * 1024 * 1024;
/// Of a log from before.
const TAIL: usize = 24 * 1024;
const FILE: &str = "one-world-friend.log";
/// While this is there the log stays here.
const NOT: &str = "one-world-no-log.txt";

/// The log on its way out: a row of bytes, of which the other side has all
/// before `done`.
#[derive(Default)]
pub struct Out {
    /// This start of the game, never 0 once it goes out.
    run: u32,
    done: u32,
    bytes: VecDeque<u8>,
    sent: Option<Instant>,
}

impl Out {
    pub fn new(run: u32) -> Out {
        Out {
            run,
            ..Out::default()
        }
    }

    pub fn add(&mut self, line: &str) {
        self.bytes.extend(line.bytes().chain(*b"\n"));
        if self.bytes.len() > MOST {
            let end = self.bytes.iter().skip(CUT).position(|b| *b == b'\n');
            let cut = end.map_or(self.bytes.len(), |e| CUT + e + 1);
            self.bytes.drain(..cut);
            self.done = self.done.wrapping_add(cut as u32);
            self.sent = None;
        }
    }

    /// The next piece, or the same again when nobody said that it came.
    pub fn next(&mut self, now: Instant) -> Option<(u32, u32, Vec<u8>)> {
        if self.bytes.is_empty() || self.sent.is_some_and(|t| now - t < RESEND) {
            return None;
        }
        self.sent = Some(now);
        let piece = self.bytes.iter().take(PIECE).copied().collect();
        Some((self.run, self.done, piece))
    }

    pub fn got(&mut self, run: u32, next: u32) {
        let many = next.wrapping_sub(self.done) as usize;
        if run == self.run && (1..=self.bytes.len()).contains(&many) {
            self.bytes.drain(..many);
            self.done = next;
            self.sent = None;
        }
    }
}

/// The same on its way in.
#[derive(Default)]
pub struct In {
    from: Option<(u32, u32)>,
}

impl In {
    /// What is new of a piece, and what to answer.
    pub fn add(&mut self, run: u32, at: u32, data: &[u8]) -> (Vec<u8>, u32) {
        let mut out = Vec::new();
        let next = match self.from {
            Some((r, next)) if r == run => next,
            _ => {
                out.extend(b"==== the friend's log ====\n");
                at
            }
        };
        let ahead = at.wrapping_sub(next);
        let known = if ahead == 0 {
            0
        } else if ahead < 1 << 31 {
            out.extend(b"\n==== a part is missing ====\n");
            0
        } else {
            next.wrapping_sub(at) as usize
        };
        let next = match data.get(known..) {
            Some(new) => {
                let plain = |b: &&u8| **b >= b' ' || **b == b'\n';
                out.extend(new.iter().filter(plain));
                at.wrapping_add(data.len() as u32)
            }
            None => next,
        };
        self.from = Some((run, next));
        (out, next)
    }
}

/// Without internet addresses and names of Windows users.
pub fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while !rest.is_empty() {
        let digits = |c: char| c.is_ascii_digit() || c == '.';
        let long = rest.find(|c| !digits(c)).unwrap_or(rest.len());
        let word = &rest[..long];
        let parts = word.trim_end_matches('.').split('.');
        if parts.filter(|p| !p.is_empty()).count() == 4 {
            out.push_str("x.x.x.x");
        } else {
            out.push_str(word);
        }
        rest = &rest[long..];
        let Some(c) = rest.chars().next() else { break };
        const USERS: &str = "users";
        let folder = rest.get(1..1 + USERS.len());
        if matches!(c, '\\' | '/') && folder.is_some_and(|f| f.eq_ignore_ascii_case(USERS)) {
            let after = &rest[1 + USERS.len()..];
            let name = after.trim_start_matches(['\\', '/']);
            let end = name.find(['\\', '/', '"']).unwrap_or(name.len());
            out.push_str("\\Users\\...");
            rest = &name[end..];
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Of the launcher's list of crashes: when, what and where, not what was in the
/// memory.
pub fn crash_lines(text: &str) -> Vec<&str> {
    let keep = |l: &&str| !l.contains("->") && !l.trim().is_empty() && l.len() < 300;
    let lines: Vec<&str> = text.lines().filter(keep).collect();
    lines[lines.len().saturating_sub(60)..].to_vec()
}

static OUT: Mutex<Option<Out>> = Mutex::new(None);
static IN: Mutex<Option<(In, Option<std::fs::File>, usize)>> = Mutex::new(None);
/// Until the role is known everything is kept.
static OFF: AtomicBool = AtomicBool::new(false);
static GOES: AtomicBool = AtomicBool::new(false);
static TELL: AtomicBool = AtomicBool::new(false);

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A line of our own log. Never writes to it.
pub fn line(line: &str) {
    if OFF.load(Ordering::Relaxed) {
        return;
    }
    let run = || {
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        time.map_or(1, |t| t.as_millis() as u32).max(1)
    };
    locked(&OUT)
        .get_or_insert_with(|| Out::new(run()))
        .add(&plain(line));
}

fn tail(path: &std::path::Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let long = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(long.saturating_sub(TAIL as u64)))
        .ok()?;
    let mut bytes = Vec::new();
    file.take(TAIL as u64).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Once the role is known.
pub fn begin(host: bool) {
    if host || crate::beside_dll(NOT).exists() {
        OFF.store(true, Ordering::Relaxed);
        *locked(&OUT) = None;
        if !host {
            TELL.store(true, Ordering::Relaxed);
            crate::say("one-world-no-log.txt is there: the log stays on this PC");
        }
        return;
    }
    GOES.store(true, Ordering::Relaxed);
    TELL.store(true, Ordering::Relaxed);
    crate::say("this log goes to the friend while you play");
    // How it ended the last time, for after a crash.
    if let Some(text) = tail(&crate::beside_dll("one-world-before.log")) {
        let lines: Vec<&str> = text.lines().skip(1).collect();
        line("---- the end of the log from before");
        lines[lines.len().saturating_sub(60)..]
            .iter()
            .for_each(|l| line(l));
    }
    let games = std::fs::read_dir(crate::beside_dll("").join("..").join("data"));
    for game in games.into_iter().flatten().flatten() {
        let path = game.path().join("crashes.log");
        let when = path.metadata().and_then(|m| m.modified()).ok();
        let ago = when.and_then(|w| w.elapsed().ok());
        if let (Some(ago), Some(text)) = (ago, tail(&path)) {
            line(&format!(
                "---- the launcher's last crash, {} minutes ago",
                ago.as_secs() / 60
            ));
            crash_lines(&text).iter().for_each(|l| line(l));
        }
    }
    line("---- now");
}

/// The guest switched it on or off, which holds for the next times as well.
pub fn turn() {
    let file = crate::beside_dll(NOT);
    if state() == 1 {
        if let Err(e) = std::fs::write(&file, "") {
            crate::say(&format!("the log can't be kept here: {e}"));
        }
        crate::say("the log stays on this PC from now on");
        GOES.store(false, Ordering::Relaxed);
        OFF.store(true, Ordering::Relaxed);
        *locked(&OUT) = None;
        return;
    }
    if let Err(e) = std::fs::remove_file(&file)
        && file.exists()
    {
        crate::say(&format!("the log can't be switched on: {e}"));
        return;
    }
    OFF.store(false, Ordering::Relaxed);
    let until_now = tail(&crate::beside_dll("one-world.log"));
    begin(false);
    if let Some(text) = until_now {
        line("---- the log of this game until now");
        text.lines().skip(1).for_each(line);
    }
}

/// What becomes of our log: 0 while that is not known, 1 when it goes out, 2
/// when a file keeps it here.
pub fn state() -> u8 {
    match (GOES.load(Ordering::Relaxed), OFF.load(Ordering::Relaxed)) {
        (true, _) => 1,
        (false, true) => 2,
        _ => 0,
    }
}

/// The friend said what becomes of theirs.
pub fn told(state: u8) {
    static BEFORE: AtomicU8 = AtomicU8::new(0);
    if BEFORE.swap(state, Ordering::Relaxed) == state {
        return;
    }
    match state {
        1 => crate::say("the friend's log comes to one-world-friend.log"),
        2 => crate::say(
            "the friend's log stays on their PC: one-world-no-log.txt is next to their mod",
        ),
        _ => {}
    }
}

/// Whether the player still has to be told that their log goes out.
pub fn to_be_told() -> bool {
    TELL.swap(false, Ordering::Relaxed)
}

pub fn next() -> Option<(u32, u32, Vec<u8>)> {
    if !GOES.load(Ordering::Relaxed) {
        return None;
    }
    locked(&OUT).as_mut()?.next(Instant::now())
}

pub fn got(run: u32, next: u32) {
    if let Some(out) = locked(&OUT).as_mut() {
        out.got(run, next);
    }
}

/// A piece of the friend's log. Back comes what to answer.
pub fn heard(run: u32, at: u32, data: &[u8]) -> u32 {
    let mut all = locked(&IN);
    let (reader, file, kept) = all.get_or_insert_with(|| {
        // The one from before stays.
        let _ = std::fs::rename(
            crate::beside_dll(FILE),
            crate::beside_dll("one-world-friend-before.log"),
        );
        let file = std::fs::File::create(crate::beside_dll(FILE));
        if let Err(e) = &file {
            crate::say(&format!("the friend's log can't be written: {e}"));
        }
        let file = file.ok();
        (In::default(), file, 0)
    });
    let (new, next) = reader.add(run, at, data);
    *kept += new.len();
    if let Some(file) = file.as_mut().filter(|_| *kept < MOST_KEPT) {
        let _ = file.write_all(&new);
    }
    next
}
