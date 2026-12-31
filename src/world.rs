//! What the host's story does to the world around both: the weather, slow
//! motion and the goal on the screen. The guest's game follows it.

use std::time::{Duration, Instant};

/// Longer texts the game cuts off itself.
pub const MOST_GOAL: usize = 511;
/// How far the weathers may be apart on their way from one to the next.
const WEATHER_APART: f32 = 0.01;
pub const MOST_STARS: u8 = 6;
const STARS_AGAIN: Duration = Duration::from_secs(1);
const DATE_AGAIN: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    /// The game's numbers for the two names.
    pub from: u32,
    pub to: u32,
    /// How far it is on the way, 0 to 1.
    pub part: f32,
}

/// What comes with the weather, besides its name.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sky {
    /// What the story asks for, below 0 when it leaves it to the weather.
    pub rain: f32,
    pub wind: f32,
    /// How strong the water moves and how high its waves are, 1 is normal.
    pub water: f32,
    pub waves: f32,
    /// How wet the ground is and how high the puddles stand.
    pub wet: [f32; 2],
    /// Day, month and year, as the game counts them.
    pub date: [u32; 3],
}

impl Sky {
    /// Numbers no game has are none at all.
    pub fn sane(self) -> Sky {
        let own = |v: f32| if v >= 0.0 { v.min(100.0) } else { -1.0 };
        let sure = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 100.0)
            } else {
                0.0
            }
        };
        // Finer than anybody sees, and it need not be told in every step.
        let round = |v: f32| (v * 50.0).round() / 50.0;
        Sky {
            rain: own(self.rain),
            wind: own(self.wind),
            water: sure(self.water),
            waves: sure(self.waves),
            wet: self.wet.map(|v| round(sure(v))),
            date: self.date,
        }
    }

    /// A day there can be. The game does not take any other either.
    fn has_day(&self) -> bool {
        let [day, month, year] = self.date;
        (1..=31).contains(&day) && month <= 12 && (1..10_000).contains(&year)
    }
}

/// One thing of it to be made so here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SkyAct {
    Rain(f32),
    Wind(f32),
    Water(f32),
    Waves(f32),
    Wet([f32; 2]),
    Date([u32; 3]),
}

/// How wet it may be differently in the two games: each lets it dry by itself.
const WET_APART: f32 = 0.05;

/// What is to be done so that `here` is like `want`.
fn sky_acts(want: &Sky, here: &Sky, wet: bool) -> Vec<Act> {
    let mut acts = Vec::new();
    let apart = |a: f32, b: f32| (a - b).abs() > 0.005;
    for (there, here, act) in [
        (want.rain, here.rain, SkyAct::Rain(want.rain)),
        (want.wind, here.wind, SkyAct::Wind(want.wind)),
        (want.water, here.water, SkyAct::Water(want.water)),
        (want.waves, here.waves, SkyAct::Waves(want.waves)),
    ] {
        if apart(there, here) {
            acts.push(act);
        }
    }
    let far = want
        .wet
        .iter()
        .zip(&here.wet)
        .any(|(a, b)| (a - b).abs() > WET_APART);
    if wet && far {
        acts.push(SkyAct::Wet(want.wet));
    }
    if want.has_day() && want.date != here.date {
        acts.push(SkyAct::Date(want.date));
    }
    acts.into_iter().map(Act::Sky).collect()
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
    pub sky: Sky,
}

impl Default for World {
    fn default() -> World {
        World {
            weather: None,
            pace: 1.0,
            goal: Vec::new(),
            stars: 0,
            sky: Sky::default(),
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
    Sky(SkyAct),
}

/// What of the host's is in this game now.
#[derive(Default)]
pub struct Follow {
    weather: bool,
    slow: bool,
    goal: Vec<u8>,
    /// What was asked for last, and when: the game takes a moment.
    stars: Option<(u8, Instant)>,
    /// What this game had before the host's came.
    sky: Option<Sky>,
    /// When the date was asked for last.
    dated: Option<Instant>,
}

impl Follow {
    /// Nothing of the host's is left here.
    pub fn is_idle(&self) -> bool {
        !self.weather
            && !self.slow
            && self.goal.is_empty()
            && self.stars.is_none()
            && self.sky.is_none()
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
        // Not before this game has weather of its own.
        let ready = here.weather.is_some();
        match host {
            Some(host) if ready => {
                self.sky.get_or_insert(here.sky);
                let mut sky = sky_acts(&host.sky, &here.sky, true);
                // The game may say no to a date; it is not asked all the time.
                let again = self.dated.is_none_or(|t| t.elapsed() >= DATE_AGAIN);
                sky.retain(|a| again || !matches!(a, Act::Sky(SkyAct::Date(_))));
                if sky.iter().any(|a| matches!(a, Act::Sky(SkyAct::Date(_)))) {
                    self.dated = Some(Instant::now());
                }
                acts.extend(sky);
            }
            Some(_) => {}
            // How wet it is comes from the weather again by itself.
            None => {
                self.dated = None;
                let own = self.sky.take();
                acts.extend(own.iter().flat_map(|s| sky_acts(s, &here.sky, false)));
            }
        }
        acts
    }
}
