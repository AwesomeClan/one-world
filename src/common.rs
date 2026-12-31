//! What the two games have in common besides people and cars: what each may
//! start by itself, clerks that both have, tills, what lies about after a
//! fight, and the doors and marks of events. Nobody is first because of being
//! the host: who began earlier is, by the time both share.

use crate::car::place_of;
use crate::doors;
use crate::fight::Event;
use crate::garage::Someone;
use crate::hook::hook_world::{self as world, Start};
use crate::hook::{self, Handle, Take};
use crate::link::Link;
use crate::map;
use crate::marks;
use crate::skeleton::apart;
use crate::street::Stand;
use crate::wire::Reader;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The parts of this that the test menu turns on and off.
pub const STARTS: usize = 0;
pub const CLERKS: usize = 1;
pub const LOOT: usize = 2;
pub const PLACES: usize = 3;
const PARTS: [&str; 4] = ["starts", "clerks", "loot", "places"];
static PARTS_ON: [AtomicBool; 4] = [const { AtomicBool::new(true) }; 4];

pub fn is_on(part: usize) -> bool {
    PARTS_ON[part].load(Ordering::Relaxed)
}

pub fn turn(part: usize) {
    let on = !PARTS_ON[part].fetch_xor(true, Ordering::Relaxed);
    let how = if on { "on" } else { "off" };
    crate::say(&format!("world: {} is {how}", PARTS[part]));
}

/// The sorts of things a game starts, by the names the game gives them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sort {
    /// The story and what hangs on it: only the game whose save counts.
    Story,
    /// For whoever is there alone: each game its own, also both at once.
    Own,
    /// Something in the street that both would see: one game at a time.
    Event,
    /// Not known what it is. Left to the host's game.
    Unknown,
}

const STORY: [u32; 16] = [
    0x303B_6E25, // storymission
    0x9258_E032, // charactermission
    0x98EB_7FE1, // contactmission
    0xDABC_6E56, // contacttip
    0xCBDE_051F, // flowtask
    0x360D_78E7, // switchopportunity
    0x59A7_6CD8, // switchscene
    0x7EEF_8E06, // spawnscene
    0xF3EC_DEEE, // partnerconversation
    0xF766_231E, // heistpersistent
    0x07D6_8CDE, // conversationvignette
    0x8D50_23AD, // specialevent
    0x543D_81C2, // hangout
    0xAEF8_AB2C, // aftermath
    0x81B1_B9D0, // storyhub
    0x702A_90E5, // contact
];
/// That these are safe in both games is a guess, from what their scripts ask:
/// all of them only about their own player.
const OWN: [u32; 15] = [
    0xDBE4_BF79, // shop
    0x3E16_3046, // activity
    0x5B7B_1429, // arcadegame
    0xDFB8_4E72, // ambientactivity
    0xB502_763B, // ambientloot
    0xF5D8_22D2, // carpark
    0x83FB_ED1D, // stuntjump
    0x0603_1D29, // discoverable
    0x9B8F_9A35, // secret
    0x8817_50F6, // puzzle
    0xA6D4_3A68, // collectible
    0xBF5A_5394, // region
    0x8A6A_62BF, // realestate
    0xBC29_AD2D, // ambientinteraction
    0xE448_9813, // competitive
];
const INTERACTIVE: u32 = 0x0428_79F4;
const EVENTS: [u32; 3] = [
    INTERACTIVE,
    0x583B_726F, // noninteractiveevent
    0x0357_4A55, // contactinteraction
];
/// Of the interactive ones: somebody at the till of a shop, who waits for a
/// gun. Each game has its own, for its own player.
pub const CASHIER: u32 = 0xE4DF_46D5;

/// The missions themselves, of all that hangs on the story.
pub fn is_mission(kind: u32) -> bool {
    const MISSIONS: [u32; 3] = [
        0x303B_6E25, // storymission
        0x9258_E032, // charactermission
        0x98EB_7FE1, // contactmission
    ];
    MISSIONS.contains(&kind)
}

pub fn is_own(kind: u32) -> bool {
    sort_of(kind) == Sort::Own
}

pub fn sort_of(kind: u32) -> Sort {
    match kind {
        k if STORY.contains(&k) => Sort::Story,
        k if OWN.contains(&k) => Sort::Own,
        k if EVENTS.contains(&k) => Sort::Event,
        _ => Sort::Unknown,
    }
}

/// One game has begun this, or is about to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Claim {
    pub key: u64,
    pub kind: u32,
    /// The time both share, 0 when it was not known yet.
    pub stamp: u64,
    pub place: [f32; 3],
}

impl Claim {
    /// Whether ours is the one that counts. Both games come to the same answer.
    pub fn before(&self, theirs: &Claim, host: bool) -> bool {
        if self.stamp == theirs.stamp || self.stamp == 0 || theirs.stamp == 0 {
            return self.key.is_multiple_of(2) == host;
        }
        self.stamp < theirs.stamp
    }
}

/// Somebody with a name of their own whom a game has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Known {
    pub id: u32,
    pub name: u32,
    pub how: u8,
}

/// The player there has to do with them right now.
const BUSY: u8 = 1;
const DEAD: u8 = 2;
/// They hold up their hands or are scared.
const GIVES_UP: u8 = 4;

/// What the two games tell each other about all this.
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    /// Whether a mission of the host's story runs.
    Story(bool),
    Claim(Claim),
    Over(u64),
    People(Vec<Known>),
    /// A shop near the player, and whether it is being robbed.
    Store {
        which: u32,
        state: u8,
        place: [f32; 3],
    },
    Emptied(u32, u8),
    /// A case of this shop is smashed.
    Smashed(u32, u8),
    /// What was taken out of a case, or a safe if so, a bit for each thing.
    Taken {
        which: u32,
        safe: bool,
        part: u8,
        things: u64,
    },
    /// Nothing is left to take from this body.
    Looted(u32),
    /// Doors, marks and the map, for an event of the guest's game.
    Shared(Box<Event>),
}

const MOST_KNOWN: usize = 16;
const MOST_TILLS: u8 = 8;
const MOST_CASES: u8 = 64;

impl Told {
    pub fn pack(&self, out: &mut Vec<u8>) {
        let spot = |out: &mut Vec<u8>, place: &[f32; 3]| {
            place.iter().for_each(|v| out.extend(v.to_le_bytes()));
        };
        match self {
            Told::Story(runs) => out.extend([60, u8::from(*runs)]),
            Told::Claim(claim) => {
                out.push(61);
                out.extend(claim.key.to_le_bytes());
                out.extend(claim.kind.to_le_bytes());
                out.extend(claim.stamp.to_le_bytes());
                spot(out, &claim.place);
            }
            Told::Over(key) => {
                out.push(62);
                out.extend(key.to_le_bytes());
            }
            Told::People(all) => {
                out.push(63);
                out.push(all.len().min(MOST_KNOWN) as u8);
                for one in all.iter().take(MOST_KNOWN) {
                    out.extend(one.id.to_le_bytes());
                    out.extend(one.name.to_le_bytes());
                    out.push(one.how);
                }
            }
            Told::Store {
                which,
                state,
                place,
            } => {
                out.push(64);
                out.extend(which.to_le_bytes());
                out.push(*state);
                spot(out, place);
            }
            Told::Emptied(which, till) => {
                out.push(65);
                out.extend(which.to_le_bytes());
                out.push(*till);
            }
            Told::Smashed(which, case) => {
                out.push(68);
                out.extend(which.to_le_bytes());
                out.push(*case);
            }
            Told::Taken {
                which,
                safe,
                part,
                things,
            } => {
                out.push(69);
                out.extend(which.to_le_bytes());
                out.extend([u8::from(*safe), *part]);
                out.extend(things.to_le_bytes());
            }
            Told::Looted(id) => {
                out.push(66);
                out.extend(id.to_le_bytes());
            }
            Told::Shared(event) => {
                out.push(67);
                event.pack(out);
            }
        }
    }

    pub(crate) fn read(what: u8, r: &mut Reader) -> Option<Told> {
        fn spot(r: &mut Reader) -> Option<[f32; 3]> {
            Some([r.float(30_000.0)?, r.float(30_000.0)?, r.float(30_000.0)?])
        }
        fn long(r: &mut Reader) -> Option<u64> {
            r.take().map(u64::from_le_bytes)
        }
        Some(match what {
            60 => Told::Story(r.byte()? != 0),
            61 => Told::Claim(Claim {
                key: long(r)?,
                kind: r.words::<1>()?[0],
                stamp: long(r)?,
                place: spot(r)?,
            }),
            62 => Told::Over(long(r)?),
            63 => {
                let count = usize::from(r.byte()?);
                if count > MOST_KNOWN {
                    return None;
                }
                let one = |r: &mut Reader| {
                    let [id, name] = r.words()?;
                    let how = r.byte()?;
                    Some(Known { id, name, how })
                };
                Told::People((0..count).map(|_| one(r)).collect::<Option<_>>()?)
            }
            64 => Told::Store {
                which: r.words::<1>()?[0],
                state: r.byte()?,
                place: spot(r)?,
            },
            65 => Told::Emptied(r.words::<1>()?[0], r.byte().filter(|t| *t < MOST_TILLS)?),
            66 => Told::Looted(r.words::<1>()?[0]),
            68 => Told::Smashed(r.words::<1>()?[0], r.byte().filter(|c| *c < MOST_CASES)?),
            69 => Told::Taken {
                which: r.words::<1>()?[0],
                safe: r.byte()? != 0,
                part: r.byte().filter(|p| *p < MOST_CASES)?,
                things: long(r)?,
            },
            67 => {
                // Nothing else goes this way, and never one in another.
                let event = match r.0.first()? {
                    60..=69 => return None,
                    _ => Event::read(r)?,
                };
                match event {
                    Event::Door(..) | Event::Mark(..) | Event::NoMark(_) | Event::Map(_) => {
                        Told::Shared(Box::new(event))
                    }
                    _ => return None,
                }
            }
            _ => return None,
        })
    }
}

