//! Things of the world that break or are knocked over: signs, fences, lamps,
//! bins. Whoever sees one start to move tells how it flies, which parts are off
//! or damaged, and where it came to rest; the same happens in the other game.

use crate::car::{Matrix, place_of, turn_of};
use crate::fight::Event;
use crate::hook::{self, Loose};
use crate::link::Link;
use crate::skeleton::apart;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

const LOOK: Duration = Duration::from_millis(100);
/// Metres around our player.
const NEAR: f32 = 50.0;
/// What flies is watched this far: who hit it drives on.
const FAR: f32 = 250.0;
/// The same thing in both games is no further off than this.
const SAME: f32 = 1.0;
/// If there is only one of its kind this close it is that one.
const ALONE: f32 = 2.5;
/// A piece that came off is looked for this close to where it was seen.
const PIECE: f32 = 8.0;
/// Pieces come soon after the thing broke.
const FRESH: Duration = Duration::from_secs(2);
/// One that is not there yet is waited for this long.
const WAIT: Duration = Duration::from_secs(60);
const MOST: usize = 256;
/// Metres and turns a second.
pub const MOST_PUSH: f32 = 100.0;
pub const MOST_SPIN: f32 = 20.0;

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

/// One that was knocked over or away, as it flies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knocked {
    pub model: u64,
    /// Where it stood, or for a piece where it was first seen.
    pub from: [f32; 3],
    pub place: [f32; 3],
    /// x, y, z, w, of length one.
    pub turn: [f32; 4],
    /// Metres and radians a second.
    pub push: [f32; 3],
    pub spin: [f32; 3],
    /// Only for a piece that came off something: the parts it does not have.
    pub piece: Option<u64>,
}

/// Parts that still hang on it but look damaged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Worn {
    pub model: u64,
    pub place: [f32; 3],
    pub parts: u64,
}

/// Between two looks: at rest is less than this.
const RESTS: f32 = 0.01;
/// What flew lies still for this many looks; at its highest it only seems to.
const STILL: u8 = 3;
/// Something that stands loose moves this much before it counts as knocked.
const NUDGED: f32 = 0.1;
/// Less than this is not worth a word.
const PUSHED: f32 = 0.3;
/// Lifts and the like go up and down by themselves.
const LIFTED: f32 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Flies {
    Ours,
    /// The other side told: how it moves and ends here is not told back.
    Theirs,
}

struct Known {
    /// Where it was first seen: what is hit does not stay there.
    first: [f32; 3],
    /// How both games have it, once it was seen at rest.
    told: Option<Matrix>,
    now: Matrix,
    off: u64,
    worn: u64,
    rooted: bool,
    piece: bool,
    flies: Option<Flies>,
    still: u8,
    remote_launch: Option<Instant>,
    // Fixed props keep the original base as their shared identifier.
    fixed: bool,
    local_fall: bool,
    /// What the other side said: not told back when it shows.
    theirs: u64,
    their_worn: u64,
}

impl Known {
    fn new(thing: &Loose) -> Known {
        Known {
            first: place_of(&thing.matrix),
            told: None,
            now: [[f32::MAX; 4]; 4],
            off: thing.off,
            worn: thing.worn,
            rooted: thing.rooted,
            piece: thing.piece,
            flies: None,
            still: 0,
            remote_launch: None,
            fixed: thing.rooted && !thing.piece,
            local_fall: false,
            theirs: 0,
            their_worn: 0,
        }
    }

    /// How far it is from here, by where it stood or stands.
    fn from(&self, place: [f32; 3]) -> f32 {
        let told = self.told.map_or(f32::MAX, |m| apart(place_of(&m), place));
        apart(self.first, place).min(told)
    }
}

/// Whether one is moved this many metres or tenths of a full lean.
fn differs(a: &Matrix, b: &Matrix, by: f32) -> bool {
    let lean = (0..3).flat_map(|i| (0..3).map(move |k| (a[i][k] - b[i][k]).abs()));
    // Not `<`: a place nobody knows yet is no number.
    !(apart(place_of(a), place_of(b)) <= by && lean.fold(0.0, f32::max) <= by)
}

