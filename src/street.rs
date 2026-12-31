//! The people and cars around, in the game. The host reads their own; the
//! guest's game gets none of its own while it shows copies of the host's.

use crate::car::{Car, Seat, lean_of, place_of, turn_of};
use crate::crowd::{Held, Joints, Raw, RawCar, Seen, Shown, ShownCar, With, is_car};
use crate::fight::{About, Looks};
use crate::garage::{Garage, Someone};
use crate::hook::{self, Dressing, Handle, List};
use crate::skeleton::{Skeleton, Source, seen_from};
use crate::solid;
use crate::wire::Clothes;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Between two messages about the street.
const EVERY: Duration = Duration::from_millis(20);
/// The game had no room for one of these: it is asked again after this long.
const REFUSED: Duration = Duration::from_secs(5);
/// Metres around either player in which people and cars are told about, by
/// `nearness`, and how many seconds ahead on their way that looks.
const AROUND: f32 = 120.0;
const AHEAD: f32 = 2.0;
const CARS_AROUND: f32 = 300.0;
const CARS_AHEAD: f32 = 6.0;
/// Copies are made up to here and kept up to there. How far cars are told about
/// is up to the host's game, which knows how fast both are.
const MAKE: f32 = 180.0;
const KEEP: f32 = 210.0;
const MAKE_CARS: f32 = 580.0;
const KEEP_CARS: f32 = 620.0;
/// How often somebody's clothes are looked at.
const LOOK: Duration = Duration::from_secs(5);
/// Before getting in or out is asked for once more.
const AGAIN: Duration = Duration::from_millis(1500);
/// How old a look at a car's damage may get, and how many a message brings.
const HURT: Duration = Duration::from_millis(400);
const LOOKS: usize = 5;
/// Metres up to which wheels, doors and guns are told about.
const PARTS: f32 = 60.0;
/// The same for what an engine does.
const HEARD: f32 = 50.0;
/// How often the fire on a copy is looked at.
const FIRE: Duration = Duration::from_millis(500);
/// Something that was ordered, or clothes, and did not come.
const LATE: Duration = Duration::from_secs(10);
/// Orders on their way at the same time, and clothes.
const ORDERS: usize = 10;
const JOBS: usize = 3;
/// Clothes that would not go on are tried again after this.
const REFIT: Duration = Duration::from_secs(5);
/// Between two looks for people and cars of the guest's own game, and how many
/// go at once.
const SWEEP: Duration = Duration::from_millis(250);
const AT_ONCE: usize = 12;

/// Metres somebody goes in the host's game until they count as moving, and how
/// long without that until they stand.
const STRAYS: f32 = 0.5;
const RESTS: Duration = Duration::from_millis(600);
/// How often the host hears whom the guest has to do with.
const CONTACT: Duration = Duration::from_millis(1000);
/// The same while we are at blows with them.
const PUNCHED: Duration = Duration::from_millis(300);
/// How close somebody in a fist fight is.
const AT_BLOWS: f32 = 6.0;
/// How far from us somebody can be whom we touch, and who is pressed against us
/// for certain.
const REACH: f32 = 2.5;
const PRESSED: f32 = 0.7;

/// For so long after somebody let go of a body, the other game still puts its
/// own where it is, and for so long it is told about at all.
const FALLS: Duration = Duration::from_millis(2500);
const TOLD_ON: Duration = Duration::from_millis(3500);
/// A body that lies still for so long, and farther than this from where it is
/// in the host's game, is put there.
const LIES: Duration = Duration::from_millis(2000);
const ASTRAY: f32 = 1.5;
/// Whoever is dragged out of a car here is left to it for so long after.
const PULLED: Duration = Duration::from_millis(1200);
/// Before somebody who would not die is asked once more.
const DIES: Duration = Duration::from_millis(1000);
const TRIES: u8 = 3;

/// People belong to the game of the player who is closest to them or has to do
/// with them: it runs them, and the other one shows what they do there. All are
/// the host's at first. How many the guest may have at a time.
const MOST_LENT: usize = 24;
/// Metres to the guest within which the host gives people away by itself when
/// they are closer to the guest than to the host, how often it looks, and how
/// many go at once.
const CLOSE: f32 = 25.0;
const SHARE: Duration = Duration::from_millis(350);
const SHARES: usize = 4;
/// Who came back stays this long, and longer when the guest's game could not
/// have them at all.
const STAYS: Duration = Duration::from_secs(3);
const STAYS_ON: Duration = Duration::from_secs(8);
/// Whoever is not ready in the guest's game yet is waited for this long, while
/// they go on in the host's. Shorter than `LOST`.
const WAITS: Duration = Duration::from_millis(1500);
/// The host hears nothing of them for so long: they are its own again.
const LOST: Duration = Duration::from_secs(3);
/// The guest gives those back who have been calm for so long and are farther
/// away than this, or this much closer to the host, and anybody beyond `FAR`.
const CALM: Duration = Duration::from_secs(5);
const AWAY: f32 = 28.0;
const THEIRS: f32 = 5.0;
const FAR: f32 = 110.0;
/// So long after the guest last had to do with somebody they still do.
const DEALS: Duration = Duration::from_millis(1500);
/// How often it is looked whether somebody is calm.
const MOODS: Duration = Duration::from_millis(200);
/// Metres up to which the guest talks to people, and aims at them.
const TALKS: f32 = 18.0;
const AIMS: f32 = 60.0;
/// The police stay with the host, whose stars count.
const POLICE: [u32; 5] = [
    0x2A31_8608,
    0x7D0B_139E,
    0xB08D_4479,
    0x28AE_66AB,
    0xA49E_591C,
];

const PEOPLE: usize = 3;

/// Where somebody is put: the place, the way they look, how they lie.
type At = ([f32; 3], f32, Option<[f32; 4]>);

/// Somebody who is shown as the other game has them.
struct Put {
    /// Where that was last.
    at: At,
    /// How far this game had them from there when that began, how much further
    /// turned, when it began and how long it takes: they glide over and do not
    /// jump.
    glide: Option<([f32; 3], f32, Instant, Duration)>,
}

/// Up to so many metres somebody glides, and for so long.
const GLIDES: f32 = 2.5;
const GLIDE: Duration = Duration::from_millis(300);
/// The same for somebody who was dragged out of a car: each game does that by
/// itself, so they end up further apart.
const DRAGGED: f32 = 9.0;
const FROM_DRAG: Duration = Duration::from_millis(900);
/// The longest somebody is waited for who is being dragged out.
const DRAG_LASTS: Duration = Duration::from_secs(8);
/// The doors of a car somebody got into still move by themselves for so long.
const OPENED: Duration = Duration::from_millis(1500);

/// Only one game runs somebody. The other one only shows them, and there they
/// may do nothing by themselves: they would pull against what is shown and
/// shake. The game's own calm is not enough, they still run from a gun.
#[derive(Default)]
struct Reins {
    looked: Option<Instant>,
    /// When they were stopped last, and how often lately.
    pulled: Option<Instant>,
    many: u8,
}

/// How often it is looked, how long there is between two stops at first and
/// after some, and for how long they get no chance to begin again.
const REIN: Duration = Duration::from_millis(150);
const REINS: [Duration; 2] = [Duration::from_millis(400), Duration::from_millis(2000)];
const REINED: Duration = Duration::from_millis(3000);

/// What had to be put right since the last line in the log: how often somebody
/// was stopped, how often this game had moved somebody it only shows, and the
/// farthest of it in metres.
#[derive(Clone, Copy, Default)]
struct Strays {
    stopped: u32,
    moved: u32,
    most: f32,
}
static STRAYED: Mutex<Strays> = Mutex::new(Strays {
    stopped: 0,
    moved: 0,
    most: 0.0,
});

fn strayed() -> MutexGuard<'static, Strays> {
    STRAYED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// For the log, `None` when nothing was wrong.
pub fn strays() -> Option<String> {
    let s = std::mem::take(&mut *strayed());
    (s.stopped + s.moved > 0).then(|| {
        format!(
            "  people only shown here: acted by themselves and were stopped {} times, moved by \
             this game {} times, at most {:.2} m",
            s.stopped, s.moved, s.most
        )
    })
}

impl Reins {
    /// Stops them if they do something by themselves, and says whether it did.
    unsafe fn hold(&mut self, who: Handle) -> bool {
        let within = |t: Option<Instant>, d: Duration| t.is_some_and(|t| t.elapsed() < d);
        if within(self.looked, REIN) {
            return false;
        }
        self.looked = Some(Instant::now());
        if !unsafe { hook::acts(who) } {
            if !self.is_wild() {
                self.many = 0;
            }
            return false;
        }
        // Once and again, but not for ever: ending something that has not
        // begun is not good for the game.
        if within(self.pulled, REINS[usize::from(self.many >= 5)]) {
            return false;
        }
        self.pulled = Some(Instant::now());
        self.many = self.many.saturating_add(1);
        strayed().stopped += 1;
        unsafe {
            hook::mirror_body(who);
            hook::stand_still(who);
        }
        true
    }

    /// They were stopped just now.
    fn is_wild(&self) -> bool {
        self.pulled.is_some_and(|t| t.elapsed() < REINED)
    }
}

/// Since when somebody has been calm, and when that was looked at.
struct Mood {
    calm: Instant,
    looked: Instant,
}

/// Cars this close to the one we drive have their weight, and a second of its way
/// more, up to the most. A bit farther before they lose it.
const HEAVY: f32 = 18.0;
const HEAVY_MOST: f32 = 50.0;
const HEAVY_STAYS: f32 = 6.0;
/// Between cars the other game moves, metres, and how many the game can take.
const THROUGH: f32 = 14.0;
const MOST_THROUGH: usize = 16;

/// Somebody of the host's whom the guest's game has.
struct Loan {
    heard: Instant,
    health: u8,
    put: Option<Put>,
    /// Whether they had something in the hand there, as shown last.
    drawn: bool,
    /// Their weapon, 0 for none.
    weapon: u32,
    /// The guest's game told about them, and since then this one runs them no
    /// more. Until then nobody would: they would freeze in the middle of it.
    held: bool,
    /// What they have to do with the friend, as told last.
    with: With,
    reins: Reins,
    /// What this game had made them for, while they are kept for the friend.
    street: Option<u32>,
}

/// A body of the host's that the guest carries.
struct Borne {
    put: Option<Put>,
    street: Option<u32>,
}

/// Somebody the host gives to the guest's game, as they are at that moment.
#[derive(Clone, Copy)]
pub(crate) struct Lent {
    pub id: u32,
    pub group: u32,
    pub health: u8,
    pub about: About,
    /// Their weapon, 0 for none, and whether it is in the hand.
    pub arms: (u32, bool),
}

/// Who the players are in this frame, for the host's side of that.
#[derive(Default)]
pub struct Players {
    /// Where the friend is, on foot or in a car.
    pub friend: Option<[f32; 3]>,
    pub here: Option<[f32; 3]>,
    /// Whom the friend aims at.
    pub aim: Option<u32>,
    /// The players and their bodies.
    pub not: [usize; 3],
    /// The host's player and the friend's body.
    pub both: [Option<Handle>; 2],
    /// A scene of the story is shown.
    pub scene: bool,
    /// The two are together.
    pub live: bool,
    /// The friend's car, as it is over there.
    pub car: Option<Car>,
}

struct CarCopy {
    id: u32,
    handle: Handle,
    vehicle: *const u8,
    model: u64,
    frozen: bool,
    put: Option<([f32; 3], [f32; 4])>,
}

struct PersonCopy {
    id: u32,
    handle: Handle,
    person: *const u8,
    /// The number of their body in this game.
    own: u32,
    model: u64,
    ready: bool,
    available: bool,
    /// Ours for now: they live here, and the host shows it.
    ours: Option<Mood>,
    /// They died while they were ours, and stay as they fell.
    fell: bool,
    /// The host carries their body.
    borne: bool,
    /// They died in the host's game: when they were to do so here, and how
    /// often that did not work.
    dies: Option<Instant>,
    lives_on: u8,
    /// Where they were in the host's game when they moved last, and when.
    rest: Option<([f32; 3], Instant)>,
    /// When the host heard last that the guest has to do with them.
    called: Option<Instant>,
    said: u32,
    put: Option<Put>,
    reins: Reins,
    /// Nobody can bump into the dead.
    dead: bool,
    /// When the fire on them was looked at last.
    fire: Option<Instant>,
    asked_seat: Option<Instant>,
    /// When we were last seen dragging them out of a car.
    pulled: Option<Instant>,
    /// They were just dragged out of their car here.
    dragged: bool,
    wears: Option<Arc<Clothes>>,
}

/// One of the guest's own who has the same name as one of the host's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    /// The host's number.
    pub id: u32,
    pub handle: Handle,
    pub model: u64,
}

struct Order {
    number: u32,
    id: u32,
    model: u64,
    car: bool,
    since: Instant,
}

/// Clothes on their way onto a copy.
struct Job {
    id: u32,
    clothes: Arc<Clothes>,
    list: List,
    since: Instant,
}