/// How often we look at what runs here, and tell again what does.
const LOOK: Duration = Duration::from_millis(500);
const AGAIN: Duration = Duration::from_secs(5);
/// Without a word for so long the other game does not run it any more.
const OLD: Duration = Duration::from_secs(16);
/// What the game asks for again and again waits so long for the other game's
/// answer, when the friend is as near as this to it.
const WAIT: Duration = Duration::from_millis(300);
const NEAR: f32 = 300.0;
/// What was asked for once and did not start is forgotten.
const ASKED: Duration = Duration::from_secs(10);
/// No other event begins so near to one that the other game runs, in metres.
const ROOM: f32 = 60.0;
/// The same for a shop that the friend robs.
const SHOP: f32 = 40.0;

struct Ours {
    claim: Claim,
    since: Instant,
    /// Nobody was before us: it may start.
    sure: bool,
    /// It was seen to run.
    seen: bool,
    told: Instant,
}

/// Who may start what. The game asks from inside its own work, so this has a
/// lock of its own and nothing here calls the game.
#[derive(Default)]
pub struct Gate {
    host: bool,
    me: [f32; 3],
    friend: [f32; 3],
    /// The shared time, and when it was so late.
    time: Option<(u64, Instant)>,
    ours: HashMap<u64, Ours>,
    theirs: HashMap<u64, (Claim, Instant)>,
    /// Shops that the friend robs.
    robbed: Vec<([f32; 3], Instant)>,
    /// What the guest heard last about the host's story.
    story: Option<(bool, Instant)>,
    tell: Vec<Told>,
    /// The log has these.
    noted: HashSet<u64>,
}

impl Gate {
    fn note(&mut self, key: u64, line: impl FnOnce() -> String) {
        const MOST: usize = 300;
        if self.noted.len() < MOST && self.noted.insert(key) {
            crate::say(&line());
        }
    }

    /// Whether this game may start it now.
    pub fn ask(&mut self, start: Option<&Start>, now: Instant) -> bool {
        let Some(start) = start else {
            self.note(0, || "world: asked for something unknown".to_string());
            return self.host;
        };
        let what = |how: &str| {
            format!(
                "world: {how}: {:08x}, sort {:08x} {:08x}, starts {}",
                start.name, start.kind, start.sort, start.how
            )
        };
        match sort_of(start.kind) {
            Sort::Story => return self.host,
            Sort::Own => {
                self.note(start.key, || what("each game its own"));
                return true;
            }
            Sort::Unknown => {
                self.note(start.kind.into(), || what("left to the host"));
                return self.host;
            }
            Sort::Event => {}
        }
        let place = if start.place == [0.0; 3] {
            self.me
        } else {
            start.place
        };
        if start.sort == CASHIER {
            // The clerks near the host are the host's: another event of ours
            // would pull at them.
            if !self.host && apart(place, self.friend) < NEAR {
                self.note(start.key ^ 1 << 60, || {
                    what("a clerk near the host, left to them")
                });
                return false;
            }
            let robbed = self.robbed.iter().any(|r| apart(r.0, place) < SHOP);
            if robbed {
                self.note(start.key, || what("the friend robs that shop"));
            }
            return !robbed;
        }
        // What happens near the host both see only if the host's game has it: it
        // has no copies of the guest's people.
        if !self.host && apart(place, self.friend) < NEAR {
            self.note(start.key ^ 1 << 60, || what("near the host, left to them"));
            return false;
        }
        let theirs = |c: &(Claim, Instant)| {
            c.0.key == start.key
                || [c.0.kind, start.kind] == [INTERACTIVE; 2] && apart(c.0.place, place) < ROOM
        };
        if self.theirs.values().any(theirs) {
            self.note(start.key ^ 1 << 63, || what("the other game has it"));
            return false;
        }
        match self.ours.get_mut(&start.key) {
            Some(ours) if ours.sure => return true,
            Some(ours) if now - ours.since < WAIT => return false,
            Some(ours) if now - ours.since < ASKED => {
                ours.sure = true;
                self.note(start.key, || what("starts here"));
                return true;
            }
            _ => {}
        }
        let claim = Claim {
            key: start.key,
            kind: start.kind,
            stamp: self.time(now),
            place,
        };
        // The others are chosen once, by chance: that both games choose the
        // same in the same moment is rare, and a refusal would waste it.
        let waits = start.how == 1 && apart(place, self.friend) < NEAR;
        self.tell.push(Told::Claim(claim));
        self.ours.insert(
            start.key,
            Ours {
                claim,
                since: now,
                sure: !waits,
                seen: false,
                told: now,
            },
        );
        if !waits {
            self.note(start.key, || what("starts here"));
        }
        !waits
    }

    fn time(&self, now: Instant) -> u64 {
        self.time.map_or(0, |(time, at)| {
            time + now.saturating_duration_since(at).as_millis() as u64
        })
    }

    /// The other game has begun something.
    pub fn claimed(&mut self, claim: Claim, now: Instant) {
        if let Some(ours) = self.ours.get(&claim.key) {
            if ours.claim.before(&claim, self.host) {
                return;
            }
            if ours.sure {
                let key = claim.key;
                self.note(key ^ 1 << 62, || {
                    format!("world: both games began {key:x} at once")
                });
            } else {
                self.ours.remove(&claim.key);
            }
        }
        if self.theirs.insert(claim.key, (claim, now)).is_none() {
            self.note(claim.key ^ 1 << 61, || {
                format!(
                    "world: the friend's game has {:x}, sort {:08x}",
                    claim.key, claim.kind
                )
            });
        }
    }

    /// Goes through what runs in this game.
    pub fn look(&mut self, runs: &[Start], now: Instant) {
        self.theirs.retain(|_, t| now - t.1 < OLD);
        self.robbed.retain(|r| now - r.1 < OLD);
        for start in runs {
            if start.sort == CASHIER || self.ours.contains_key(&start.key) {
                continue;
            }
            // Begun before the friend came.
            let claim = Claim {
                key: start.key,
                kind: start.kind,
                stamp: self.time(now),
                place: if start.place == [0.0; 3] {
                    self.me
                } else {
                    start.place
                },
            };
            self.tell.push(Told::Claim(claim));
            self.ours.insert(
                start.key,
                Ours {
                    claim,
                    since: now,
                    sure: true,
                    seen: true,
                    told: now,
                },
            );
        }
        let (ours, tell) = (&mut self.ours, &mut self.tell);
        ours.retain(|key, one| {
            let there = runs.iter().any(|r| r.key == *key);
            one.seen |= there;
            if !there && (one.seen || now - one.since >= ASKED) {
                tell.push(Told::Over(*key));
                return false;
            }
            if now - one.told >= AGAIN {
                one.told = now;
                tell.push(Told::Claim(one.claim));
            }
            true
        });
    }

    fn robs(&mut self, place: [f32; 3], state: u8, now: Instant) {
        self.robbed.retain(|r| apart(r.0, place) >= SHOP);
        if ROBBERY.contains(&state) {
            self.robbed.push((place, now));
        }
    }
}

static GATE: Mutex<Option<Gate>> = Mutex::new(None);
/// The gate is asked at all.
static SORTS: AtomicBool = AtomicBool::new(false);

