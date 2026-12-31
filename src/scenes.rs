//! A cutscene of the story, played by the guest's own game. The host tells which
//! scene has its camera, where it is and who has which part. The guest's game
//! makes the same one, with those who stand for them there, and goes along with
//! the host's time. Until it runs, and whenever it can not, the guest sees the
//! host's camera as before (`hook::film`).

use crate::fight::Event;
use crate::garage::Someone;
use crate::hook::hook_scenes::{self, Made, Picture, Role};
use crate::hook::{self, Handle};
use crate::link::Link;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Next to the mod this file turns it off: the guest only gets the camera.
const NOT: &str = "one-world-camera-only.txt";
/// The scenes that play now, one name in each line. What is still in there when
/// the game starts did not end well.
const TRIED: &str = "one-world-scenes-tried.txt";
/// After so many of them no scene is played any more, until the file is gone.
const MOST_BAD: usize = 3;
/// How many parts are told at most.
pub const MOST_PARTS: usize = 64;

/// No scene is longer, in seconds.
pub const MOST_SECONDS: f32 = 86_400.0;
/// The host: the picture was another one's for so long, so the scene is over.
const OVER: Duration = Duration::from_millis(700);
/// The guest: so long until everybody is ready for it, and for how long it
/// waits for those who are missing.
const READY: Duration = Duration::from_millis(150);
const WAITS: Duration = Duration::from_secs(5);
const LOADS: Duration = Duration::from_secs(10);
const STARTS: Duration = Duration::from_secs(2);
/// Without its camera on the screen, or word from the host's.
const UNSEEN: Duration = Duration::from_millis(1500);
const LOST: Duration = Duration::from_secs(1);
/// The host's stands still.
const STILL: Duration = Duration::from_millis(300);
/// Seconds: what is as good as together, when it goes faster or slower to get
/// there, and what it can not make up for.
const TOGETHER: f32 = 0.08;
const APART: f32 = 0.25;
const TOO_FAR: f32 = 15.0;
/// How fast and how slow it goes for that.
const RATES: [f32; 2] = [0.6, 1.4];
const SAYS: Duration = Duration::from_secs(5);