/// What is known about somebody of the host's.
struct Dressed {
    clothes: Clothes,
    looked: Instant,
}

/// Those of this frame who are not the street's.
pub struct Scene {
    pub here: Option<[f32; 3]>,
    pub me: Option<Someone>,
    pub body: Option<Someone>,
    /// The other main character of this game.
    pub other: *const u8,
    /// The cars that belong to the two players.
    pub cars: Vec<(u32, Handle, *const u8)>,
    /// The friend's, as it is over there.
    pub theirs: Option<Car>,
    /// The street is the host's now.
    pub live: bool,
}

// Rate-limit only new background spawns. Keep existing entities, players
// and mission updates running. An unloaded model must not block the queue.
#[derive(Default)]
struct BackgroundRequests {
    asked: HashMap<u64, Instant>,
    last: Option<Instant>,
}
impl BackgroundRequests {
    fn low() -> bool {
        crate::LOW_MEMORY.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn available(&self) -> bool {
        !Self::low()
            || self
                .last
                .is_none_or(|at| at.elapsed() >= Duration::from_millis(100))
    }
    fn due(&self, model: u64) -> bool {
        self.asked
            .get(&model)
            .is_none_or(|at| at.elapsed() >= Duration::from_millis(500))
    }
    fn mark(&mut self) {
        self.last = Some(Instant::now());
    }
    unsafe fn request(&mut self, model: u64) {
        if !self.available() || !self.due(model) {
            return;
        }
        self.asked
            .retain(|_, at| at.elapsed() < Duration::from_millis(500));
        self.asked.insert(model, Instant::now());
        self.mark();
        unsafe {
            hook::load_model(model);
        }
    }
}

#[derive(Default)]
pub struct Street {
    requests: BackgroundRequests,
    /// Whom this game has itself.
    left_out: Vec<u32>,
    /// Who of this game is to be the body of one of the host's, and what the
    /// host's people look like.
    stands: Vec<Stand>,
    models: Vec<(u32, u64)>,
    pub(crate) reserved: Option<u32>,
    /// Once the local grab starts, traffic snapshots must not move the door.
    pub(crate) grabbed: Option<u32>,
    /// The same for the friend: the car they get into and drag somebody out of,
    /// and that car once they do.
    pub(crate) friend_takes: Option<u32>,
    pub(crate) friend_grabs: Option<u32>,
    /// Cars somebody gets into, and when that was seen last.
    opened: Vec<(u32, Instant)>,
    pub(crate) remote_seat: Option<Seat>,
    pub(crate) towed: Option<u32>,
    told: Option<Instant>,
    dressed: HashMap<u32, Dressed>,
    /// Which models of people are no animals.
    human: HashMap<u64, bool>,
    /// People and animals around the players, and how many of each were told
    /// about last.
    around: [[usize; 2]; 2],
    /// Who of them that was. They keep their place unless others are clearly
    /// nearer: each change is somebody deleted and somebody made over there.
    chosen: HashSet<u32>,
    /// The same for cars.
    chosen_cars: HashSet<u32>,
    /// How the friend and we go, and for the log: how many cars this game has,
    /// how many of them were told about, and how far away one of those was.
    ways: [Way; 2],
    cars_told: (usize, usize, f32),
    /// The guest's: how many cars came since the last line in the log, how long
    /// all of them and the slowest one took, and how far away the farthest was.
    came: (u32, Duration, Duration, f32),
    /// How often somebody's clothes could not be read.
    unread: u32,
    looks: Looks,
    /// The host's side: whom the guest has, when it was looked last who is to
    /// go, and until when those stay who came back.
    lent: HashMap<u32, Loan>,
    shared: Option<Instant>,
    back: HashMap<u32, Instant>,
    /// Bodies that our own player carries, and when that was seen last.
    hands: HashMap<u32, Instant>,
    /// The host's side: bodies that the guest carries.
    borne: HashMap<u32, Borne>,
    /// Who was not to be had when it was looked last.
    refused_people: HashMap<u32, (Instant, &'static str)>,
    /// Whom our player holds, and whom the friend's.
    grip: crate::grips::Grip,
    their_grip: crate::grips::Theirs,
    /// The living one our player carries, for the log.
    bears: Option<u32>,
    /// How often somebody stayed since the last line in the log, and why.
    stayed: BTreeMap<&'static str, u32>,
    /// The guest's: who died since the last time.
    fallen: Vec<u32>,
    cars: Vec<CarCopy>,
    people: Vec<PersonCopy>,
    /// Whom the host gives us and who is not ready here yet, and since when.
    coming: Vec<(Lent, Instant)>,
    ordered: Vec<Order>,
    number: u32,
    /// Cars the host told about last.
    wanted: HashSet<u32>,
    /// Models this game would not make.
    refused: HashMap<u64, Instant>,
    jobs: Vec<Job>,
    /// How often that was since the last line in the log.
    unfit: u32,
    /// Clothes that did not go on somebody, and when they were tried.
    misfits: HashMap<u32, (Arc<Clothes>, Instant)>,
    swept: Option<Instant>,
    /// Who was here at the last look already.
    strangers: HashSet<u32>,
    /// People of this game alone that the sweep has to leave, and how often it
    /// was tried to get rid of them.
    alone: HashMap<u32, u8>,
    /// Customers of this game alone in a shop where the friend is too: the
    /// friend's are there in their place.
    aside: HashMap<u32, Handle>,
    meet: meet::Meet,
    /// People and cars of this game that went away.
    pub removed: u32,
}

// SAFETY: the pointers are looked up again in every frame, and used only there.
unsafe impl Send for Street {}

#[path = "street_meet.rs"]
mod meet;
pub use meet::Bring;

/// Who is to be shown in which pose, by the number of their body here.
pub type Poses = Vec<(u32, Option<Arc<Joints>>)>;

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The game's birds and dogs are people to it as well, and a roof full of birds
/// took most of the places. They get this many, and more, up to a limit, when
/// there are not enough people: how many of the nearest of each are told about.
pub fn places(people: usize, animals: usize) -> [usize; 2] {
    const ANIMALS: usize = 8;
    const MOST_ANIMALS: usize = 24;
    const ALL: usize = crate::crowd::MOST_PEOPLE;
    let animals = animals.min(ALL.saturating_sub(people).clamp(ANIMALS, MOST_ANIMALS));
    [people.min(ALL - animals), animals]
}

/// How near something is to somebody on their way, in metres: what lies where
/// they will be within so many seconds counts as nearer than it is.
pub fn nearness(from: [f32; 3], speed: [f32; 2], seconds: f32, to: [f32; 3]) -> f32 {
    /// What a metre of the way there counts.
    const LATER: f32 = 0.3;
    let way = speed.map(|v| v * seconds);
    let to = [to[0] - from[0], to[1] - from[1]];
    let long = way[0].powi(2) + way[1].powi(2);
    let part = match long > 1.0 {
        true => ((to[0] * way[0] + to[1] * way[1]) / long).clamp(0.0, 1.0),
        false => 0.0,
    };
    let there = way.map(|w| w * part);
    (to[0] - there[0]).hypot(to[1] - there[1]) + there[0].hypot(there[1]) * LATER
}

/// How fast a player goes, from where they were a moment ago.
#[derive(Default)]
pub struct Way {
    last: Option<([f32; 3], Instant)>,
    speed: [f32; 2],
}

impl Way {
    pub fn goes(&mut self, place: [f32; 3], now: Instant) -> [f32; 2] {
        /// Their place comes in steps: this many seconds are taken together.
        const SMOOTH: f32 = 0.4;
        /// Nobody drives or flies faster: they were put elsewhere.
        const FASTEST: f32 = 120.0;
        let Some((was, when)) = self.last.replace((place, now)) else {
            return self.speed;
        };
        let time = now.saturating_duration_since(when).as_secs_f32().max(0.001);
        let new = [0, 1].map(|i| (place[i] - was[i]) / time);
        let part = 1.0 - (-time / SMOOTH).exp();
        for (speed, new) in self.speed.iter_mut().zip(new) {
            *speed += (new - *speed) * part;
        }
        if time > 1.0 || self.speed[0].hypot(self.speed[1]) > FASTEST {
            self.speed = [0.0; 2];
        }
        self.speed
    }
}

/// The number of an entity's parts: which kind it is, and its place.
unsafe fn part_number(entity: *const u8) -> u32 {
    unsafe { entity.add(0x9C).cast::<u32>().read() }
}

unsafe fn source(skeleton: &Skeleton) -> Source {
    Source {
        pose: unsafe { skeleton.pose() },
        slots: unsafe { skeleton.slots() },
        base_bones: skeleton.base_bones,
        pieces: Vec::new(),
    }
}

/// How somebody stands who is upright or not.
pub fn stance(place: [f32; 3], heading: f32, lean: Option<[f32; 4]>) -> ([f32; 3], [f32; 4]) {
    let (sin, cos) = (heading / 2.0).sin_cos();
    (place, lean.unwrap_or([0.0, 0.0, sin, cos]))
}

/// Whether somebody points a gun at that body, which is at `at`: with one in the
/// hand, turned to it, and out to hurt it or of the police.
///
/// # Safety
/// Both are living people of this frame. See `hook::set_clock`.
pub unsafe fn aims_at(
    who: *const u8,
    body: *const u8,
    at: [f32; 3],
    far: f32,
    within: f32,
) -> bool {
    unsafe {
        let own = hook::matrix(who);
        let (from, looks) = (place_of(&own), own[1]);
        let way = [at[0] - from[0], at[1] - from[1]];
        let long = way[0].hypot(way[1]);
        if long > far || (at[2] - from[2]).abs() > far {
            return false;
        }
        let along = (way[0] * looks[0] + way[1] * looks[1]) / long.max(0.01);
        if along < within.cos() || hook::dead(who) || !hook::has_handle(who) {
            return false;
        }
        let handle = hook::handle(who);
        let gun = hook::object(hook::gun(handle, 0));
        if gun.is_null() || !hook::visible(gun) {
            return false;
        }
        hook::is_after(handle, hook::handle(body)) || POLICE.contains(&hook::manner(handle).group)
    }
}

/// The gun somebody has in the right hand, if it is to be seen.
unsafe fn gun_of(person: *const u8) -> Option<Held> {
    unsafe {
        let gun = hook::gun(hook::spare_handle(person)?, 0);
        let object = hook::object(gun);
        if object.is_null() || !hook::visible(object) {
            return None;
        }
        let (own, its) = (hook::matrix(person), hook::matrix(object));
        let heading = own[0][1].atan2(own[1][1]);
        let whose = stance(place_of(&own), heading, lean_of(&own));
        let (place, turn) = seen_from(whose, place_of(&its), turn_of(&its));
        let model = hook::model(gun);
        let near = place.iter().all(|v| v.abs() < 3.0);
        (model != 0 && near).then_some(Held { model, place, turn })
    }
}

/// The rest of what they have on them. The order stays from message to message.
unsafe fn holds_of(person: *const u8, things: &[*const u8]) -> Vec<Held> {
    const REACH: f32 = crate::crowd::HOLDS_REACH - 0.1;
    if things.is_empty() {
        return Vec::new();
    }
    unsafe {
        let gun = hook::spare_handle(person).map(|h| hook::object(hook::gun(h, 0)));
        let own = hook::matrix(person);
        let heading = own[0][1].atan2(own[1][1]);
        let whose = stance(place_of(&own), heading, lean_of(&own));
        let one = |thing: &*const u8| {
            let its = hook::matrix(*thing);
            let (place, turn) = seen_from(whose, place_of(&its), turn_of(&its));
            let model = hook::entity_model(*thing);
            let near = place.iter().all(|v| v.abs() < REACH);
            (model != 0 && near && gun != Some(*thing)).then_some(Held { model, place, turn })
        };
        let mut all: Vec<Held> = things.iter().filter_map(one).collect();
        all.truncate(crate::crowd::MOST_HOLDS);
        all
    }
}

unsafe fn seat(person: *const u8) -> Option<i8> {
    i8::try_from(unsafe { hook::seat_of(person) })
        .ok()
        .filter(|s| (-1..=31).contains(s))
}

/// Somebody as the other game is to show them, but for their clothes.
/// `things` is what is fastened to them.
unsafe fn seen(
    id: u32,
    person: *const u8,
    away: f32,
    seat: Option<Seat>,
    things: &[*const u8],
) -> Option<Raw> {
    unsafe {
        let model = Some(hook::entity_model(person)).filter(|m| *m != 0)?;
        let skeleton = Skeleton::read(hook::skeleton_of(person))?;
        let matrix = hook::matrix(person);
        Some(Raw {
            seen: Seen {
                id,
                place: place_of(&matrix),
                heading: matrix[0][1].atan2(matrix[1][1]),
                lean: lean_of(&matrix).filter(|_| seat.is_none()),
                dead: hook::dead(person),
                seat,
                model,
                clothes: Clothes::default(),
                held: (away <= PARTS).then(|| gun_of(person)).flatten(),
                holds: match away <= PARTS {
                    true => holds_of(person, things),
                    false => Vec::new(),
                },
                burning: hook::spare_handle(person).is_some_and(|h| hook::burning(h)),
                carried: false,
                with: With::Nothing,
                joints: Vec::new(),
                reach: Vec::new(),
                away,
            },
            body: source(&skeleton),
            parents: skeleton.parents(),
        })
    }
}

/// So far somebody may be from where they are in the other game, in metres
/// along the ground, up or down, and in radians.
use crate::hook::hook_keep::{ASIDE, HIGHER, TURNED};

/// The short way from one heading to another.
fn turn(from: f32, to: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (to - from + PI).rem_euclid(TAU) - PI
}

/// What is left of a glide: all of it at first, nothing at the end.
fn left(begun: Instant, long: Duration) -> f32 {
    let part = begun.elapsed().as_secs_f32() / long.as_secs_f32();
    let part = part.clamp(0.0, 1.0);
    1.0 - part * part * (3.0 - 2.0 * part)
}

/// Puts somebody where they are in the other game, if they moved there.
/// `dragged`: they were just dragged out of a car.
unsafe fn put(person: *const u8, to: &Shown, last: &mut Option<Put>, dragged: bool) {
    let matrix = unsafe { hook::matrix(person) };
    let (from, heading) = (place_of(&matrix), matrix[0][1].atan2(matrix[1][1]));
    let glide = match last {
        Some(put) => put.glide.filter(|g| g.2.elapsed() < g.3),
        None => {
            let off = [0, 1, 2].map(|i| from[i] - to.place[i]);
            let long = crate::skeleton::apart(from, to.place);
            let (most, lasts) = match dragged {
                true => (DRAGGED, FROM_DRAG),
                false => (GLIDES, GLIDE),
            };
            (!to.dead && (ASIDE..most).contains(&long))
                .then(|| (off, turn(to.heading, heading), Instant::now(), lasts))
        }
    };
    let now: At = match glide {
        Some((off, turned, begun, lasts)) => {
            let left = left(begun, lasts);
            let place = [0, 1, 2].map(|i| to.place[i] + off[i] * left);
            (place, to.heading + turned * left, to.lean)
        }
        None => (to.place, to.heading, to.lean),
    };
    let was = last.replace(Put { at: now, glide });
    if let Some(was) = &was {
        // Nobody but this game's own ideas moves them between two frames.
        let own = flat(from, was.at.0);
        if own > ASIDE && !to.dead {
            let mut strayed = strayed();
            strayed.moved += 1;
            strayed.most = strayed.most.max(own);
        }
    }
    let (place, turned, _) = now;
    // Also back to where they were, if something here moved them.
    let leans = to.lean.is_some();
    let pushed = hook::hook_keep::was_pushed(person);
    let there = !pushed
        && flat(from, place) < ASIDE
        && (from[2] - place[2]).abs() < HIGHER
        && (leans || turn(heading, turned).abs() < TURNED);
    // The dead fall as they do here.
    let stay = || {
        if !to.dead {
            unsafe { hook::hook_keep::hold(person, place, turned, leans) };
        }
    };
    if there && was.is_some_and(|was| was.at == now) {
        stay();
        return;
    }
    let far = flat(from, place) >= 20.0 || (from[2] - place[2]).abs() >= 20.0;
    unsafe {
        if !hook::place(person, place, turned, far, true) {
            *last = None;
            return;
        }
        if let Some(lean) = to.lean {
            hook::lay(person, place, lean);
        }
    }
    stay();
}

fn again(since: &mut Option<Instant>) -> bool {
    let ready = since.is_none_or(|t| t.elapsed() >= AGAIN);
    if ready {
        *since = Some(Instant::now());
    }
    ready
}

impl PersonCopy {
    fn new(id: u32, handle: Handle, person: *const u8, model: u64) -> PersonCopy {
        PersonCopy {
            id,
            handle,
            person,
            own: unsafe { part_number(person) },
            model,
            ready: false,
            available: false,
            ours: None,
            fell: false,
            borne: false,
            dies: None,
            lives_on: 0,
            rest: None,
            called: None,
            said: 0,
            put: None,
            reins: Reins::default(),
            dead: false,
            fire: None,
            asked_seat: None,
            pulled: None,
            dragged: false,
            wears: None,
        }
    }