/// Radians a second around the world's axes.
fn spin(before: &Matrix, now: &Matrix, seconds: f32) -> [f32; 3] {
    let around = |j: usize, k: usize| {
        let rows = before.iter().zip(now).take(3);
        rows.map(|(a, b)| a[j] * b[k] - a[k] * b[j]).sum::<f32>()
    };
    let all = [around(1, 2), around(2, 0), around(0, 1)];
    limited(all.map(|v| v / 2.0 / seconds.max(0.01)), MOST_SPIN)
}

fn limited(v: [f32; 3], most: f32) -> [f32; 3] {
    v.map(|v| {
        if v.is_finite() {
            v.clamp(-most, most)
        } else {
            0.0
        }
    })
}

/// Something lost a part here, or was told to.
struct Lost {
    model: u64,
    place: [f32; 3],
    when: Instant,
    ours: bool,
}

/// Half the width and length of a car around its middle, and the height.
const CAR: [f32; 3] = [1.0, 2.4, 2.0];
/// Slower than this (m/s) nothing is run over.
const ROLLS: f32 = 2.0;
/// Faster than this it was put somewhere else.
const JUMPS: f32 = 90.0;
/// Things that move so often without anything hitting them fly or are blown
/// about. Each game has its own, and there is nothing to share.
const DRIFTS: u32 = 4;
const DRIFTING: Duration = Duration::from_secs(30);
/// Between two lines in the log.
const SAYS: Duration = Duration::from_secs(5);

/// A thing knocked off its base is off it by then.
const CHECKS: Duration = Duration::from_millis(500);

/// One that stays on its base is knocked again so often: the physics may not
/// have had it yet.
const MOST_TRIES: u32 = 40;

/// So many of each kind that are not found are named in the log.
const MOST_NAMED: u32 = 5;

/// How the other side has something stays known for this long.
const KEPT: Duration = Duration::from_secs(600);
/// Between two looks at whether one of them is still so here.
const LOOKS_AGAIN: Duration = Duration::from_secs(3);
/// So many of them are looked at in one step.
const AT_ONCE: usize = 8;
/// One that will not stay so is put right this often.
const MOST_AGAIN: u32 = 5;
/// Only this close to us: what is farther off has no physics here, and trying it
/// there did nothing and used up the tries.
const REACHES: f32 = 45.0;

/// How the other side has one thing. What was done here once is not always
/// what is there later: the game makes things anew, or they never came loose.
struct Kept {
    model: u64,
    /// Where it stood at first.
    from: [f32; 3],
    /// Where it came to rest.
    lies: Option<([f32; 3], [f32; 4])>,
    off: u64,
    heard: Instant,
    looked: Instant,
    tries: u32,
}

/// 1 upright, 0 on its side.
fn up(q: [f32; 4]) -> f32 {
    1.0 - 2.0 * (q[0] * q[0] + q[1] * q[1])
}

struct Check {
    id: u32,
    since: Instant,
    tries: u32,
    place: [f32; 3],
    turn: [f32; 4],
}

/// For the log.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Counts {
    told: u32,
    heard: u32,
    done: u32,
    run_over: u32,
    not_here: u32,
    /// Our own fall counts.
    ours: u32,
    /// It was so already.
    already: u32,
    stuck: u32,
    /// It was right once and had to be put right again.
    again: u32,
    /// It hangs on something else here.
    hangs: u32,
    /// The same, so nothing was told of it.
    kept_back: u32,
}

#[derive(Default)]
pub struct Broken {
    counts: Counts,
    said: Option<(Counts, Instant)>,
    /// Which car the friend drives here and where it was at the last look.
    their_car: Option<(usize, [f32; 3])>,
    /// What was knocked off its base here, to see whether it came loose.
    check: Vec<Check>,
    known: HashMap<u32, Known>,
    told: Vec<(Event, Instant)>,
    /// Where we are.
    me: Option<[f32; 3]>,
    looked: Option<Instant>,
    lost: Vec<Lost>,
    /// How often things of a kind moved by themselves here.
    drifted: HashMap<u64, (u32, Instant)>,
    kept: Vec<Kept>,
    /// How many of a kind were named in the log.
    named: HashMap<u64, u32>,
    /// The same for those that came off their base here.
    based: HashMap<u64, u32>,
}

/// What is to be done to one thing here.
#[derive(Debug, PartialEq)]
pub enum Do {
    Break(u32, u64),
    Wear(u32, u64),
    Knock(u32, Knocked),
    Move(u32, [f32; 3], [f32; 4]),
}

