//! What somebody does in a car the other game moves: whoever rides along turns
//! the radio's dial, rolls a window down or switches the light inside. The car
//! is the other game's, so it is asked to do the same to the real one, and
//! until it did, ours is left as we made it.
//!
//! Which windows are down is told about the cars the two sit in, by the game
//! that moves them.

use crate::car::Lamps;
use crate::hook::{self, Handle};
use crate::link::Link;
use crate::say;
use crate::wire::Reader;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A change has to last so long, and what was before it as well: the dial goes
/// over stations nobody wants, and the game sets the radio when one gets in.
const STILL: Duration = Duration::from_millis(250);
const KNOWN: Duration = Duration::from_millis(1500);
/// How long the other game has to do it too.
const WAITS: Duration = Duration::from_secs(3);
/// So many changes in so short a time are the two games at odds, not a hand.
const MOST: u32 = 6;
const SHORT: Duration = Duration::from_secs(15);
const RESTS: Duration = Duration::from_secs(60);
/// Between two looks at the windows of a car.
const LOOK: Duration = Duration::from_millis(250);
const MOST_CARS: usize = 128;

/// What the two games tell each other about it, always with the car's number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Told {
    /// Somebody who rides along wants this station, 0 for none.
    Dial(u32, u32),
    /// The same for lamps inside: which, and which of those are on.
    Inside(u32, u64, u64),
    /// Which windows this is about, and which of them are down.
    Windows(u32, u8, u8),
    /// It was locked, and somebody got it open.
    Opened(u32),
    /// Somebody set its alarm off.
    Alarm(u32),
}

impl Told {
    pub fn car(&self) -> u32 {
        match self {
            Told::Dial(car, _)
            | Told::Inside(car, ..)
            | Told::Windows(car, ..)
            | Told::Opened(car)
            | Told::Alarm(car) => *car,
        }
    }

    pub fn pack(&self, out: &mut Vec<u8>) {
        match self {
            Told::Dial(car, station) => {
                out.push(46);
                out.extend(car.to_le_bytes());
                out.extend(station.to_le_bytes());
            }
            Told::Inside(car, which, on) => {
                out.push(47);
                out.extend(car.to_le_bytes());
                out.extend(which.to_le_bytes());
                out.extend(on.to_le_bytes());
            }
            Told::Windows(car, which, down) => {
                out.push(48);
                out.extend(car.to_le_bytes());
                out.extend([*which, *down]);
            }
            Told::Opened(car) => {
                out.push(70);
                out.extend(car.to_le_bytes());
            }
            Told::Alarm(car) => {
                out.push(71);
                out.extend(car.to_le_bytes());
            }
        }
    }

    pub(crate) fn read(what: u8, r: &mut Reader) -> Option<Told> {
        let car = u32::from_le_bytes(r.take()?);
        if car == 0 {
            return None;
        }
        match what {
            46 => Some(Told::Dial(car, u32::from_le_bytes(r.take()?))),
            47 => {
                let [which, on] = [r.take()?, r.take()?].map(u64::from_le_bytes);
                (which != 0).then_some(Told::Inside(car, which, on & which))
            }
            48 => {
                let [which, down] = r.take()?;
                Some(Told::Windows(car, which, down & which))
            }
            70 => Some(Told::Opened(car)),
            71 => Some(Told::Alarm(car)),
            _ => None,
        }
    }
}

/// What to do with something both games have, seen from where we ride along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    /// Both have the same, or the other game's counts.
    Theirs,
    /// Ours stays for now.
    Ours,
    /// We changed it: they are to do so as well.
    Tell,
    /// They did not.
    GiveUp,
}

/// One such thing, in one car.
#[derive(Clone, Copy, Debug)]
pub struct Shared<T> {
    here: (T, Instant),
    /// What both had last, and since when.
    both: Option<(T, Instant)>,
    /// What they were asked for.
    asked: Option<(T, Instant)>,
    /// How often lately, since when, and until when nothing is asked.
    often: (u32, Instant),
    rests: Option<Instant>,
}

impl<T: Copy + PartialEq> Shared<T> {
    pub fn new(here: T, now: Instant) -> Self {
        Shared {
            here: (here, now),
            both: None,
            asked: None,
            often: (0, now),
            rests: None,
        }
    }