    /// We take the car they drive: the game drags them out, and nothing of the
    /// host's may hold them in the seat or in its pose meanwhile.
    unsafe fn is_pulled(&mut self, taken: [Option<*const u8>; 2]) -> bool {
        unsafe {
            let inside = hook::vehicle_of(self.own);
            let drives = !inside.is_null()
                && taken.contains(&Some(inside))
                && self::seat(self.person) == Some(crate::car::WHEEL);
            let now = drives
                || (!inside.is_null() || self.pulled.is_some()) && hook::being_jacked(self.handle);
            if now {
                if self.pulled.replace(Instant::now()).is_none() {
                    hook::protect(self.handle, false);
                    crate::say(&format!("steal: {:x} may be dragged out", self.id));
                }
                self.put = None;
                return true;
            }
            let Some(last) = self.pulled else {
                return false;
            };
            if last.elapsed() < PULLED {
                return true;
            }
            self.pulled = None;
            self.ready = false;
            self.dragged = inside.is_null();
            let where_now = if inside.is_null() {
                "out"
            } else {
                "still inside"
            };
            crate::say(&format!(
                "steal: {:x} is {where_now}, as in the host's game again",
                self.id
            ));
            false
        }
    }

    /// They died in the host's game: here too, so that their body can be picked
    /// up and searched.
    unsafe fn die(&mut self) {
        unsafe {
            hook::release_copy(self.handle);
            hook::drops_weapons(self.handle, false);
            hook::bump(self.handle, true);
            hook::set_health(self.person, self.handle, 0);
            self.fell = hook::dead(self.person);
        }
        if self.fell {
            self.put = None;
        } else {
            // A copy as before, until the next try.
            self.ready = false;
            self.lives_on += 1;
            if self.lives_on == TRIES {
                crate::say(&format!("street: {} would not die here", self.id));
            }
            unsafe { hook::bump(self.handle, false) };
        }
    }

    /// Their body lies as it fell here, unless the host carries it or has it
    /// somewhere else. `ours`: we carry it, or just did.
    unsafe fn lie(&mut self, to: &Shown, ours: bool) {
        unsafe {
            if to.dead && to.carried {
                if !std::mem::replace(&mut self.borne, true) {
                    crate::say(&format!(
                        "street: the friend carries the body of {}",
                        self.id
                    ));
                    if ours {
                        hook::let_go(self.handle);
                    }
                    hook::hold_body(self.handle);
                    self.put = None;
                }
                put(self.person, to, &mut self.put, false);
                return;
            }
            if std::mem::replace(&mut self.borne, false) {
                hook::lie_free(self.handle);
                self.put = None;
            }
            let still = self.rest.is_some_and(|(_, t)| t.elapsed() >= LIES);
            let now = (to.place, to.heading, to.lean);
            let here = place_of(&hook::matrix(self.person));
            if to.dead
                && still
                && !ours
                && to.seat.is_none()
                && self.put.as_ref().is_none_or(|p| p.at != now)
                && crate::skeleton::apart(here, to.place) > ASTRAY
                && hook::vehicle_of(self.own).is_null()
            {
                put(self.person, to, &mut self.put, false);
            }
        }
    }
}

impl Street {
    /// Copies of these are not made: this game has the same people itself.
    pub fn leave_out(&mut self, ids: &[u32]) {
        self.left_out = ids.to_vec();
    }

    /// These of this game are the host's from now on, and all others that were
    /// are this game's again.
    pub fn stand_in(&mut self, who: Vec<Stand>) {
        self.stands = who;
    }

    /// The model of one of the host's who was told about last.
    pub fn told_model(&self, id: u32) -> Option<u64> {
        self.models.iter().find(|m| m.0 == id).map(|m| m.1)
    }

    /// Who this is: the number of the game that has them, whether that is ours,
    /// and whether both games know them by it.
    ///
    /// # Safety
    /// `person` is a person of this frame.
    pub unsafe fn whose(&self, host: bool, person: *const u8) -> Option<(u32, bool, bool)> {
        if let Some(copy) = self.people.iter().find(|p| p.person == person) {
            return Some((copy.id, copy.ours.is_some(), true));
        }
        unsafe { hook::number(person) }.map(|id| (id, true, host))
    }

    /// The other way round, for those that both games know.
    pub fn known(&self, host: bool, id: u32) -> Option<*const u8> {
        if host {
            return Some(unsafe { hook::by_number(id) }).filter(|p| !p.is_null());
        }
        let copy = self.people.iter().find(|p| p.id == id);
        copy.map(|p| p.person)
    }

    /// Nothing of ours is in the world.
    pub fn is_empty(&self) -> bool {
        self.cars.is_empty()
            && self.people.is_empty()
            && self.ordered.is_empty()
            && self.meet.is_empty()
            && !hook::streets_calm()
    }

    pub fn count(&self) -> (usize, usize) {
        (self.people.len(), self.cars.len())
    }

    /// Looks up everything again: a new frame.
    ///
    /// # Safety
    /// In place of the game's scripts step, like all that follow.
    pub unsafe fn refresh(&mut self) {
        for car in &mut self.cars {
            car.vehicle = unsafe { hook::vehicle(car.handle) };
        }
        self.cars.retain(|c| !c.vehicle.is_null());
        for p in &mut self.people {
            p.person = unsafe { hook::person(p.handle) };
            if !p.person.is_null() {
                p.own = unsafe { part_number(p.person) };
            }
        }
        self.people.retain(|p| !p.person.is_null());
    }

    /// The street's car with this number.
    ///
    /// # Safety
    /// See `refresh`.
    pub unsafe fn find(&self, host: bool, id: u32) -> Option<(Handle, *const u8)> {
        if !host {
            let car = self.cars.iter().find(|c| c.id == id)?;
            return Some((car.handle, car.vehicle));
        }
        let vehicle = is_car(id).then(|| unsafe { hook::by_number(id) })?;
        (!vehicle.is_null()).then(|| (unsafe { hook::handle(vehicle) }, vehicle))
    }

    /// The copy of one of the host's people, to have a part in a scene, or the
    /// one of this game who is them.
    pub fn actor(&self, id: u32) -> Option<(Handle, *const u8)> {
        let copy = self
            .people
            .iter()
            .find(|p| p.id == id && p.ours.is_none() && !p.fell && !p.dead);
        if let Some(copy) = copy {
            return Some((copy.handle, copy.person));
        }
        let own = self.stands.iter().find(|s| s.id == id)?;
        let person = unsafe { hook::person(own.handle) };
        (!person.is_null()).then_some((own.handle, person))
    }

    /// The number both games know a car of the street by.
    ///
    /// # Safety
    /// See `refresh`.
    pub unsafe fn id_of(&self, host: bool, vehicle: *const u8) -> Option<u32> {
        if host {
            return unsafe { hook::number(vehicle) };
        }
        let car = self.cars.iter().find(|c| c.vehicle == vehicle)?;
        Some(car.id)
    }

    /// The cars somebody gets into right now. What the host tells of their
    /// doors comes later than what is seen here, or not at all: nobody opens
    /// them over there when it is us.
    pub(crate) fn opens(&mut self, cars: impl Iterator<Item = u32>) {
        self.opened.retain(|o| o.1.elapsed() < OPENED);
        let now = Instant::now();
        for id in cars {
            match self.opened.iter_mut().find(|o| o.0 == id) {
                Some(o) => o.1 = now,
                None => self.opened.push((id, now)),
            }
        }
    }

    pub(crate) fn opened(&self) -> Vec<u32> {
        self.opened.iter().map(|o| o.0).collect()
    }

    /// A copy that one of the players drives from now on.
    pub fn give(&mut self, id: u32) {
        self.cars.retain(|c| c.id != id);
    }

    /// A copy nobody drives any more. False when it is of no use here.
    pub fn take_back(&mut self, id: u32, handle: Handle, vehicle: *const u8, model: u64) -> bool {
        let wanted = self.wanted.contains(&id) && !self.cars.iter().any(|c| c.id == id);
        if wanted {
            self.cars.push(CarCopy {
                id,
                handle,
                vehicle,
                model,
                frozen: false,
                put: None,
            });
        }
        wanted
    }

    /// All copies here: where they are, and the host's number for them.
    pub fn copies(&self) -> Vec<(*const u8, u32)> {
        let theirs = self.people.iter().filter(|p| p.ours.is_none() && !p.fell);
        theirs
            .map(|p| (p.person, p.id))
            .chain(self.cars.iter().map(|c| (c.vehicle, c.id)))
            .collect()
    }

    /// The host's people who live in this game now, or died in it.
    pub fn ours(&self) -> Vec<(*const u8, u32)> {
        let ours = self.people.iter().filter(|p| p.ours.is_some() || p.fell);
        ours.map(|p| (p.person, p.id)).collect()
    }