impl Broken {
    pub fn heard(&mut self, event: Event) {
        self.counts.heard += 1;
        if self.told.len() >= MOST {
            self.told.remove(0);
        }
        self.keep(&event);
        self.told.push((event, Instant::now()));
    }

    fn kept(&mut self, model: u64, at: [f32; 3]) -> Option<usize> {
        self.kept.retain(|k| k.heard.elapsed() < KEPT);
        self.kept.iter().position(|k| {
            let lies = k.lies.is_some_and(|l| apart(l.0, at) < SAME);
            k.model == model && (lies || apart(k.from, at) < SAME)
        })
    }

    /// What the other side says of a thing is how it has to be from now on.
    fn keep(&mut self, event: &Event) {
        let (model, from, lies, off) = match event {
            Event::Moved(m) => (m.model, m.from, Some((m.place, m.turn)), 0),
            Event::Broke(b) => (b.model, b.place, None, b.off),
            _ => return,
        };
        // Each game has its own of those that drift about.
        if self.drifted.get(&model).is_some_and(|d| d.0 >= DRIFTS) {
            return;
        }
        let now = Instant::now();
        let at = self.kept(model, from).unwrap_or_else(|| {
            if self.kept.len() >= MOST {
                self.kept.remove(0);
            }
            self.kept.push(Kept {
                model,
                from,
                lies: None,
                off: 0,
                heard: now,
                looked: now,
                tries: 0,
            });
            self.kept.len() - 1
        });
        let kept = &mut self.kept[at];
        kept.lies = lies.or(kept.lies);
        kept.off |= off;
        (kept.heard, kept.looked, kept.tries) = (now, now, 0);
    }

    /// Whoever moved it last says how it is: this time that was us.
    fn forget(&mut self, event: &Event) {
        let (model, from) = match event {
            Event::Moved(m) => (m.model, m.from),
            Event::Knocked(k) if k.piece.is_none() => (k.model, k.from),
            _ => return,
        };
        if let Some(at) = self.kept(model, from) {
            self.kept.remove(at);
        }
    }

    /// What is not any more, or never was, as the other side has it.
    pub fn again(&mut self, here: [f32; 3], model: impl Fn(u32) -> u64) -> Vec<Do> {
        let mut out = Vec::new();
        let mut looked = 0;
        for kept in &mut self.kept {
            if kept.looked.elapsed() < LOOKS_AGAIN
                || kept.tries > MOST_AGAIN
                || apart(kept.from, here) > REACHES
            {
                continue;
            }
            // The others in the next steps, not all of them in one frame.
            looked += 1;
            if looked > AT_ONCE {
                break;
            }
            kept.looked = Instant::now();
            let same = |id: &u32, k: &Known| !k.piece && model(*id) == kept.model;
            let quiet = |k: &Known| k.flies.is_none() && k.still >= STILL;
            let there = |k: &Known| apart(place_of(&k.now), kept.from) < SAME;
            let lies = kept.lies.filter(|(place, turn)| {
                // Only what can be told apart from one that nobody touched, and
                // not when it lies there already.
                let far = apart(*place, kept.from) > 2.0 * SAME;
                let down = |k: &Known| {
                    apart(place_of(&k.now), *place) < ALONE && (far || k.now[2][2] < 0.7)
                };
                (up(*turn) < 0.7 || far) && !self.known.iter().any(|(id, k)| down(k) && same(id, k))
            });
            let stands = |k: &Known| {
                let tipped = lies.is_some_and(|(_, turn)| up(turn) < 0.7);
                there(k) && (!tipped || k.now[2][2] > 0.9)
            };
            let mut all = self.known.iter_mut();
            let one = all.find(|(id, k)| {
                let parts = kept.off & !k.off != 0 && k.from(kept.from) < SAME;
                quiet(k) && (parts || lies.is_some() && stands(k)) && same(id, k)
            });
            let Some((id, k)) = one else {
                let at = |k: &Known| {
                    let place = place_of(&k.now);
                    let lies = kept.lies.map_or(kept.from, |l| l.0);
                    apart(place, lies) < ALONE || apart(place, kept.from) < SAME
                };
                let here = self.known.iter().any(|(id, k)| at(k) && same(id, k));
                if here && std::mem::take(&mut kept.tries) > 0 {
                    crate::say(&format!(
                        "signs and the like: {:016x} is as the friend has it now",
                        kept.model
                    ));
                }
                continue;
            };
            kept.tries += 1;
            let given_up = kept.tries > MOST_AGAIN;
            let [x, y, z] = kept.from;
            crate::say(&format!(
                "signs and the like: {:016x} at {x:.1} {y:.1} {z:.1} is not as the friend has it \
                 (rooted {}, upright {:.1}, parts off {:x}, there {:x}), {}",
                kept.model,
                k.rooted,
                k.now[2][2],
                k.off,
                kept.off,
                match given_up {
                    true => "given up".into(),
                    false => format!("put right, try {}", kept.tries),
                }
            ));
            if given_up {
                continue;
            }
            let missing = kept.off & !k.off;
            if missing != 0 && k.from(kept.from) < SAME {
                k.theirs |= missing;
                out.push(Do::Break(*id, missing));
            }
            if let Some((place, turn)) = lies.filter(|_| there(k)) {
                out.push(Do::Move(*id, place, turn));
            }
            k.flies = Some(Flies::Theirs);
            k.remote_launch = None;
            k.still = 0;
        }
        out
    }

