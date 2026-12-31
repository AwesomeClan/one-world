//! Where the camera of a cutscene gets lost between the two games, for the log.
//! Only looks: what is shown to whom is decided elsewhere.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

type Place = [f32; 3];

/// Changes are told at most this often.
const GAP: Duration = Duration::from_secs(1);
/// What goes on is told again after this.
const AGAIN: Duration = Duration::from_secs(5);

/// Says when something is worth a line: it is another than the last time.
struct Told<T> {
    last: Option<T>,
    at: Option<Instant>,
}

impl<T: PartialEq + Copy> Told<T> {
    const fn new() -> Told<T> {
        Told {
            last: None,
            at: None,
        }
    }

    fn step(&mut self, what: T, goes_on: bool, now: Instant) -> bool {
        let since = self.at.map(|at| now.saturating_duration_since(at));
        let wait = match self.last == Some(what) {
            true if goes_on => AGAIN,
            true => return false,
            false => GAP,
        };
        if since.is_some_and(|s| s < wait) {
            return false;
        }
        (self.last, self.at) = (Some(what), Some(now));
        true
    }
}

/// What the host's game says about its picture in one frame.
#[derive(Clone, Copy, PartialEq)]
pub struct Host {
    /// Another camera than the player's has the picture, for some frames now.
    pub other: bool,
    pub we_act: bool,
    pub friend_acts: bool,
    /// Asked only when neither of the two does.
    pub others: bool,
    pub mission: bool,
    /// The friend is close enough for a scene neither of the two is in.
    pub near: bool,
    pub picture: crate::hook::hook_scenes::Picture,
    pub chosen: bool,
    /// What the camera says can be one.
    pub good: bool,
}

fn at(p: Place) -> String {
    format!("{:.1} {:.1} {:.1}", p[0], p[1], p[2])
}

/// The host's clock, the same in both logs.
fn clock() -> u64 {
    crate::LINK.get().map_or(0, |l| l.time())
}

pub fn host(is: Host, away: Option<f32>, shot: Option<(Place, Place, f32)>) {
    static TOLD: Mutex<Told<Host>> = Mutex::new(Told::new());
    let mut told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
    let first = told.last.is_none();
    if !told.step(is, is.other, Instant::now()) || first && !is.other {
        return;
    }
    let what = match is {
        Host { other: false, .. } => "our own camera has the picture, nothing to submit",
        Host { chosen: false, .. } => "another camera has the picture, NOT chosen: no reason to",
        Host { good: false, .. } => "another camera has the picture, NOT chosen: it is nowhere",
        _ => "another camera has the picture, for the friend",
    };
    let seen = shot.map_or(String::new(), |(place, turn, wide)| {
        format!("; from {}, turned {}, {wide:.0} wide", at(place), at(turn))
    });
    crate::say(&format!(
        "camera: {what}; it is {}; we have a part: {}, the friend: {}, others: {}, mission: {}, the friend is \
         {} away, near enough: {}{seen}; at {}",
        is.picture.name(),
        is.we_act,
        is.friend_acts,
        is.others,
        is.mission,
        away.map_or("?".into(), |a| format!("{a:.0} m")),
        is.near,
        clock()
    ));
}

/// Moments submitted for sending, with a camera in them or not. Whether one was
/// dropped on the way out or got there is not known here.
pub fn sent(with: bool) {
    static SENT: Mutex<u32> = Mutex::new(0);
    let mut sent = SENT.lock().unwrap_or_else(PoisonError::into_inner);
    if with {
        *sent += 1;
        if *sent == 1 {
            crate::say(&format!(
                "camera: the first moment with it is submitted for sending; at {}",
                clock()
            ));
        }
    } else if *sent != 0 {
        crate::say(&format!(
            "camera: no longer submitted, {sent} moments had it; at {}",
            clock()
        ));
        *sent = 0;
    }
}

/// The scenes of the story that play in this game: said when one begins and
/// when it is over, on both PCs, to see whether the two are the same.
pub fn plays(now: &[crate::hook::hook_scenes::Plays]) {
    use crate::hook::hook_scenes::Plays;
    static WAS: Mutex<Vec<Plays>> = Mutex::new(Vec::new());
    const MOST: usize = 12;
    let mut was = WAS.lock().unwrap_or_else(PoisonError::into_inner);
    let has = |all: &[Plays], one: &Plays| all.iter().any(|p| p.own == one.own);
    let say = |what: &str, one: &Plays| {
        crate::say(&format!(
            "scene: {:08x} {what} at {:.1} s of it (number {} here); at {}",
            one.name,
            one.seconds,
            one.own,
            clock()
        ));
    };
    for one in now.iter().filter(|p| !has(&was, p)).take(MOST) {
        say("plays", one);
    }
    for one in was.iter().filter(|p| !has(now, p)).take(MOST) {
        say("is over", one);
    }
    *was = now.to_vec();
}