    pub fn take_fallen(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.fallen)
    }

    pub(crate) fn aim_id(&self, person: *const u8) -> Option<u32> {
        self.people
            .iter()
            .find(|p| !p.dead && p.person == person && !person.is_null())
            .map(|p| p.id)
    }

    /// One of the host's whom our game has for now.
    pub(crate) fn ours_id(&self, person: *const u8) -> Option<u32> {
        let mut ours = self.people.iter().filter(|p| p.ours.is_some());
        ours.find(|p| p.person == person && !person.is_null())
            .map(|p| p.id)
    }

    /// For the log, what is here of the host's street.
    pub fn here(&self) -> crate::gaps::Here {
        let (ours, theirs) = self
            .people
            .iter()
            .partition::<Vec<_>, _>(|p| p.ours.is_some() || p.fell);
        [
            self.cars.iter().map(|c| (c.id, c.vehicle)).collect(),
            theirs.iter().map(|p| (p.id, p.person)).collect(),
            ours.iter().map(|p| (p.id, p.person)).collect(),
        ]
    }

    /// For the log, whom the guest's game has now.
    pub fn over_there<'a>(&self, people: &'a [Shown]) -> Vec<(&'a Shown, *const u8)> {
        let lent = people.iter().filter(|p| self.is_lent(p.id));
        lent.filter_map(|p| Some((p, self.known(true, p.id)?)))
            .collect()
    }

    pub fn car_copies(&self) -> Vec<(u32, Handle, *const u8)> {
        let cars = self.cars.iter();
        cars.map(|c| (c.id, c.handle, c.vehicle)).collect()
    }

    /// People of the street in a car.
    ///
    /// # Safety
    /// See `refresh`.
    pub unsafe fn riders(&self, host: bool, vehicle: *const u8) -> Vec<*const u8> {
        let people: Vec<*const u8> = if host {
            unsafe { hook::everyone(PEOPLE) }
                .iter()
                .map(|p| p.1)
                .collect()
        } else {
            self.people.iter().map(|p| p.person).collect()
        };
        let inside = |p: &*const u8| unsafe { hook::vehicle_of(part_number(*p)) } == vehicle;
        people.into_iter().filter(inside).collect()
    }