struct Open(MutexGuard<'static, Option<Gate>>);

fn gate() -> Open {
    let mut guard = GATE.lock().unwrap_or_else(PoisonError::into_inner);
    guard.get_or_insert_default();
    Open(guard)
}

impl std::ops::Deref for Open {
    type Target = Gate;
    fn deref(&self) -> &Gate {
        self.0.as_ref().expect("filled in `gate`")
    }
}

impl std::ops::DerefMut for Open {
    fn deref_mut(&mut self) -> &mut Gate {
        self.0.as_mut().expect("filled in `gate`")
    }
}

pub fn sorts() -> bool {
    SORTS.load(Ordering::Relaxed)
}

/// For the game, from wherever it asks.
pub fn may_start(start: Option<&Start>) -> bool {
    gate().ask(start, Instant::now())
}

/// Whether the guest's game starts nothing at all, as long as the host's story
/// runs, or nobody said that it does not.
pub fn holds() -> bool {
    !is_on(STARTS) || story_there()
}

pub fn story_there() -> bool {
    let story = gate().story;
    !story.is_some_and(|(runs, at)| !runs && at.elapsed() < OLD)
}

/// The states of a shop that is being robbed.
const ROBBERY: std::ops::RangeInclusive<u8> = 2..=6;

/// People with a name of their own whom both games have: at one counter stand
/// our clerk and the friend's. There is only ever one to be seen, and that is
/// always the one this game made itself, or its shop would have nobody to sell
/// anything. Together the guest's does as the host's; apart each is its own.
#[derive(Default)]
struct Clerks {
    told: Option<(Vec<Known>, Instant)>,
    theirs: Option<(Vec<Known>, Instant)>,
    /// When our player last had to do with one.
    busy: HashMap<u32, Instant>,
    hidden: HashMap<u32, Handle>,
    /// The guest's: who of ours does as the host's of the same name.
    stands: HashMap<u32, Handle>,
    /// Whose model is another one over there, which the log has.
    unlike: HashSet<u32>,
    /// The host's: at whose counter the friend's robbery was begun, once for
    /// each time that the hands are up.
    begun: HashSet<u32>,
    /// The host's: whose hands are up only because the friend's clerk has them
    /// up.
    raised: HashMap<u32, Handle>,
    /// The host's: whose hands are up for the friend's gun, and when that was
    /// pointed at them last.
    held_up: HashMap<u32, (Handle, Instant)>,
    /// When each of those was told so last, and whether the log has how it went.
    ordered: HashMap<u32, (Instant, bool)>,
    /// The friend's body here.
    body: Handle,
    /// Dead over there, and so here.
    mourned: HashSet<u32>,
    /// Who of ours that are not shown was stopped, and when last.
    calmed: HashMap<u32, Instant>,
    /// Whose copy of the friend's is not to be seen, since when, and whether the
    /// log has it.
    unseen: HashMap<u32, (Instant, bool)>,
    /// Whose copy is not here at all, and since when.
    missing: HashMap<u32, Instant>,
    /// The host's: who in a shop was scared by the friend's gun, and when.
    panicked: HashMap<u32, Instant>,
    left_out: Vec<u32>,
    /// When each of those was in both games last.
    paired: HashMap<u32, Instant>,
}

/// Named people as near as this to one of the players are told about, metres.
const ABOUT: f32 = 60.0;
/// Somebody our player had to do with stays ours for so long.
const DEALT: Duration = Duration::from_secs(20);
const PEOPLE: Duration = Duration::from_secs(2);
/// One of ours that is not shown is stopped at most this often.
const CALMED: Duration = Duration::from_millis(500);
/// Ours may be gone for a moment: the friend's copy is not made that soon.
const PAIRED: Duration = Duration::from_secs(3);

/// Everybody of this frame that this part looks at.
struct One {
    /// The number both games have them by.
    id: u32,
    person: *const u8,
    place: [f32; 3],
    ours: bool,
    dead: bool,
    /// Both games know them by this number.
    shared: bool,
}

/// What `step` needs to know of a frame.
pub struct Scene {
    pub host: bool,
    /// A mission of the host's story runs here.
    pub mission: bool,
    pub me: Option<Someone>,
    pub body: Option<Someone>,
    pub friend: Option<[f32; 3]>,
    /// Whom the friend aims at, by the host's number.
    pub aim: Option<u32>,
}

/// Our player, as script functions want them.
fn player(scene: &Scene) -> Handle {
    scene.me.map_or(Handle::default(), |me| me.handle)
}

/// The guest's: whom of ours that are not shown the friend has under which
/// number.
static INSTEAD: Mutex<Vec<(usize, u32)>> = Mutex::new(Vec::new());

/// Who of the friend's stands in the place of one of ours that is not shown. An
/// aim can still find ours.
pub fn instead_of(person: *const u8) -> Option<u32> {
    let all = INSTEAD.lock().unwrap_or_else(PoisonError::into_inner);
    all.iter().find(|p| p.0 == person as usize).map(|p| p.1)
}

/// The friend's body here.
fn their_body(scene: &Scene) -> Handle {
    scene.body.map_or(Handle::default(), |b| b.handle)
}

impl Clerks {
    /// Clerks as near as this to the one aimed at give up with them, in metres.
    const BESIDE: f32 = 10.0;
    /// So long after the last time the friend aimed at one of them.
    const STAY_UP: Duration = Duration::from_secs(20);
    /// Then it has to be seen that they are scared.
    const SHOWS: Duration = Duration::from_millis(1500);

    /// By the friend's gun, or just so when the friend has no body here.
    unsafe fn scare(&self, handle: Handle) {
        unsafe {
            match self.body == Handle::default() {
                true => world::raise_hands(handle),
                false => world::scare(handle, self.body),
            }
        }
    }

    /// Everybody else in the shop sees the friend's gun too: who sees the friend
    /// is scared stiff, who does not runs. Each of them once.
    unsafe fn panic(&mut self, all: &[One], hit: &One, body: Handle, now: Instant) {
        /// In metres from who is aimed at.
        const NEAR: f32 = 15.0;
        /// So long one is left alone after that.
        const DONE: Duration = Duration::from_secs(30);
        /// Not everybody in the same moment.
        const AT_ONCE: usize = 2;
        self.panicked.retain(|_, at| now - *at < DONE);
        if body == Handle::default() {
            return;
        }
        let mut many = 0;
        for one in all.iter().filter(|o| o.ours && !o.dead) {
            if many == AT_ONCE
                || apart(one.place, hit.place) > NEAR
                || self.panicked.contains_key(&one.id)
                || unsafe { world::serves(one.person) || !world::shops(one.person) }
            {
                continue;
            }
            let Some(handle) = (unsafe { hook::spare_handle(one.person) }) else {
                continue;
            };
            self.panicked.insert(one.id, now);
            let what = unsafe {
                let how = hook::manner(handle);
                if !how.human {
                    continue;
                }
                if how.kept {
                    "is left alone, the mission has them"
                } else if hook::upset(handle) || scared(one.person) {
                    "was upset already"
                } else if hook::can_notice(handle, body) {
                    hook::intimidate(handle, body);
                    "is scared"
                } else {
                    hook::flee(handle, body);
                    "runs"
                }
            };
            many += 1;
            crate::say(&format!(
                "robbery: {} in the shop {what}, for the friend's gun",
                one.id
            ));
        }
    }

    /// The host's clerks put up their hands for the friend's gun, also in a
    /// mission. They stay the host's, so both see the same.
    unsafe fn hold_up(
        &mut self,
        ours: &[(u32, &One)],
        all: &[One],
        (aim, body): (Option<u32>, Handle),
        story: bool,
        now: Instant,
    ) {
        let hit = all
            .iter()
            .find(|o| aim.is_some() && Some(o.id) == aim && o.ours && !o.dead)
            .filter(|o| unsafe { world::shops(o.person) });
        if let Some(hit) = hit {
            unsafe { self.panic(all, hit, body, now) };
            for (name, one) in ours {
                if one.dead || apart(one.place, hit.place) > Self::BESIDE {
                    continue;
                }
                let Some(handle) = (unsafe { hook::spare_handle(one.person) }) else {
                    continue;
                };
                let known = self.held_up.get(name).is_some_and(|h| h.0 == handle);
                let free = || unsafe {
                    world::serves(one.person)
                        && !hook::upset(handle)
                        // Only a mission has to be left alone: whoever sells
                        // something is held by a script too.
                        && !(story && hook::manner(handle).kept)
                        && !scared(one.person)
                };
                if !known && !free() {
                    continue;
                }
                if !known {
                    crate::say(&format!(
                        "robbery: clerk {name:08x} puts up their hands for the friend's gun"
                    ));
                    unsafe { self.scare(handle) };
                    self.ordered.insert(*name, (now, false));
                } else if let Some((since, told)) = self.ordered.get_mut(name)
                    && now - *since >= Self::SHOWS
                {
                    let shows = unsafe { hook::surrendered(handle) };
                    if !std::mem::replace(told, true) {
                        let tasks = unsafe { hook::doing(one.person) };
                        crate::say(&format!(
                            "robbery: clerk {name:08x} {}, does {tasks:x?}",
                            if shows {
                                "is scared now"
                            } else {
                                "is NOT scared"
                            }
                        ));
                    }
                    if shows && !story && self.begun.insert(*name) {
                        unsafe { Self::begin(one, body) };
                    }
                    if !shows && unsafe { !hook::upset(handle) } {
                        *since = now;
                        unsafe { self.scare(handle) };
                    }
                }
                self.held_up.insert(*name, (handle, now));
            }
        }
        let over = |handle: Handle| unsafe { hook::person(handle) }.is_null();
        let done = self
            .held_up
            .extract_if(|_, (handle, last)| now - *last >= Self::STAY_UP || over(*handle));
        for (name, (handle, _)) in done {
            crate::say(&format!("robbery: clerk {name:08x} takes their hands down"));
            self.begun.remove(&name);
            unsafe { lower(handle) };
        }
    }

    /// The game itself says that a shop is robbed when its clerk gives up for a
    /// player's gun. This one gave up because the mod said so.
    unsafe fn begin(clerk: &One, body: Handle) {
        const COUNTER: f32 = 20.0;
        unsafe {
            if let Some(shop) = hook::store_near(clerk.place, COUNTER)
                && shop.state == i32::from(Tills::IDLE)
                && body != Handle::default()
            {
                crate::say(&format!(
                    "robbery: the friend begins to rob shop {:08x}",
                    shop.which
                ));
                world::rob(shop.which, body);
            }
        }
    }

    /// `story`: a mission of the host runs. The host's own people are the only
    /// ones then: the guest sees those, and what the guest's game does with its
    /// own of the same name is nothing to the mission.
    ///
    /// # Safety
    /// See `hook::set_clock`; `all` is of this frame.
    unsafe fn step(
        &mut self,
        link: &Link,
        [host, story]: [bool; 2],
        aim: (Option<u32>, Handle),
        all: &[One],
        (player, me, friend): (Handle, [f32; 3], [f32; 3]),
        now: Instant,
    ) {
        /// The host this near to a clerk of the guest's, and no more, metres. As
        /// for the customers, see `street`.
        const WITH: f32 = 40.0;
        const NO_MORE: f32 = 60.0;
        /// Closer than this we ask what they are up to.
        const CLOSE: f32 = 25.0;
        self.body = aim.1;
        let aimed = unsafe { hook::aimed_person() };
        let mut give_up = HashSet::new();
        let mut ours = Vec::new();
        for one in all.iter().filter(|o| o.ours) {
            let Some(name) = (unsafe { world::name_of(one.person) }) else {
                continue;
            };
            if [hook::JASON, hook::LUCIA].contains(&name) {
                continue;
            }
            let close = apart(one.place, me) < CLOSE;
            if close && !one.dead {
                // Not by the friend: that would go back and forth for ever.
                let ordered = self.raised.contains_key(&name) || self.held_up.contains_key(&name);
                let scared = !ordered && unsafe { scared(one.person) };
                if scared {
                    give_up.insert(name);
                }
                if one.person == aimed || scared {
                    self.busy.insert(name, now);
                }
            }
            ours.push((name, one));
        }
        self.busy.retain(|_, at| now - *at < DEALT);
        let known = ours.iter().map(|(name, one)| Known {
            id: one.id,
            name: *name,
            how: if self.busy.contains_key(name) {
                BUSY
            } else {
                0
            } | if one.dead { DEAD } else { 0 }
                | if give_up.contains(name) { GIVES_UP } else { 0 },
        });
        let known: Vec<Known> = known.take(MOST_KNOWN).collect();
        let same = self
            .told
            .as_ref()
            .is_some_and(|t| t.0 == known && now - t.1 < PEOPLE);
        let silent = known.is_empty() && self.told.as_ref().is_none_or(|t| t.0.is_empty());
        if !same && !silent {
            link.tell(&Event::Common(Told::People(known.clone())));
            self.told = Some((known, now));
        }
        if host {
            unsafe { self.hold_up(&ours, all, aim, story, now) };
        }
        if host && story {
            return;
        }
        let theirs = self
            .theirs
            .as_ref()
            .filter(|t| now - t.1 < PEOPLE * 3)
            .map_or(Vec::new(), |t| t.0.clone());
        let mut left_out = Vec::new();
        let mut wish = Vec::new();
        for their in &theirs {
            let name = &their.name;
            if their.how & DEAD == 0 {
                self.mourned.remove(name);
            }
            // One of ours who does as theirs already counts as the friend's.
            let stood = self.stands.get(name).and_then(|handle| {
                let person = unsafe { hook::person(*handle) };
                let one = all.iter().find(|o| o.person == person)?;
                Some((one, *handle))
            });
            let own = ours.iter().find(|o| o.0 == *name).map(|o| o.1);
            let (one, handle, stood) = match (stood, own) {
                (Some((one, handle)), _) => (one, handle, true),
                (None, Some(one)) => match unsafe { hook::spare_handle(one.person) } {
                    Some(handle) => (one, handle, false),
                    None => {
                        left_out.push(their.id);
                        continue;
                    }
                },
                (None, None) => {
                    self.stands.remove(name);
                    continue;
                }
            };
            // The host's game has no copies of the guest's people.
            let theirs_busy = their.how & BUSY != 0;
            let mine = self.busy.contains_key(name) && !theirs_busy;
            let deals = theirs_busy && !self.busy.contains_key(name);
            // Together in a shop it is the host's clerk, mission or not. Whom we
            // began to rob alone stays ours until that is over.
            let hidden = self.hidden.contains_key(name);
            let near = if hidden || stood { NO_MORE } else { WITH };
            let serves = unsafe { world::serves(one.person) };
            let with = apart(one.place, friend) < near && (stood || serves && !mine);
            let follows = !host && (story || deals || with);
            if host {
                let up = their.how & (GIVES_UP | DEAD) == GIVES_UP;
                unsafe { self.follow(*name, one, handle, up) };
            }
            // Of the mission's own people only a copy is safe: a script of ours
            // may take its own away.
            let clerk = stood || serves || !story;
            let model = unsafe { hook::entity_model(one.person) };
            let told = follows
                .then(|| crate::with_street(|s| s.told_model(their.id)))
                .flatten();
            let like = told.map_or(stood, |told| told == model);
            if follows && clerk && like && (stood || !one.dead) {
                if self.stands.insert(*name, handle).is_none() {
                    crate::say(&format!(
                        "world: our own {name:08x} does as the friend's {:x} now",
                        their.id
                    ));
                    unsafe { self.back(*name) };
                }
                let id = their.id;
                wish.push(Stand { id, handle, model });
                continue;
            }
            if self.stands.remove(name).is_some() {
                crate::say(&format!("world: our own {name:08x} is ours again"));
            }
            unsafe {
                let copy = all.iter().find(|o| !o.ours && o.id == their.id);
                if follows && clerk {
                    // Not told of yet, or they look different over there: then
                    // ours stays, to have somebody who sells things.
                    if told.is_some() {
                        left_out.push(their.id);
                        if !one.dead && self.unlike.insert(*name) {
                            crate::say(&format!(
                                "world: {name:08x} is another model in the friend's game, ours \
                                 stays"
                            ));
                        }
                    }
                    self.back(*name);
                } else if follows && !one.dead && self.empty(*name, copy.is_some(), now) {
                    // Nobody would stand there. The copy may still come.
                    if self.hidden.contains_key(name) {
                        crate::say(&format!(
                            "world: the friend's {name:08x} does not come here, ours is shown \
                             until it does"
                        ));
                        self.back(*name);
                    }
                } else if follows && !one.dead {
                    self.look(*name, copy, now);
                    if self.hidden.get(name) != Some(&handle) {
                        crate::say(&format!(
                            "world: {name:08x} is the friend's now, ours is not shown"
                        ));
                        self.hidden.insert(*name, handle);
                        world::put_aside(handle, true);
                    } else {
                        // The shop's script may show them or set them on us again.
                        let seen = hook::visible(one.person);
                        let before = self.calmed.get(name).copied();
                        if (seen || hook::is_after(handle, player))
                            && before.is_none_or(|at| now - at >= CALMED)
                        {
                            if before.is_none() {
                                let did = if seen {
                                    "was to be seen"
                                } else {
                                    "went for us"
                                };
                                crate::say(&format!(
                                    "world: our own {name:08x} {did} again: put away"
                                ));
                            }
                            self.calmed.insert(*name, now);
                            world::put_aside(handle, true);
                        }
                    }
                } else {
                    left_out.push(their.id);
                    self.back(*name);
                }
                if their.how & DEAD != 0 && self.mourned.insert(*name) && !one.dead {
                    crate::say(&format!(
                        "world: clerk {name:08x} died in the friend's game"
                    ));
                    hook::set_health(one.person, handle, 0);
                }
            }
        }
        let known = |name: &u32| theirs.iter().any(|t| t.name == *name);
        self.stands.retain(|name, _| {
            let stays = known(name);
            if !stays {
                crate::say(&format!(
                    "world: our own {name:08x} is ours again, the friend's is gone"
                ));
            }
            stays
        });
        // Whom we aim at the friend has too, under a number of theirs.
        let instead = ours.iter().filter(|_| !host).filter_map(|(name, one)| {
            let their = theirs.iter().find(|t| t.name == *name)?;
            Some((one.person as usize, their.id))
        });
        *INSTEAD.lock().unwrap_or_else(PoisonError::into_inner) = instead.collect();
        // Not told of any more: over there they may do as ours does by now, with
        // the friend's gun still at them.
        for (name, handle) in self.raised.extract_if(|name, _| !known(name)) {
            self.held_up.entry(name).or_insert((handle, now));
            self.ordered.entry(name).or_insert((now, true));
        }
        self.unseen.retain(|name, _| self.hidden.contains_key(name));
        self.missing
            .retain(|name, _| theirs.iter().any(|t| t.name == *name));
        let gone: Vec<u32> = self.hidden.keys().copied().collect();
        for name in gone.iter().filter(|n| theirs.iter().all(|t| t.name != **n)) {
            unsafe { self.back(*name) };
        }
        self.paired.extend(left_out.iter().map(|id| (*id, now)));
        // Hidden ones have the friend's in their place, others are the friend's.
        let shown: HashSet<u32> = theirs
            .iter()
            .filter(|t| self.hidden.contains_key(&t.name) || self.stands.contains_key(&t.name))
            .map(|t| t.id)
            .collect();
        self.paired
            .retain(|id, at| now - *at < PAIRED && !shown.contains(id));
        let mut left_out: Vec<u32> = self.paired.keys().copied().collect();
        left_out.sort_unstable();
        if left_out != self.left_out {
            crate::say(&format!(
                "world: {} clerks are in both games",
                left_out.len()
            ));
            self.left_out.clone_from(&left_out);
        }
        crate::with_street(|s| {
            s.leave_out(&left_out);
            s.stand_in(wish);
        });
    }

    /// The host's clerk does as the one that the friend robs in their game: that
    /// one is not to be seen here.
    unsafe fn follow(&mut self, name: u32, one: &One, handle: Handle, up: bool) {
        let ours = self.busy.contains_key(&name);
        if up && !one.dead && !ours {
            let was = self.raised.get(&name) == Some(&handle);
            if !was && !unsafe { hook::upset(handle) || scared(one.person) } {
                crate::say(&format!(
                    "robbery: the friend's clerk {name:08x} gives up, ours too"
                ));
                unsafe { self.scare(handle) };
                self.raised.insert(name, handle);
            }
        } else if !up && let Some(handle) = self.raised.remove(&name) {
            crate::say(&format!(
                "robbery: the friend's clerk {name:08x} gives up no more"
            ));
            unsafe { lower(handle) };
        }
    }

    /// Whether the friend's is not here, for so long that ours is shown.
    fn empty(&mut self, name: u32, there: bool, now: Instant) -> bool {
        const LONG: Duration = Duration::from_secs(3);
        if there {
            self.missing.remove(&name);
            return false;
        }
        let since = *self.missing.entry(name).or_insert(now);
        !self.hidden.contains_key(&name) || now - since >= LONG
    }

    /// Ours is not shown, so the friend's has to be.
    unsafe fn look(&mut self, name: u32, copy: Option<&One>, now: Instant) {
        const LONG: Duration = Duration::from_secs(2);
        if copy.is_some_and(|c| unsafe { hook::visible(c.person) }) {
            self.unseen.remove(&name);
            return;
        }
        let (since, told) = self.unseen.entry(name).or_insert((now, false));
        if now - *since < LONG {
            return;
        }
        let handle = copy.and_then(|c| unsafe { hook::spare_handle(c.person) });
        if let Some(handle) = handle {
            unsafe { world::show(handle, true) };
        }
        if !std::mem::replace(told, true) {
            let what = match (copy, handle) {
                (None, _) => "IS NOT HERE",
                (_, None) => "is NOT SHOWN and has no handle",
                _ => "was NOT SHOWN, now it is",
            };
            crate::say(&format!("world: the friend's {name:08x} {what}"));
        }
        *since = now;
    }

    /// Shows ours again.
    unsafe fn back(&mut self, name: u32) {
        if let Some(handle) = self.hidden.remove(&name)
            && !unsafe { hook::person(handle) }.is_null()
        {
            unsafe {
                world::put_aside(handle, false);
            }
        }
    }

    unsafe fn stop(&mut self) {
        let hidden: Vec<u32> = self.hidden.keys().copied().collect();
        hidden.into_iter().for_each(|n| unsafe { self.back(n) });
        let raised = self.raised.drain();
        raised.for_each(|(_, handle)| unsafe { lower(handle) });
        let held_up = self.held_up.drain();
        held_up.for_each(|(_, (handle, _))| unsafe { lower(handle) });
        self.begun.clear();
        let stood = !self.stands.is_empty();
        if !std::mem::take(&mut self.left_out).is_empty() || stood {
            crate::with_street(|s| {
                s.leave_out(&[]);
                s.stand_in(Vec::new());
            });
        }
        INSTEAD
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        *self = Clerks::default();
    }
}

/// Hands up, or too scared to do anything.
unsafe fn scared(person: *const u8) -> bool {
    unsafe {
        world::hands_up(person) || hook::spare_handle(person).is_some_and(|h| hook::surrendered(h))
    }
}

/// Only what we told them to do ends.
unsafe fn lower(handle: Handle) {
    unsafe {
        let person = hook::person(handle);
        if !person.is_null() && !hook::dead(person) && scared(person) {
            world::lower_hands(handle);
        }
    }
}

/// Cases of a shop: smashed in one game is smashed in both.
#[derive(Default)]
struct Cases {
    looked: Option<Instant>,
    /// Smashed, and both know.
    known: HashSet<(u32, u8)>,
    /// Smashed by the friend, and not yet here; and how often we tried.
    waits: Vec<((u32, u8), Instant, u8)>,
}

impl Cases {
    /// How often one is hit that will not break.
    const TRIES: u8 = 5;

    fn heard(&mut self, one: (u32, u8), now: Instant) {
        self.waits.retain(|w| w.0 != one);
        self.waits.push((one, now, 0));
    }

    /// What to tell, and which are to be smashed here.
    fn look(&mut self, which: u32, states: &[Option<i32>], now: Instant) -> [Vec<u8>; 2] {
        self.waits
            .retain(|w| now - w.1 < Tills::KEPT && w.2 < Self::TRIES);
        let [mut tell, mut smash] = [Vec::new(), Vec::new()];
        for (case, state) in (0..MOST_CASES).zip(states) {
            let one = (which, case);
            let waits = self.waits.iter().position(|w| w.0 == one);
            match state {
                Some(0) => {
                    // Whole again some day, and may be smashed again.
                    self.known.remove(&one);
                    if let Some(at) = waits {
                        self.waits[at].2 += 1;
                        smash.push(case);
                    }
                }
                Some(_) => {
                    let theirs = waits.map(|at| self.waits.remove(at)).is_some();
                    if self.known.insert(one) && !theirs {
                        tell.push(case);
                    }
                }
                None => {}
            }
        }
        [tell, smash]
    }

    /// # Safety
    /// See `hook::set_clock`.
    unsafe fn step(&mut self, link: &Link, me: [f32; 3], now: Instant) {
        if self.looked.is_some_and(|t| now - t < LOOK) {
            return;
        }
        self.looked = Some(now);
        let Some(shop) = (unsafe { hook::store_near(me, SHOP) }) else {
            return;
        };
        if shop.has[2] == 0 {
            return;
        }
        let [cases, _] = unsafe { world::parts(&shop) };
        let states: Vec<Option<i32>> = cases.iter().map(|c| c.state).collect();
        let [tell, smash] = self.look(shop.which, &states, now);
        for case in tell {
            crate::say(&format!(
                "robbery: case {case} of shop {:08x} is smashed here",
                shop.which
            ));
            link.tell(&Event::Common(Told::Smashed(shop.which, case)));
        }
        for case in smash {
            let done = unsafe { world::smash(shop.which, case.into()) };
            crate::say(&format!(
                "robbery: the friend smashed case {case} of shop {:08x}, here: {}",
                shop.which,
                if done { "smashed" } else { "STILL WHOLE" }
            ));
        }
    }
}

/// What one player takes out of a case or a safe is gone in both games, and
/// only the one who took it has it.
#[derive(Default)]
struct Taken {
    looked: Option<Instant>,
    /// Of each shop, whether it is a safe, and its place in the list: what was
    /// gone at the last look.
    here: HashMap<Place, u64>,
    /// What the friend took, and when we heard of it.
    theirs: HashMap<Place, (u64, Instant)>,
    /// Taken here for the friend, and when: it should be out of sight soon.
    done: HashMap<(Place, usize), Instant>,
    /// Those the game would not take, for the log once each.
    stuck: HashSet<(Place, usize)>,
}

type Place = (u32, bool, u8);

impl Taken {
    /// A thing that was taken goes by itself, or we take it away after this.
    const LIES: Duration = Duration::from_secs(1);

    fn heard(&mut self, place: Place, things: u64, now: Instant) {
        let known = self.theirs.entry(place).or_insert((0, now));
        *known = (known.0 | things, now);
    }

    /// What to tell of one that has `gone` taken, and what to take here.
    fn look(&mut self, place: Place, gone: u64, now: Instant) -> [u64; 2] {
        let was = self.here.insert(place, gone);
        // Filled again: what was taken before does not count any more.
        if gone == 0 && was.is_some_and(|w| w != 0) {
            self.theirs.remove(&place);
            self.done.retain(|(p, _), _| *p != place);
            self.stuck.retain(|(p, _)| *p != place);
            return [0, 0];
        }
        self.theirs.retain(|_, t| now - t.1 < Tills::KEPT);
        let theirs = self.theirs.get(&place).map_or(0, |t| t.0);
        // What the friend took is no news to them.
        let news = gone & !was.unwrap_or(0) & !theirs;
        [news, theirs & !gone]
    }

    /// # Safety
    /// See `hook::set_clock`.
    unsafe fn step(&mut self, link: &Link, me: [f32; 3], now: Instant) {
        if self.looked.is_some_and(|t| now - t < LOOK / 2) {
            return;
        }
        self.looked = Some(now);
        let Some(shop) = (unsafe { hook::store_near(me, SHOP) }) else {
            return;
        };
        let which = shop.which;
        let [safes, _, cases] = shop.has.map(|n| n.min(MOST_CASES.into()) as u8);
        let parts = (0..cases).map(|i| (false, i));
        for (safe, part) in parts.chain((0..safes).map(|i| (true, i))) {
            let gone = unsafe { world::taken_from(which, safe, part.into()) };
            let Some(gone) = gone else { continue };
            let place = (which, safe, part);
            let [news, take] = self.look(place, gone, now);
            let kind = if safe { "safe" } else { "case" };
            if news != 0 {
                let many = news.count_ones();
                crate::say(&format!(
                    "robbery: {many} taken here out of {kind} {part} of shop {which:08x}"
                ));
                link.tell(&Event::Common(Told::Taken {
                    which,
                    safe,
                    part,
                    things: news,
                }));
            }
            let bits = |all: u64| (0..64).filter(move |i| all >> i & 1 != 0);
            let [mut done, mut left] = [0, 0];
            for thing in bits(take) {
                if unsafe { world::take_from(which, safe, part.into(), thing) } {
                    self.done.insert((place, thing), now);
                    *self.here.entry(place).or_default() |= 1 << thing;
                    self.stuck.remove(&(place, thing));
                    done += 1;
                } else if self.stuck.insert((place, thing)) {
                    left += 1;
                }
            }
            if done + left > 0 {
                crate::say(&format!(
                    "robbery: the friend took out of {kind} {part} of shop {which:08x}: {done} \
                     gone here too, {left} not yet"
                ));
            }
        }
        let due: Vec<_> = self
            .done
            .extract_if(|(place, _), at| place.0 == which && now - *at >= Self::LIES)
            .map(|(key, _)| key)
            .collect();
        for ((which, safe, part), thing) in due {
            if unsafe { world::clear_from(which, safe, part.into(), thing) } {
                crate::say(&format!(
                    "robbery: thing {thing} of part {part} still lay there, taken away"
                ));
            }
        }
    }
}

/// Tills: what one player took is gone in both games.
#[derive(Default)]
struct Tills {
    /// The shop we are at, and what was left in each till.
    was: Option<(u32, u8, Vec<u32>)>,
    told: Option<Instant>,
    looked: Option<Instant>,
    /// Emptied by the friend, and not yet here.
    waits: Vec<(u32, u8, Instant)>,
    /// Shops that the friend robs, as their game tells again and again.
    robbed: HashMap<u32, Raid>,
}

/// The friend robs a shop.
struct Raid {
    state: u8,
    heard: Instant,
    /// Here it is robbed too, or it was: never twice for one time over there.
    here: bool,
    /// When this game was told so, until the log has what came of it.
    asked: Option<Instant>,
}

impl Tills {
    /// The friend may have taken it long before we come by.
    const KEPT: Duration = Duration::from_secs(600);
    /// Nobody robs it: only from this state on this game is told to.
    const IDLE: u8 = 1;
    /// Somebody is in there and robs it. Later states are what comes after.
    const ROBS: u8 = 2;

    /// What the friend's game says of a shop.
    fn heard(&mut self, which: u32, state: u8, now: Instant) {
        if !ROBBERY.contains(&state) {
            self.robbed.remove(&which);
            return;
        }
        let raid = self.robbed.entry(which).or_insert(Raid {
            state,
            heard: now,
            here: false,
            asked: None,
        });
        (raid.state, raid.heard) = (state, now);
    }

    /// Whether this game has to be told that the friend robs the shop we are at.
    fn joins(&mut self, which: u32, state: u8, now: Instant) -> bool {
        self.robbed.retain(|_, r| now - r.heard < OLD);
        let Some(raid) = self.robbed.get_mut(&which) else {
            return false;
        };
        if ROBBERY.contains(&state) {
            raid.here = true;
        }
        if raid.here || state != Tills::IDLE || raid.state != Tills::ROBS {
            return false;
        }
        raid.here = true;
        raid.asked = Some(now);
        true
    }

    /// What to tell and which tills to empty.
    fn look(
        &mut self,
        which: u32,
        state: u8,
        left: Vec<u32>,
        place: [f32; 3],
        now: Instant,
    ) -> (Vec<Told>, Vec<u8>) {
        let mut tell = Vec::new();
        let waits = self.waits.iter().filter(|w| w.0 == which).map(|w| w.1);
        let waits: Vec<u8> = waits.collect();
        self.waits.retain(|w| w.0 != which);
        let robbed = ROBBERY.contains(&state);
        let was = self.was.take().filter(|w| w.0 == which);
        if let Some((_, _, before)) = &was {
            for (i, (before, left)) in before.iter().zip(&left).enumerate() {
                if *before > 0 && *left == 0 && !waits.contains(&(i as u8)) {
                    tell.push(Told::Emptied(which, i as u8));
                }
            }
        }
        let news = was.map_or(robbed, |w| w.1 != state);
        if news || robbed && self.told.is_none_or(|t| now - t >= AGAIN) {
            self.told = Some(now);
            tell.push(Told::Store {
                which,
                state,
                place,
            });
        }
        let empty = |till: &u8| left.get(usize::from(*till)).is_some_and(|l| *l > 0);
        let empty = waits.into_iter().filter(empty).collect();
        self.was = Some((which, state, left));
        (tell, empty)
    }

    /// # Safety
    /// See `hook::set_clock`.
    /// `friend`: their body here, `None` when this game may not begin a robbery
    /// for them.
    unsafe fn step(&mut self, link: &Link, me: [f32; 3], friend: Option<Handle>, now: Instant) {
        if self.looked.is_some_and(|t| now - t < LOOK) {
            return;
        }
        self.looked = Some(now);
        self.waits.retain(|w| now - w.2 < Tills::KEPT);
        let Some(store) = (unsafe { hook::store_near(me, SHOP) }) else {
            self.was = None;
            return;
        };
        let left: Vec<u32> = store.tills.iter().map(|t| t[1]).collect();
        let state = u8::try_from(store.state).unwrap_or(0);
        if let Some(raid) = self.robbed.get_mut(&store.which)
            && raid.asked.is_some_and(|t| t < now)
        {
            raid.asked = None;
            crate::say(&format!(
                "robbery: shop {:08x} is state {state} here after that",
                store.which
            ));
        }
        if let Some(friend) = friend
            && self.joins(store.which, state, now)
        {
            crate::say(&format!(
                "robbery: the friend robs shop {:08x}, so it is robbed here too",
                store.which
            ));
            unsafe { world::rob(store.which, friend) };
        }
        let (tell, empty) = self.look(store.which, state, left, me, now);
        for told in tell {
            crate::say(&format!("world: shop {:08x}: {told:?}", store.which));
            link.tell(&Event::Common(told));
        }
        for till in empty {
            crate::say(&format!(
                "world: the friend emptied till {till} of shop {:08x}",
                store.which
            ));
            let done = unsafe { world::empty_till(store.which, till.into()) };
            // So that it is not told back.
            if let Some(left) = self
                .was
                .as_mut()
                .and_then(|w| w.2.get_mut(usize::from(till)))
                && done
            {
                *left = 0;
            }
        }
    }
}

/// What goes on in the shop we are at, only for the log: each game writes down
/// what it knows, for the two to be laid side by side.
#[derive(Default)]
struct Robbery {
    looked: Option<Instant>,
    told: Option<String>,
    /// The shop, its cases and its safes at the last look.
    parts: Option<(u32, [Vec<world::Part>; 2])>,
}

impl Robbery {
    /// Whoever has a name and stands this near may be the clerk.
    const COUNTER: f32 = 15.0;

    /// # Safety
    /// See `hook::set_clock`; `all` is of this frame.
    unsafe fn step(&mut self, all: &[One], me: [f32; 3], now: Instant) {
        if self.looked.is_some_and(|t| now - t < LOOK) {
            return;
        }
        self.looked = Some(now);
        let Some(shop) = (unsafe { hook::store_near(me, SHOP) }) else {
            self.parts = None;
            if self.told.take().is_some() {
                crate::say("robbery: no shop near any more");
            }
            return;
        };
        let time = crate::LINK.get().map_or(0, Link::time);
        let parts = unsafe { world::parts(&shop) };
        if let Some((_, was)) = self.parts.take().filter(|p| p.0 == shop.which) {
            for ((was, is), what) in was.iter().zip(&parts).zip(["case", "safe"]) {
                for (i, (was, is)) in was.iter().zip(is).enumerate() {
                    if was != is {
                        crate::say(&format!(
                            "robbery: {what} {i} of shop {:08x}: state {:?} to {:?}, taken {} to \
                             {}, still there {} to {}; at {time}",
                            shop.which,
                            was.state,
                            is.state,
                            was.taken,
                            is.taken,
                            was.there,
                            is.there
                        ));
                    }
                }
            }
        }
        let sums = parts.each_ref().map(|p| p.len());
        self.parts = Some((shop.which, parts));
        let aimed = unsafe { hook::aimed_person() };
        let mut people = Vec::new();
        for one in all.iter().filter(|o| apart(o.place, me) < Self::COUNTER) {
            let Some(name) = (unsafe { world::name_of(one.person) }) else {
                continue;
            };
            if [hook::JASON, hook::LUCIA].contains(&name) {
                continue;
            }
            let gives_up = !one.dead && unsafe { scared(one.person) };
            let is = [
                (one.ours, "of our game"),
                (!one.ours, "of the friend's game"),
                (one.dead, "dead"),
                (gives_up, "gives up"),
                (one.person == aimed, "WE AIM AT THEM"),
            ];
            let is: Vec<&str> = is.iter().filter(|i| i.0).map(|i| i.1).collect();
            people.push(format!("{name:08x} {} {}", one.id, is.join(", ")));
        }
        people.sort();
        let left: Vec<u32> = shop.tills.iter().map(|t| t[1]).collect();
        let line = format!(
            "robbery: shop {:08x}, state {}{}, left in the tills {left:?}, cases and safes {sums:?}; with a \
             name: [{}]",
            shop.which,
            shop.state,
            match u8::try_from(shop.state) {
                Ok(state) if ROBBERY.contains(&state) => " (robbed)",
                _ => "",
            },
            people.join("; ")
        );
        if self.told.as_ref() != Some(&line) {
            crate::say(&format!("{line}; at {time}"));
            self.told = Some(line);
        }
    }
}

/// What people leave behind.
#[derive(Default)]
struct Loot {
    /// The weapon each of our game's people had in hand, and since when they
    /// are dead.
    guns: HashMap<u32, (Handle, Option<Instant>)>,
}

/// Bodies with nothing left, for as long as there is anything to know: the
/// number of a new body is another one.
#[derive(Default)]
struct Searched {
    /// The oldest first.
    ids: Vec<u32>,
    /// The game would not have these marked, which the log knows.
    stuck: HashSet<u32>,
    /// The host's: the guest was told of all there are.
    told_all: bool,
}

impl Searched {
    const MOST: usize = 256;

    /// Whether it is news.
    fn add(&mut self, id: u32) -> bool {
        if self.ids.contains(&id) {
            return false;
        }
        if self.ids.len() == Searched::MOST {
            let old = self.ids.remove(0);
            self.stuck.remove(&old);
        }
        self.ids.push(id);
        true
    }

    /// # Safety
    /// See `hook::set_clock`; `all` is of this frame.
    unsafe fn step(&mut self, link: &Link, host: bool, all: &[One], me: [f32; 3]) {
        let tell = |id| link.tell(&Event::Common(Told::Looted(id)));
        if host {
            self.ids
                .retain(|id| !unsafe { hook::by_number(*id) }.is_null());
            if !std::mem::replace(&mut self.told_all, true) {
                const PERSONS: usize = 3;
                for (id, body) in unsafe { hook::everyone(PERSONS) } {
                    if unsafe { hook::dead(body) && world::looted(body) } {
                        self.add(id);
                    }
                }
                if !self.ids.is_empty() {
                    let many = self.ids.len();
                    crate::say(&format!("world: told the friend of {many} searched bodies"));
                }
                self.ids.iter().copied().for_each(tell);
            }
        }
        let ids = &self.ids;
        self.stuck.retain(|id| ids.contains(id));
        for one in all.iter().filter(|o| o.dead && o.shared) {
            if unsafe { world::looted(one.person) } {
                if apart(one.place, me) < Loot::CLOSE && self.add(one.id) {
                    crate::say(&format!("world: {} is searched", one.id));
                    tell(one.id);
                }
                continue;
            }
            if !self.ids.contains(&one.id) {
                continue;
            }
            // Done only when the game says so: else again the next time.
            let handle = unsafe { hook::spare_handle(one.person) };
            if let Some(handle) = handle {
                unsafe { world::set_looted(handle) };
            }
            if unsafe { world::looted(one.person) } {
                self.stuck.remove(&one.id);
                crate::say(&format!("world: the friend searched {}", one.id));
            } else if self.stuck.insert(one.id) {
                let why = match handle {
                    Some(_) => "the game did not take it",
                    None => "no handle to spare",
                };
                crate::say(&format!("world: {} not marked as searched: {why}", one.id));
            }
        }
    }
}

impl Loot {
    /// A dead hand opens within this.
    const FALLS: Duration = Duration::from_secs(5);
    const CLOSE: f32 = 40.0;

    /// # Safety
    /// See `hook::set_clock`; `all` is of this frame.
    unsafe fn step(&mut self, all: &[One], me: [f32; 3], now: Instant) {
        let close = |one: &&One| apart(one.place, me) < Loot::CLOSE;
        for one in all.iter().filter(close).filter(|o| o.ours) {
            let held = unsafe { world::in_hand(one.person) };
            if !one.dead {
                match held {
                    Some(gun) => self.guns.insert(one.id, (gun, None)),
                    None => self.guns.remove(&one.id),
                };
                continue;
            }
            let Some((gun, dead)) = self.guns.get_mut(&one.id) else {
                continue;
            };
            let over = now - *dead.get_or_insert(now) >= Loot::FALLS;
            let gun = *gun;
            if held == Some(gun) && !over {
                continue;
            }
            self.guns.remove(&one.id);
            if held != Some(gun) && !unsafe { hook::object(gun) }.is_null() {
                crate::say(&format!("things: {} dropped a weapon", one.id));
                crate::with_props(|p| p.fell(gun));
            }
        }
        self.guns.retain(|id, _| all.iter().any(|o| o.id == *id));
    }
}

/// Something that lies around the players.
struct Item {
    place: [f32; 3],
    why: Why,
}

/// What became of it. All but `Told` and `Goal` are tried again.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Why {
    New,
    /// The friend has it too now.
    Told,
    /// They know it already, as something somebody had in hand.
    Known,
    /// A mission waits for it. The friend has it too, and when they take it our
    /// game takes it as well: only the host's game counts it.
    Goal,
    /// The game lets nobody take it now, by its reason.
    Blocked(u32),
    /// It only looks like something to take.
    Never,
    NoHandle,
    NoItem,
}