    pub fn step(&mut self, here: T, theirs: T, now: Instant) -> Do {
        let past = |then: Instant| now.saturating_duration_since(then);
        if self.here.0 != here {
            self.here = (here, now);
        }
        if here == theirs {
            self.asked = None;
            if self.both.is_none_or(|b| b.0 != here) {
                self.both = Some((here, now));
            }
            return Do::Theirs;
        }
        if self.rests.is_some_and(|r| past(r) < RESTS) {
            return Do::Theirs;
        }
        let still = past(self.here.1) >= STILL;
        let changed = match self.asked {
            Some((what, when)) if what == here => {
                if past(when) < WAITS {
                    return Do::Ours;
                }
                (self.asked, self.both) = (None, None);
                return Do::GiveUp;
            }
            Some(_) => true,
            None => self
                .both
                .is_some_and(|(what, since)| what == theirs && past(since) >= KNOWN),
        };
        if !changed {
            return Do::Theirs;
        }
        if !still {
            return Do::Ours;
        }
        if past(self.often.1) > SHORT {
            self.often = (0, now);
        }
        self.often.0 += 1;
        if self.often.0 > MOST {
            (self.asked, self.both, self.rests) = (None, None, Some(now));
            return Do::GiveUp;
        }
        self.asked = Some((here, now));
        Do::Tell
    }
}

/// The windows of a car as this game has them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Windows {
    /// Those that are there and whole, and those of them that are down.
    pub whole: u8,
    pub down: u8,
}

/// A car that somebody of us sits in.
#[derive(Clone, Copy)]
pub struct Inside {
    pub id: u32,
    pub handle: Handle,
    pub vehicle: *const u8,
    /// The other game moves it.
    pub theirs: bool,
    /// We ourselves are in it.
    pub me: bool,
}

struct Ride {
    car: u32,
    dial: Shared<u32>,
    lamps: Shared<u64>,
    switched: Switched,
}

/// The lamps we told of in one ride. The game switches some of them itself, and
/// not alike where one drives and where one rides along: no hand did that, and
/// telling it made them go on and off for as long as the ride went.
struct Switched {
    often: [u8; 64],
    on: u64,
    /// Those the game switches: the driver's counts.
    game: u64,
}

impl Default for Switched {
    fn default() -> Self {
        Switched {
            often: [0; 64],
            on: 0,
            game: 0,
        }
    }
}

impl Switched {
    /// Nobody switches the same lamp so often in one ride.
    const MOST: u8 = 4;

    /// `which` are to be `on`: what is left of that, and is worth telling.
    pub fn by_hand(&mut self, which: u64, on: u64) -> u64 {
        for lamp in (0..64).filter(|l| which >> l & 1 != 0) {
            let bit = 1u64 << lamp;
            let often = &mut self.often[lamp];
            // The same as the last time: it went back by itself.
            let same = *often > 0 && (self.on ^ on) & bit == 0;
            *often = often.saturating_add(1);
            if same || *often > Self::MOST {
                self.game |= bit;
            }
        }
        self.on = self.on & !which | on & which;
        which & !self.game
    }
}

#[derive(Default)]
pub struct Riding {
    ride: Option<Ride>,
    /// The windows that the other game told of, and those we told of.
    heard: HashMap<u32, (u8, u8)>,
    told: HashMap<u32, Windows>,
    panes: HashMap<u32, Shared<u8>>,
    looked: Option<Instant>,
    /// Stations somebody who rides along with us asked for.
    wanted: HashMap<u32, (u32, Instant)>,
}

fn note(text: &str) {
    say(&format!("ride {}: {text}", crate::link_time()));
}

impl Riding {
    pub fn stop(&mut self) {
        *self = Riding::default();
    }