    /// The host's side: all there are around the players, if it is time.
    ///
    /// # Safety
    /// See `refresh`.
    pub unsafe fn tell(
        &mut self,
        garage: &Garage,
        not: [*const u8; 2],
        cars_not: [usize; 2],
        spots: &[[f32; 3]],
    ) -> Option<(Vec<RawCar>, Vec<Raw>)> {
        if self.told.is_some_and(|t| t.elapsed() < EVERY) {
            return None;
        }
        self.told = Some(Instant::now());
        let now = Instant::now();
        let ways: Vec<([f32; 3], [f32; 2])> = spots
            .iter()
            .zip(&mut self.ways)
            .map(|(s, way)| (*s, way.goes(*s, now)))
            .collect();
        // By how soon they matter, then the number, the entity and how far away
        // it is.
        let near = |kind: usize, seconds: f32, within: f32, had: &HashSet<u32>, stays: f32| {
            let mut list: Vec<(f32, u32, *const u8, f32)> = unsafe { hook::everyone(kind) }
                .into_iter()
                .map(|(id, entity)| {
                    let place = place_of(&unsafe { hook::matrix(entity) });
                    let least =
                        |all: &mut dyn Iterator<Item = f32>| all.fold(f32::INFINITY, f32::min);
                    let soon = least(&mut ways.iter().map(|w| nearness(w.0, w.1, seconds, place)));
                    let away = least(&mut ways.iter().map(|w| flat(w.0, place)));
                    let stays = if had.contains(&id) { stays } else { 1.0 };
                    (soon * stays, id, entity, away)
                })
                .filter(|e| e.0 <= within && unsafe { hook::visible(e.2) })
                .collect();
            list.sort_by(|a, b| a.0.total_cmp(&b.0));
            list
        };
        const CAR_KEEPS: f32 = 0.85;
        let mut near_cars = near(
            hook::CARS,
            CARS_AHEAD,
            CARS_AROUND,
            &self.chosen_cars,
            CAR_KEEPS,
        );
        self.cars_told.0 = near_cars.len();
        near_cars.truncate(crate::crowd::MOST_CARS + 2);
        self.chosen_cars = near_cars.iter().map(|c| c.1).collect();
        near_cars.retain_mut(|c| {
            // Those the guest parked keep the number both know them by.
            let known = garage.id_of(c.2);
            c.1 = known.unwrap_or(c.1);
            !cars_not.contains(&(c.2 as usize)) && (!garage.is_copy(c.2) || garage.is_left(c.1))
        });
        self.looks.keep(|id| near_cars.iter().any(|c| c.1 == id));
        // Whose last look is the longest ago.
        let mut old: Vec<_> = near_cars.iter().map(|c| (c.1, c.2)).collect();
        // Asked once each: the clock goes on while it sorts, and an order that
        // changes in between ends in a panic.
        old.sort_by_cached_key(|c| std::cmp::Reverse(self.looks.age(c.0)));
        for (id, vehicle) in old.into_iter().take(LOOKS) {
            self.looks.at(id, HURT, || unsafe {
                hook::car_hurt(hook::spare_handle(vehicle)?)
            });
        }
        // The nearest whose engine runs, which are those that can be heard.
        let mut loud: Vec<usize> = Vec::new();
        let mut close: Vec<_> = near_cars.iter().filter(|c| c.3 <= HEARD).collect();
        close.sort_by(|a, b| a.3.total_cmp(&b.3));
        for (_, _, vehicle, _) in close {
            if loud.len() < hook::hook_engine::MOST_LOUD && unsafe { hook::lamps(*vehicle) }.engine
            {
                loud.push(*vehicle as usize);
            }
        }
        let motors = hook::hook_engine::street_does(&loud);
        let cars: Vec<RawCar> = near_cars
            .into_iter()
            .filter_map(|(_, id, vehicle, away)| {
                let matrix = unsafe { hook::matrix(vehicle) };
                let model = unsafe { hook::entity_model(vehicle) };
                let car = (model != 0 && !unsafe { hook::is_train(model) }).then(|| Car {
                    id,
                    model,
                    place: place_of(&matrix),
                    turn: turn_of(&matrix),
                    look: unsafe { hook::look(vehicle) },
                    hurt: self.looks.last(id).unwrap_or_default(),
                    lamps: {
                        let mut lamps = unsafe { hook::lamps(vehicle) };
                        // What was ours or the friend's is open for both.
                        if garage.was_used(id) {
                            lamps.locks = 0;
                        }
                        lamps
                    },
                })?;
                let seen = (away <= PARTS).then_some(vehicle);
                let parts = seen.and_then(|v| unsafe { Skeleton::read(hook::skeleton_of(v)) });
                let parts = parts.map(|s| unsafe { (source(&s), s.parents()) });
                let motor = motors.iter().find(|m| m.0 == vehicle as usize);
                Some(RawCar {
                    car,
                    away,
                    motor: motor.map(|m| m.1),
                    parts,
                })
            })
            .take(crate::crowd::MOST_CARS)
            .collect();
        let farthest = cars.iter().map(|c| c.away).fold(0.0, f32::max);
        (self.cars_told.1, self.cars_told.2) = (cars.len(), farthest);
        let mut fresh = 2;
        let mut people = Vec::new();
        let mut all = near(PEOPLE, AHEAD, AROUND, &HashSet::new(), 1.0);
        all.retain(|p| !not.contains(&p.2));
        let (mut some, animals): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|p| unsafe { self.is_human(p.2) });
        let told = places(some.len(), animals.len());
        self.around = [[some.len(), animals.len()], told];
        const KEEPS: f32 = 0.7;
        let rank = |p: &(f32, u32, *const u8, f32)| match self.chosen.contains(&p.1) {
            true => p.0 * KEEPS,
            false => p.0,
        };
        some.sort_by(|a, b| rank(a).total_cmp(&rank(b)));
        some.truncate(told[0]);
        self.chosen = some.iter().map(|p| p.1).collect();
        some.extend(animals.into_iter().take(told[1]));
        some.sort_by(|a, b| a.0.total_cmp(&b.0));
        let close = |p: [f32; 3]| spots.iter().any(|s| flat(*s, p) <= PARTS);
        let things = unsafe { hook::hook_hands::on_people(close) };
        for (_, id, person, away) in some {
            let on = things.get(&(person as usize)).map_or(&[][..], |t| t);
            let inside = unsafe { hook::vehicle_of(part_number(person)) };
            if !inside.is_null() && unsafe { hook::is_train(hook::entity_model(inside)) } {
                continue;
            }
            let seat = if inside.is_null() {
                None
            } else {
                let car = garage.id_of(inside).or(unsafe { hook::number(inside) });
                car.zip(unsafe { seat(person) })
            };
            let Some(mut raw) = (unsafe { seen(id, person, away, seat, on) }) else {
                continue;
            };
            raw.seen.clothes = unsafe { self.clothes(id, person, &mut fresh) };
            raw.seen.carried = raw.seen.dead && self.in_hands(id);
            people.push(raw);
        }
        self.dressed
            .retain(|id, _| people.iter().any(|p| p.seen.id == *id));
        Some((cars, people))
    }

    /// Asked once for each model.
    unsafe fn is_human(&mut self, person: *const u8) -> bool {
        let model = unsafe { hook::entity_model(person) };
        if let Some(human) = self.human.get(&model) {
            return *human;
        }
        // One without a handle counts as a person until there is one to ask.
        let Some(handle) = (unsafe { hook::spare_handle(person) }) else {
            return true;
        };
        let human = unsafe { hook::is_human(handle) };
        self.human.insert(model, human);
        human
    }

    /// For the log, the host's side.
    pub fn around(&self) -> Option<String> {
        let [[people, animals], [told, beasts]] = self.around;
        (people + animals > 0).then(|| {
            format!(
                "  within {AROUND:.0} m of either player and their way: {people} people, \
                 {animals} animals; the friend is told of the nearest {told} and {beasts}"
            )
        })
    }

    /// For the log: how far ahead the friend's game knows of cars.
    pub fn cars_ahead(&mut self) -> Option<String> {
        let (known, told, away) = self.cars_told;
        if told > 0 {
            let fast = self.ways.iter().map(|w| w.speed[0].hypot(w.speed[1]));
            return Some(format!(
                "  cars: {known} near the players and their way, the friend is told of {told}, \
                 the farthest {away:.0} m away, at {:.0} m/s",
                fast.fold(0.0, f32::max)
            ));
        }
        let (many, all, most, away) = std::mem::take(&mut self.came);
        (many > 0).then(|| {
            format!(
                "  cars of the host: {many} made here, {} ms after they were ordered on average, \
                 {} at most, the farthest {away:.0} m away; {} on their way",
                all.as_millis() / u128::from(many),
                most.as_millis(),
                self.ordered.iter().filter(|o| o.car).count()
            )
        })
    }

    /// Reading them is slow: only `fresh` people at a time.
    unsafe fn clothes(&mut self, id: u32, person: *const u8, fresh: &mut u32) -> Clothes {
        let known = self.dressed.get_mut(&id);
        if *fresh > 0 && known.as_ref().is_none_or(|k| k.looked.elapsed() >= LOOK) {
            *fresh -= 1;
            let Some(handle) = (unsafe { hook::spare_handle(person) }) else {
                return known.map(|k| k.clothes.clone()).unwrap_or_default();
            };
            // Not to be read for once, like while they fall: what they had on
            // before still counts, or a new copy of them would have nothing on.
            let Some(now) = (unsafe { hook::worn(handle) }) else {
                self.unread += 1;
                // Asked again after a while, or the first two who can't be
                // read would take the turns of everybody else.
                let known = self.dressed.entry(id).or_insert_with(|| Dressed {
                    clothes: Clothes::default(),
                    looked: Instant::now(),
                });
                known.looked = Instant::now();
                return known.clothes.clone();
            };
            let looked = Instant::now();
            self.dressed.insert(
                id,
                Dressed {
                    clothes: now.clone(),
                    looked,
                },
            );
            return now;
        }
        known.map(|k| k.clothes.clone()).unwrap_or_default()
    }

    /// The guest's side, one frame: makes this street like the host's.
    ///
    /// # Safety
    /// See `refresh`.
    pub unsafe fn show(&mut self, all: &[ShownCar], people: &[Shown], scene: &Scene) -> Poses {
        unsafe {
            self.refresh();
            let away = |place| scene.here.map_or(f32::INFINITY, |h| flat(h, place));
            let theirs = |id: u32| scene.cars.iter().any(|c| c.0 == id);
            let cars: Vec<&Car> = all
                .iter()
                .map(|c| &c.car)
                .filter(|c| scene.live && away(c.place) <= KEEP_CARS)
                .collect();
            // Also those a player has now: they may be left at any time.
            self.wanted = cars.iter().map(|c| c.id).collect();
            let cars: Vec<&Car> = cars.into_iter().filter(|c| !theirs(c.id)).collect();
            let people: Vec<&Shown> = people
                .iter()
                .filter(|p| scene.live && away(p.place) <= KEEP)
                .collect();
            self.stands(&people, scene);
            let people: Vec<&Shown> = people
                .into_iter()
                // One of theirs who lives here now stays.
                .filter(|p| {
                    let here = |c: &PersonCopy| c.id == p.id && c.ours.is_some();
                    !self.left_out.contains(&p.id) || self.people.iter().any(here)
                })
                .collect();
            self.meet(&cars, &people, scene);
            self.arrivals(&cars, &people, &away);
            self.remove(&cars, &people, scene);
            let players = [scene.me, scene.body].map(|p| p.map_or(std::ptr::null(), |p| p.person));
            self.clear(&players);
            hook::calm_streets(scene.live);
            // A scene may have people of its own.
            hook::hook_makers::host_fills_streets(scene.live && !crate::scenes::wanted());
            if scene.live {
                hook::empty_streets();
                self.order(&cars, &people, &away);
                self.sweep(scene);
            } else {
                self.strangers.clear();
                self.alone.clear();
                self.customers_back(|_| false);
            }
            self.move_cars(&cars, scene);
            let motors = self.cars.iter().filter_map(|c| {
                let told = all.iter().find(|s| s.car.id == c.id)?.motor?;
                (scene.live && !theirs(c.id)).then_some((c.vehicle as usize, told))
            });
            hook::hook_engine::street_sounds(motors.collect());
            self.move_people(&people, scene);
            self.dress(&people);
            let parts = self.cars.iter().map(|c| {
                let shown = all
                    .iter()
                    .find(|s| s.car.id == c.id && !self.opened.iter().any(|o| o.0 == c.id));
                let number = part_number(c.vehicle);
                let shown = shown.filter(|_| !crate::scenes::acts(number));
                (number, shown.and_then(|s| s.joints.clone()))
            });
            let bodies = self
                .people
                .iter()
                .filter(|p| p.ours.is_none() && (!p.fell || p.borne) && p.pulled.is_none())
                .filter(|p| !crate::scenes::acts(p.own))
                .map(|p| {
                    let shown = people.iter().find(|s| s.id == p.id);
                    (p.own, shown.and_then(|s| s.joints.clone()))
                });
            parts.chain(bodies).collect()
        }
    }

    /// Copies that were ordered and are here now.
    unsafe fn arrivals(
        &mut self,
        cars: &[&Car],
        people: &[&Shown],
        away: &dyn Fn([f32; 3]) -> f32,
    ) {
        self.ordered.retain(|o| o.since.elapsed() < LATE);
        for (number, handle) in hook::made_street_cars() {
            let order = self
                .ordered
                .iter()
                .position(|o| o.number == number && o.car);
            let order = order.map(|at| self.ordered.swap_remove(at));
            match order.filter(|o| cars.iter().any(|c| c.id == o.id)) {
                Some(o) if !self.cars.iter().any(|c| c.id == o.id) => {
                    let vehicle = unsafe { hook::vehicle(handle) };
                    if !vehicle.is_null() {
                        let took = o.since.elapsed();
                        let told = cars.iter().find(|c| c.id == o.id);
                        let far = told.map_or(0.0, |c| away(c.place));
                        self.came.0 += 1;
                        self.came.1 += took;
                        self.came.2 = self.came.2.max(took);
                        self.came.3 = self.came.3.max(far);
                        self.cars.push(CarCopy {
                            id: o.id,
                            handle,
                            vehicle,
                            model: o.model,
                            frozen: false,
                            put: None,
                        });
                    }
                }
                _ => unsafe { self.meet.retire(handle, true) },
            }
        }
        for (number, handle) in hook::made_street_people() {
            let order = self
                .ordered
                .iter()
                .position(|o| o.number == number && !o.car);
            let order = order.map(|at| self.ordered.swap_remove(at));
            match order.filter(|o| people.iter().any(|p| p.id == o.id)) {
                Some(o) if !self.people.iter().any(|p| p.id == o.id) => {
                    let person = unsafe { hook::person(handle) };
                    if !person.is_null() {
                        self.people
                            .push(PersonCopy::new(o.id, handle, person, o.model));
                    }
                }
                _ => unsafe { self.meet.retire(handle, false) },
            }
        }
    }

    /// Copies of those who are not there any more, or became another one.
    unsafe fn remove(&mut self, cars: &[&Car], people: &[&Shown], scene: &Scene) {
        let mut riders: Vec<*const u8> = self.people.iter().map(|p| p.person).collect();
        riders.extend([scene.me, scene.body].iter().flatten().map(|p| p.person));
        let used: Vec<*const u8> = riders
            .iter()
            .map(|p| unsafe { hook::vehicle_of(part_number(*p)) })
            .collect();
        self.people.retain(|p| {
            let stays = people.iter().any(|s| s.id == p.id && s.model == p.model)
                || crate::scenes::acts(p.own)
                || scene.live && p.pulled.is_some_and(|t| t.elapsed() < PULLED);
            if !stays {
                crate::say(&format!(
                    "street: person {:x} of model {:x} goes away",
                    p.id, p.model
                ));
                unsafe { self.meet.retire(p.handle, false) };
            }
            stays
        });
        self.cars.retain(|c| {
            // Not from under anyone: their turn comes when it is empty.
            let stays = self.towed == Some(c.id)
                || crate::scenes::acts(unsafe { part_number(c.vehicle) })
                || scene.live && [self.reserved, self.friend_takes].contains(&Some(c.id))
                || used.contains(&c.vehicle)
                || cars.iter().any(|s| s.id == c.id && s.model == c.model);
            if !stays {
                // Written at once, so the last one is known after a crash.
                crate::say(&format!(
                    "street: car {:x} of model {:x} goes away",
                    c.id, c.model
                ));
                unsafe { self.meet.retire(c.handle, true) };
            }
            stays
        });
        let gone: HashSet<u32> = people.iter().map(|p| p.id).collect();
        self.misfits.retain(|id, _| gone.contains(id));
    }

    /// Has the nearest one made that is missing, of each kind.
    unsafe fn order(&mut self, cars: &[&Car], people: &[&Shown], away: &dyn Fn([f32; 3]) -> f32) {
        let limit = if BackgroundRequests::low() { 2 } else { ORDERS };
        if self.ordered.len() >= limit || !self.requests.available() {
            return;
        }
        let missing = |id: u32, model: u64, place: [f32; 3], within: f32| {
            away(place) <= within
                && self
                    .refused
                    .get(&model)
                    .is_none_or(|t| t.elapsed() >= REFUSED)
                && !self.ordered.iter().any(|o| o.id == id)
        };
        let car = cars
            .iter()
            .filter(|c| {
                missing(c.id, c.model, c.place, MAKE_CARS)
                    && !self.cars.iter().any(|k| k.id == c.id)
            })
            .min_by(|a, b| away(a.place).total_cmp(&away(b.place)));
        let person = people
            .iter()
            .filter(|p| {
                self.requests.due(p.model)
                    && missing(p.id, p.model, p.place, MAKE)
                    && !self.people.iter().any(|k| k.id == p.id)
            })
            .min_by(|a, b| away(a.place).total_cmp(&away(b.place)));
        let mut order = |id: u32, model: u64, car: bool, send: &dyn Fn(u32) -> bool| {
            if self.ordered.len() >= limit {
                return;
            }
            self.number = self.number.wrapping_add(1);
            // Listed first: it may come at once.
            self.ordered.push(Order {
                number: self.number,
                id,
                model,
                car,
                since: Instant::now(),
            });
            if !send(self.number) {
                self.ordered.pop();
                if self.refused.insert(model, Instant::now()).is_none() {
                    crate::say(&format!("street: the game can't make {model:x} now"));
                }
            }
        };
        if let Some(c) = car {
            self.requests.mark();
            let [_, forward, ..] = crate::car::moved(&[[0.0; 4]; 4], c.place, c.turn);
            let heading = (-forward[0]).atan2(forward[1]);
            order(c.id, c.model, true, &|number| unsafe {
                hook::order_street_car(number, c, heading)
            });
        }
        if let Some(p) = person.filter(|_| self.requests.available()) {
            if unsafe { hook::model_loaded(p.model) } {
                self.requests.mark();
                order(p.id, p.model, false, &|number| unsafe {
                    hook::order_street_person(number, p.model, p.place)
                });
            } else {
                unsafe { self.requests.request(p.model) };
            }
        }
    }

    unsafe fn move_cars(&mut self, cars: &[&Car], scene: &Scene) {
        let mut riders: Vec<(*const u8, *const u8)> = self
            .people
            .iter()
            .map(|p| p.person)
            .chain([scene.me, scene.body].iter().flatten().map(|p| p.person))
            .map(|p| (unsafe { hook::vehicle_of(part_number(p)) }, p))
            .collect();
        riders.retain(|r| !r.0.is_null());
        // Around the car we drive they are real ones, that a crash moves.
        let ours = scene.me.filter(|_| scene.live).and_then(|me| unsafe {
            let car = hook::vehicle_of(part_number(me.person));
            let drives = !car.is_null() && hook::seat_of(me.person) == i32::from(crate::car::WHEEL);
            let fast = drives
                .then(|| hook::push_of(car))?
                .iter()
                .map(|v| v * v)
                .sum::<f32>();
            Some((
                place_of(&hook::matrix(car)),
                (HEAVY + fast.sqrt()).min(HEAVY_MOST),
            ))
        });
        // The friend's car and these have the same way as over there, and there
        // they hit each other already.
        let theirs = scene
            .theirs
            .and_then(|t| scene.cars.iter().find(|c| c.0 == t.id));
        let theirs = theirs.filter(|c| solid::is(c.2));
        if let Some((_, handle, vehicle)) = theirs {
            let there = place_of(&unsafe { hook::matrix(*vehicle) });
            let close = |c: &&CarCopy| {
                crate::skeleton::apart(place_of(&unsafe { hook::matrix(c.vehicle) }), there)
                    < THROUGH
            };
            for copy in self.cars.iter().filter(close).take(MOST_THROUGH) {
                unsafe { hook::pass_through(*handle, copy.handle) };
            }
        }
        for copy in &mut self.cars {
            if [self.towed, self.grabbed, self.friend_grabs].contains(&Some(copy.id))
                || crate::scenes::acts(unsafe { part_number(copy.vehicle) })
            {
                if std::mem::take(&mut copy.frozen) {
                    unsafe { hook::freeze(copy.handle, false) }
                }
                copy.put = None;
                continue;
            }
            let Some(to) = cars.iter().find(|c| c.id == copy.id) else {
                continue;
            };
            let more = if solid::is(copy.vehicle) {
                HEAVY_STAYS
            } else {
                0.0
            };
            let solid = ours
                .is_some_and(|(at, far)| crate::skeleton::apart(at, to.place) < far + more)
                && unsafe { solid::may(copy.vehicle, copy.handle, scene.here, to.place) };
            if std::mem::replace(&mut copy.frozen, !solid) == solid {
                unsafe { hook::freeze(copy.handle, !solid) };
            }
            // Parked ones cost nothing.
            let put = (!solid).then_some((to.place, to.turn));
            if std::mem::replace(&mut copy.put, put) == put && !solid {
                continue;
            }
            let inside: Vec<*const u8> = riders
                .iter()
                .filter(|r| r.0 == copy.vehicle)
                .map(|r| r.1)
                .collect();
            unsafe {
                match solid {
                    true => solid::drive(copy.handle, copy.vehicle, to, &inside, true),
                    false => hook::drive(copy.vehicle, to, &inside),
                }
            }
        }
    }

    unsafe fn move_people(&mut self, people: &[&Shown], scene: &Scene) {
        let (focus, aim) = if scene.live && scene.me.is_some() && !self.people.is_empty() {
            unsafe { (hook::focused_person(), hook::aimed_person()) }
        } else {
            (std::ptr::null(), std::ptr::null())
        };
        // Whom we are about to punch: their own game has to feel it.
        let foe = match scene.me.filter(|_| scene.live && !self.people.is_empty()) {
            Some(me) => unsafe { hook::fist_target(me.handle) },
            None => std::ptr::null(),
        };
        let cars = &self.cars;
        let car = |id: u32| {
            let own = cars.iter().map(|c| (c.id, c.handle, c.vehicle));
            own.chain(scene.cars.iter().copied()).find(|c| c.0 == id)
        };
        let friend = scene
            .body
            .map(|b| place_of(&unsafe { hook::matrix(b.person) }));
        let taken = [self.reserved, self.friend_takes].map(|id| id.and_then(car).map(|c| c.2));
        for copy in &mut self.people {
            let Some(to) = people.iter().find(|p| p.id == copy.id) else {
                continue;
            };
            let gone = copy.rest.map_or(f32::INFINITY, |(at, _)| {
                crate::skeleton::apart(at, to.place)
            });
            if gone > STRAYS {
                copy.rest = Some((to.place, Instant::now()));
            }
            if copy.fell {
                unsafe { copy.lie(to, self.hands.contains_key(&copy.id)) };
                continue;
            }
            if copy.ours.is_some() && unsafe { hook::dead(copy.person) } {
                copy.ours = None;
                copy.fell = true;
                self.fallen.push(copy.id);
                continue;
            }
            if unsafe { copy.is_pulled(taken) } {
                continue;
            }
            // A scene of this game moves them.
            if crate::scenes::acts(copy.own) {
                (copy.ready, copy.available, copy.put) = (false, false, None);
                continue;
            }
            let apart = scene
                .here
                .map_or(f32::INFINITY, |h| crate::skeleton::apart(h, to.place));
            let near = apart < TALKS;
            let free = scene.live && to.seat.is_none() && !to.dead && scene.me.is_some();
            let close = free && near;
            // Whoever just did something by themselves gets no chance to.
            let available = close && !copy.reins.is_wild();
            // Bumping into somebody is a thing to notice, too.
            let touched = close
                && copy.ours.is_none()
                && apart < REACH
                && copy.called.is_none_or(|t| t.elapsed() >= CONTACT)
                && scene.me.is_some_and(|me| {
                    apart < PRESSED || unsafe { hook::touch(copy.handle, me.handle) }
                });
            let target = touched
                || close && [focus, foe].contains(&copy.person)
                || free && apart < AIMS && aim == copy.person;
            if let Some(mood) = &mut copy.ours {
                let place = place_of(&unsafe { hook::matrix(copy.person) });
                if mood.looked.elapsed() >= MOODS {
                    mood.looked = Instant::now();
                    if target
                        || unsafe { hook::upset(copy.handle) || hook::surrendered(copy.handle) }
                    {
                        mood.calm = Instant::now();
                    }
                }
                let away = scene.here.map_or(f32::INFINITY, |h| flat(h, place));
                let theirs = friend.is_some_and(|f| flat(f, place) + THEIRS < away);
                let over = !free
                    || away > FAR
                    || !target && mood.calm.elapsed() >= CALM && (away > AWAY || theirs)
                    || !unsafe { hook::vehicle_of(copy.own) }.is_null();
                let words = unsafe { hook::last_words(copy.handle) };
                if words != 0
                    && words != copy.said
                    && let Some(link) = crate::LINK.get()
                {
                    link.tell(&crate::fight::Event::Contact(copy.id, words));
                }
                copy.said = words;
                if !over {
                    continue;
                }
                if let Some(link) = crate::LINK.get() {
                    let health = unsafe { hook::health(copy.person) };
                    link.tell(&crate::fight::Event::Back(copy.id, health));
                }
                copy.ours = None;
                copy.ready = false;
                copy.available = false;
                copy.put = None;
            } else if target
                && copy.called.is_none_or(|t| {
                    let soon = foe == copy.person;
                    t.elapsed() >= if soon { PUNCHED } else { CONTACT }
                })
                && let Some(link) = crate::LINK.get()
            {
                copy.called = Some(Instant::now());
                let reason = if aim == copy.person {
                    "aim"
                } else if foe == copy.person {
                    "fight"
                } else if focus == copy.person {
                    "focus"
                } else {
                    "proximity-or-contact"
                };
                crate::notice::event(copy.id, "request", reason);
                link.tell(&crate::fight::Event::Contact(copy.id, 0));
            }
            if copy.available && !available {
                copy.ready = false;
                copy.put = None;
            }
            if !std::mem::replace(&mut copy.ready, true) {
                unsafe {
                    hook::mirror_body(copy.handle);
                    hook::stand_still(copy.handle);
                }
            }
            if available && !copy.available {
                unsafe { hook::available(copy.handle) };
            }
            copy.available = available;
            if copy.fire.is_none_or(|t| t.elapsed() >= FIRE) {
                copy.fire = Some(Instant::now());
                unsafe {
                    if hook::burning(copy.handle) != to.burning {
                        hook::set_burning(copy.handle, to.burning);
                    }
                }
            }
            if std::mem::replace(&mut copy.dead, to.dead) != to.dead {
                unsafe { hook::bump(copy.handle, !to.dead) };
            }
            let inside = unsafe { hook::vehicle_of(copy.own) };
            if inside.is_null() && !to.dead && unsafe { copy.reins.hold(copy.handle) } {
                // Calm again, and not stopped once more in the next frame.
                copy.available = false;
            }
            if let Some((seat, (_, handle, vehicle))) =
                to.seat.and_then(|(id, seat): Seat| Some((seat, car(id)?)))
            {
                copy.put = None;
                if self.remote_seat == to.seat
                    || seat == crate::car::WHEEL
                        && (self.reserved == to.seat.map(|s| s.0)
                            || scene.me.is_some_and(|m| unsafe {
                                hook::vehicle_of(m.id) == vehicle
                                    && hook::seat_of(m.person) == i32::from(seat)
                            }))
                {
                    continue;
                }
                let sits = inside == vehicle && unsafe { self::seat(copy.person) } == Some(seat);
                if !sits && again(&mut copy.asked_seat) {
                    unsafe { hook::sit(copy.handle, handle, seat) };
                }
                continue;
            }
            if !inside.is_null() {
                if again(&mut copy.asked_seat) {
                    unsafe { hook::get_out(copy.person) };
                    // Getting out ended their standing still.
                    copy.ready = false;
                }
                continue;
            }
            let dragged = std::mem::take(&mut copy.dragged);
            unsafe { put(copy.person, to, &mut copy.put, dragged) };
            if to.dead && copy.lives_on < TRIES && copy.dies.is_none_or(|t| t.elapsed() >= DIES) {
                copy.dies = Some(Instant::now());
                unsafe { copy.die() };
            }
        }
    }

    /// The guest's side: the host gives us somebody.
    pub(crate) fn comes(&mut self, lent: Lent) {
        self.coming.retain(|c| c.0.id != lent.id);
        self.coming.push((lent, Instant::now()));
    }

    pub(crate) fn is_coming(&self, id: u32) -> bool {
        self.coming.iter().any(|c| c.0.id == id)
    }

    /// The guest's side: who of those is ours from now on, and who is not to be
    /// had here. A copy that was only just ordered, or is getting out of a car,
    /// is ready a moment later. Sent back at once, they never came over.
    ///
    /// # Safety
    /// See `refresh`.
    pub(crate) unsafe fn who_came(&mut self, us: Option<Handle>) -> Vec<(Lent, bool)> {
        let mut out = Vec::new();
        for (lent, since) in std::mem::take(&mut self.coming) {
            let late = since.elapsed();
            match unsafe { self.take_over(&lent, us) } {
                None if late < WAITS
                    || late < DRAG_LASTS && unsafe { self.is_dragged(lent.id) } =>
                {
                    self.coming.push((lent, since));
                }
                taken => {
                    let here = taken == Some(true);
                    if !here || late >= EVERY {
                        let id = lent.id;
                        let how = if here { "ready" } else { "NOT to be had here" };
                        crate::say(&format!(
                            "street: {id} was {how} after {} ms",
                            late.as_millis()
                        ));
                    }
                    out.push((lent, here));
                }
            }
        }
        out
    }

    unsafe fn is_dragged(&self, id: u32) -> bool {
        let copy = self.people.iter().find(|p| p.id == id);
        copy.is_some_and(|p| unsafe { hook::being_jacked(p.handle) })
    }

    /// Somebody of the host's who may be about `us` lives here from now on.
    /// `None` when they are not ready yet, false when they never will be.
    unsafe fn take_over(&mut self, lent: &Lent, us: Option<Handle>) -> Option<bool> {
        let Lent {
            id,
            group,
            health,
            about,
            arms: (weapon, drawn),
        } = *lent;
        let copy = self.people.iter_mut().find(|p| p.id == id)?;
        if copy.fell || copy.dead {
            return Some(false);
        }
        // Not out of the hands of whoever drags them out of their car.
        if !copy.ready || copy.person.is_null() || unsafe { hook::being_jacked(copy.handle) } {
            return None;
        }
        if unsafe { hook::dead(copy.person) } {
            return Some(false);
        }
        if !unsafe { hook::vehicle_of(copy.own) }.is_null() {
            return None;
        }
        let now = Instant::now();
        let new = Mood {
            calm: now,
            looked: now,
        };
        if copy.ours.replace(new).is_some() {
            return Some(true);
        }
        unsafe {
            hook::release_copy(copy.handle);
            hook::available(copy.handle);
            if group != 0 {
                hook::set_group(copy.handle, group);
            }
            if health < u8::MAX {
                hook::set_health(copy.person, copy.handle, health);
            }
            copy.said = hook::last_words(copy.handle);
            // The host's game lets it fall when they die, once is enough.
            hook::drops_weapons(copy.handle, false);
            if weapon != 0 {
                let has = hook::best_weapon(copy.handle) == weapon
                    || hook::give_weapon(copy.handle, weapon);
                if has && drawn {
                    hook::take_up(copy.handle, weapon);
                }
                let how = match (has, drawn) {
                    (false, _) => "could not get",
                    (true, false) => "has",
                    (true, true) => "holds",
                };
                crate::say(&format!("street: {id} {how} their weapon {weapon:x}"));
            }
            // Whoever was on their way goes on.
            if let (About::Flees, Some(us)) = (about, us) {
                hook::flee(copy.handle, us);
            } else if let (About::Fights, Some(us)) = (about, us) {
                hook::fight(copy.handle, us);
            } else if copy.rest.is_some_and(|(_, t)| t.elapsed() < RESTS)
                && let Some(put) = &copy.put
            {
                hook::wander(copy.handle, put.at.1);
            }
        }
        copy.put = None;
        copy.reins = Reins::default();
        Some(true)
    }

    /// The host has them again.
    pub(crate) fn returned(&mut self, id: u32) {
        self.coming.retain(|c| c.0.id != id);
        if let Some(copy) = self.people.iter_mut().find(|p| p.id == id && !p.fell) {
            copy.ours = None;
            copy.ready = false;
            copy.available = false;
            copy.put = None;
            // What they hold is shown as a thing again.
            if !copy.person.is_null() && !unsafe { hook::dead(copy.person) } {
                unsafe { hook::take_up(copy.handle, 0) };
            }
        }
    }

    /// What the host is to show of those who are ours, if it is time.
    ///
    /// # Safety
    /// See `refresh`.
    pub unsafe fn tell_ours(&mut self, here: [f32; 3], me: Handle) -> Option<Vec<Raw>> {
        let hands = &self.hands;
        let told = |p: &PersonCopy| p.ours.is_some() || p.fell && hands.contains_key(&p.id);
        let some = self.people.iter().any(told);
        if !some || self.told.is_some_and(|t| t.elapsed() < EVERY) {
            return None;
        }
        self.told = Some(Instant::now());
        let ours = self.people.iter().filter(|p| told(p));
        let things = unsafe { hook::hook_hands::on_people(|p| flat(p, here) <= PARTS) };
        let raw = ours.filter_map(|p| unsafe {
            let on = things.get(&(p.person as usize)).map_or(&[][..], |t| t);
            let away = flat(place_of(&hook::matrix(p.person)), here);
            let mut raw = seen(p.id, p.person, away, None, on)?;
            raw.seen.carried = raw.seen.dead && self.in_hands(p.id);
            if let Some(mood) = p.ours.as_ref().filter(|_| !raw.seen.dead) {
                raw.seen.with = match () {
                    () if hook::is_after(p.handle, me) => With::Fights,
                    () if hook::acts(p.handle) => With::Flees,
                    () if mood.calm.elapsed() < DEALS => With::Deals,
                    () => With::Nothing,
                };
            }
            Some(raw)
        });
        Some(raw.collect())
    }

    /// The host's side: whether the guest's game has them.
    pub(crate) fn is_lent(&self, id: u32) -> bool {
        self.lent.contains_key(&id)
    }

    /// The host's side: the same people in this game's memory.
    pub(crate) fn lent_people(&self) -> Vec<(usize, u32)> {
        let all = self.lent.keys();
        all.map(|id| (unsafe { hook::by_number(*id) } as usize, *id))
            .filter(|p| p.0 != 0)
            .collect()
    }

    /// How many the guest has, and who stayed why since this was asked last.
    pub fn shares(&mut self) -> Option<String> {
        let stayed = std::mem::take(&mut self.stayed);
        if self.lent.is_empty() && stayed.is_empty() {
            return None;
        }
        let why: Vec<String> = stayed.iter().map(|(why, n)| format!("{why} {n}")).collect();
        Some(format!(
            "  people the friend's game has: {}, asked for in vain: [{}]",
            self.lent.len(),
            why.join(", ")
        ))
    }

    /// How many people's clothes would not go on since this was asked last.
    pub fn unfit(&mut self) -> u32 {
        std::mem::take(&mut self.unfit)
    }

    /// Of how many people the clothes are known, and of how many not.
    pub fn read(&self) -> [usize; 2] {
        let bare = |d: &&Dressed| d.clothes.items.is_empty();
        let not = self.dressed.values().filter(bare).count();
        [self.dressed.len() - not, not]
    }

    /// How often clothes could not be read since this was asked last.
    pub fn unread(&mut self) -> u32 {
        std::mem::take(&mut self.unread)
    }

    /// The guest's game has somebody, or carries a body.
    pub fn lends(&self) -> bool {
        let meets = crate::is_host() && !self.meet.is_done();
        !self.lent.is_empty() || !self.borne.is_empty() || meets
    }

    /// Whose body our own player carries, looked at in every frame.
    ///
    /// # Safety
    /// See `refresh`.
    pub unsafe fn note_hands(&mut self, host: bool, me: Option<Handle>) {
        self.hands.retain(|_, seen| seen.elapsed() < TOLD_ON);
        unsafe { self.note_grip(host, me) };
        let Some(me) = me else { return };
        unsafe {
            let body = hook::person(hook::carried(me));
            let lives = if body.is_null() || hook::dead(body) {
                None
            } else {
                self.whose(host, body)
            };
            if self.bears != lives.map(|l| l.0) {
                self.bears = lives.map(|l| l.0);
                crate::say(&match lives {
                    Some((id, true, _)) => format!("carry: we carry {id} alive, of our game"),
                    Some((id, ..)) => format!("carry: we carry {id} alive, of the friend's game"),
                    None => "carry: nobody alive any more".to_owned(),
                });
            }
            if body.is_null() || !hook::dead(body) || hook::is_player(part_number(body)) {
                return;
            }
            let id = if host {
                hook::number(body)
            } else {
                let copy = self.people.iter().find(|p| p.person == body && p.fell);
                copy.map(|p| p.id)
            };
            if let Some(id) = id
                && self.hands.insert(id, Instant::now()).is_none()
            {
                crate::say(&format!("street: we carry the body of {id}"));
            }
        }
    }

    /// Whom our own player holds: told to the host, whose game leaves them to
    /// us for so long.
    unsafe fn note_grip(&mut self, host: bool, me: Option<Handle>) {
        let held = me.and_then(|me| unsafe { hook::grips(me) });
        let held = held.and_then(|(who, sure)| {
            let (id, ours, _) = unsafe { self.whose(host, who) }?;
            Some(crate::grips::Held { id, ours, sure })
        });
        let (tell, say) = self.grip.step(held, Instant::now());
        say.iter().for_each(|line| crate::say(line));
        if !host && let Some(link) = crate::LINK.get() {
            for (id, holds) in tell {
                link.tell(&crate::fight::Event::Grip(id, holds));
            }
        }
    }

    /// The host's side: the friend holds somebody, or no more.
    pub(crate) fn gripped(&mut self, id: u32, holds: bool) {
        if !self.their_grip.heard(id, holds, Instant::now()) {
            return;
        }
        let how = match (holds, self.is_lent(id)) {
            (false, _) => "no more".to_owned(),
            (true, true) => "who stays with them".to_owned(),
            (true, false) => format!(
                "whom their game has not: {}",
                self.refused_people
                    .get(&id)
                    .map_or("not known why", |r| r.1)
            ),
        };
        crate::say(&format!("grab: the friend holds {id}, {how}"));
    }

    fn in_hands(&self, id: u32) -> bool {
        self.hands.get(&id).is_some_and(|t| t.elapsed() < FALLS)
    }

    /// The host's side: bodies that the guest carries go where they are there.
    unsafe fn bear(&mut self, people: &[Shown], live: bool, poses: &mut Poses) {
        let there = |id: u32| {
            let to = people.iter().find(|p| p.id == id);
            to.filter(|p| live && p.dead && p.carried)
        };
        let hands = &self.hands;
        self.borne.retain(|id, body| {
            let stays = there(*id).is_some() && !hands.contains_key(id);
            let person = unsafe { hook::by_number(*id) };
            if !stays && !person.is_null() {
                unsafe {
                    hook::lie_free(hook::handle(person));
                    if let Some(why) = body.street {
                        hook::keep_no_more(person, why);
                    }
                }
            }
            if stays && person.is_null() {
                crate::say(&format!(
                    "street: the body of {id} the friend carries is gone"
                ));
            }
            stays && !person.is_null()
        });
        for to in people.iter().filter(|p| there(p.id).is_some()) {
            if self.hands.contains_key(&to.id) || self.lent.contains_key(&to.id) {
                continue;
            }
            unsafe {
                let person = hook::by_number(to.id);
                if person.is_null()
                    || hook::is_player(part_number(person))
                    || !hook::dead(person)
                    || !hook::vehicle_of(part_number(person)).is_null()
                {
                    continue;
                }
                let body = self.borne.entry(to.id).or_insert_with(|| {
                    crate::say(&format!("street: the friend carries the body of {}", to.id));
                    hook::hold_body(hook::handle(person));
                    Borne {
                        put: None,
                        street: hook::keep(person),
                    }
                });
                put(person, to, &mut body.put, false);
                poses.push((part_number(person), to.joints.clone()));
            }
        }
    }

    /// Gives somebody to the guest's game, if it can have them: `asked` for
    /// by the guest, or only because they are close.
    ///
    /// # Safety
    /// See `refresh`.
    pub(crate) unsafe fn lend(
        &mut self,
        link: &crate::link::Link,
        id: u32,
        asked: bool,
        [me, friend]: [*const u8; 2],
    ) -> bool {
        let denied = |reason: &str| {
            if asked {
                crate::notice::event(id, "kept", reason);
            }
            false
        };
        if self.is_lent(id) {
            if asked {
                crate::notice::event(id, "already-lent", "request");
            }
            return true;
        }
        self.back.retain(|_, until| *until > Instant::now());
        self.refused_people.retain(|_, r| r.0.elapsed() < STAYS);
        let known = self.refused_people.contains_key(&id);
        if self.lent.len() >= MOST_LENT {
            return denied("capacity");
        }
        if self.back.contains_key(&id) {
            return denied("recent-return");
        }
        if known && !asked {
            return false;
        }
        unsafe {
            let person = hook::by_number(id);
            if person.is_null() {
                return denied("missing");
            }
            if [me, friend].contains(&person) || hook::is_player(id) {
                return denied("player");
            }
            if hook::dead(person) {
                return denied("dead");
            }
            if !hook::vehicle_of(part_number(person)).is_null() {
                return denied("in-car");
            }
            if person == hook::focused_person()
                || person == hook::aimed_person()
                || !me.is_null() && person == hook::fist_target(hook::handle(me))
            {
                return denied("host-target");
            }
            let Some(handle) = hook::spare_handle(person) else {
                return denied("no-handle");
            };
            if hook::being_jacked(handle) {
                return denied("dragged-out");
            }
            let how = hook::manner(handle);
            // A fight belongs into the game of the one they fight.
            let with = |who: *const u8| !who.is_null() && hook::is_after(handle, hook::handle(who));
            let at_us = !how.flees && with(friend) && !with(me);
            let brought = self.meet.holds(id);
            let why = if !brought && (how.kept || !hook::by_chance(person)) {
                "a script has them"
            } else if !how.human {
                "no human"
            } else if POLICE.contains(&how.group) {
                "police"
            } else if hook::hook_world::serves(person) {
                // The friend's game knows nothing of their shop.
                "a clerk"
            } else if hook::surrendered(handle) || hook::hook_world::hands_up(person) {
                // Over there they would forget that they are scared.
                "gives up"
            } else if hook::upset(handle) && !(asked && how.flees) && !at_us {
                if how.flees { "flees" } else { "fights" }
            } else if !asked && how.busy && !at_us {
                "busy"
            } else {
                ""
            };
            if !why.is_empty() {
                *self.stayed.entry(why).or_default() += 1;
                if asked && !known {
                    let group = how.group;
                    crate::say(&format!(
                        "street: {id} stays with us: {why}, group {group:x}"
                    ));
                }
                // Looked at again after a while, or when asked for.
                self.refused_people.insert(id, (Instant::now(), why));
                return denied(why);
            }
            let health = hook::health(person);
            let about = match () {
                () if how.flees => About::Flees,
                () if at_us => About::Fights,
                () => About::Nothing,
            };
            let arms = (how.weapon, how.weapon != 0 && how.gun);
            link.tell(&crate::fight::Event::Lend(
                id, how.group, health, about, arms,
            ));
            let by = if asked { "asked for" } else { "close" };
            crate::notice::event(id, "lend-sent", by);
            let with = match arms {
                (0, _) => "no weapon".to_owned(),
                (weapon, false) => format!("weapon {weapon:x}"),
                (weapon, true) => format!("weapon {weapon:x} in the hand"),
            };
            let group = how.group;
            // This game would take them away as soon as nobody sees them here.
            let street = hook::keep(person);
            let kept = match street {
                Some(why) => format!("kept here, was {why}"),
                None => "not one of the street".to_owned(),
            };
            crate::say(&format!(
                "street: the friend's game has {id} now, {by}, {about:?}, {with}, \
                 group {group:x}, {kept}"
            ));
            self.lent.insert(
                id,
                Loan {
                    heard: Instant::now(),
                    health,
                    put: None,
                    drawn: arms.1,
                    weapon: arms.0,
                    held: false,
                    with: match about {
                        About::Nothing if asked => With::Deals,
                        About::Nothing => With::Nothing,
                        About::Flees => With::Flees,
                        About::Fights => With::Fights,
                    },
                    reins: Reins::default(),
                    street,
                },
            );
        }
        true
    }

    /// The guest does not have them any more. What they had to do with the
    /// `friend` goes on here.
    ///
    /// # Safety
    /// See `refresh`.
    pub(crate) unsafe fn end_loan(&mut self, id: u32, health: Option<u8>, friend: Option<Handle>) {
        let Some(loan) = self.lent.remove(&id) else {
            return;
        };
        crate::notice::event(id, "return", "host-resumes");
        let not_there = health == Some(u8::MAX) && loan.put.is_none();
        let stays = if not_there { STAYS_ON } else { STAYS };
        self.back.insert(id, Instant::now() + stays);
        unsafe {
            let person = hook::by_number(id);
            if person.is_null() {
                crate::say(&format!(
                    "street: {id} is gone from this game while the friend's had them"
                ));
                return;
            }
            // Also a dead one, or the body would lie there for good.
            if let Some(why) = loan.street {
                hook::keep_no_more(person, why);
            }
            if hook::dead(person) {
                return;
            }
            let handle = hook::handle(person);
            if loan.held {
                hook::release_copy(handle);
            }
            if let Some(health) = health.filter(|h| *h != 0 && *h < loan.health) {
                hook::set_health(person, handle, health);
            }
            match (loan.with, friend) {
                // This game never stopped running them, or what just happened
                // to them here comes first.
                _ if loan.put.is_none() => {}
                (With::Fights, Some(friend)) => hook::fight(handle, friend),
                (With::Flees, Some(friend)) => hook::flee(handle, friend),
                _ => {
                    if let Some(put) = &loan.put {
                        hook::wander(handle, put.at.1);
                    }
                }
            }
        }
    }

    /// The host's side, one frame: whom the guest's game has does here what
    /// they do there, and whoever is closer to the guest goes over.
    ///
    /// # Safety
    /// See `refresh`.
    pub unsafe fn share(
        &mut self,
        link: &crate::link::Link,
        people: &[Shown],
        who: &Players,
    ) -> Poses {
        unsafe { self.host_meets(link, who) };
        let mut over = Vec::new();
        let mut poses = Vec::new();
        // Whom our own player turns to comes back, unless the friend has them
        // at gunpoint.
        let wants = if self.lent.is_empty() {
            [std::ptr::null(); 3]
        } else {
            let foe = who.both[0].map(|me| unsafe { hook::fist_target(me) });
            unsafe {
                [
                    hook::focused_person(),
                    hook::aimed_person(),
                    foe.unwrap_or(std::ptr::null()),
                ]
            }
        };
        let now = Instant::now();
        if let Some(id) = self.their_grip.lapsed(now) {
            crate::say(&format!(
                "grab: no word any more that the friend holds {id}"
            ));
        }
        let theirs = &self.their_grip;
        for (id, loan) in &mut self.lent {
            unsafe {
                let person = hook::by_number(*id);
                if person.is_null() || !who.live {
                    over.push(*id);
                    continue;
                }
                let own = part_number(person);
                let to = people.iter().find(|p| p.id == *id && !p.dead);
                if to.is_some() {
                    loan.heard = Instant::now();
                }
                if let Some(to) = to {
                    loan.with = to.with;
                }
                let hurt = hook::dead(person) || hook::health(person) < loan.health;
                // Not out of the hands of the friend: two games would take turns
                // in the middle of a fight.
                let busy =
                    loan.with != With::Nothing || who.aim == Some(*id) || theirs.holds(*id, now);
                let wanted = wants.contains(&person) && !busy;
                if hurt || wanted {
                    // They have to do with us now, and do not just walk on.
                    loan.put = None;
                }
                if hurt || wanted || loan.heard.elapsed() >= LOST {
                    over.push(*id);
                    continue;
                }
                let Some(to) = to else { continue };
                let handle = hook::handle(person);
                if !std::mem::replace(&mut loan.held, true) {
                    hook::mirror_body(handle);
                    hook::stand_still(handle);
                    loan.put = None;
                }
                loan.reins.hold(handle);
                if to.burning {
                    hook::set_burning(hook::handle(person), true);
                    over.push(*id);
                    continue;
                }
                // They draw and put away as they do there.
                let drawn = to.held.is_some();
                if loan.weapon != 0 && loan.drawn != drawn {
                    loan.drawn = drawn;
                    let what = if drawn { loan.weapon } else { 0 };
                    hook::take_up(hook::handle(person), what);
                }
                put(person, to, &mut loan.put, false);
                poses.push((own, to.joints.clone()));
            }
        }
        unsafe { self.bear(people, who.live, &mut poses) };
        for id in over {
            unsafe {
                let person = hook::by_number(id);
                let health = if person.is_null() {
                    0
                } else {
                    hook::health(person)
                };
                link.tell(&crate::fight::Event::Back(id, health));
                if self.their_grip.ended(id) {
                    let why = match self.lent.get(&id) {
                        _ if person.is_null() => "they are gone",
                        _ if !who.live => "the two are not together",
                        _ if hook::dead(person) => "they are dead",
                        Some(loan) if health < loan.health => "they were hurt here",
                        Some(loan) if loan.heard.elapsed() >= LOST => "no word of them",
                        _ => "they burn",
                    };
                    crate::say(&format!("grab: {id} is taken from the friend: {why}"));
                }
                self.end_loan(id, None, who.both[1]);
            }
        }
        if let Some(friend) = who.friend.filter(|_| who.live && !who.scene)
            && self.shared.is_none_or(|t| t.elapsed() >= SHARE)
        {
            self.shared = Some(Instant::now());
            let mut near: Vec<(f32, u32)> = unsafe { hook::everyone(PEOPLE) }
                .into_iter()
                .filter(|p| !self.is_lent(p.0) && !who.not.contains(&(p.1 as usize)))
                .filter_map(|(id, person)| {
                    let place = place_of(&unsafe { hook::matrix(person) });
                    let away = crate::skeleton::apart(friend, place);
                    let ours = who
                        .here
                        .map_or(f32::INFINITY, |h| crate::skeleton::apart(h, place));
                    // Whoever is at blows with the friend goes, also beside us.
                    let at_blows = || {
                        away < AT_BLOWS
                            && who.both[1].is_some_and(|f| unsafe {
                                hook::has_handle(person) && hook::is_after(hook::handle(person), f)
                            })
                    };
                    (away < CLOSE && (away < ours || at_blows())).then_some((away, id))
                })
                .collect();
            let players = [0, 1].map(|i| who.not[i] as *const u8);
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut gone = 0;
            for (_, id) in near {
                if gone == SHARES {
                    break;
                }
                gone += usize::from(unsafe { self.lend(link, id, false, players) });
            }
        }
        poses
    }

    unsafe fn dress(&mut self, people: &[&Shown]) {
        let jobs = &self.jobs;
        for (list, what) in hook::dressing(|l| jobs.iter().any(|j| j.list == l)) {
            let Some(at) = self.jobs.iter().position(|j| j.list == list) else {
                continue;
            };
            let id = self.jobs[at].id;
            let Some(copy) = self.people.iter_mut().find(|p| p.id == id) else {
                continue;
            };
            if what == Dressing::Ready && unsafe { hook::wear(copy.person, list) } {
                continue;
            }
            let job = self.jobs.swap_remove(at);
            unsafe { hook::end_list(list) };
            if what == Dressing::Worn {
                copy.wears = Some(job.clothes);
            } else {
                self.misfits.insert(id, (job.clothes, Instant::now()));
                self.unfit += 1;
            }
        }
        let here: HashSet<u32> = self.people.iter().map(|p| p.id).collect();
        self.jobs.retain(|j| {
            let stays = here.contains(&j.id) && j.since.elapsed() < LATE;
            if !stays {
                unsafe { hook::end_list(j.list) };
            }
            stays
        });
        for copy in &self.people {
            if self.jobs.len() >= JOBS {
                return;
            }
            let Some(to) = people.iter().find(|p| p.id == copy.id) else {
                continue;
            };
            let busy = self.jobs.iter().any(|j| j.id == copy.id);
            let same = copy.wears.as_ref() == Some(&to.clothes)
                || self
                    .misfits
                    .get(&copy.id)
                    .is_some_and(|(what, at)| *what == to.clothes && at.elapsed() < REFIT);
            if busy || same || to.clothes.items.is_empty() {
                continue;
            }
            match unsafe { hook::build(&to.clothes) } {
                Some(list) => self.jobs.push(Job {
                    id: copy.id,
                    clothes: to.clothes.clone(),
                    list,
                    since: Instant::now(),
                }),
                None => {
                    self.misfits
                        .insert(copy.id, (to.clothes.clone(), Instant::now()));
                    self.unfit += 1;
                }
            }
        }
    }

    /// People of this game that the friend can't see and the sweep leaves, such
    /// as those a script made. Whoever of them fights our player, or is aimed
    /// at, goes: to the friend our player would fight nobody.
    unsafe fn only_here(
        &mut self,
        all: &[(u32, *const u8)],
        ours: &HashSet<*const u8>,
        scene: &Scene,
    ) {
        const TRIES: u8 = 3;
        let Some(me) = scene.me else {
            return;
        };
        let aimed = unsafe { hook::aimed_person() };
        let friend = scene
            .body
            .map(|b| place_of(&unsafe { hook::matrix(b.person) }));
        let mut there = HashSet::new();
        let mut together = HashSet::new();
        let not = |e: &&(u32, *const u8)| !ours.contains(&e.1) && !self.meet.is_own(e.0);
        let strangers: Vec<_> = all.iter().filter(not).collect();
        for (id, person) in strangers {
            // Made just now, and not yet known as a copy.
            let model = unsafe { hook::entity_model(*person) };
            let comes = self.ordered.iter().any(|o| !o.car && o.model == model);
            if comes || unsafe { hook::by_chance(*person) || hook::dead(*person) } {
                continue;
            }
            there.insert(*id);
            let name = unsafe { hook::hook_world::name_of(*person) };
            let new = !self.alone.contains_key(id);
            self.alone.entry(*id).or_insert(0);
            if new {
                let (why, held) = unsafe { hook::made_for(*person) };
                let place = place_of(&unsafe { hook::matrix(*person) });
                let far = scene.here.map_or(f32::INFINITY, |h| flat(h, place));
                crate::say(&format!(
                    "street: only here: {id}, model {model:016x}, made for {why}, held by a \
                     script {held}, name {:08x}, in a car {}, {far:.0} m from us",
                    name.unwrap_or(0),
                    !unsafe { hook::vehicle_of(part_number(*person)) }.is_null(),
                ));
                continue;
            }
            if name.is_some() {
                continue;
            }
            if unsafe { self.customer(*id, *person, friend) } {
                together.insert(*id);
                continue;
            }
            let tries = self.alone.entry(*id).or_insert(0);
            if *tries >= TRIES {
                continue;
            }
            // Asked only of those with a handle: whoever has a task from a
            // script has one.
            let after = unsafe {
                hook::has_handle(*person) && hook::is_after(hook::handle(*person), me.handle)
            };
            let how = match (after, aimed == *person) {
                (true, _) => "is after us",
                (_, true) if crate::common::story_there() => "is aimed at",
                _ => continue,
            };
            *tries += 1;
            let gone = unsafe { hook::remove_person(*person) };
            self.removed += u32::from(gone);
            // Then at least nobody the friend can't see is a danger to us.
            if !gone && *tries == TRIES {
                unsafe {
                    let handle = hook::handle(*person);
                    if handle != Handle::default() {
                        hook::set_health(*person, handle, 0);
                        hook::hook_world::show(handle, false);
                    }
                }
            }
            crate::say(&format!(
                "street: {id} is only here and {how}: {}",
                match (gone, *tries == TRIES) {
                    (true, _) => "taken away",
                    (_, true) => "the game keeps them, dead and not shown now",
                    _ => "the game keeps them, trying again",
                }
            ));
        }
        self.alone.retain(|id, _| there.contains(id));
        unsafe { self.customers_back(|id| together.contains(&id)) };
    }

    /// A customer that a script of this game put into a shop. Is the friend there
    /// too, only the friend's are to be seen. True when this one is out of the way.
    unsafe fn customer(&mut self, id: u32, person: *const u8, friend: Option<[f32; 3]>) -> bool {
        /// The friend's game has its shop full from about here. Further to end it,
        /// so that nobody comes and goes.
        const WITH: f32 = 40.0;
        const NO_MORE: f32 = 60.0;
        let known = self.aside.get(&id).copied();
        let reach = if known.is_some() { NO_MORE } else { WITH };
        let place = place_of(&unsafe { hook::matrix(person) });
        unsafe {
            if friend.is_none_or(|f| crate::skeleton::apart(f, place) > reach)
                || !hook::vehicle_of(part_number(person)).is_null()
                || !hook::hook_world::shops(person)
            {
                return false;
            }
            let Some(handle) = known.or_else(|| hook::spare_handle(person)) else {
                return false;
            };
            if known.is_none() || hook::visible(person) {
                hook::hook_world::put_aside(handle, true);
            }
            if known.is_none() {
                self.aside.insert(id, handle);
                crate::say(&format!(
                    "street: {id} is a customer of our own shop, not shown: the friend's are here"
                ));
            }
        }
        true
    }

    /// Gives back the customers that do not have to stay aside.
    unsafe fn customers_back(&mut self, stays: impl Fn(u32) -> bool) {
        for (id, handle) in self.aside.extract_if(|id, _| !stays(*id)) {
            if !unsafe { hook::person(handle) }.is_null() {
                unsafe { hook::hook_world::put_aside(handle, false) };
                crate::say(&format!(
                    "street: {id}, a customer of our own shop, is back"
                ));
            }
        }
    }

    /// Takes this game's own street away: only what it made by chance and no
    /// script holds on to, and only what was here at the last look too.
    unsafe fn sweep(&mut self, scene: &Scene) {
        // A scene may have people of its own.
        if self.swept.is_some_and(|t| t.elapsed() < SWEEP) || crate::scenes::wanted() {
            return;
        }
        self.swept = Some(Instant::now());
        let mut ours: HashSet<*const u8> = self.people.iter().map(|p| p.person).collect();
        ours.extend(self.cars.iter().map(|c| c.vehicle));
        ours.extend(scene.cars.iter().map(|c| c.2));
        ours.extend([scene.me, scene.body].iter().flatten().map(|p| p.person));
        ours.insert(scene.other);
        ours.extend(self.meet.spared());
        let everyone = unsafe { hook::everyone(PEOPLE) };
        let taken: HashSet<*const u8> = everyone
            .iter()
            .map(|p| unsafe { hook::vehicle_of(part_number(p.1)) })
            .collect();
        // Whoever was here before the streets became one stays, seen or not.
        let own: HashSet<u32> = everyone
            .iter()
            .map(|e| e.0)
            .chain(
                unsafe { hook::everyone(hook::CARS) }
                    .into_iter()
                    .map(|c| c.0),
            )
            .filter(|n| self.meet.is_own(*n))
            .collect();
        let own = |number: u32| own.contains(&number);
        let stranger = |e: &(u32, *const u8)| {
            !ours.contains(&e.1) && !own(e.0) && unsafe { hook::by_chance(e.1) }
        };
        // Not those with a name, like who stands behind a counter: a shop puts
        // them up again at once, and that went on for as long as one was near.
        let all = everyone.clone();
        let people: Vec<_> = everyone
            .into_iter()
            .filter(|e| stranger(e) && unsafe { hook::hook_world::name_of(e.1) }.is_none())
            .collect();
        unsafe { self.only_here(&all, &ours, scene) };
        // Those with somebody in them have to wait until they are gone.
        let cars: Vec<_> = unsafe { hook::everyone(hook::CARS) }
            .into_iter()
            .filter(|c| !taken.contains(&c.1) && stranger(c))
            // A train goes as a whole, and those of the host's stay.
            .filter(|c| match unsafe { hook::carriage(c.1) } {
                None => true,
                Some(which) => which == 0 && !unsafe { hook::is_our_train(c.1) },
            })
            .collect();
        let before = std::mem::take(&mut self.strangers);
        self.strangers = people.iter().chain(&cars).map(|e| e.0).collect();
        let known = |e: &&(u32, *const u8)| before.contains(&e.0);
        for (_, person) in people.iter().filter(known).take(AT_ONCE) {
            self.removed += u32::from(unsafe { hook::remove_person(*person) });
        }
        for (_, car) in cars.iter().filter(known).take(AT_ONCE) {
            self.removed += u32::from(unsafe {
                match hook::carriage(*car) {
                    Some(_) => hook::remove_train(*car),
                    None => hook::remove_car(*car),
                }
            });
        }
    }
}