/// Weapons that fall to the ground beside the dead of the host's game, also in
/// the middle of a mission. The guest's game has only their copies, and a copy
/// drops nothing.
#[derive(Default)]
struct Drops {
    /// When each was first seen dead.
    dead: HashMap<u32, Instant>,
    looked: Option<Instant>,
    /// Items that lie around the players, where each was, and whether it was
    /// told, with when they were looked for.
    items: HashMap<u32, Item>,
    tables: Option<Instant>,
}

impl Drops {
    /// Items on tables and shelves: how often they are looked for, how far
    /// from a player, and how many the friend is told of at once.
    const TABLES: Duration = Duration::from_secs(1);
    const TABLE: f32 = 12.0;
    const MOST: usize = 14;

    /// What lies on a table in the host's game may not be in the guest's: a
    /// mission put it there, or chance did. The guest is told, and gets a real
    /// one to take unless there is the same already.
    /// Whether something can be taken the game itself says, as for its prompt:
    /// neither the model counts nor whether somebody touched it.
    unsafe fn tables(&mut self, us: *const u8, friend: [f32; 3], now: Instant) {
        if self.tables.is_some_and(|t| now - t < Drops::TABLES) {
            return;
        }
        self.tables = Some(now);
        let me = place_of(&unsafe { hook::matrix(us) });
        let mut there = unsafe { hook::loose_items(me, Drops::TABLE) };
        if apart(me, friend) > 1.0 {
            there.extend(unsafe { hook::loose_items(friend, Drops::TABLE) });
        }
        let near = |p: [f32; 3]| apart(p, me).min(apart(p, friend));
        let mut there: Vec<_> = there
            .into_iter()
            .map(|(id, at)| (id, at, place_of(&unsafe { hook::matrix(at) })))
            .collect();
        there.sort_by(|a, b| near(a.2).total_cmp(&near(b.2)));
        there.dedup_by_key(|t| t.0);
        self.items.retain(|id, _| there.iter().any(|t| t.0 == *id));
        // Only what the friend really was told of counts.
        let mut told = 0;
        for (id, at, place) in there {
            let Some(known) = self.items.get_mut(&id) else {
                let why = Why::New;
                self.items.insert(id, Item { place, why });
                continue;
            };
            // Not what flies or rolls, and each only once.
            let lies = apart(std::mem::replace(&mut known.place, place), place) < 0.05;
            if !lies || told >= Drops::MOST {
                continue;
            }
            let (made, script) = unsafe { hook::made_for(at) };
            let mut says = unsafe { hook::may_take(at, us) };
            // Not for us only as long as it is the friend's turn.
            if says == Take::Blocked(hook::NOT_US)
                && let Some(h) = unsafe { hook::spare_handle(at) }
                && crate::with_props(|p| p.lends(h))
            {
                says = Take::Yes;
            }
            let free = matches!(says, Take::Yes | Take::NotNow(_));
            let handle = free.then(|| unsafe { hook::spare_handle(at) }).flatten();
            let item = handle.and_then(|h| Some((h, unsafe { hook::as_item(h) }?)));
            // What it was a second ago does not count: a script may let go of
            // it, or put a mark on it, at any time.
            let why = match (says, handle, item) {
                (Take::Never, ..) => Why::Never,
                (Take::Blocked(why), ..) => Why::Blocked(why),
                (_, None, _) => Why::NoHandle,
                (_, _, None) => Why::NoItem,
                (_, _, Some((handle, gun))) => {
                    // What a mission waits for: once the friend has theirs, our
                    // own player gets this one, so that the mission counts it.
                    let goal = script
                        && (unsafe { hook::has_mark(handle) }
                            || hook::is_pickup(&gun)
                                && unsafe { hook::hook_stage::of_mission(at) });
                    match crate::with_props(|p| p.offer(handle, goal)) {
                        true if goal => Why::Goal,
                        true => Why::Told,
                        false => Why::Known,
                    }
                }
            };
            told += usize::from(matches!(why, Why::Told | Why::Goal));
            // Said once for each answer, tried again every time.
            if std::mem::replace(&mut known.why, why) != why {
                let [x, y, z] = place;
                crate::say(&format!(
                    "items: {id:x} {:x}, item {:x}, lies at {x:.1} {y:.1} {z:.1}, made for \
                     {made}, a script has it: {script}, can we take it: {says:?}; {why:?}",
                    unsafe { hook::entity_model(at) },
                    item.map_or(0, |i| i.1.kind),
                ));
            }
        }
    }