/// The guest: what is in the friend's moment that this frame plays back, which
/// is some time after it came over the network.
pub fn came(place: Option<Place>) {
    static CAME: Mutex<u32> = Mutex::new(0);
    let mut came = CAME.lock().unwrap_or_else(PoisonError::into_inner);
    match place {
        Some(place) => {
            *came += 1;
            if *came == 1 {
                crate::say(&format!(
                    "camera: the friend's reached playback, from {}; at {}",
                    at(place),
                    clock()
                ));
            }
        }
        None if *came != 0 => {
            crate::say(&format!(
                "camera: the friend's is no longer in playback, {came} frames had it; at {}",
                clock()
            ));
            *came = 0;
        }
        None => (),
    }
}

/// The guest: the file that cameras are made from.
pub fn file(there: bool, asked: bool) {
    static TOLD: Mutex<Told<(bool, bool)>> = Mutex::new(Told::new());
    let mut told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
    if told.step((there, asked), asked, Instant::now()) {
        let what = match (there, asked) {
            (true, _) => "is there",
            (_, true) => "was not there, asked for it",
            _ => "is on its way",
        };
        crate::say(&format!("camera: the file for it {what}; at {}", clock()));
    }
}

/// What the game needs to make a camera.
#[derive(Clone, Copy, PartialEq)]
pub struct Needs {
    pub on: bool,
    pub file: bool,
    pub kind: bool,
    pub full: bool,
}

/// The guest's game would not give us a camera.
pub fn refused(id: Option<u32>, needs: Needs) {
    static TOLD: Mutex<Told<(Option<u32>, Needs)>> = Mutex::new(Told::new());
    let mut told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
    if told.step((id, needs), true, Instant::now()) {
        let why = id.map_or("the game has none to ask".into(), |id| {
            format!("the game answered {id:08x}")
        });
        crate::say(&format!(
            "camera: NOT shown: {why}; cameras on: {}, file there: {}, kind known: {}, no room: {}; at {}",
            needs.on,
            needs.file,
            needs.kind,
            needs.full,
            clock()
        ));
    }
}

/// How the guest's camera stands: asked for is not yet on the screen.
#[derive(Clone, Copy, PartialEq)]
pub struct Shown {
    /// In the game's list of cameras in use.
    pub active: bool,
    /// The game says the picture is this one's.
    pub on_screen: bool,
    /// The game says the player's own has it.
    pub own: bool,
}

struct Guest {
    told: Told<Shown>,
    since: Option<Instant>,
    asked: Option<(Place, Place)>,
}

static GUEST: Mutex<Guest> = Mutex::new(Guest {
    told: Told::new(),
    since: None,
    asked: None,
});

/// What this frame asks the camera for. To be compared with the next picture.
pub fn asked(place: Place, turn: Place) {
    let mut guest = GUEST.lock().unwrap_or_else(PoisonError::into_inner);
    guest.since.get_or_insert_with(Instant::now);
    guest.asked = Some((place, turn));
}

/// The picture of the frame that has just been, before the next is asked for.
pub fn shown(is: Shown, place: Place, turn: Place) {
    let mut guest = GUEST.lock().unwrap_or_else(PoisonError::into_inner);
    let (Some(since), Some(asked)) = (guest.since, guest.asked) else {
        return;
    };
    if !guest.told.step(is, true, Instant::now()) {
        return;
    }
    let what = match is {
        Shown {
            on_screen: true, ..
        } => "the friend's is ON THE SCREEN",
        Shown { active: true, .. } => "the friend's is in use but NOT on the screen",
        _ => "the friend's is asked for but NOT in use",
    };
    crate::say(&format!(
        "camera: {what}, {} ms after the first try; the picture is {:.2} m and {:.2} of a turn \
         from what we asked, our own camera has it: {}; at {}",
        since.elapsed().as_millis(),
        off(place, asked.0),
        turned(turn, asked.1),
        is.own,
        clock()
    ));
}

pub fn over() {
    let mut guest = GUEST.lock().unwrap_or_else(PoisonError::into_inner);
    *guest = Guest {
        told: Told::new(),
        since: None,
        asked: None,
    };
}

fn off(a: Place, b: Place) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

/// The widest of the three angles between them, in whole turns.
fn turned(a: Place, b: Place) -> f32 {
    let whole = std::f32::consts::TAU;
    (0..3)
        .map(|i| {
            let d = (a[i] - b[i]).rem_euclid(whole) / whole;
            d.min(1.0 - d)
        })
        .fold(0.0, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_told_once_and_not_too_often() {
        let mut told = Told::new();
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        assert!(told.step(1, false, start));
        assert!(!told.step(1, false, after(9_000)));
        assert!(told.step(2, true, after(9_000)));
        assert!(!told.step(1, true, after(9_100)));
        assert!(told.step(1, true, after(10_100)));
        assert!(!told.step(1, true, after(12_000)));
        assert!(told.step(1, true, after(16_000)));
    }

    #[test]
    fn angles_go_around() {
        let near = turned([3.1, 0.0, 0.0], [-3.1, 0.0, 0.0]);
        assert!(near < 0.02);
        assert!(turned([0.0; 3], [0.0, 0.0, std::f32::consts::PI]) > 0.49);
    }
}