    /// We ride along in this car: whether our station and our lamps inside, of
    /// which `mask` are, stay as they are for now.
    pub fn along(
        &mut self,
        link: &Link,
        car: u32,
        here: &Lamps,
        theirs: &Lamps,
        mask: u64,
    ) -> [bool; 2] {
        let now = Instant::now();
        if self.ride.as_ref().is_none_or(|r| r.car != car) {
            self.ride = Some(Ride {
                car,
                dial: Shared::new(here.radio, now),
                lamps: Shared::new(here.on & mask, now),
                switched: Switched::default(),
            });
            note(&format!("we ride along in car {car:x}"));
        }
        let Some(ride) = &mut self.ride else {
            return [false; 2];
        };
        let dial = ride.dial.step(here.radio, theirs.radio, now);
        match dial {
            Do::Tell => {
                note(&format!(
                    "we turn the radio of car {car:x} to {:08x}, it was {:08x}; told",
                    here.radio, theirs.radio
                ));
                link.tell(&Told::Dial(car, here.radio).into());
            }
            Do::GiveUp => note(&format!(
                "NOT DONE: the radio of car {car:x} stays on {:08x} in the friend's game, we wanted {:08x}",
                theirs.radio, here.radio
            )),
            _ => {}
        }
        let mask = mask & !ride.switched.game;
        let (on, their_on) = (here.on & mask, theirs.on & mask);
        let lamps = ride.lamps.step(on, their_on, now);
        match lamps {
            Do::Tell if ride.switched.by_hand(on ^ their_on, on) != on ^ their_on => {
                let game = ride.switched.game;
                note(&format!(
                    "lamps {game:x} inside car {car:x} are switched by the game, not by us: the \
                     friend's count from now on"
                ));
                ride.lamps = Shared::new(on & !game, now);
                return [matches!(dial, Do::Ours | Do::Tell), false];
            }
            Do::Tell => {
                note(&format!(
                    "we switch lamps inside car {car:x}: {:x} of {mask:x} are on now; told",
                    on
                ));
                link.tell(&Told::Inside(car, on ^ their_on, on).into());
            }
            Do::GiveUp => note(&format!(
                "NOT DONE: the lamps inside car {car:x} stay {their_on:x} in the friend's game, we wanted {on:x}"
            )),
            _ => {}
        }
        [dial, lamps].map(|d| matches!(d, Do::Ours | Do::Tell))
    }

    /// We are in no car of theirs.
    pub fn alone(&mut self) {
        if let Some(ride) = self.ride.take() {
            note(&format!("we ride along in car {:x} no more", ride.car));
        }
    }

    /// The other game told something; `own` is the car, when we move it.
    ///
    /// # Safety
    /// In place of the game's scripts step, and the car is alive.
    pub unsafe fn heard(&mut self, told: Told, own: Option<(Handle, *const u8)>) {
        let missing = |car: u32, what: &str| {
            note(&format!(
                "NOT DONE: the friend {what} in car {car:x}, but it is not ours to change"
            ));
        };
        match (told, own) {
            (Told::Dial(car, station), Some(_)) => {
                note(&format!(
                    "the friend turns the radio of our car {car:x} to {station:08x}"
                ));
                self.wanted.insert(car, (station, Instant::now()));
            }
            (Told::Dial(car, _), None) => missing(car, "turned the radio"),
            (Told::Inside(car, which, on), Some((handle, vehicle))) => {
                note(&format!(
                    "the friend switches lamps {which:x} inside our car {car:x} to {on:x}"
                ));
                let now = unsafe { hook::lamps(vehicle) };
                let to = Lamps {
                    on: now.on & !which | on,
                    ..now
                };
                unsafe { hook::set_lamps(handle, vehicle, &to) };
            }
            (Told::Inside(car, ..), None) => missing(car, "switched a lamp"),
            (Told::Windows(car, which, down), Some((handle, _))) => {
                note(&format!(
                    "the friend rolls windows {which:x} of our car {car:x}, down are {down:x}"
                ));
                unsafe { roll(handle, which, down) };
            }
            (Told::Opened(car), Some((handle, vehicle))) => {
                let was = unsafe { hook::hook_locks::locks(vehicle) };
                note(&format!(
                    "lock: the friend got car {car:x} open, here it was locked {was}: open now"
                ));
                unsafe { hook::hook_locks::set_locks(handle, vehicle, 0) };
            }
            (Told::Opened(car), None) => missing(car, "opened the lock"),
            (Told::Alarm(car), Some((handle, vehicle))) => {
                note(&format!("alarm: the friend set the one of car {car:x} off"));
                unsafe {
                    if !hook::hook_locks::wails(vehicle) {
                        hook::hook_locks::wail(handle, vehicle, true);
                    }
                }
            }
            (Told::Alarm(car), None) => missing(car, "set off the alarm"),
            (Told::Windows(car, which, down), None) => {
                note(&format!(
                    "windows of car {car:x} that are down there: {down:x} of {which:x}"
                ));
                if self.heard.len() >= MOST_CARS {
                    self.heard.clear();
                }
                self.heard.insert(car, (which, down));
            }
        }
    }

    /// Stations that somebody who rides along with us wants in our cars, until
    /// they play or it took too long.
    pub fn wanted(&mut self) -> Vec<(u32, u32)> {
        self.wanted.retain(|_, (_, since)| since.elapsed() < WAITS);
        self.wanted.iter().map(|(car, w)| (*car, w.0)).collect()
    }