/// Who has a part, in a way both games know.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Who {
    Host,
    Guest,
    /// Somebody or a car of the host's game or the guest's, by its number there.
    Hosts(u32),
    Guests(u32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Part {
    pub role: u32,
    pub who: Who,
    pub how: u8,
    /// The script says it is them. Else the scene found them by itself, and may
    /// do so again.
    pub given: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Told {
    /// The host's number of it.
    pub own: u32,
    pub made: Made,
    pub parts: Vec<Part>,
}

fn locked<T>(what: &'static Mutex<T>) -> MutexGuard<'static, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Host {
    /// The scene, and whether the guest was told of it.
    on: Option<(u32, bool)>,
    lost: Option<Instant>,
}

static HOST: Mutex<Host> = Mutex::new(Host {
    on: None,
    lost: None,
});

/// The host's side, one frame: what the guest needs for the scene that has the
/// picture. Its number and its time, to go with the camera.
///
/// `filmed`: the camera is told, too. `who`: we and the friend's body. `theirs`:
/// the friend's cars, by their number over there.
///
/// # Safety
/// In place of the game's scripts step.
pub unsafe fn host(
    link: &Link,
    filmed: bool,
    who: [Option<u32>; 2],
    theirs: &[(u32, *const u8)],
) -> Option<(u32, f32)> {
    let mut host = locked(&HOST);
    let now = Instant::now();
    if !filmed || unsafe { hook_scenes::picture() } != Picture::Story {
        let (own, told) = host.on?;
        if host.lost.get_or_insert(now).elapsed() >= OVER {
            *host = Host::default();
            if told {
                link.tell(&Event::SceneOver(own));
            }
        }
        return None;
    }
    host.lost = None;
    let was = host.on.map(|o| o.0);
    let (own, seconds) = unsafe { hook_scenes::with_camera(was) }?;
    if was != Some(own) {
        if let Some((old, true)) = host.on {
            link.tell(&Event::SceneOver(old));
        }
        let told = match unsafe { hook_scenes::describe(own) } {
            Err(why) => {
                crate::say(&format!(
                    "scene: number {own} has the picture, the friend only gets its camera: {why}"
                ));
                false
            }
            Ok((made, roles)) => {
                let told = tell(own, made, &roles, who, theirs, seconds);
                link.tell(&Event::Scene(told));
                true
            }
        };
        host.on = Some((own, told));
    }
    // The other side takes no message with a time that is none.
    let good = seconds.is_finite() && (0.0..MOST_SECONDS).contains(&seconds);
    (host.on?.1 && good).then_some((own, seconds))
}

fn tell(
    own: u32,
    made: Made,
    roles: &[Role],
    who: [Option<u32>; 2],
    theirs: &[(u32, *const u8)],
    seconds: f32,
) -> Told {
    let part = |role: &Role| {
        let id = Some(role.who);
        let car = theirs
            .iter()
            .find(|c| !c.1.is_null() && role.who == unsafe { hook::number_of(c.1) });
        let is = match car {
            _ if id == who[0] => Who::Host,
            _ if id == who[1] => Who::Guest,
            Some((number, _)) => Who::Guests(*number),
            None if crate::crowd::is_person(role.who) || crate::crowd::is_car(role.who) => {
                Who::Hosts(role.who)
            }
            // Things: the scene has its own, or they are shown as before.
            None => return None,
        };
        Some(Part {
            role: role.role,
            who: is,
            how: role.how,
            given: role.given,
        })
    };
    let mut parts: Vec<Part> = roles.iter().filter_map(part).collect();
    parts.truncate(MOST_PARTS);
    let has = |who| parts.iter().any(|p| p.who == who);
    crate::say(&format!(
        "scene: {:08x} has the picture (number {own}), told to the friend at {seconds:.1} s of it: \
         {} parts, {} of them given by a script, {} are things and not told; we have one: {}, \
         the friend: {}; at {:.1} {:.1} {:.1}, flags {:x}",
        made.name,
        roles.len(),
        roles.iter().filter(|r| r.given).count(),
        roles.len() - parts.len(),
        has(Who::Host),
        has(Who::Guest),
        made.place[0],
        made.place[1],
        made.place[2],
        made.flags
    ));
    Told { own, made, parts }
}

/// Our own scene that goes along with the host's.
struct Play {
    /// The host's number of it, and ours.
    there: u32,
    own: u32,
    name: u32,
    since: Instant,
    started: Option<Instant>,
    runs: Option<Instant>,
    /// When its camera had the picture last.
    seen: Option<Instant>,
    heard: Instant,
    /// The host said it is over.
    over: bool,
    /// Those of this game who are in it.
    acting: Vec<u32>,
    rate: f32,
    paused: bool,
    /// The host's time, and since when it is that.
    host: (f32, Instant),
    said: Instant,
    worst: f32,
}

struct Guest {
    told: Option<(Told, Instant)>,
    play: Option<Play>,
}

static GUEST: Mutex<Guest> = Mutex::new(Guest {
    told: None,
    play: None,
});
/// Our own runs, the host's camera is not needed.
static PLAYS: AtomicBool = AtomicBool::new(false);
/// Those the scene moves now, by their number here. Nobody else may.
static ACTING: Mutex<Vec<u32>> = Mutex::new(Vec::new());

pub fn plays() -> bool {
    PLAYS.load(Ordering::Relaxed)
}

/// We watch a scene, in one way or the other.
pub fn watches() -> bool {
    hook::films() || plays()
}

/// There is one to play, or it plays already.
pub fn wanted() -> bool {
    let guest = locked(&GUEST);
    guest.told.is_some() || guest.play.is_some()
}

pub fn acts(number: u32) -> bool {
    locked(&ACTING).contains(&number)
}

fn off() -> bool {
    static OFF: OnceLock<bool> = OnceLock::new();
    *OFF.get_or_init(|| {
        let off = crate::beside_dll(NOT).exists();
        if off {
            crate::say(&format!("{NOT} is there: of cutscenes only the camera"));
        }
        off
    })
}

/// The names of scenes the game ended in the middle of, in its earlier runs.
fn bad() -> &'static [u32] {
    static BAD: OnceLock<Vec<u32>> = OnceLock::new();
    BAD.get_or_init(|| {
        let bad =
            read_tried(&std::fs::read_to_string(crate::beside_dll(TRIED)).unwrap_or_default());
        if !bad.is_empty() {
            crate::say(&format!(
                "scene: the game ended while {} of them played here ({TRIED}): {}",
                bad.len(),
                match bad.len() >= MOST_BAD {
                    true => "none is played any more, only the camera is shown",
                    false => "those are not played again, only their camera is shown",
                }
            ));
        }
        bad
    })
}

pub fn read_tried(text: &str) -> Vec<u32> {
    let mut out: Vec<u32> = text
        .lines()
        .filter_map(|l| u32::from_str_radix(l.trim(), 16).ok())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Notes which scene plays now, so that it is known after a crash. False when
/// that can not be written down.
fn note(now: Option<u32>) -> bool {
    let file = crate::beside_dll(TRIED);
    let all = bad().iter().copied().chain(now);
    let text: String = all.map(|n| format!("{n:08x}\n")).collect();
    match text.is_empty() {
        true => std::fs::remove_file(file).is_ok(),
        false => std::fs::write(file, text).is_ok(),
    }
}

/// The host has a scene.
pub fn heard(told: Told) {
    if off() {
        return;
    }
    let name = told.made.name;
    if bad().contains(&name) || bad().len() >= MOST_BAD {
        crate::say(&format!(
            "scene: {name:08x} is NOT played here: {TRIED} says so, only its camera is shown"
        ));
        return;
    }
    let given = |given| told.parts.iter().filter(|p| p.given == given).count();
    crate::say(&format!(
        "scene: the friend's game plays {name:08x} (number {} there), with {} parts from a \
         script and {} of its own",
        told.own,
        given(true),
        given(false)
    ));
    locked(&GUEST).told = Some((told, Instant::now()));
}

pub fn heard_over(own: u32) {
    let mut guest = locked(&GUEST);
    guest.told.take_if(|t| t.0.own == own);
    if let Some(play) = guest.play.as_mut().filter(|p| p.there == own) {
        play.over = true;
    }
}

/// What the guest's side has to know in a frame.
pub struct Now<'a> {
    /// The host's number and time of its scene, as this frame shows the host.
    pub film: Option<(u32, f32)>,
    /// We, and who stands for the host.
    pub who: [Option<Someone>; 2],
    /// Those of the street, and cars.
    pub find: &'a dyn Fn(Who) -> Option<(Handle, *const u8)>,
}

/// The guest's side, one frame.
///
/// # Safety
/// In place of the game's scripts step; what is in `now` is of this frame.
pub unsafe fn step(now: &Now) {
    let mut guest = locked(&GUEST);
    if let Some(play) = &mut guest.play {
        if let Some(why) = unsafe { play.go_on(now) } {
            unsafe { play.end(why) };
            guest.play = None;
        }
        return;
    }
    let Some((told, since)) = &guest.told else {
        return;
    };
    if let Some((_, at)) = now.film.filter(|f| f.0 == told.own && f.1 > TOO_FAR) {
        crate::say(&format!(
            "scene: {:08x} is NOT played here, only its camera is shown: the host's is at {at:.1} s of it",
            told.made.name
        ));
        guest.told = None;
        return;
    }
    // Whoever stands for a player is let go of first.
    if since.elapsed() < READY || hook::waits_for_loading() {
        if since.elapsed() > WAITS {
            crate::say(&format!(
                "scene: {:08x} is NOT played here, only its camera is shown: our game is loading",
                told.made.name
            ));
            guest.told = None;
        }
        return;
    }
    let find = |who: Who| match who {
        Who::Host => now.who[1].map(|w| (w.handle, w.person)),
        Who::Guest => now.who[0].map(|w| (w.handle, w.person)),
        other => (now.find)(other),
    };
    let found: Vec<_> = told.parts.iter().map(|p| (p, find(p.who))).collect();
    let missing: Vec<String> = found
        .iter()
        .filter(|(p, is)| p.given && is.is_none())
        .map(|(p, _)| format!("{:08x} {:?}", p.role, p.who))
        .collect();
    if !missing.is_empty() {
        if since.elapsed() > WAITS {
            crate::say(&format!(
                "scene: {:08x} is NOT played here, only its camera is shown: not in our game: {}",
                told.made.name,
                missing.join(", ")
            ));
            guest.told = None;
        }
        return;
    }
    let there: Vec<_> = found
        .iter()
        .filter_map(|(p, is)| is.map(|(handle, at)| (p, handle, at)))
        .filter(|(_, handle, _)| *handle != [0; 2])
        .collect();
    let parts: Vec<(u32, Handle, u8)> = there.iter().map(|(p, h, _)| (p.role, *h, p.how)).collect();
    let acting: Vec<u32> = there
        .iter()
        .map(|(_, _, at)| unsafe { hook::number_of(*at) })
        .collect();
    let noted = note(Some(told.made.name));
    let own = noted.then(|| unsafe { hook_scenes::make(&told.made, &parts) });
    let at = Instant::now();
    let (told, _) = guest.told.take().expect("just looked at");
    let Some(own) = own.flatten() else {
        note(None);
        crate::say(&format!(
            "scene: {:08x} is NOT played here, only its camera is shown: {}",
            told.made.name,
            match noted {
                true => "the game did not make it",
                false => "the file for it can not be written",
            }
        ));
        return;
    };
    crate::say(&format!(
        "scene: {:08x} made here (number {own}) with {} of {} parts, loads",
        told.made.name,
        parts.len(),
        told.parts.len()
    ));
    guest.play = Some(Play {
        there: told.own,
        own,
        name: told.made.name,
        since: at,
        started: None,
        runs: None,
        seen: None,
        heard: at,
        over: false,
        acting,
        rate: 1.0,
        paused: false,
        host: (0.0, at),
        said: at,
        worst: 0.0,
    });
}

/// Ends ours at once: the mod is off, or the friend is gone.
///
/// # Safety
/// In place of the game's scripts step.
pub unsafe fn stop() {
    let mut guest = locked(&GUEST);
    guest.told = None;
    if let Some(mut play) = guest.play.take() {
        unsafe { play.end("nobody to watch it with") };
    }
}

/// How fast ours has to go, `lag` seconds behind the host's.
pub fn rate_for(lag: f32, now: f32) -> f32 {
    // Once together it goes as it is made to, or voices would never sound right.
    let near = if now == 1.0 { APART } else { TOGETHER };
    match lag.abs() < near {
        true => 1.0,
        false => (1.0 + lag * 0.5).clamp(RATES[0], RATES[1]),
    }
}

impl Play {
    /// Why it is over, `None` while it goes on.
    unsafe fn go_on(&mut self, now: &Now) -> Option<&'static str> {
        let Some(is) = (unsafe { hook_scenes::stands(self.own) }) else {
            return Some("our game threw it away");
        };
        let theirs = now.film.filter(|f| f.0 == self.there).map(|f| f.1);
        match theirs {
            Some(_) => self.heard = Instant::now(),
            None if now.film.is_some() => return Some("the host's game shows another one"),
            None if self.over || self.heard.elapsed() > LOST => return Some("the host's is over"),
            None => {}
        }
        let Some(started) = self.started else {
            if unsafe { hook_scenes::is_loaded(self.own) } {
                let seconds = theirs?;
                unsafe { hook_scenes::start(self.own) };
                self.started = Some(Instant::now());
                locked(&ACTING).clone_from(&self.acting);
                crate::say(&format!(
                    "scene: {:08x} loaded in {} ms, started; the host's is at {seconds:.1} s",
                    self.name,
                    self.since.elapsed().as_millis()
                ));
            } else if self.since.elapsed() > LOADS {
                return Some("it did not load");
            }
            return None;
        };
        if !is.runs() {
            return match self.runs {
                Some(_) => Some("ours is at its end"),
                None if started.elapsed() > STARTS => Some("it did not start"),
                None => None,
            };
        }
        let runs = *self.runs.get_or_insert_with(|| {
            crate::say(&format!(
                "scene: {:08x} runs here, the host's camera is not needed",
                self.name
            ));
            Instant::now()
        });
        PLAYS.store(true, Ordering::Relaxed);
        // Who watches a scene does not walk or drive on blindly.
        unsafe { hook::no_controls() };
        if unsafe { hook_scenes::picture() } == Picture::Story {
            if self.seen.replace(Instant::now()).is_none() {
                crate::say(&format!(
                    "scene: {:08x} has the picture here, {} ms after it began",
                    self.name,
                    runs.elapsed().as_millis()
                ));
            }
        } else if self.seen.unwrap_or(runs).elapsed() > UNSEEN {
            return Some("its camera does not have the picture");
        }
        unsafe { self.keep_time(theirs?, is.seconds) }
    }

    unsafe fn keep_time(&mut self, host: f32, ours: f32) -> Option<&'static str> {
        if (host - self.host.0).abs() > 0.001 {
            self.host = (host, Instant::now());
        }
        let lag = host - ours;
        if lag.abs() > TOO_FAR {
            return Some("the host's is somewhere else in it");
        }
        if self.said.elapsed() >= SAYS {
            crate::say(&format!(
                "scene: {:08x} at {ours:.1} s here and {host:.1} s there, goes {:.2} times as fast; \
                 most apart since the last look {:.2} s",
                self.name, self.rate, self.worst
            ));
            (self.said, self.worst) = (Instant::now(), 0.0);
        }
        self.worst = self.worst.max(lag.abs());
        let pause = self.host.1.elapsed() > STILL && lag < TOGETHER;
        if std::mem::replace(&mut self.paused, pause) != pause {
            unsafe { hook_scenes::set_paused(self.own, pause) };
        }
        let rate = rate_for(lag, self.rate);
        if rate != self.rate && (rate == 1.0 || (rate - self.rate).abs() > 0.03) {
            self.rate = rate;
            unsafe { hook_scenes::set_rate(self.own, rate) };
        }
        None
    }

    unsafe fn end(&mut self, why: &str) {
        unsafe { hook_scenes::end(self.own) };
        PLAYS.store(false, Ordering::Relaxed);
        locked(&ACTING).clear();
        note(None);
        crate::say(&format!(
            "scene: {:08x} no longer played here: {why}; it had the picture: {}, {} s after it was made",
            self.name,
            self.seen.is_some(),
            self.since.elapsed().as_secs()
        ));
    }
}