    const LOOKS: Duration = Duration::from_millis(250);
    /// As far as this from one of the players, metres.
    const CLOSE: f32 = 50.0;
    /// So far from the body.
    const FALLS: f32 = 3.0;

    /// # Safety
    /// In place of the game's scripts step.
    unsafe fn step(&mut self, me: [f32; 3], friend: [f32; 3], now: Instant) {
        if self.looked.is_some_and(|t| now - t < Drops::LOOKS) {
            return;
        }
        self.looked = Some(now);
        let mut there = HashSet::new();
        for (id, person) in unsafe { hook::everyone(3) } {
            let place = place_of(&unsafe { hook::matrix(person) });
            let close = apart(place, me) < Drops::CLOSE || apart(place, friend) < Drops::CLOSE;
            if !close || !unsafe { hook::dead(person) } {
                continue;
            }
            there.insert(id);
            if now - *self.dead.entry(id).or_insert(now) > Loot::FALLS {
                continue;
            }
            for gun in unsafe { hook::loose_guns(place, Drops::FALLS) } {
                if let Some(handle) = unsafe { hook::spare_handle(gun) } {
                    crate::say(&format!(
                        "things: a weapon lies beside {id}, {:.1} m from the body, told",
                        apart(place_of(&unsafe { hook::matrix(gun) }), place)
                    ));
                    crate::with_props(|p| p.fell(handle));
                }
            }
        }
        self.dead.retain(|id, _| there.contains(id));
    }
}