    fn flies(&self, id: u32) -> bool {
        self.known.get(&id).is_some_and(|k| k.flies.is_some())
    }

    /// The things around us, `seconds` after the last time. What asks one for
    /// its model says 0 when it is not one to push. Back comes what the other
    /// side has to hear.
    pub fn look(
        &mut self,
        near: &[Loose],
        seconds: f32,
        model: impl Fn(&Loose) -> u64,
        push: impl Fn(&Loose) -> [f32; 3],
    ) -> Vec<Event> {
        let here: HashSet<u32> = near.iter().map(|thing| thing.id).collect();
        self.known.retain(|id, _| here.contains(id));
        self.lost.retain(|lost| lost.when.elapsed() < FRESH);
        let mut events = Vec::new();
        for thing in near.iter().filter(|thing| !thing.piece) {
            let known = self
                .known
                .entry(thing.id)
                .or_insert_with(|| Known::new(thing));
            let place = place_of(&thing.matrix);
            if thing.off & !known.off != 0 {
                let ours = thing.off & !(known.off | known.theirs) != 0;
                self.lost.push(Lost {
                    model: model(thing),
                    place,
                    when: Instant::now(),
                    ours,
                });
                if ours {
                    events.push(Event::Broke(Broke {
                        model: model(thing),
                        place: known.first,
                        off: thing.off,
                    }));
                }
            }
            known.off = thing.off;
            if thing.worn & !(known.worn | known.their_worn) != 0 {
                events.push(Event::Worn(Worn {
                    model: model(thing),
                    place: known.first,
                    parts: thing.worn,
                }));
            }
            known.worn = thing.worn;
            let before = std::mem::replace(&mut known.now, thing.matrix);
            let rests = !differs(&before, &thing.matrix, RESTS);
            // The game takes the body first from what it removes.
            let uprooted =
                thing.solid && std::mem::replace(&mut known.rooted, thing.rooted) && !thing.rooted;
            let nudged = || {
                let told = known.told.as_ref();
                told.is_some_and(|told| differs(told, &thing.matrix, NUDGED))
            };
            if known.flies.is_none() && (uprooted || !rests && thing.active && nudged()) {
                known.flies = Some(Flies::Ours);
                known.local_fall = false;
                events.push(Event::Knocked(Knocked {
                    model: model(thing),
                    from: if known.fixed {
                        known.first
                    } else {
                        known.told.map_or(known.first, |m| place_of(&m))
                    },
                    place,
                    turn: turn_of(&thing.matrix),
                    push: limited(push(thing), MOST_PUSH),
                    spin: match known.told {
                        Some(_) => spin(&before, &thing.matrix, seconds),
                        None => [0.0; 3],
                    },
                    piece: None,
                }));
            }
            known.still = if rests {
                known.still.saturating_add(1)
            } else {
                0
            };
            // Physics may pause after a remote impulse. Wait for the
            // sender's final pose, with a timeout if it never arrives.
            if known.flies == Some(Flies::Theirs)
                && known.remote_launch.is_some_and(|t| t.elapsed() < FRESH)
            {
                continue;
            }
            if !rests || known.flies.is_some() && known.still < STILL {
                continue;
            }
            let flew = known.flies.take();
            // A collision can occur before the second sample. Keep the
            // original base as the address for the final resting pose.
            let first_landing = known.told.is_none();
            let told = *known.told.get_or_insert(thing.matrix);
            if flew == Some(Flies::Ours) && first_landing && apart(known.first, place) > PUSHED {
                events.push(Event::Moved(Moved {
                    model: model(thing),
                    from: known.first,
                    place,
                    turn: turn_of(&thing.matrix),
                }));
                continue;
            }
            if flew == Some(Flies::Theirs) {
                known.told = Some(thing.matrix);
            } else if differs(&told, &thing.matrix, PUSHED) {
                let kind = model(thing);
                let now = Instant::now();
                let (drifted, since) = self.drifted.entry(kind).or_insert((0, now));
                if *drifted < DRIFTS && since.elapsed() > DRIFTING {
                    (*drifted, *since) = (0, now);
                }
                if flew.is_none() && kind != 0 {
                    *drifted += 1;
                    if *drifted == DRIFTS {
                        crate::say(&format!(
                            "signs and the like: {kind:016x} moves by itself, told no more"
                        ));
                    }
                }
                if flew.is_some()
                    || *drifted < DRIFTS && (place[2] - place_of(&told)[2]).abs() < LIFTED
                {
                    events.push(Event::Moved(Moved {
                        model: model(thing),
                        from: if known.fixed {
                            known.first
                        } else {
                            place_of(&told)
                        },
                        place,
                        turn: turn_of(&thing.matrix),
                    }));
                }
                known.told = Some(thing.matrix);
            }
        }
        // How pieces fly is told, but not where they end: they are too many.
        for thing in near.iter().filter(|thing| thing.piece) {
            let place = place_of(&thing.matrix);
            if self.known.contains_key(&thing.id) {
                continue;
            }
            self.known.insert(thing.id, Known::new(thing));
            if self.lost.is_empty() {
                continue;
            }
            let which = model(thing);
            let from = self.lost.iter().filter(|lost| lost.model == which);
            let from = from.min_by(|a, b| apart(a.place, place).total_cmp(&apart(b.place, place)));
            if from.is_some_and(|lost| lost.ours && apart(lost.place, place) < PIECE) {
                events.push(Event::Knocked(Knocked {
                    model: which,
                    from: place,
                    place,
                    turn: turn_of(&thing.matrix),
                    push: limited(push(thing), MOST_PUSH),
                    spin: [0.0; 3],
                    piece: Some(thing.off),
                }));
            }
        }
        let all = events.len();
        events.retain(|event| match event {
            Event::Broke(Broke { model, .. })
            | Event::Moved(Moved { model, .. })
            | Event::Knocked(Knocked { model, .. })
            | Event::Worn(Worn { model, .. }) => *model != 0,
            _ => false,
        });
        self.counts.kept_back += (all - events.len()) as u32;
        events
    }

