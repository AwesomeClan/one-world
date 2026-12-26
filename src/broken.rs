//! Things of the world that break or are pushed around: fences, lamps, bins.
//! Whoever sees one break tells which parts are off, and where one came to
//! rest; the same one breaks or moves in the other game too.

use crate::car::{place_of, turn_of};
use crate::fight::Event;
use crate::hook::{self, Loose};
use crate::link::Link;
use crate::skeleton::apart;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const LOOK: Duration = Duration::from_millis(200);
/// Metres around our player.
const NEAR: f32 = 50.0;
/// The same thing in both games is no further off than this.
const SAME: f32 = 1.0;
/// One that is not there yet is waited for this long.
const WAIT: Duration = Duration::from_secs(60);
const MOST: usize = 256;

/// Which thing, by its model and where it stood, and which parts are off it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Broke {
    pub model: u64,
    pub place: [f32; 3],
    pub off: u64,
}

/// One that was pushed: where it stood at first, and where it is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moved {
    pub model: u64,
    pub from: [f32; 3],
    pub place: [f32; 3],
    /// x, y, z, w, of length one.
    pub turn: [f32; 4],
}

/// Between two looks: at rest is less than this.
const RESTS: f32 = 0.02;
/// Less than this is not worth a word.
const PUSHED: f32 = 0.3;
/// Lifts and the like go up and down by themselves.
const LIFTED: f32 = 1.5;

struct Known {
    /// Where it was first seen: what is hit does not stay there.
    first: [f32; 3],
    /// Where both games have it, once it was seen at rest.
    told: Option<[f32; 3]>,
    now: [f32; 3],
    off: u64,
    /// What the other side said: not told back when it shows.
    theirs: u64,
}

#[derive(Default)]
pub struct Broken {
    known: HashMap<u32, Known>,
    told: Vec<(Event, Instant)>,
    looked: Option<Instant>,
}

/// What is to be done to one thing here.
#[derive(Debug, PartialEq)]
pub enum Do {
    Break(u32, u64),
    Move(u32, [f32; 3], [f32; 4]),
}

impl Broken {
    pub fn heard(&mut self, event: Event) {
        if self.told.len() < MOST {
            self.told.push((event, Instant::now()));
            self.looked = None;
        }
    }

    /// The things around us, and what asks one for its model, 0 when it is not
    /// one to push; back comes what the other side has to hear.
    pub fn look(&mut self, near: &[Loose], model: impl Fn(&Loose) -> u64) -> Vec<Event> {
        self.known
            .retain(|id, _| near.iter().any(|thing| thing.id == *id));
        let mut events = Vec::new();
        for thing in near {
            let place = place_of(&thing.matrix);
            let known = self.known.entry(thing.id).or_insert(Known {
                first: place,
                told: None,
                now: [f32::MAX; 3],
                off: thing.off,
                theirs: 0,
            });
            if thing.off & !(known.off | known.theirs) != 0 {
                events.push(Event::Broke(Broke {
                    model: model(thing),
                    place: known.first,
                    off: thing.off,
                }));
            }
            known.off = thing.off;
            let rests = apart(place, known.now) < RESTS;
            known.now = place;
            // Pieces that fly off are not told, they are too many.
            if !rests || thing.off != 0 {
                continue;
            }
            let told = known.told.get_or_insert(place);
            if apart(place, *told) > PUSHED {
                if (place[2] - told[2]).abs() < LIFTED {
                    events.push(Event::Moved(Moved {
                        model: model(thing),
                        from: known.first,
                        place,
                        turn: turn_of(&thing.matrix),
                    }));
                }
                *told = place;
            }
        }
        events.retain(|event| match event {
            Event::Broke(Broke { model, .. }) | Event::Moved(Moved { model, .. }) => *model != 0,
            _ => false,
        });
        events
    }

    pub fn wanted(&mut self, model: impl Fn(u32) -> u64) -> Vec<Do> {
        let mut out = Vec::new();
        let known = &mut self.known;
        self.told.retain(|(event, since)| {
            let (which, first) = match event {
                Event::Broke(broke) => (broke.model, broke.place),
                Event::Moved(moved) => (moved.model, moved.from),
                _ => return false,
            };
            // Pieces that lie there have the same model: the wholest one is it.
            let same = known
                .iter_mut()
                .filter(|(id, k)| apart(k.first, first) < SAME && model(**id) == which)
                .min_by_key(|(_, k)| k.off.count_ones());
            let Some((id, thing)) = same else {
                return since.elapsed() < WAIT;
            };
            match event {
                Event::Moved(moved) => {
                    thing.told = Some(moved.place);
                    out.push(Do::Move(*id, moved.place, moved.turn));
                }
                Event::Broke(broke) if broke.off & !(thing.off | thing.theirs) != 0 => {
                    out.push(Do::Break(*id, broke.off & !(thing.off | thing.theirs)));
                    thing.theirs |= broke.off;
                }
                _ => {}
            }
            false
        });
        out
    }

    /// `shown`: the things that this game only shows for the other.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn step(&mut self, link: &Link, me: [f32; 3], shown: &[*const u8]) {
        if self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        self.looked = Some(Instant::now());
        let mut near = unsafe { hook::loose_things(me, NEAR) };
        near.retain(|thing| !shown.contains(&thing.at));
        let model = |thing: &Loose| unsafe {
            match hook::is_held_or_door(thing.at) {
                true => 0,
                false => hook::model(hook::handle(thing.at)),
            }
        };
        let events = self.look(&near, model);
        events.iter().for_each(|event| link.tell(event));
        let which = |id: u32| near.iter().find(|thing| thing.id == id);
        for act in self.wanted(|id| which(id).map_or(0, model)) {
            unsafe {
                match act {
                    Do::Break(id, parts) => {
                        if let Some(thing) = which(id) {
                            hook::break_parts(hook::handle(thing.at), parts);
                        }
                    }
                    Do::Move(id, place, turn) => {
                        if let Some(thing) = which(id) {
                            hook::move_object(thing.at, place, turn);
                        }
                    }
                }
            }
        }
    }
}
