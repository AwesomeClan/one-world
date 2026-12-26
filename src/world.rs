//! What the host's story does to the world around both: the weather, slow
//! motion and the goal on the screen. The guest's game follows it.

use std::time::{Duration, Instant};

/// Longer texts the game cuts off itself.
pub const MOST_GOAL: usize = 511;
/// How far the weathers may be apart on their way from one to the next.
const WEATHER_APART: f32 = 0.01;
pub const MOST_STARS: u8 = 6;
const STARS_AGAIN: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    /// The game's numbers for the two names.
    pub from: u32,
    pub to: u32,
    /// How far it is on the way, 0 to 1.
    pub part: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct World {
    /// `None` until the game has loaded it.
    pub weather: Option<Weather>,
    /// How fast the story lets the time run, 1 is normal.
    pub pace: f32,
    /// The words of the goal while they are shown, as the game has them.
    pub goal: Vec<u8>,
    /// How much the police want them.
    pub stars: u8,
}

impl Default for World {
    fn default() -> World {
        World {
            weather: None,
            pace: 1.0,
            goal: Vec::new(),
            stars: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Weather(Weather),
    /// The game's own weather goes on from here.
    FreeWeather,
    Pace(f32),
    Goal(Vec<u8>),
    NoGoal,
    Stars(u8),
}

/// What of the host's is in this game now.
#[derive(Default)]
pub struct Follow {
    weather: bool,
    slow: bool,
    goal: Vec<u8>,
    /// What was asked for last, and when: the game takes a moment.
    stars: Option<(u8, Instant)>,
}

impl Follow {
    /// Nothing of the host's is left here.
    pub fn is_idle(&self) -> bool {
        !self.weather && !self.slow && self.goal.is_empty() && self.stars.is_none()
    }

    /// `host` is `None` when there is nobody to follow: everything goes back.
    pub fn step(&mut self, host: Option<&World>, here: &World) -> Vec<Act> {
        let mut acts = Vec::new();
        match host.and_then(|h| h.weather) {
            Some(want) => {
                let same = here.weather.is_some_and(|w| {
                    (w.from, w.to) == (want.from, want.to)
                        && (w.part - want.part).abs() <= WEATHER_APART
                });
                // Not before this game has weather of its own.
                if here.weather.is_some() && !(same && self.weather) {
                    self.weather = true;
                    acts.push(Act::Weather(want));
                }
            }
            None if std::mem::take(&mut self.weather) => acts.push(Act::FreeWeather),
            None => {}
        }
        let pace = host.map_or(1.0, |h| h.pace);
        if (host.is_some() || self.slow) && here.pace != pace {
            acts.push(Act::Pace(pace));
        }
        self.slow = pace != 1.0;
        let goal = host.map_or(&[][..], |h| &h.goal);
        if self.goal != goal {
            self.goal = goal.to_vec();
            acts.push(if goal.is_empty() {
                Act::NoGoal
            } else {
                Act::Goal(goal.to_vec())
            });
        }
        let stars = host.map_or(0, |h| h.stars);
        let asked = |s: &(u8, Instant)| s.0 == stars && s.1.elapsed() < STARS_AGAIN;
        if (host.is_some() || self.stars.is_some())
            && here.stars != stars
            && !self.stars.as_ref().is_some_and(asked)
        {
            self.stars = Some((stars, Instant::now()));
            acts.push(Act::Stars(stars));
        }
        if host.is_none() {
            self.stars = None;
        }
        acts
    }
}