    /// What both games knocked over at once flies as the host has it.
    pub fn wanted(&mut self, host: bool, model: impl Fn(u32) -> u64) -> Vec<Do> {
        let mut out = Vec::new();
        let known = &mut self.known;
        let counts = &mut self.counts;
        let names = &mut self.named;
        let me = self.me;
        self.told.retain_mut(|(event, since)| {
            let (which, first, piece) = match event {
                Event::Broke(broke) => (broke.model, broke.place, None),
                Event::Moved(moved) => (moved.model, moved.from, None),
                Event::Worn(worn) => (worn.model, worn.place, None),
                Event::Knocked(knocked) => (knocked.model, knocked.from, knocked.piece),
                _ => return false,
            };
            let reach = if piece.is_some() { PIECE } else { SAME };
            // Pieces that lie there have the same model.
            let exact = known
                .iter()
                .filter(|(id, k)| {
                    let one = match piece {
                        Some(off) => k.piece && k.off == off && k.flies.is_none(),
                        None => !k.piece,
                    };
                    one && k.from(first) < reach && model(**id) == which
                })
                .min_by(|a, b| a.1.from(first).total_cmp(&b.1.from(first)))
                .map(|(id, _)| *id);
            // Hit before it was first looked at: it did not stand where they say.
            let alone = || {
                let mut close = known.iter().filter(|(id, k)| {
                    !k.piece && k.from(first) < ALONE && model(**id) == which
                });
                let one = close.next().map(|(id, _)| *id);
                one.filter(|_| close.next().is_none())
            };
            let late = piece.is_none() && since.elapsed() > FRESH;
            let same = exact.or_else(|| late.then(alone).flatten());
            let Some((id, thing)) = same.and_then(|id| known.get_mut(&id).map(|k| (id, k))) else {
                // Far from us it waits until we get there, and by then it has
                // long come to rest.
                let far = me.is_some_and(|me| apart(me, first) > NEAR);
                if far && piece.is_none() {
                    let old = Instant::now().checked_sub(FRESH * 2);
                    if let Some(old) = old.filter(|_| since.elapsed() > FRESH) {
                        *since = old;
                    }
                    return true;
                }
                let wait = if piece.is_some() { FRESH } else { WAIT };
                let waits = since.elapsed() < wait;
                counts.not_here += u32::from(!waits);
                let mut unnamed = || {
                    let named = names.entry(which).or_insert(0);
                    *named += 1;
                    *named <= MOST_NAMED
                };
                if !waits && piece.is_none() && unnamed() {
                    let kind = known.iter().filter(|(id, _)| model(**id) == which);
                    let kind = kind.map(|(_, k)| k.from(first)).reduce(f32::min);
                    let kind = kind.map_or("none of its kind is here".into(), |far| {
                        format!("the next of its kind is {far:.1} m from there")
                    });
                    let what = match event {
                        Event::Broke(_) => "broken",
                        Event::Moved(_) => "moved",
                        Event::Worn(_) => "damaged",
                        _ => "knocked over",
                    };
                    let any = known.values().map(|k| k.from(first)).fold(f32::MAX, f32::min);
                    let here = me.map_or(f32::MAX, |me| apart(me, first));
                    crate::say(&format!(
                        "signs and the like: {which:016x}, {what} at {:.1} {:.1} {:.1}, is not here, \
                         {here:.0} m from us; {kind}, anything {any:.1} m",
                        first[0], first[1], first[2]
                    ));
                }
                return waits;
            };
            let ours = host && thing.flies == Some(Flies::Ours);
            match event {
                Event::Moved(moved) if !ours => {
                    if thing.local_fall {
                        // Let a fresh local simulation run before deciding it failed.
                        // A late-loaded object gets the fallback immediately.
                        if thing.still < STILL
                            && thing.remote_launch.is_some_and(|t| t.elapsed() < FRESH)
                        {
                            return true;
                        }
                        thing.local_fall = false;
                        thing.remote_launch = None;
                        let tipped = up(moved.turn) < 0.7;
                        let simulated = if tipped {
                            thing.now[2][2] < 0.7
                        } else {
                            apart(place_of(&thing.now), thing.first) > PUSHED
                        };
                        if !thing.rooted && simulated {
                            // Never teleport a successful local landing to the sender.
                            if thing.still >= STILL {
                                thing.told = Some(thing.now);
                                thing.flies = None;
                            }
                            return false;
                        }
                    }
                    thing.flies = Some(Flies::Theirs);
                    thing.remote_launch = None;
                    thing.still = 0;
                    out.push(Do::Move(id, moved.place, moved.turn));
                }
                Event::Knocked(knocked) if !ours => {
                    thing.flies = Some(Flies::Theirs);
                    thing.remote_launch = Some(Instant::now());
                    thing.still = 0;
                    thing.local_fall = thing.fixed && since.elapsed() <= FRESH;
                    let mut knocked = *knocked;
                    if thing.local_fall && !thing.rooted && thing.told.is_some() {
                        // A second impulse starts where this PC left the pole.
                        knocked.place = place_of(&thing.now);
                        knocked.turn = turn_of(&thing.now);
                    }
                    if since.elapsed() > FRESH {
                        // It has long come to rest over there.
                        (knocked.push, knocked.spin) = ([0.0; 3], [0.0; 3]);
                    }
                    out.push(Do::Knock(id, knocked));
                }
                Event::Broke(broke) if broke.off & !(thing.off | thing.theirs) != 0 => {
                    out.push(Do::Break(id, broke.off & !(thing.off | thing.theirs)));
                    thing.theirs |= broke.off;
                    // Losing a part may make it wobble.
                    thing.flies.get_or_insert(Flies::Theirs);
                }
                Event::Worn(worn) => {
                    let new = worn.parts & !(thing.worn | thing.their_worn | thing.off);
                    if new != 0 {
                        out.push(Do::Wear(id, new));
                        thing.their_worn |= new;
                        thing.flies.get_or_insert(Flies::Theirs);
                    }
                }
                Event::Moved(_) | Event::Knocked(_) => counts.ours += 1,
                _ => counts.already += 1,
            }
            false
        });
        out
    }

