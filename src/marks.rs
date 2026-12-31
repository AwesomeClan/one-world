//! Markers on the map that the host's missions make: the host tells where each
//! one is and how it looks, and the guest's game has one like it.

use crate::fight::Event;
use crate::hook;
use crate::link::Link;
use crate::skeleton::apart;
use std::collections::{HashMap, HashSet};
use std::ffi::CStr;
use std::time::{Duration, Instant};

/// How often the host looks at them, and tells of one that did not change: the
/// guest may have come later.
const LOOK: Duration = Duration::from_millis(200);
const AGAIN: Duration = Duration::from_secs(5);
/// Without a word for so long it is gone.
const OLD: Duration = Duration::from_secs(16);
/// Metres one has to move to be told anew.
const MOVED: f32 = 1.0;
/// More than a mission ever has.
const MOST: usize = 100;
pub const MOST_CHANGES: usize = 12;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    /// The game's own numbers for how it looks, 0 for none.
    pub style: u32,
    pub label: u32,
    pub sprite: u32,
    pub changes: Vec<u32>,
    /// 0 when the story did not set it.
    pub scale: f32,
    /// Metres of the circle around it, 0 for a point.
    pub round: f32,
    pub place: [f32; 3],
}

impl Mark {
    fn looks_like(&self, other: &Mark) -> bool {
        let still = Mark {
            place: other.place,
            ..self.clone()
        };
        still == *other
    }
}

/// Which of the host's are to be told now.
#[derive(Default)]
pub struct Told {
    looked: Option<Instant>,
    told: HashMap<u32, (Mark, Instant)>,
}

impl Told {
    /// Whether it is time to look.
    pub fn due(&mut self) -> bool {
        let due = self.looked.is_none_or(|t| t.elapsed() >= LOOK);
        if due {
            self.looked = Some(Instant::now());
        }
        due
    }

    pub fn step(&mut self, now: Vec<(u32, Mark)>) -> Vec<Event> {
        let there: HashSet<u32> = now.iter().map(|n| n.0).collect();
        let gone = self.told.keys().filter(|id| !there.contains(id));
        let mut events: Vec<Event> = gone.map(|id| Event::NoMark(*id)).collect();
        self.told.retain(|id, _| there.contains(id));
        for (id, mark) in now.into_iter().take(MOST) {
            let known = self.told.get(&id).is_some_and(|(was, when)| {
                when.elapsed() < AGAIN
                    && was.looks_like(&mark)
                    && apart(was.place, mark.place) < MOVED
            });
            if !known {
                self.told.insert(id, (mark.clone(), Instant::now()));
                events.push(Event::Mark(id, mark));
            }
        }
        events
    }
}

/// The guest's copies: the host's number, ours, what it is and when it was
/// told last.
#[derive(Default)]
pub struct Copies(Vec<(u32, u32, Mark, Instant)>);

impl Copies {
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn show(&mut self, id: u32, mark: Mark) {
        let at = self.0.iter().position(|c| c.0 == id);
        if let Some(copy) = at.map(|i| &mut self.0[i])
            && copy.2.looks_like(&mark)
            && unsafe { hook::mark_exists(copy.1) }
        {
            if copy.2.place != mark.place {
                unsafe { hook::move_mark(copy.1, mark.place) };
            }
            (copy.2, copy.3) = (mark, Instant::now());
            return;
        }
        unsafe {
            self.hide(id);
            if self.0.len() < MOST
                && let Some(own) = hook::make_mark(&mark)
            {
                self.0.push((id, own, mark, Instant::now()));
            }
        }
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn hide(&mut self, id: u32) {
        unsafe { self.keep(|c| c.0 != id) };
    }

    /// Those the host stopped telling about go too.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn step(&mut self) {
        if !crate::bars::friend_waits() {
            unsafe { self.keep(|c| c.3.elapsed() < OLD) };
        }
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn clear(&mut self) {
        unsafe { self.keep(|_| false) };
    }

    unsafe fn keep(&mut self, stays: impl Fn(&(u32, u32, Mark, Instant)) -> bool) {
        self.0.retain(|copy| {
            let stays = stays(copy);
            if !stays {
                unsafe { hook::drop_mark(copy.1) };
            }
            stays
        });
    }
}

/// How the friend's dot looks and what is written at it; and the same for the
/// marker they put on the map.
const DOT: (&str, &CStr) = ("blip_style_friendly", c"Friend");
const MARKER: (&str, &CStr) = ("blip_style_waypoint", c"Friend's marker");
/// Before the game is asked for a dot once more.
const ASKS: Duration = Duration::from_secs(2);

/// The friend's dot on both maps, or their marker.
pub struct Dot {
    looks: (&'static str, &'static CStr),
    own: Option<u32>,
    asked: Option<Instant>,
}

impl Dot {
    pub const fn new() -> Self {
        Self {
            looks: DOT,
            own: None,
            asked: None,
        }
    }

    pub const fn marker() -> Self {
        Self {
            looks: MARKER,
            own: None,
            asked: None,
        }
    }

    pub fn is_there(&self) -> bool {
        self.own.is_some()
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn show(&mut self, place: Option<[f32; 3]>) {
        // Loading takes ours away with all others.
        self.own.take_if(|id| !unsafe { hook::mark_exists(*id) });
        let place = place.filter(|p| p.iter().all(|v| v.is_finite()) && *p != [0.0; 3]);
        let Some(place) = place else {
            if let Some(id) = self.own.take() {
                unsafe { hook::drop_mark(id) };
                crate::say(&format!("map: {:?} is gone", self.looks.1));
            }
            return;
        };
        if let Some(id) = self.own {
            unsafe { hook::move_mark(id, place) };
            return;
        }
        if self.asked.is_some_and(|t| t.elapsed() < ASKS) {
            return;
        }
        self.asked = Some(Instant::now());
        // The look of a dot is there in any case.
        self.own = [self.looks.0, DOT.0].iter().find_map(|style| {
            let mark = Mark {
                style: crate::props::name(style),
                place,
                ..Mark::default()
            };
            unsafe { hook::make_mark(&mark) }
        });
        if let Some(id) = self.own {
            unsafe { hook::name_mark(id, self.looks.1) };
        }
        let how = if self.own.is_some() {
            "here"
        } else {
            "not made"
        };
        crate::say(&format!("map: {:?} is {how}", self.looks.1));
    }
}

impl Default for Dot {
    fn default() -> Self {
        Self::new()
    }
}

/// The host's markers, as they are to be shown to the friend: one that is on
/// their own body is on ours for them.
///
/// # Safety
/// See `hook::set_clock`.
pub unsafe fn tell(told: &mut Told, link: &Link, ours: [f32; 3]) {
    let changes = unsafe { changes(told, ours) };
    changes.iter().for_each(|event| link.tell(event));
}

/// # Safety
/// See `hook::set_clock`.
pub unsafe fn changes(told: &mut Told, ours: [f32; 3]) -> Vec<Event> {
    if !told.due() {
        return Vec::new();
    }
    told.step(unsafe { hook::marks(ours) })
}