/// Doors, marks and pieces of the map that an event of the guest's game sets,
/// for the host. The other way round `battle.rs` does it.
#[derive(Default)]
struct Places {
    doors: doors::Told,
    marks: marks::Told,
    map: map::Told,
    their_doors: doors::Doors,
    their_marks: marks::Copies,
    their_map: map::Waits,
}

impl Places {
    /// # Safety
    /// See `hook::set_clock`.
    unsafe fn step(&mut self, link: &Link, host: bool, me: [f32; 3], now: Instant) {
        if host {
            unsafe {
                self.their_doors.step();
                self.their_marks.step();
                self.their_map.step();
            }
            // The host's own story may change it back at any time.
            hook::free_map();
            return;
        }
        // Forgets the scripts that are over.
        unsafe { hook::mission_runs() };
        let mut tell = doors::changes(&mut self.doors);
        tell.extend(unsafe { marks::changes(&mut self.marks, me) });
        let changes = hook::map_changes();
        if world::events_run() {
            tell.extend(self.map.step(&changes, now));
        } else {
            // What the guest's game does to its map by itself is its own.
            self.map.skip(&changes);
        }
        for event in tell {
            link.tell(&Event::Common(Told::Shared(Box::new(event))));
        }
    }

    unsafe fn heard(&mut self, event: Event) {
        match event {
            Event::Door(number, order) => self.their_doors.told(number, order),
            Event::Mark(id, mark) => unsafe { self.their_marks.show(id, mark) },
            Event::NoMark(id) => unsafe { self.their_marks.hide(id) },
            Event::Map(change) => self.their_map.told(change),
            _ => {}
        }
    }