    /// What the friend's car stands on or drives over here while it is still
    /// rooted: over there it can't be standing any more.
    pub fn run_over(&mut self, near: &[Loose], car: &Matrix, speed: [f32; 3]) -> Vec<Do> {
        let fast = speed.iter().map(|v| v * v).sum::<f32>().sqrt();
        if !(ROLLS..JUMPS).contains(&fast) {
            return Vec::new();
        }
        // Also what lay between two looks.
        let reach = [CAR[0], CAR[1] + fast * LOOK.as_secs_f32() / 2.0, CAR[2]];
        let mut out = Vec::new();
        for thing in near.iter().filter(|t| t.rooted && !t.piece) {
            let Some(known) = self.known.get_mut(&thing.id) else {
                continue;
            };
            let place = place_of(&thing.matrix);
            let from = std::array::from_fn::<f32, 3, _>(|i| place[i] - place_of(car)[i]);
            let under = (0..3).all(|side| {
                let off: f32 = (0..3).map(|i| from[i] * car[side][i]).sum();
                off.abs() < reach[side]
            });
            if !under || known.flies.is_some() {
                continue;
            }
            // The other side tells how it really flew and where it lies.
            known.flies = Some(Flies::Theirs);
            known.remote_launch = Some(Instant::now());
            known.local_fall = true;
            known.still = 0;
            let [x, y, _] = speed;
            out.push(Do::Knock(
                thing.id,
                Knocked {
                    model: 0,
                    from: known.first,
                    place,
                    turn: turn_of(&thing.matrix),
                    push: limited([x * 0.8, y * 0.8, 1.0], MOST_PUSH),
                    // Its top falls the way the car goes.
                    spin: limited([-y * 0.2, x * 0.2, 0.0], MOST_SPIN),
                    piece: None,
                },
            ));
        }
        out
    }