    pub fn plays(&mut self, car: u32) {
        if let Some((station, since)) = self.wanted.remove(&car) {
            note(&format!(
                "our car {car:x} plays {station:08x} now, {} ms after the friend asked",
                since.elapsed().as_millis()
            ));
        }
    }

    /// The windows of the cars the two of us sit in, now and then.
    ///
    /// # Safety
    /// See `heard`.
    pub unsafe fn windows(&mut self, link: &Link, cars: &[Inside]) {
        if self.looked.is_some_and(|l| l.elapsed() < LOOK) {
            return;
        }
        let now = Instant::now();
        self.looked = Some(now);
        self.panes
            .retain(|id, _| cars.iter().any(|c| c.id == *id && c.me && c.theirs));
        for car in cars {
            let here = unsafe { hook::windows(car.handle, car.vehicle) };
            if !car.theirs {
                let before = self.told.get(&car.id).copied();
                if before == Some(here) || before.is_none() && here.whole == 0 {
                    continue;
                }
                if self.told.len() >= MOST_CARS {
                    self.told.clear();
                }
                self.told.insert(car.id, here);
                // One that broke is told in another way.
                if before.is_none_or(|b| b.down != here.down) {
                    note(&format!(
                        "windows of our car {:x} that are down: {:x} of {:x}; told",
                        car.id, here.down, here.whole
                    ));
                    link.tell(&Told::Windows(car.id, here.whole, here.down).into());
                }
                continue;
            }
            let Some((which, down)) = self.heard.get(&car.id).copied() else {
                continue;
            };
            let which = which & here.whole;
            let (ours, theirs) = (here.down & which, down & which);
            let what = if car.me {
                let pane = self.panes.entry(car.id);
                let pane = pane.or_insert_with(|| Shared::new(ours, now));
                pane.step(ours, theirs, now)
            } else {
                Do::Theirs
            };
            match what {
                Do::Theirs | Do::GiveUp if ours != theirs => {
                    if what == Do::GiveUp {
                        note(&format!(
                            "NOT DONE: windows of car {:x} stay {theirs:x} in the friend's game, we wanted {ours:x}",
                            car.id
                        ));
                    }
                    unsafe { roll(car.handle, ours ^ theirs, theirs) };
                }
                Do::Tell => {
                    note(&format!(
                        "we roll windows of car {:x}: {ours:x} are down now, {theirs:x} were; told",
                        car.id
                    ));
                    link.tell(&Told::Windows(car.id, ours ^ theirs, ours).into());
                }
                _ => {}
            }
        }
    }
}

/// # Safety
/// See `Riding::heard`.
pub unsafe fn roll(handle: Handle, which: u8, down: u8) {
    for window in (0..8).filter(|w| which & 1 << w != 0) {
        unsafe { hook::roll_window(handle, window, down & 1 << window != 0) };
    }
}

impl From<Told> for crate::fight::Event {
    fn from(told: Told) -> Self {
        crate::fight::Event::Ride(told)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn a_turn_of_the_dial_is_told_once() {
        let t = Instant::now();
        let mut dial = Shared::new(5u32, t);
        assert_eq!(dial.step(5, 5, t), Do::Theirs);
        // Over a station nobody wants, then it stays.
        assert_eq!(dial.step(6, 5, at(t, 2000)), Do::Ours);
        assert_eq!(dial.step(7, 5, at(t, 2100)), Do::Ours);
        assert_eq!(dial.step(7, 5, at(t, 2400)), Do::Tell);
        assert_eq!(dial.step(7, 5, at(t, 2500)), Do::Ours);
        assert_eq!(dial.step(7, 7, at(t, 2600)), Do::Theirs);
    }

    #[test]
    fn what_the_driver_does_counts() {
        let t = Instant::now();
        let mut dial = Shared::new(5u32, t);
        dial.step(5, 5, t);
        assert_eq!(dial.step(5, 9, at(t, 3000)), Do::Theirs);
        assert_eq!(dial.step(9, 9, at(t, 3100)), Do::Theirs);
        // What the game sets when one gets in is not ours.
        assert_eq!(dial.step(3, 9, at(t, 3200)), Do::Theirs);
    }

    #[test]
    fn nobody_waits_for_ever() {
        let t = Instant::now();
        let mut dial = Shared::new(5u32, t);
        dial.step(5, 5, t);
        dial.step(6, 5, at(t, 2000));
        assert_eq!(dial.step(6, 5, at(t, 2300)), Do::Tell);
        assert_eq!(dial.step(6, 5, at(t, 5400)), Do::GiveUp);
        assert_eq!(dial.step(6, 5, at(t, 5500)), Do::Theirs);
    }
}