    unsafe fn stop(&mut self) {
        unsafe {
            self.their_doors.clear();
            self.their_marks.clear();
        }
        *self = Places::default();
    }
}

#[derive(Default)]
pub struct Common {
    on: bool,
    host: bool,
    /// The host's: what the guest was told about the story.
    story: Option<(bool, Instant)>,
    looked: Option<Instant>,
    quick: Option<Instant>,
    clerks: Clerks,
    tills: Tills,
    cases: Cases,
    taken: Taken,
    loot: Loot,
    searched: Searched,
    robbery: Robbery,
    drops: Drops,
    /// When a mission of the host ran last.
    ran: Option<Instant>,
    /// When what lies here of the friend was last asked for.
    asked: Option<Instant>,
    places: Places,
}

impl Common {
    /// What the other game said.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    pub unsafe fn heard(&mut self, told: Told) {
        let now = Instant::now();
        match told {
            Told::Story(runs) => {
                let was = gate().story.replace((runs, now));
                if was.is_none_or(|w| w.0 != runs) {
                    let how = if runs { "runs" } else { "does not run" };
                    crate::say(&format!("world: a mission of the host {how}"));
                }
            }
            Told::Claim(claim) => gate().claimed(claim, now),
            Told::Over(key) => {
                gate().theirs.remove(&key);
            }
            Told::People(all) => self.clerks.theirs = Some((all, now)),
            Told::Store {
                which,
                state,
                place,
            } => {
                gate().robs(place, state, now);
                self.tills.heard(which, state, now);
            }
            Told::Emptied(which, till) => {
                self.tills.waits.retain(|w| (w.0, w.1) != (which, till));
                self.tills.waits.push((which, till, now));
            }
            Told::Smashed(which, case) => self.cases.heard((which, case), now),
            Told::Taken {
                which,
                safe,
                part,
                things,
            } => self.taken.heard((which, safe, part), things, now),
            Told::Looted(id) => {
                self.searched.add(id);
            }
            // The host's own story must not hear of it while it runs.
            Told::Shared(event) if self.on && self.host && is_on(PLACES) => unsafe {
                self.places.heard(*event)
            },
            Told::Shared(_) => {}
        }
    }

    /// Nobody to have anything in common with.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    pub unsafe fn stop(&mut self) {
        SORTS.store(false, Ordering::Relaxed);
        // The numbers are of one meeting.
        if !crate::LINK.get().is_some_and(Link::connected) {
            self.searched = Searched::default();
        }
        if self.story.is_none() && !self.on && self.looked.is_none() {
            return;
        }
        unsafe { self.rest() };
        *gate() = Gate::default();
        *self = Common::default();
    }

    /// As it was without this, for as long as the host's story runs.
    unsafe fn rest(&mut self) {
        self.on = false;
        unsafe {
            self.clerks.stop();
            self.places.stop();
        }
        self.loot = Loot::default();
    }

    /// # Safety
    /// In place of the game's scripts step, with nothing locked but this; the
    /// pointers are of this frame.
    pub unsafe fn step(&mut self, link: &Link, scene: &Scene) {
        let Some(friend) = scene.friend else {
            unsafe { self.stop() };
            return;
        };
        let now = Instant::now();
        let due = |t: Instant| now - t >= Duration::from_secs(3);
        // Between two parts of one there is none for some seconds. That is not
        // the end: the guest's clerks came back in the middle of a robbery.
        const PARTS: Duration = Duration::from_secs(10);
        if scene.mission {
            self.ran = Some(now);
        }
        let mission = self.ran.is_some_and(|t| now - t < PARTS);
        if scene.host
            && self
                .story
                .is_none_or(|(runs, at)| runs != mission || due(at))
        {
            self.story = Some((mission, now));
            link.tell(&Event::Common(Told::Story(mission)));
        }
        self.host = scene.host;
        let story = if scene.host { mission } else { story_there() };
        SORTS.store(is_on(STARTS) && !story, Ordering::Relaxed);
        let me = scene
            .me
            .map_or(std::ptr::null(), |m| unsafe { hook::person(m.handle) });
        const QUICK: Duration = Duration::from_millis(250);
        let body = || {
            scene
                .body
                .map_or(std::ptr::null(), |b| unsafe { hook::person(b.handle) })
        };
        if scene.host && !me.is_null() && is_on(LOOT) {
            let ours = place_of(&unsafe { hook::matrix(me) });
            unsafe {
                self.drops.step(ours, friend, now);
                crate::timed(crate::Share::Items, || self.drops.tables(me, friend, now));
            }
        }
        if !me.is_null() && self.asked.is_none_or(|t| now - t >= Drops::TABLES) {
            self.asked = Some(now);
            crate::with_props(|p| unsafe {
                p.ask(me);
                p.put_back();
            });
        }
        // Also in a mission: a shop is there to be robbed once.
        if !me.is_null() && is_on(LOOT) {
            let ours = place_of(&unsafe { hook::matrix(me) });
            unsafe {
                // The host's mission says itself when its shop is robbed.
                let body = their_body(scene);
                let may = body != Handle::default() && !(scene.host && mission);
                self.tills.step(link, ours, may.then_some(body), now);
                self.cases.step(link, ours, now);
                self.taken.step(link, ours, now);
            }
        }
        if story || me.is_null() {
            if self.on || me.is_null() {
                unsafe { self.rest() };
            }
            if !me.is_null() && self.quick.is_none_or(|t| now - t >= QUICK) {
                self.quick = Some(now);
                let ours = place_of(&unsafe { hook::matrix(me) });
                let all = unsafe { people(scene.host, [me, body()], ours, friend) };
                unsafe {
                    if is_on(CLERKS) {
                        self.clerks.step(
                            link,
                            [scene.host, true],
                            (scene.aim, their_body(scene)),
                            &all,
                            (player(scene), ours, friend),
                            now,
                        );
                    }
                    if is_on(LOOT) {
                        self.searched.step(link, scene.host, &all, ours);
                    }
                    self.robbery.step(&all, ours, now);
                }
            }
            return;
        }
        self.on = true;
        let ours = place_of(&unsafe { hook::matrix(me) });
        unsafe { self.starts(link, scene.host, ours, friend, now) };
        if is_on(PLACES) {
            unsafe { self.places.step(link, scene.host, ours, now) };
        } else {
            unsafe { self.places.stop() };
        }
        if self.quick.is_some_and(|t| now - t < QUICK) {
            return;
        }
        self.quick = Some(now);
        let all = unsafe { people(scene.host, [me, body()], ours, friend) };
        unsafe {
            if is_on(CLERKS) {
                self.clerks.step(
                    link,
                    [scene.host, false],
                    (scene.aim, their_body(scene)),
                    &all,
                    (player(scene), ours, friend),
                    now,
                );
            } else {
                self.clerks.stop();
            }
            if is_on(LOOT) {
                self.loot.step(&all, ours, now);
                self.searched.step(link, scene.host, &all, ours);
            }
            self.robbery.step(&all, ours, now);
        }
    }

    /// What runs in this game, for the other one.
    unsafe fn starts(
        &mut self,
        link: &Link,
        host: bool,
        me: [f32; 3],
        friend: [f32; 3],
        now: Instant,
    ) {
        let look = self.looked.is_none_or(|t| now - t >= LOOK);
        let runs = if look {
            self.looked = Some(now);
            unsafe { world::running(|s| sort_of(s.kind) == Sort::Event) }
        } else {
            Vec::new()
        };
        let time = link.time();
        let mut gate = gate();
        (gate.host, gate.me, gate.friend) = (host, me, friend);
        gate.time = (time != 0).then_some((time, now));
        if look {
            gate.look(&runs, now);
        }
        let tell = std::mem::take(&mut gate.tell);
        drop(gate);
        for told in tell {
            link.tell(&Event::Common(told));
        }
    }

    /// For the log.
    pub fn sums(&self) -> Option<String> {
        let (ours, theirs) = {
            let gate = gate();
            (gate.ours.len(), gate.theirs.len())
        };
        let clerks = &self.clerks;
        let clerks = clerks.left_out.len() + clerks.hidden.len() + clerks.stands.len();
        (ours + theirs + clerks > 0).then(|| {
            format!("  events here {ours}, in the friend's game {theirs}; people in both {clerks}")
        })
    }
}