    /// What came of it, now and then and only when something did.
    fn say(&mut self) {
        let (before, since) = self
            .said
            .unwrap_or_else(|| (Counts::default(), Instant::now()));
        if self.counts == before {
            self.said = Some((before, Instant::now()));
        } else if since.elapsed() >= SAYS {
            let c = self.counts;
            crate::say(&format!(
                "signs and the like: told {}, heard {}, done here {}, run over by the friend's \
                 car {}, not found here {}, ours counts {}, so already {}, did not come loose {}, \
                 waiting {}, put right again {}, hangs on something here {}, not told as it \
                 hangs on something {}, kept in mind {}",
                c.told,
                c.heard,
                c.done,
                c.run_over,
                c.not_here,
                c.ours,
                c.already,
                c.stuck,
                self.told.len(),
                c.again,
                c.hangs,
                c.kept_back,
                self.kept.len()
            ));
            self.said = Some((c, Instant::now()));
        }
    }

    /// `shown`: the things that this game only shows for the other. `car`: the
    /// one the friend drives, null without.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn step(
        &mut self,
        link: &Link,
        host: bool,
        me: [f32; 3],
        friend: [f32; 3],
        car: *const u8,
        shown: &[*const u8],
    ) {
        if self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        let last = self.looked.replace(Instant::now());
        let seconds = last.map_or(LOOK, |t| t.elapsed()).as_secs_f32();
        self.me = Some(me);
        let mut near = unsafe { hook::loose_things(me, FAR) };
        near.retain(|thing| {
            let pos = place_of(&thing.matrix);
            let close = apart(pos, me) < NEAR || apart(pos, friend) < NEAR;
            (close || self.flies(thing.id)) && !shown.contains(&thing.at)
        });
        let model = |thing: &Loose| unsafe {
            match hook::is_held_or_door(thing.at) {
                true => 0,
                // Read as it is: asking a script would take a handle for each.
                false => hook::entity_model(thing.at),
            }
        };
        let push = |thing: &Loose| unsafe { hook::push_of(thing.at) };
        let events = self.look(&near, seconds, model, push);
        for event in &events {
            self.forget(event);
            link.tell(event);
        }
        self.counts.told += events.len() as u32;
        // Asked for every pair of things: a room full of them made the whole
        // game stand still for a third of a second when each was searched for.
        let by_id: HashMap<u32, &Loose> = near.iter().map(|thing| (thing.id, thing)).collect();
        let which = |id: u32| by_id.get(&id).copied();
        // Also what hangs on something here: it is found, and then left alone.
        let plain = |thing: &Loose| unsafe { hook::entity_model(thing.at) };
        let mut acts = self.wanted(host, |id| which(id).map_or(0, plain));
        self.counts.done += acts.len() as u32;
        let again = self.again(me, |id| which(id).map_or(0, model));
        self.counts.again += again.len() as u32;
        acts.extend(again);
        let last_car = self.their_car.take();
        if !car.is_null() {
            let now = unsafe { hook::matrix(car) };
            let place = place_of(&now);
            self.their_car = Some((car as usize, place));
            if let Some((_, was)) = last_car.filter(|c| c.0 == car as usize) {
                let speed = std::array::from_fn(|i| (place[i] - was[i]) / seconds.max(0.01));
                let more = self.run_over(&near, &now, speed);
                self.counts.run_over += more.len() as u32;
                acts.extend(more);
            }
        }
        let mut stuck = 0;
        self.check.retain_mut(|check| {
            if check.since.elapsed() < CHECKS {
                return true;
            }
            if let Some(thing) = which(check.id).filter(|t| t.rooted) {
                if check.tries < MOST_TRIES {
                    check.tries += 1;
                    check.since = Instant::now();
                    // It lies there by now.
                    unsafe { hook::knock(thing.at, check.place, check.turn, [0.0; 3], [0.0; 3]) };
                    if check.tries != 1 {
                        return true;
                    }
                }
                let again = check.tries < MOST_TRIES;
                stuck += u32::from(!again);
                let how = unsafe { hook::how_it_stands(thing.at) };
                crate::say(&format!(
                    "signs and the like: {:016x} stays on its base, {how}, {}",
                    model(thing),
                    if again { "trying again" } else { "given up" }
                ));
                return again;
            }
            if check.tries > 0 && which(check.id).is_some() {
                crate::say(&format!(
                    "signs and the like: one came off its base after {} more tries",
                    check.tries
                ));
            }
            false
        });
        self.counts.stuck += stuck;
        for act in acts {
            let (Do::Break(id, _) | Do::Wear(id, _) | Do::Knock(id, _) | Do::Move(id, ..)) = act;
            let Some(thing) = which(id) else {
                continue;
            };
            if unsafe { hook::is_held_or_door(thing.at) } {
                self.counts.hangs += 1;
                continue;
            }
            let to = match &act {
                Do::Knock(_, k) => Some((k.place, k.turn)),
                Do::Move(_, place, turn) => Some((*place, *turn)),
                _ => None,
            };
            if let Some((place, turn)) = to {
                let known = self.check.iter_mut().find(|c| c.id == id);
                match known {
                    // Where it came to rest counts, not how it flew.
                    Some(known) => (known.place, known.turn) = (place, turn),
                    None if thing.rooted => self.check.push(Check {
                        id,
                        since: Instant::now(),
                        tries: 0,
                        place,
                        turn,
                    }),
                    None => {}
                }
            }
            if thing.rooted && matches!(act, Do::Knock(..) | Do::Move(..)) {
                let named = self.based.entry(model(thing)).or_insert(0);
                *named += 1;
                if *named <= MOST_NAMED {
                    let [x, y, z] = place_of(&thing.matrix);
                    let how = unsafe { hook::how_it_stands(thing.at) };
                    crate::say(&format!(
                        "signs and the like: {:016x} at {x:.1} {y:.1} {z:.1} comes off its base \
                         ({how})",
                        model(thing)
                    ));
                }
            }
            unsafe {
                match act {
                    Do::Break(_, parts) => hook::break_parts(thing.at, parts),
                    Do::Wear(_, parts) => hook::wear_parts(thing.at, parts),
                    Do::Knock(_, k) => hook::knock(thing.at, k.place, k.turn, k.push, k.spin),
                    // Off its base first, and what still flies here stops.
                    Do::Move(_, place, turn) if thing.rooted || thing.active => {
                        hook::knock(thing.at, place, turn, [0.0; 3], [0.0; 3]);
                    }
                    Do::Move(_, place, turn) => hook::move_object(thing.at, place, turn),
                }
            }
        }
        self.say();
    }
}