/// Everybody near one of the players, without the two themselves.
unsafe fn people(host: bool, not: [*const u8; 2], me: [f32; 3], friend: [f32; 3]) -> Vec<One> {
    const PERSONS: usize = 3;
    let mut near = Vec::new();
    for (_, person) in unsafe { hook::everyone(PERSONS) } {
        if not.contains(&person) {
            continue;
        }
        let place = place_of(&unsafe { hook::matrix(person) });
        if apart(place, me) < ABOUT || apart(place, friend) < ABOUT {
            near.push((person, place, unsafe { hook::dead(person) }));
        }
    }
    crate::with_street(|street| {
        let one = |(person, place, dead)| {
            let (id, ours, shared) = unsafe { street.whose(host, person) }?;
            Some(One {
                id,
                person,
                place,
                ours,
                dead,
                shared,
            })
        };
        near.into_iter().filter_map(one).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_smashed_case_is_told_once_and_done_once() {
        let now = Instant::now();
        let mut cases = Cases::default();
        let whole = [Some(0), Some(0)];
        assert_eq!(cases.look(1, &whole, now), [vec![], vec![]]);
        assert_eq!(cases.look(1, &[Some(0), Some(1)], now), [vec![1], vec![]]);
        assert_eq!(cases.look(1, &[Some(0), Some(2)], now), [vec![], vec![]]);
        // The friend's is smashed here and not told back.
        cases.heard((1, 0), now);
        assert_eq!(cases.look(2, &whole, now), [vec![], vec![]]);
        assert_eq!(cases.look(1, &[Some(0), Some(2)], now), [vec![], vec![0]]);
        assert_eq!(cases.look(1, &[Some(1), Some(2)], now), [vec![], vec![]]);
        // Whole again later: a new one.
        assert_eq!(cases.look(1, &whole, now), [vec![], vec![]]);
        assert_eq!(cases.look(1, &[Some(1), Some(0)], now), [vec![0], vec![]]);
    }

    #[test]
    fn a_case_that_will_not_break_is_left() {
        let now = Instant::now();
        let mut cases = Cases::default();
        cases.heard((1, 0), now);
        for _ in 0..Cases::TRIES {
            assert_eq!(cases.look(1, &[Some(0)], now)[1], [0]);
        }
        assert_eq!(cases.look(1, &[Some(0)], now), [vec![], vec![]]);
    }

    #[test]
    fn a_thing_is_taken_once() {
        let now = Instant::now();
        let place = (1, false, 0);
        let mut taken = Taken::default();
        assert_eq!(taken.look(place, 0, now), [0, 0]);
        // We take the first, the friend the second.
        assert_eq!(taken.look(place, 1, now), [1, 0]);
        taken.heard(place, 2, now);
        assert_eq!(taken.look(place, 1, now), [0, 2]);
        assert_eq!(taken.look(place, 3, now), [0, 0]);
        // Filled again.
        assert_eq!(taken.look(place, 0, now), [0, 0]);
        assert_eq!(taken.look(place, 2, now), [2, 0]);
    }

    #[test]
    fn taken_things_go_over_the_wire() {
        let told = Told::Taken {
            which: 7,
            safe: true,
            part: 3,
            things: 5 << 40,
        };
        let mut out = Vec::new();
        told.pack(&mut out);
        let mut r = Reader(&out[1..]);
        assert_eq!(Told::read(out[0], &mut r), Some(told));
    }

    #[test]
    fn a_smashed_case_goes_over_the_wire() {
        let told = Told::Smashed(0xD189_66BE, 3);
        let mut out = Vec::new();
        told.pack(&mut out);
        let mut r = Reader(&out[1..]);
        assert_eq!(Told::read(out[0], &mut r), Some(told));
    }
}
