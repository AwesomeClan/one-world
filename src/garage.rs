//! The cars both have. Whoever drives a car, or drove it last, says where it
//! is; the other game shows it there, with its own car or with a copy.

use crate::car::{Car, Lamps, PRESET, Seat, WHEEL, place_of, turn_of};
use crate::fight::{Hurt, Looks};
use crate::fits::{Fit, Fits, Here};
use crate::hook::{self, Handle};
use crate::solid;
use crate::street::Street;
use crate::wire::Player;
use std::time::{Duration, Instant};

/// Farther away than this a copy is taken out of the world again.
const GONE: f32 = 250.0;
/// Before getting in or out is asked for once more.
const AGAIN: Duration = Duration::from_millis(1500);
/// A car that was ordered and did not come.
/// How often it is looked at how damaged our car is.
const LOOK: Duration = Duration::from_millis(100);
/// The same for parked ones.
const SELDOM: Duration = Duration::from_secs(1);
const LATE: Duration = Duration::from_secs(10);
/// The game makes no car while it has too many. That passes, so it is asked
/// again after this long: the friend would sit in the air for good.
const REFUSED: Duration = Duration::from_secs(2);

/// They get out at once, or something is wrong.
const TAKES: Duration = Duration::from_secs(3);

/// Nearer than this and slower than this (m/s) somebody walks to the door and
/// gets in; otherwise they are put on the seat.
const WALKS: f32 = 8.0;
const SLOW: f32 = 3.0;
/// The game starts getting in, or it does not want to.
const BEGINS: Duration = Duration::from_millis(1500);
/// After this long the game goes for the seat it was asked for, not for the one
/// the key alone means.
const TURNS: Duration = Duration::from_millis(700);
/// Nothing is under way for this long: it has ended.
const STOPS: Duration = Duration::from_millis(500);
/// Longer than this nobody needs.
const PATIENCE: Duration = Duration::from_secs(10);
/// Getting into a car of the street takes no longer than this, with the way to
/// the door and somebody to drag out. Then the game is asked once more, and
/// after `GIVES_UP` it is let be: nobody is put on the seat.
const HANGS: Duration = Duration::from_secs(12);
const GIVES_UP: Duration = Duration::from_secs(20);
/// They sit over there for so long already, or their car is this far from their
/// body: no time to get in any more.
const SITS: Duration = Duration::from_millis(2500);
/// The same while their body is still on the way.
const FINISHES: Duration = Duration::from_secs(8);
/// Nothing ends it while somebody is being dragged out, but this.
const LONGEST: Duration = Duration::from_secs(30);
/// They have been on foot here for so long: we saw them get in.
const ON_FOOT: Duration = Duration::from_secs(1);
/// So long their body is let be until it tries again.
const RESTS: Duration = Duration::from_secs(3);
/// How often the friend's body is asked to get in.
const TRIES: u8 = 3;
const DRIVES_OFF: f32 = 6.0;
/// The key for getting in counts for the friend's car from this close.
const REACH: f32 = 6.0;
const LEVEL: f32 = 4.0;
/// So long the game has to start by itself after the key.
const OWN_WAY: Duration = Duration::from_millis(350);
/// The key for getting out can be this old: the car has to stop first.
const KEY_LASTS: Duration = Duration::from_secs(10);
/// Metres off our place on the seat: climbing out from the first on, and
/// sitting again within the second.
const OFF_SEAT: f32 = 0.2;
const ON_SEAT: f32 = 0.1;
/// Our place on the seat is where we stay for so long, by so little.
const RESTED: Duration = Duration::from_millis(300);
const STEADY: f32 = 0.04;
/// The friend's body goes back to its seat no sooner than this after the last
/// time.
const BACK: Duration = Duration::from_secs(1);
/// The door of somebody who got out stays open so long.
const SWINGS: Duration = Duration::from_millis(1500);
/// So long off it is no slip.
const SURELY: Duration = Duration::from_millis(100);
/// Another way to sit, not the way out.
const ANEW: Duration = Duration::from_secs(2);
/// The game did not begin: it is asked once more.
const ONCE_MORE: Duration = Duration::from_millis(600);
/// In place of a seat: they do not get in after all.
pub const NOT: i8 = -2;

/// A car of the street waits so many seconds for the friend to get in.
const HALTS: u8 = 6;

/// So many cars are remembered that one of the two sat in.
const MOST_USED: usize = 64;

/// Somebody on the way into a car, the game's own way. Into the seat of the
/// driver they drag out whoever has it.
struct Getting {
    id: u32,
    seat: i8,
    since: Instant,
    begun: bool,
    /// How often it was asked, and since when they sit in their own game.
    tries: u8,
    sat: Option<Instant>,
    /// Since when the game does nothing about it.
    idle: Option<Instant>,
    /// The guest is taking a vehicle from the host's street.
    street: bool,
}

#[derive(Debug, PartialEq)]
enum How {
    Goes,
    /// They let it be.
    Stopped,
    /// The game does not get it done.
    Failed,
}

#[derive(Debug, PartialEq)]
enum Replay {
    Ask,
    Native,
    Wait,
    Recover,
    Cancel,
}

impl Getting {
    fn new(id: u32, seat: i8, now: Instant) -> Self {
        Getting {
            id,
            seat,
            since: now,
            begun: false,
            tries: 1,
            sat: None,
            idle: None,
            street: false,
        }
    }

    fn street(id: u32, now: Instant) -> Self {
        Self {
            street: true,
            tries: 0,
            ..Self::new(id, WHEEL, now)
        }
    }

    // An ongoing native task wins over distance, car speed and early seat reports.
    // Idle retries are bounded separately from the stuck-task watchdog.
    fn replay(&mut self, active: bool, seated: bool, now: Instant) -> Replay {
        if seated {
            self.sat.get_or_insert(now);
        } else if self.sat.is_some() {
            return Replay::Cancel;
        }
        // A lost cancellation or a stuck engine task must not hold the car forever.
        if now - self.since >= LONGEST {
            return if seated {
                Replay::Recover
            } else {
                Replay::Cancel
            };
        }
        if active {
            self.begun = true;
            self.idle = None;
            return Replay::Native;
        }
        let idle = now - *self.idle.get_or_insert(now);
        if self.tries == 0 || (idle >= BEGINS && self.tries < TRIES) {
            self.tries += 1;
            self.idle = Some(now);
            return Replay::Ask;
        }
        if self.tries >= TRIES && idle >= BEGINS && self.sat.is_some_and(|at| now - at >= SITS) {
            return Replay::Recover;
        }
        Replay::Wait
    }

    /// Asked once more, from the beginning.
    fn once_more(&mut self, now: Instant) {
        (self.since, self.begun, self.idle) = (now, false, None);
        self.tries += 1;
    }

    /// Their body has no time left to get in by itself.
    fn too_late(&self, entering: bool, drags: bool, away: f32, now: Instant) -> bool {
        self.sat.is_some_and(|sat| {
            let most = match (entering, drags) {
                (_, true) => LONGEST,
                (true, _) => FINISHES,
                _ => SITS,
            };
            now - sat >= most || away > DRIVES_OFF
        })
    }

    /// `drags`: somebody is being dragged out right now.
    fn step(&mut self, entering: bool, drags: bool, now: Instant) -> How {
        if entering || drags {
            self.begun = true;
            self.idle = None;
        }
        let long = now - self.since;
        let most = if drags { LONGEST } else { PATIENCE };
        if long >= most || !self.begun && long >= BEGINS {
            return How::Failed;
        }
        let idle = !entering && !drags && now - *self.idle.get_or_insert(now) >= STOPS;
        if self.begun && idle {
            How::Stopped
        } else {
            How::Goes
        }
    }
}

/// How the friend came to the seat they have, which says how their body gets
/// there.
#[derive(Default)]
struct Entry {
    seat: Option<Seat>,
    body: u32,
    /// Since when they are on foot here.
    foot: Option<Instant>,
    /// They sat there before we saw them, or their body did and lost the seat:
    /// it is put there. Otherwise it only ever gets in by itself.
    put: bool,
    /// When their body may try once more.
    next: Option<Instant>,
}

impl Entry {
    /// `body`: which one shows them here, if one does.
    fn step(&mut self, seat: Option<Seat>, body: Option<u32>, now: Instant) {
        let other = body.is_some_and(|b| b != self.body);
        if seat.is_none() {
            self.put = false;
            self.next = None;
            if body.is_none() || other {
                self.foot = None;
            }
            if body.is_some() {
                self.foot.get_or_insert(now);
            }
        } else if self.seat != seat || other || body.is_none() {
            let walked = self.foot.take().is_some_and(|t| now - t >= ON_FOOT);
            self.put = !(self.seat.is_none() && walked && !other && body.is_some());
            self.next = None;
        }
        self.seat = seat;
        self.body = body.unwrap_or(0);
    }
}

/// How fast a car goes that is only shown, m/s.
#[derive(Default)]
struct Pace(Option<(u32, [f32; 3], Instant)>, f32);

impl Pace {
    fn step(&mut self, id: u32, place: [f32; 3], now: Instant) -> f32 {
        const PART: Duration = Duration::from_millis(100);
        match self.0 {
            Some((of, from, since)) if of == id => {
                let time = now - since;
                if time >= PART {
                    self.1 = apart(from, place) / time.as_secs_f32();
                    self.0 = Some((id, place, now));
                }
            }
            _ => *self = Pace(Some((id, place, now)), 0.0),
        }
        self.1
    }
}

/// The friend's body gets in: whoever of the street has that seat is dragged
/// out of it, but never one of the players.
///
/// # Safety
/// In place of the game's scripts step, with what this frame has.
unsafe fn body_enters(
    host: bool,
    me: Option<Someone>,
    body: Someone,
    vehicle: *const u8,
    car: Handle,
    seat: i8,
    street: &mut Street,
) -> Work {
    let riders = unsafe { street.riders(host, vehicle) };
    let on = |r: &*const u8, s: i8| unsafe { hook::seat_of(*r) } == i32::from(s);
    let ours = me.is_some_and(|m| unsafe {
        hook::vehicle_of(m.id) == vehicle && hook::seat_of(m.person) == i32::from(WHEEL)
    });
    let taken = riders.iter().any(|r| *r != body.person && on(r, seat));
    if seat != WHEEL && taken && !ours {
        Work::Drag(body.handle, car, seat)
    } else {
        Work::Enter(body.handle, car, seat)
    }
}

/// Prefer the requested door, then the front passenger seat, then the rear.
/// A remote passenger may not yet be seated on this machine.
pub fn choose_passenger(
    count: i32,
    reserved: i8,
    preferred: i8,
    mut free: impl FnMut(i8) -> bool,
) -> Option<i8> {
    let seats = 0..count.clamp(0, 32) as i8;
    std::iter::once(preferred)
        .chain(seats.clone().filter(|s| *s != preferred))
        .find(|s| seats.contains(s) && *s != reserved && free(*s))
}

/// A copy is made for a parked car from this close.
const COMES: f32 = 130.0;
/// A parked car that goes away this close was taken away by somebody.
const TAKEN: f32 = 60.0;
/// Farther from the host than this there may be no ground under it.
const LOOSE: f32 = 150.0;
/// A tow truck or a helicopter and what hangs on it, metres. The other side
/// throws away what says more than 35.
const TOWS: f32 = 33.0;
/// A towed one that is farther off here is another matter.
const HUNG: f32 = 15.0;
/// So many cars the guest left are remembered.
const LEFT: usize = 6;

/// A car the guest had and left. The host keeps it for both.
struct Left {
    car: Car,
    /// It was in the world a frame ago.
    here: bool,
    over: bool,
}

struct Known {
    id: u32,
    handle: Handle,
    vehicle: *const u8,
    /// Made by the mod.
    copy: bool,
    frozen: bool,
    /// The ready-made look the friend's car had last.
    preset: Option<u32>,
}

/// A car of the street that the friend has something to do with, and what this
/// game had made it for. As one of the street it was steered and taken away
/// under them.
struct Kept {
    id: u32,
    handle: Handle,
    was: u32,
}

/// What has to be done in the game, in this order.
pub enum Work {
    GetOut(*const u8),
    Freeze(Handle, bool),
    Paint(Handle, u32),
    /// The same parts on it as on the friend's.
    Fit(Handle, *const u8, Fit),
    Drive(*const u8, Car, Vec<*const u8>),
    /// The same for one that goes there by its own weight.
    Roll(Handle, *const u8, Car, Vec<*const u8>),
    /// These two go through each other in this step.
    Through(Handle, Handle),
    /// It hangs on our hook, with the friend in it.
    Pulled(Handle),
    /// What the game is to take it for, see `hook::made_for`.
    For(*const u8, u32),
    Sit(Handle, Handle, i8),
    /// Walks to the door and gets in.
    Enter(Handle, Handle, i8),
    /// The same, and whoever has the seat is dragged out, on any seat.
    Drag(Handle, Handle, i8),
    /// Stops trying to.
    LetBe(Handle),
    /// Nobody has to break into it, and nobody steals it.
    Unlock(Handle, *const u8),
    /// It stays where it is for so many seconds, or no longer.
    Halt(Handle, Option<u8>),
    /// The door of a seat: open or shut, and whether at once.
    Door(Handle, i8, bool, bool),
    /// As damaged as it was.
    Hurt(Handle, Hurt),
    Delete(Handle),
}

impl Work {
    /// # Safety
    /// In the frame it was made in, in place of the game's scripts step.
    pub unsafe fn run(self) {
        unsafe {
            match self {
                Work::GetOut(person) => hook::get_out(person),
                Work::Freeze(car, on) => hook::freeze(car, on),
                Work::Paint(car, preset) => hook::paint(car, preset),
                Work::Fit(car, vehicle, to) => {
                    hook::hook_fit::fit(car, vehicle, &to);
                }
                Work::Drive(vehicle, to, riders) => hook::drive(vehicle, &to, &riders),
                Work::Roll(car, vehicle, to, riders) => {
                    solid::drive(car, vehicle, &to, &riders, false)
                }
                Work::Through(one, other) => hook::pass_through(one, other),
                Work::Pulled(car) => solid::pulled(car),
                Work::For(vehicle, why) => {
                    hook::set_made_for(vehicle, why);
                }
                Work::Sit(who, car, seat) => hook::sit(who, car, seat),
                Work::Enter(who, car, seat) => hook::get_in(who, car, seat, seat == WHEEL),
                Work::Drag(who, car, seat) => hook::get_in(who, car, seat, true),
                Work::LetBe(who) => hook::let_be(who),
                Work::Unlock(car, vehicle) => hook::hook_locks::for_both(car, vehicle),
                Work::Halt(car, seconds) => {
                    /// Metres it may still roll: they come to it on foot, so
                    /// it is slow.
                    const ROLLS: f32 = 3.0;
                    hook::hook_locks::halt(car, seconds.map(|s| (ROLLS, s)));
                }
                Work::Door(car, seat, open, at_once) => hook::swing_door(car, seat, open, at_once),
                Work::Hurt(car, to) => {
                    if let Some(now) = hook::car_hurt(car) {
                        hook::set_car_hurt(car, &now, &to);
                    }
                }
                Work::Delete(car) => crate::with_street(|s| s.retire_car(car)),
            }
        }
    }
}

/// A person and what they sit in.
#[derive(Clone, Copy)]
pub struct Someone {
    pub person: *const u8,
    pub id: u32,
    pub handle: Handle,
}

/// We sit in the car the friend drives.
struct Rode {
    id: u32,
    seat: i8,
    since: Instant,
    /// When the key was pressed last while we sat.
    key: Option<Instant>,
    /// Where we are in the car, and since when.
    at: Option<([f32; 3], Instant)>,
    /// Where we sit in it.
    rest: Option<[f32; 3]>,
    climbs: bool,
    /// Off that place since.
    off: Option<Instant>,
}

/// Our place as the car sees it.
///
/// # Safety
/// Both are of this frame.
unsafe fn inside_of(car: *const u8, who: *const u8) -> [f32; 3] {
    let (us, car) = unsafe { (hook::matrix(who), hook::matrix(car)) };
    let (us, from) = (place_of(&us), place_of(&car));
    [0, 1, 2].map(|i| (0..3).map(|k| (us[k] - from[k]) * car[i][k]).sum())
}

impl Rode {
    fn new(id: u32, seat: i8, now: Instant) -> Self {
        Self {
            id,
            seat,
            since: now,
            key: None,
            at: None,
            rest: None,
            climbs: false,
            off: None,
        }
    }

    /// `at`: our place as the car sees it. The game leaves us on the seat until
    /// we stand beside the car. Says how far off it we are when that changed.
    fn moves(&mut self, at: [f32; 3], slow: bool, now: Instant) -> Option<f32> {
        let off = |b: [f32; 3]| apart(at, b).hypot(at[2] - b[2]);
        let known = self.at.filter(|a| off(a.0) <= STEADY);
        let (from, since) = *self.at.insert(known.unwrap_or((at, now)));
        let stays = if self.rest.is_some() { ANEW } else { RESTED };
        if now - since >= stays {
            self.rest = Some(from);
        }
        let far = off(self.rest?);
        let climbs = if self.climbs {
            self.off = None;
            far > ON_SEAT
        } else if slow && far > OFF_SEAT {
            // Our place and the car's can be of different frames for one.
            now - *self.off.get_or_insert(now) >= SURELY
        } else {
            self.off = None;
            false
        };
        (std::mem::replace(&mut self.climbs, climbs) != climbs).then_some(far)
    }
}

#[derive(Default)]
pub struct Garage {
    list: Vec<Known>,
    /// The oldest first; only the host has any.
    left: Vec<Left>,
    /// The car we drove last, unless the friend took it over.
    drove: Option<u32>,
    ordered: Option<(u32, Instant)>,
    /// A model this game would not make.
    refused: Option<(u64, Instant)>,
    number: u32,
    looks: Looks,
    moved_seat: Option<Instant>,
    /// Where the friend's body sits, and how often it left by itself.
    keeps: Option<(Rode, u32)>,
    /// The seat the friend had last, their car then, and a door of ours that
    /// is to be shut.
    had: Option<(Seat, Handle)>,
    shuts: Option<(Handle, i8, Instant)>,
    /// Ride along with the friend, asked for by the player.
    pub ride: bool,
    threatened: Option<(u32, Instant)>,
    /// What hangs on our car, and what of this game hangs on the friend's.
    tows: Option<u32>,
    hung: Option<u32>,
    kept: Vec<Kept>,
    /// What we drive, since when, and whether the log has it.
    wheel: Option<(u32, Instant, bool)>,
    /// The car of the street we are getting into, since when, and when that was
    /// last seen.
    jack: Option<(u32, Instant, Instant, i8)>,
    /// What the friend's car has on its hook in their game, and what hangs on
    /// it here through us, with how often that was tried.
    pub their_hook: Option<(u32, u32, Instant)>,
    hooked: Option<(u32, u32)>,
    hook_tries: u32,
    hook_asked: Option<Instant>,
    /// When ours was last told.
    hook_told: Option<Instant>,
    /// How far that one got: asked, asked once more, let be.
    jack_tries: u8,
    entry: Entry,
    /// Take the friend's car, asked for by the player.
    pub take: bool,
    /// The one we take, until the friend is out of it.
    taking: Option<(u32, Instant)>,
    /// The friend takes this one from us.
    pub robbed: Option<u32>,
    /// We are on the way into the friend's car.
    getting: Option<Getting>,
    /// The key was pressed beside the car the friend drives.
    tried: Option<(u32, Instant)>,
    key_down: bool,
    rode: Option<Rode>,
    /// The friend is on the way into ours, and what they said last about it.
    their_getting: Option<Getting>,
    /// The friend's car and where it is over there.
    their_car: Option<(u32, [f32; 3])>,
    /// Cars one of the two sat in: open for both.
    used: Vec<u32>,
    fits: Fits,
    /// One of the host's street stands still until the friend is in.
    halted: Option<(u32, Instant)>,
    pub heard: Option<(u32, i8)>,
    pace: Pace,
}

// SAFETY: the pointers are looked up again in every frame, and used only there.
unsafe impl Send for Garage {}

#[derive(Default)]
pub struct Shared {
    pub car: Option<Car>,
    pub trailer: Option<Car>,
    pub aim: Option<u32>,
    pub seat: Option<Seat>,
    /// We climb out of the friend's car. With a seat their game would hold our
    /// body on it all the way.
    pub climbs: bool,
    /// The friend's car hardly moves.
    pub slow: bool,
    /// `car` in this game, and the one the friend moves; null for none.
    pub ours: usize,
    pub theirs: usize,
    /// The friend's body is in a car or on the way into or out of one: it must
    /// not be put on its feet.
    pub seated: bool,
    /// This game moves the friend's body, its pose is not theirs for now.
    pub led: bool,
    /// Follow the guest's live motion until the engine accepts the entry task.
    pub follow_entry: bool,
    /// Let the host's engine control the stand-in during a street entry.
    pub street_entry: bool,
    /// The friend is to be told that we get into this car, or `NOT`.
    pub getting: Option<(u32, i8)>,
    /// The friend is to be told that we take this car.
    pub take: Option<u32>,
    /// What a shop fitted to one of the cars.
    pub fitted: Option<Fit>,
    pub work: Vec<Work>,
    pub news: Vec<String>,
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn again(since: &mut Option<Instant>) -> bool {
    let ready = since.is_none_or(|t| t.elapsed() >= AGAIN);
    if ready {
        *since = Some(Instant::now());
    }
    ready
}

impl Garage {
    /// Nothing of ours is in the world.
    pub fn is_empty(&self) -> bool {
        self.list.is_empty() && self.kept.is_empty() && self.ordered.is_none()
    }

    /// The cars of the two players, for the street.
    pub fn cars(&self) -> Vec<(u32, Handle, *const u8)> {
        let cars = self.list.iter().filter(|k| !k.vehicle.is_null());
        cars.map(|k| (k.id, k.handle, k.vehicle)).collect()
    }

    /// The same with whether they are copies.
    pub fn boots(&self) -> Vec<(u32, Handle, *const u8, bool)> {
        let cars = self.list.iter().filter(|k| !k.vehicle.is_null());
        cars.map(|k| (k.id, k.handle, k.vehicle, k.copy)).collect()
    }

    pub fn id_of(&self, vehicle: *const u8) -> Option<u32> {
        self.list
            .iter()
            .find(|k| k.vehicle == vehicle)
            .map(|k| k.id)
    }

    pub fn is_copy(&self, vehicle: *const u8) -> bool {
        self.list.iter().any(|k| k.copy && k.vehicle == vehicle)
    }

    /// A car the guest parked, which counts as one of the street.
    pub fn is_left(&self, id: u32) -> bool {
        self.left.iter().any(|l| l.car.id == id)
    }

    /// The host's side: remembers what the guest drives, and has the cars they
    /// left made again where this game took them away.
    unsafe fn keep_left(
        &mut self,
        theirs: Option<Car>,
        here: Option<[f32; 3]>,
        street: &mut Street,
        out: &mut Shared,
    ) {
        let near = |place, most| here.is_some_and(|h| apart(h, place) <= most);
        let mut left = std::mem::take(&mut self.left);
        if let Some(car) = theirs {
            left.retain(|l| l.car.id != car.id);
            left.push(Left {
                car,
                here: false,
                over: car.hurt.wrecked,
            });
        }
        let mut wanted = None;
        for l in left
            .iter_mut()
            .filter(|l| theirs.is_none_or(|t| t.id != l.car.id))
        {
            let known = self.by_id(l.car.id).map(|k| (k.handle, k.vehicle));
            let there = known
                .or_else(|| unsafe { street.find(true, l.car.id) })
                // The game gives numbers of cars that are gone to new ones.
                .filter(|t| unsafe { hook::entity_model(t.1) } == l.car.model);
            if let Some((handle, vehicle)) = there {
                let matrix = unsafe { hook::matrix(vehicle) };
                l.here = true;
                l.car.place = place_of(&matrix);
                l.car.turn = turn_of(&matrix);
                l.car.look = unsafe { hook::look(vehicle) };
                l.car.hurt = self
                    .looks
                    .at(l.car.id, SELDOM, || unsafe { hook::car_hurt(handle) });
                l.over = l.car.hurt.wrecked;
            } else if std::mem::take(&mut l.here) && near(l.car.place, TAKEN) {
                l.over = true;
                out.news.push("a car the friend left is gone".into());
            } else if !l.over && near(l.car.place, COMES) {
                wanted = Some(l);
            }
        }
        // The one thing that is ordered at a time is the friend's own car first.
        if let Some(l) = wanted.filter(|_| self.ordered.is_none()) {
            if crate::crowd::is_car(l.car.id) {
                l.car.id = self.new_number(true);
            }
            unsafe { self.order(true, Some(l.car), street, out) };
        }
        left.retain(|l| !l.over);
        let many = left.len().saturating_sub(LEFT);
        left.drain(..many);
        self.left = left;
    }

    fn by_id(&self, id: u32) -> Option<&Known> {
        self.list.iter().find(|k| k.id == id)
    }

    /// For cars of the guest's own game. Numbers of the two sides never meet,
    /// nor those of an earlier start: the host's say it is a car, these a kind
    /// that does not exist.
    fn new_number(&mut self, host: bool) -> u32 {
        if self.number == 0 {
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_secs() as u32);
            self.number = time << 5 | u32::from(host);
        }
        self.number = self.number.wrapping_add(2);
        self.number & 0x1_FFFF | 0x3E_0000 | (self.number >> 17 & 0x3FF) << 22
    }

    /// The car of someone and their seat, once they sit.
    unsafe fn sits(&self, who: Someone) -> Option<(*const u8, i8)> {
        let vehicle = unsafe { hook::vehicle_of(who.id) };
        if vehicle.is_null() {
            return None;
        }
        let seat = unsafe { hook::seat_of(who.person) };
        let seat = i8::try_from(seat).ok().filter(|s| *s >= WHEEL)?;
        Some((vehicle, seat))
    }

    /// One frame. `friend` is `None` when the mod is off or nobody is there.
    ///
    /// # Safety
    /// In place of the game's scripts step, with people of this frame.
    pub unsafe fn step(
        &mut self,
        host: bool,
        me: Option<Someone>,
        body: Option<Someone>,
        friend: Option<&Player>,
        sight: f32,
        street: &mut Street,
    ) -> Shared {
        let mut out = Shared::default();
        unsafe { street.refresh() };
        let theirs = friend.and_then(|f| f.car);
        self.their_car = theirs.map(|c| (c.id, c.place));
        if !host && me.is_some() && friend.is_some() {
            let at = unsafe { hook::aimed_person() };
            out.aim = street.aim_id(at).or_else(|| crate::common::instead_of(at));
            if out.aim.is_none()
                && let Some(me) = me
            {
                // So that the host's player does not take them away.
                out.aim = street.ours_id(unsafe { hook::fist_target(me.handle) });
            }
        }
        if host
            && let Some(id) = friend.and_then(|f| f.aim)
            && let Some(source) = body
            && crate::crowd::is_person(id)
            && id != source.id
            && me.is_some_and(|m| m.id != id)
            // There they see it for themselves.
            && !street.is_lent(id)
            && self.threatened.is_none_or(|(last, time)| {
                time.elapsed()
                    >= if last == id {
                        Duration::from_secs(5)
                    } else {
                        Duration::from_millis(350)
                    }
            })
        {
            self.threatened = Some((id, Instant::now()));
            unsafe {
                let target = hook::by_number(id);
                if !target.is_null()
                    && !hook::is_player(id)
                    && !hook::dead(target)
                    && crate::skeleton::apart(
                        place_of(&hook::matrix(target)),
                        place_of(&hook::matrix(source.person)),
                    ) < 18.
                    // Clerks put up their hands, see `common`.
                    && !hook::hook_world::serves(target)
                    // Nobody of the mission itself: its script would not know.
                    && (!hook::mission_runs()
                        || hook::by_chance(target) && !hook::manner(hook::handle(target)).kept)
                {
                    let sent = hook::intimidate(hook::handle(target), source.handle);
                    crate::notice::event(
                        id,
                        "intimidate",
                        if sent {
                            "task-requested"
                        } else {
                            "mission-entity-los-or-surrender"
                        },
                    );
                } else {
                    crate::notice::event(
                        id,
                        "intimidate",
                        "target-distance-clerk-or-script-filter",
                    );
                }
            }
        }
        for (id, handle) in hook::made() {
            self.ordered.take_if(|o| o.0 == id);
            let left = self.left.iter().find(|l| l.car.id == id && !l.over);
            let left = left.filter(|_| friend.is_some()).map(|l| l.car.hurt);
            let drives = theirs.is_some_and(|c| c.id == id);
            if (drives || left.is_some()) && self.by_id(id).is_none() {
                if drives {
                    out.news.push("the friend's car is here".into());
                } else {
                    out.news.push("a car the friend left is back".into());
                    out.work.extend(left.map(|to| Work::Hurt(handle, to)));
                }
                self.list.push(Known {
                    id,
                    handle,
                    vehicle: std::ptr::null(),
                    copy: true,
                    frozen: false,
                    preset: None,
                });
            } else {
                out.work.push(Work::Delete(handle));
            }
        }
        for known in &mut self.list {
            known.vehicle = unsafe { hook::vehicle(known.handle) };
        }
        let drives = theirs.map(|c| c.id);
        let kept = &self.kept;
        self.list.retain(|k| {
            let there = !k.vehicle.is_null();
            if !there && drives == Some(k.id) {
                out.news.push(format!(
                    "the game took the friend's car away, it counts {} cars; {}",
                    hook::cars_counted(),
                    match (k.copy, kept.iter().any(|c| c.id == k.id)) {
                        (true, _) => "it was made here",
                        (_, true) => "it was kept for them",
                        _ => "it was one of the street",
                    }
                ));
            }
            there
        });

        let their_seat = friend.and_then(|f| f.seat);
        let mine = me.and_then(|m| unsafe { self.sits(m) });
        let mut wrong_wheel = false;
        if let Some((vehicle, seat)) = mine.filter(|_| friend.is_some()) {
            let id = match self.list.iter().find(|k| k.vehicle == vehicle) {
                Some(k) => Some(k.id),
                // The host tells where it is: nothing to say about it.
                None if !host && seat != WHEEL => unsafe { street.id_of(host, vehicle) },
                None => None,
            };
            let id = match id {
                Some(id) => id,
                None => {
                    let known = unsafe { street.id_of(host, vehicle) };
                    let id = known.unwrap_or_else(|| self.new_number(host));
                    let copy = !host && known.is_some();
                    if copy {
                        street.give(id);
                    }
                    self.list.push(Known {
                        id,
                        handle: unsafe { hook::handle(vehicle) },
                        vehicle,
                        copy,
                        frozen: copy,
                        preset: None,
                    });
                    id
                }
            };
            // The game can seat us before its entry task is visible. Never
            // advertise a takeover of the friend's occupied wheel in that gap.
            wrong_wheel = seat == WHEEL
                && their_seat == Some((id, WHEEL))
                && !self.wheel.is_some_and(|w| w.0 == id)
                && !self
                    .getting
                    .as_ref()
                    .is_some_and(|g| g.id == id && g.seat == WHEEL)
                && !self.taking.is_some_and(|t| t.0 == id);
            if !wrong_wheel {
                out.seat = Some((id, seat));
            }
            if seat == WHEEL && !wrong_wheel {
                self.drove = Some(id);
                let since = self.wheel.filter(|w| w.0 == id).map(|w| w.1);
                let since = since.unwrap_or_else(Instant::now);
                // Said when it is let go of, some steps after we got in.
                if self.wheel.is_none_or(|w| w.0 != id || !w.2) {
                    let say = since.elapsed() > Duration::from_secs(1);
                    self.wheel = Some((id, since, say));
                    if say {
                        let what = unsafe { hook::machine(vehicle) };
                        out.news.push(format!("we drive {id:x}: {what}"));
                    }
                }
            }
        }
        for (id, _) in [out.seat, their_seat].into_iter().flatten() {
            if !self.used.contains(&id) {
                self.used.push(id);
                if self.used.len() > MOST_USED {
                    self.used.remove(0);
                }
            }
        }
        // A driver of the host's street who is dragged out is not put back, and
        // the host's game does the same with the real one. The host tells too:
        // without it the friend saw nothing of the way in, and the driver only
        // disappeared.
        let free = self.getting.is_none() && self.taking.is_none();
        let target = me
            .filter(|_| friend.is_some() && mine.is_none() && free)
            .and_then(|m| unsafe {
                let v = hook::entering(m.handle);
                if v.is_null() {
                    return None;
                }
                let id = self.id_of(v).or_else(|| street.id_of(host, v))?;
                let ahead = i8::try_from(hook::seat_ahead(m.handle)).unwrap_or(WHEEL);
                let pulling = hook::jacking(m.handle);
                if pulling {
                    street.grabbed = Some(id);
                }
                let seat = if pulling || street.grabbed == Some(id) || !(0..16).contains(&ahead) {
                    WHEEL
                } else {
                    ahead
                };
                let place = |at| place_of(&hook::matrix(at));
                (their_seat != Some((id, WHEEL)) && apart(place(m.person), place(v)) < WALKS)
                    .then_some((id, v, m.handle, seat))
            });
        let now = Instant::now();
        if let Some((id, v, who, seat)) = target {
            if self.jack.is_none_or(|j| j.0 != id || j.3 != seat) {
                self.jack = Some((id, now, now, seat));
                self.jack_tries = 1;
                if self.was_used(id) {
                    let car = unsafe { hook::handle(v) };
                    out.work.push(Work::Unlock(car, v));
                }
                out.getting = Some((id, seat));
                out.news
                    .push(format!("getting into {id:x} of the street, seat {seat}"));
            }
            street.reserved = (seat == WHEEL).then_some(id);
            if let Some((_, since, seen, _)) = &mut self.jack {
                *seen = now;
                let long = now - *since;
                // Never put on the seat: that would skip the way in, and the
                // driver would be gone without being dragged out.
                if host {
                    // Real people and cars: the game gets it done by itself.
                } else if self.jack_tries == 1 && long >= HANGS && !unsafe { hook::jacking(who) } {
                    self.jack_tries = 2;
                    out.work
                        .push(Work::Enter(who, unsafe { hook::handle(v) }, seat));
                    out.getting = Some((id, seat));
                    out.news.push(format!(
                        "steal: it hangs, seat {seat} of {id:x}, asked once more"
                    ));
                } else if self.jack_tries < 3
                    && (long >= LONGEST || long >= GIVES_UP && !unsafe { hook::jacking(who) })
                {
                    self.jack_tries = 3;
                    out.work.push(Work::LetBe(who));
                    out.news.push(format!(
                        "steal: NOT DONE: it hung, seat {seat} of {id:x}, let be"
                    ));
                }
            }
        } else if let Some((id, since, seen, seat)) = self.jack {
            let long = (now - since).as_secs_f32();
            // The engine can clear the approach target during the actual grab.
            let pulling = seat == WHEEL
                && now - since < LONGEST
                && me.is_some_and(|m| unsafe { hook::jacking(m.handle) });
            if pulling {
                street.grabbed = Some(id);
                self.jack = Some((id, since, now, seat));
            }
            let grace = if street.grabbed == Some(id) {
                SITS
            } else {
                STOPS
            };
            if out.seat == Some((id, seat)) {
                out.news
                    .push(format!("{id:x} of the street is ours after {long:.1} s"));
                (self.jack, street.reserved) = (None, None);
            } else if friend.is_none() || (!pulling && now - seen >= grace) {
                out.getting = Some((id, NOT));
                out.news
                    .push(format!("left {id:x} alone after {long:.1} s"));
                (self.jack, street.reserved) = (None, None);
            }
        }
        if street.grabbed != street.reserved {
            street.grabbed = None;
        }
        let at_wheel = out.seat.filter(|s| s.1 == WHEEL).map(|s| s.0);
        self.wheel.take_if(|_| at_wheel.is_none());
        // Player and crowd snapshots arrive independently. Never let a
        // stale street pose reclaim the other player's seat.
        street.remote_seat = their_seat;
        if let Some((id, WHEEL)) = their_seat
            && at_wheel != Some(id)
        {
            self.drove.take_if(|d| *d == id);
        }

        let here = me.map(|m| place_of(&unsafe { hook::matrix(m.person) }));
        let near = |place, most| here.is_some_and(|h| apart(h, place) <= most);
        unsafe {
            self.order(
                host,
                theirs.filter(|c| near(c.place, sight)),
                street,
                &mut out,
            )
        };
        if host && friend.is_some() {
            unsafe { self.keep_left(theirs, here, street, &mut out) };
        } else {
            self.left.iter_mut().for_each(|l| l.here = false);
        }

        // The friend's body, before any car goes away under it.
        let sits = body.and_then(|b| unsafe { self.sits(b) });
        let inside = body.is_some_and(|b| !unsafe { hook::vehicle_of(b.id) }.is_null());
        let wanted = their_seat.and_then(|(id, seat)| match self.by_id(id) {
            Some(k) => Some((k.vehicle, k.handle, seat)),
            None => unsafe { street.find(host, id) }.map(|(h, v)| (v, h, seat)),
        });
        let shown = friend.is_some_and(|f| near(f.place, sight));
        let pace = theirs.map_or(0.0, |c| self.pace.step(c.id, c.place, Instant::now()));
        out.slow = pace < SLOW;
        self.entry
            .step(their_seat, body.filter(|_| shown).map(|b| b.id), now);
        if friend.is_none() {
            self.heard = None;
            self.their_getting = None;
        }
        unsafe {
            self.their_way(
                host,
                me,
                body.filter(|_| shown),
                their_seat,
                sits,
                at_wheel,
                street,
                &mut out,
            )
        };
        // The doors of a car somebody gets into move by themselves here.
        let ways = [
            self.jack.map(|j| j.0),
            self.getting.as_ref().map(|g| g.id),
            self.their_getting.as_ref().map(|g| g.id),
        ];
        street.opens(ways.into_iter().flatten());
        // Whoever drives the car the friend gets into is dragged out here too.
        let taken = self
            .their_getting
            .as_ref()
            .filter(|g| g.seat == WHEEL)
            .map(|g| g.id);
        let pulls = body.is_some_and(|b| unsafe { hook::jacking(b.handle) });
        street.friend_grabs = taken.filter(|id| pulls || street.friend_grabs == Some(*id));
        street.friend_takes = taken;
        // Dragged out by us.
        let dragged = self
            .getting
            .as_ref()
            .is_some_and(|g| g.seat == WHEEL && (inside || their_seat == Some((g.id, WHEEL))));
        if dragged {
            (out.led, out.seated) = (true, true);
        }
        // They got out: their game tells nothing more of the car's door.
        let had = their_seat.zip(wanted.map(|w| w.1));
        if their_seat.is_none()
            && let Some((seat, car)) = self.had.take()
            && friend.is_some_and(|f| near(f.place, sight))
            && pace < SLOW
            && let Some(vehicle) = self.by_id(seat.0).map(|k| k.vehicle)
            && here.is_some()
            && !unsafe { hook::door_bones(vehicle) }.is_empty()
        {
            // From the wheel their game has shown it open already.
            out.work
                .push(Work::Door(car, seat.1, true, seat.1 == WHEEL));
            out.news.push(format!(
                "door: the friend got out of seat {} of {:x}, opened here",
                seat.1, seat.0
            ));
            self.shuts = Some((car, seat.1, now + SWINGS));
        }
        if had.is_some() {
            self.had = had;
        }
        if let Some((car, seat, _)) = self.shuts.take_if(|s| now >= s.2) {
            out.work.push(Work::Door(car, seat, false, false));
        }
        let replaying = self
            .their_getting
            .as_ref()
            .filter(|g| g.street)
            .map(|g| g.id);
        out.street_entry = replaying.is_some();
        if let Some(body) = body.filter(|_| shown && !out.led && replaying.is_none()) {
            match wanted {
                Some((vehicle, car, seat)) => {
                    out.seated = true;
                    let taken = mine == Some((vehicle, seat));
                    let place = |at| place_of(&unsafe { hook::matrix(at) });
                    let away = apart(place(body.person), place(vehicle));
                    let gone = away > DRIVES_OFF || pace >= SLOW;
                    if sits == Some((vehicle, seat)) {
                        // From here on it only goes back to where it was.
                        self.entry.put = true;
                        // The game may have it climb out: they did not.
                        let id = their_seat.map_or(0, |s| s.0);
                        let known = self.keeps.take();
                        let known = known.filter(|k| (k.0.id, k.0.seat) == (id, seat));
                        let (mut rode, mut times) =
                            known.unwrap_or_else(|| (Rode::new(id, seat, now), 0));
                        let at = unsafe { inside_of(vehicle, body.person) };
                        let far = rode.moves(at, pace < SLOW, now);
                        if rode.climbs && self.moved_seat.is_none_or(|t| now - t >= BACK) {
                            self.moved_seat = Some(now);
                            times += 1;
                            out.work.push(Work::GetOut(body.person));
                            out.work.push(Work::Sit(body.handle, car, seat));
                            out.work.push(Work::Door(car, seat, false, true));
                            out.news.push(format!(
                                "body: the friend's left seat {seat} of {id:x} by itself, {:.2} m \
                                 off, they sit: put back, time {times}",
                                far.unwrap_or(0.0)
                            ));
                        }
                        self.keeps = Some((rode, times));
                    } else if !taken && !inside && !self.entry.put && !gone {
                        // We saw them on foot: their body gets in by itself or
                        // stays beside the car. Nobody is put out for it.
                        out.led = true;
                        if let Some((id, _)) = their_seat
                            && self.entry.next.is_none_or(|t| now >= t)
                        {
                            self.entry.next = Some(now + RESTS);
                            let mut going = Getting::new(id, seat, now);
                            going.sat = Some(now);
                            self.their_getting = Some(going);
                            out.work.push(unsafe {
                                body_enters(host, me, body, vehicle, car, seat, street)
                            });
                            out.news.push(format!(
                                "steal: the friend sits on seat {seat} of {id:x}, their body gets in"
                            ));
                        }
                    } else if !taken && again(&mut self.moved_seat) {
                        if !self.entry.put {
                            out.news.push(format!(
                                "steal: NOT DONE: put on seat {seat}, the car goes already, \
                                 {away:.1} m away, {pace:.1} m/s"
                            ));
                        }
                        // Whoever of the street has the seat loses it.
                        let riders = unsafe { street.riders(host, vehicle) };
                        out.work.extend(
                            riders
                                .into_iter()
                                .filter(|r| *r != body.person)
                                .filter(|r| me.is_none_or(|m| m.person != *r))
                                .filter(|r| unsafe { hook::seat_of(*r) } == i32::from(seat))
                                .map(Work::GetOut),
                        );
                        out.work.push(Work::Sit(body.handle, car, seat));
                    }
                }
                None if inside => {
                    out.seated = true;
                    if again(&mut self.moved_seat) {
                        out.work.push(Work::GetOut(body.person));
                    }
                }
                None => {}
            }
        } else if let Some(body) = body.filter(|_| !out.led && replaying.is_none())
            && sits.is_some_and(|s| self.list.iter().any(|k| k.copy && k.vehicle == s.0))
            && again(&mut self.moved_seat)
        {
            out.work.push(Work::GetOut(body.person));
        }

        // A normal entry, even with the key held down, means ride along.
        // Only the explicit Take command may ever ask for the friend's wheel.
        let automatic = !self.take
            && self.taking.is_none()
            && self.getting.is_none()
            && out.seat.is_none()
            && !wrong_wheel
            && matches!((me, wanted), (Some(m), Some((v, _, WHEEL))) if unsafe { hook::entering(m.handle) } == v);
        if automatic {
            self.ride = true;
        }
        unsafe {
            self.by_key(me, mine, wanted, friend, their_seat, pace, &mut out);
        }
        if wrong_wheel && let (Some(m), Some((_, car, _)), Some((id, _))) = (me, wanted, their_seat)
        {
            let preferred = self.getting.take().map_or(0, |g| g.seat);
            self.ride = false;
            out.work.push(Work::GetOut(m.person));
            if let Some(seat) = unsafe { hook::passenger_seat(car, WHEEL, preferred) } {
                out.work.push(Work::Sit(m.handle, car, seat));
                out.getting = Some((id, seat));
                out.news.push(format!(
                    "ride: corrected driver entry in {id:x}, passenger {seat}"
                ));
            } else {
                out.getting = Some((id, NOT));
                out.news
                    .push("ride: driver protected, no passenger seat".into());
            }
        }
        let walks = |vehicle: *const u8| {
            let there = place_of(&unsafe { hook::matrix(vehicle) });
            pace < SLOW && near(there, WALKS)
        };
        unsafe { self.our_way(host, me, mine, their_seat, street, &mut out) };
        let on_foot = out.seat.is_none() && self.getting.is_none() && !wrong_wheel;
        if std::mem::take(&mut self.take) {
            match (their_seat, wanted) {
                (Some((id, WHEEL)), Some((vehicle, car, _)))
                    if on_foot && self.taking.is_none() && walks(vehicle) =>
                {
                    self.get_in(me, id, car, WHEEL, &mut out);
                    out.news.push("dragging the friend out of the car".into());
                }
                (Some((id, WHEEL)), Some(_)) if out.seat.is_none() => {
                    self.taking = Some((id, Instant::now()));
                    out.take = Some(id);
                    out.news.push("taking the friend's car".into());
                }
                _ => out
                    .news
                    .push("there is no car to take from the friend".into()),
            }
        }
        if let (Some((id, since)), Some(me)) = (self.taking, me) {
            let car = match self.by_id(id) {
                Some(k) => Some((k.vehicle, k.handle)),
                None => unsafe { street.find(host, id) }.map(|(h, v)| (v, h)),
            };
            if their_seat == Some((id, WHEEL)) && since.elapsed() < TAKES {
                // Not out of it yet.
            } else if let Some((vehicle, car)) = car.filter(|_| their_seat != Some((id, WHEEL))) {
                self.taking = None;
                // Their body here may still be at the wheel.
                if let Some(body) = body
                    && sits == Some((vehicle, WHEEL))
                {
                    out.work.push(Work::GetOut(body.person));
                }
                out.work.push(Work::Sit(me.handle, car, WHEEL));
                out.news.push("the friend's car is ours".into());
            } else {
                self.taking = None;
                out.news.push("the friend's car could not be taken".into());
            }
        }
        if let Some(id) = self.robbed.take()
            && let Some(me) = me
            && at_wheel == Some(id)
        {
            out.work.push(Work::GetOut(me.person));
            out.news.push("the friend takes our car".into());
            // They are shown at the wheel as soon as they are.
            self.moved_seat = None;
        }
        if std::mem::take(&mut self.ride) && self.taking.is_none() && self.getting.is_none() {
            let news = match (me, their_seat, wanted) {
                (_, None, _) => "the friend is not in a car",
                (Some(who), Some((id, _)), Some((vehicle, car, theirs))) if on_foot => {
                    let preferred = if automatic {
                        i8::try_from(unsafe { hook::seat_ahead(who.handle) }).unwrap_or(0)
                    } else {
                        0
                    };
                    if let Some(seat) = unsafe { hook::passenger_seat(car, theirs, preferred) } {
                        out.news.push(format!("ride: passenger {seat} of {id:x}"));
                        if automatic && preferred == seat && !unsafe { hook::jacking(who.handle) } {
                            // Keep a valid door animation already running.
                            self.getting = Some(Getting::new(id, seat, Instant::now()));
                            out.getting = Some((id, seat));
                            "following passenger entry"
                        } else if automatic || walks(vehicle) {
                            if automatic {
                                out.work.push(Work::LetBe(who.handle));
                            }
                            self.get_in(me, id, car, seat, &mut out);
                            "getting in"
                        } else {
                            out.work.push(Work::Sit(who.handle, car, seat));
                            "riding along"
                        }
                    } else {
                        if automatic {
                            out.work.push(Work::LetBe(who.handle));
                        }
                        "no passenger seat is free"
                    }
                }
                (_, _, None) => "the friend's car is not here yet",
                _ => "you are in a car already",
            };
            out.news.push(news.into());
        }

        // What hangs on our car goes where that pulls it.
        let tows = at_wheel
            .and_then(|id| self.by_id(id))
            .map(|k| (k.id, k.handle, k.vehicle));
        let towed = tows.and_then(|(truck, handle, _)| {
            let towed = unsafe { hook::towed(handle) };
            if towed.is_null() {
                return None;
            }
            let id = match self.id_of(towed) {
                Some(id) => id,
                None => unsafe { street.id_of(host, towed) }?,
            };
            (id != truck).then_some((id, towed))
        });
        let now = towed.map(|t| t.0);
        unsafe { self.hooks(host, tows, now, street, &mut out) };
        if self.tows != now {
            let what = |id: u32| match theirs.is_some_and(|c| c.id == id) {
                true => format!("the friend's car {id:x}"),
                false => format!("car {id:x}"),
            };
            out.news.push(match (self.tows, now) {
                (_, Some(id)) => format!("we tow {} now", what(id)),
                (Some(id), None) => format!("we don't tow {} any more", what(id)),
                (None, None) => String::new(),
            });
            self.tows = now;
        }

        // Cars go where the friend has them, the others belong to the game.
        for known in &mut self.list {
            if theirs.is_some_and(|c| c.id == known.id) && now == Some(known.id) {
                known.frozen = false;
                out.theirs = known.vehicle as usize;
                out.work.push(Work::Pulled(known.handle));
                continue;
            }
            // The guest can already accelerate while the host is still pulling
            // the driver out. Leave the door and its occupants in native physics.
            let to = theirs.filter(|c| {
                replaying != Some(known.id)
                    && street.grabbed != Some(known.id)
                    && c.id == known.id
                    && at_wheel != Some(known.id)
                    && self.drove != Some(known.id)
                    && near(c.place, GONE)
            });
            // Nothing may be under one that is parked far from us.
            let alone = known.copy
                && self.left.iter().any(|l| l.car.id == known.id)
                && !near(place_of(&unsafe { hook::matrix(known.vehicle) }), LOOSE);
            // Close to us it is a real one, and hits what it hits.
            let solid = to
                .is_some_and(|c| unsafe { solid::may(known.vehicle, known.handle, here, c.place) });
            let holds = to.is_some() && !solid || alone;
            if known.frozen != holds {
                known.frozen = holds;
                out.work.push(Work::Freeze(known.handle, known.frozen));
            }
            if let Some(to) = to {
                out.theirs = known.vehicle as usize;
                let preset = to.look[PRESET];
                // On the real one only what changed since: their copy may have
                // been made before it was painted here.
                let was = known.preset.replace(preset);
                if was != Some(preset)
                    && (known.copy || was.is_some())
                    && preset != 0
                    && unsafe { hook::look(known.vehicle) }[PRESET] != preset
                {
                    out.work.push(Work::Paint(known.handle, preset));
                }
                let mut riders: Vec<*const u8> = [(me, mine), (body, sits)]
                    .into_iter()
                    .filter(|r| r.1.is_some_and(|s| s.0 == known.vehicle))
                    .filter_map(|r| r.0.map(|p| p.person))
                    .collect();
                for rider in unsafe { street.riders(host, known.vehicle) } {
                    if !riders.contains(&rider) {
                        riders.push(rider);
                    }
                }
                out.work.push(match solid {
                    true => Work::Roll(known.handle, known.vehicle, to, riders),
                    false => Work::Drive(known.vehicle, to, riders),
                });
            }
        }

        // What nobody uses any more.
        let drove = self.drove;
        let kept = &self.kept;
        let mut gone = Vec::new();
        self.list.retain(|k| {
            let occupied = [mine, sits].iter().flatten().any(|s| s.0 == k.vehicle);
            let used = friend.is_some() && drove == Some(k.id)
                || theirs.is_some_and(|c| c.id == k.id && near(c.place, GONE))
                || their_seat.is_some_and(|s| s.0 == k.id) && shown;
            if used || occupied {
                return true;
            }
            let place = place_of(&unsafe { hook::matrix(k.vehicle) });
            let stays = k.copy || kept.iter().any(|c| c.id == k.id);
            if host && stays && friend.is_some() {
                let parked = self.left.iter().any(|l| l.car.id == k.id);
                let by_them = friend.is_some_and(|f| apart(f.place, place) <= GONE);
                if parked && (by_them || near(place, GONE)) {
                    return true;
                }
            }
            // The host tells of the cars both know. One of the guest's own stays
            // as it is until then.
            let own = !host && !k.copy;
            if (k.copy || own)
                && street.take_back(k.id, k.handle, k.vehicle, unsafe { hook::model(k.handle) })
            {
                return false;
            }
            if k.copy {
                gone.push(Work::Delete(k.handle));
            }
            own && friend.is_some()
        });
        out.work.extend(gone);

        let looks = &mut self.looks;
        let driven = |k: &&Known| drove == Some(k.id);
        out.car = self.list.iter().find(driven).map(|k| {
            let matrix = unsafe { hook::matrix(k.vehicle) };
            out.ours = k.vehicle as usize;
            Car {
                id: k.id,
                model: unsafe { hook::model(k.handle) },
                place: place_of(&matrix),
                turn: turn_of(&matrix),
                look: unsafe { hook::look(k.vehicle) },
                hurt: looks.at(k.id, LOOK, || unsafe { hook::car_hurt(k.handle) }),
                // One of us drives or drove it: open for both.
                lamps: Lamps {
                    locks: 0,
                    ..unsafe { hook::lamps(k.vehicle) }
                },
            }
        });
        // Without the car the other side could do nothing with a seat in it.
        out.car.take_if(|c| c.model == 0);
        street.towed = now.filter(|_| !host);
        // The host's street tells of the host's own.
        if let Some((id, vehicle)) = towed
            && (!host || theirs.is_some_and(|c| c.id == id))
            && let Some(truck) = out.car.filter(|c| Some(c.id) == at_wheel)
        {
            let matrix = unsafe { hook::matrix(vehicle) };
            let model = unsafe { hook::model(hook::handle(vehicle)) };
            // Farther than the other side believes.
            if model != 0 && crate::skeleton::apart(truck.place, place_of(&matrix)) < TOWS {
                out.trailer = Some(Car {
                    id,
                    model,
                    place: place_of(&matrix),
                    turn: turn_of(&matrix),
                    ..truck
                });
            }
        }
        let pulls = theirs.filter(|c| their_seat == Some((c.id, WHEEL)) && out.theirs != 0);
        let told = friend.and_then(|p| p.trailer);
        let told = told.filter(|t| pulls.is_some_and(|truck| truck.id != t.id));
        // Two that pull each other: the host's word counts.
        let told = told.filter(|t| !(host && now == pulls.map(|p| p.id)) && now != Some(t.id));
        let hung = told.and_then(|t| unsafe { self.hangs(host, &t, street, here) });
        if self.hung != hung.as_ref().map(|h| h.0) {
            self.hung = hung.as_ref().map(|h| h.0);
            out.news.push(match (&hung, self.drove) {
                (Some((id, ..)), drove) if drove == Some(*id) => {
                    format!("the friend tows our car {id:x} now, it goes where they pull it")
                }
                (Some((id, ..)), _) => format!("the friend tows car {id:x} now"),
                _ => "the friend tows nothing of ours any more".into(),
            });
        }
        if let Some((_, car, works)) = hung {
            out.work.push(works);
            if let Some(truck) = self.list.iter().find(|k| k.vehicle as usize == out.theirs) {
                out.work.push(Work::Through(car, truck.handle));
            }
        }
        // At our own wheel it is safe, and ours.
        let uses = [
            (
                theirs.filter(|c| near(c.place, GONE)).map(|c| c.id),
                "drives",
            ),
            (their_seat.filter(|_| shown).map(|s| s.0), "rides in"),
            (self.hung, "tows"),
        ];
        let uses = uses.map(|(id, how)| (id.filter(|id| at_wheel != Some(*id)), how));
        unsafe { self.keep_cars(host, uses, at_wheel, street, &mut out) };
        match friend {
            Some(friend) => unsafe {
                self.fit(host, friend.fitted.as_ref(), at_wheel, street, &mut out);
            },
            None => self.fits.alone(),
        }
        out
    }

    /// Shop parts, both ways.
    unsafe fn fit(
        &mut self,
        host: bool,
        told: Option<&Fit>,
        at_wheel: Option<u32>,
        street: &Street,
        out: &mut Shared,
    ) {
        let here = |k: &Known| Here {
            id: k.id,
            handle: k.handle,
            vehicle: k.vehicle,
            copy: k.copy,
        };
        let there = self.list.iter().filter(|k| !k.vehicle.is_null());
        let cars: Vec<Here> = there.map(here).collect();
        // Before anything is asked for here: it is done after this.
        out.fitted = unsafe { self.fits.tell(at_wheel, &cars) };
        if let Some(told) = told {
            let known = cars.iter().find(|c| c.id == told.car).copied();
            let ours = known.or_else(|| {
                let (handle, vehicle) = unsafe { street.find(host, told.car) }?;
                (!vehicle.is_null()).then_some(Here {
                    id: told.car,
                    handle,
                    vehicle,
                    copy: !host,
                })
            });
            // After the ready-made paint, not in the same step.
            let paints = |c: &Here| {
                let mut work = out.work.iter();
                work.any(|w| matches!(w, Work::Paint(car, _) if *car == c.handle))
            };
            if let Some(ours) = ours.filter(|c| !paints(c))
                && self.fits.takes(told, &ours, at_wheel == Some(told.car))
            {
                let to = told.clone();
                out.work.push(Work::Fit(ours.handle, ours.vehicle, to));
            }
        }
    }

    /// Cars of the street which the friend uses, or left and may come back to:
    /// this game must not take them away.
    unsafe fn keep_cars(
        &mut self,
        host: bool,
        uses: [(Option<u32>, &str); 3],
        at_wheel: Option<u32>,
        street: &mut Street,
        out: &mut Shared,
    ) {
        let used = |id: u32| uses.iter().any(|u| u.0 == Some(id));
        let (list, left) = (&self.list, &self.left);
        self.kept.retain(|k| {
            let vehicle = unsafe { hook::vehicle(k.handle) };
            if vehicle.is_null() {
                out.news
                    .push(format!("car {:x} is gone though this game kept it", k.id));
                return false;
            }
            let parked = at_wheel != Some(k.id)
                && list.iter().any(|c| c.id == k.id)
                && left.iter().any(|l| l.car.id == k.id);
            if used(k.id) || parked {
                return true;
            }
            // Unless a script of the game has it by now.
            if unsafe { hook::made_for(vehicle) } == (hook::A_SCRIPTS, false) {
                out.work.push(Work::For(vehicle, k.was));
            }
            out.news
                .push(format!("car {:x} is one of the street again", k.id));
            false
        });
        for (id, how) in uses {
            let Some(id) = id.filter(|id| self.kept.iter().all(|k| k.id != *id)) else {
                continue;
            };
            let Some((vehicle, handle)) = (unsafe { self.car_of(host, id, street) }) else {
                continue;
            };
            let (was, script) = unsafe { hook::made_for(vehicle) };
            if script || !(1..=5).contains(&was) || unsafe { hook::carriage(vehicle) }.is_some() {
                continue;
            }
            self.kept.push(Kept { id, handle, was });
            out.work.push(Work::For(vehicle, hook::A_SCRIPTS));
            out.news.push(format!(
                "car {id:x} of the street, which the friend {how}, is kept here (was {was})"
            ));
        }
    }

    /// What hangs on a hook in one game hangs on it in the other: with only
    /// the places of both told, the hook dangled beside the car.
    unsafe fn hooks(
        &mut self,
        host: bool,
        ours: Option<(u32, Handle, *const u8)>,
        tows: Option<u32>,
        street: &mut Street,
        out: &mut Shared,
    ) {
        const TELLS: Duration = Duration::from_secs(2);
        const SILENT: Duration = Duration::from_secs(6);
        const TRIES: u32 = 8;
        let now = Instant::now();
        if let Some((truck, _, vehicle)) = ours
            && (self.tows != tows
                || tows.is_some() && self.hook_told.is_none_or(|t| now - t >= TELLS))
            && unsafe { hook::has_hook(vehicle) }
            && let Some(link) = crate::LINK.get()
        {
            self.hook_told = Some(now);
            link.tell(&crate::fight::Event::Hook(truck, tows.unwrap_or(0)));
        }
        self.their_hook.take_if(|t| now - t.2 >= SILENT);
        let wanted = self
            .their_hook
            .filter(|t| t.1 != 0 && ours.is_none_or(|o| o.0 != t.0))
            .map(|t| (t.0, t.1));
        if let Some((truck, car)) = self.hooked.filter(|h| wanted != Some(*h)) {
            self.hooked = None;
            if let Some((vehicle, _)) = unsafe { self.car_of(host, truck, street) } {
                unsafe { hook::hook_off(vehicle) };
            }
            out.news
                .push(format!("hook: {car:x} is off the friend's {truck:x} here"));
        }
        let Some((truck, car)) = wanted else {
            self.hook_tries = 0;
            return;
        };
        let both = unsafe {
            self.car_of(host, truck, street)
                .zip(self.car_of(host, car, street))
        };
        let Some(((vehicle, handle), (other, _))) = both else {
            return;
        };
        if unsafe { hook::towed(handle) } == other {
            self.hooked = Some((truck, car));
            return;
        }
        let place = |at| place_of(&unsafe { hook::matrix(at) });
        if self.hook_tries >= TRIES
            || apart(place(vehicle), place(other)) > TOWS
            || !unsafe { hook::has_hook(vehicle) }
            || !again(&mut self.hook_asked)
        {
            return;
        }
        self.hook_tries += 1;
        let answer = unsafe { hook::hook_on(vehicle, other) };
        if answer == 0 {
            self.hooked = Some((truck, car));
        }
        out.news.push(match answer {
            0 => format!("hook: {car:x} hangs on the friend's {truck:x} here too"),
            why => format!(
                "hook: NOT DONE: {car:x} does not go on the friend's {truck:x}, reason {why:x}, \
                 try {}",
                self.hook_tries
            ),
        });
    }

    /// What the friend has on the hook, in this game: ours to put there.
    unsafe fn hangs(
        &self,
        host: bool,
        to: &Car,
        street: &Street,
        here: Option<[f32; 3]>,
    ) -> Option<(u32, Handle, Work)> {
        let ours = self.drove == Some(to.id);
        let (handle, vehicle) = match self.by_id(to.id) {
            Some(k) if ours || host && !k.frozen => (k.handle, k.vehicle),
            // The host's street has the others, and tells the guest.
            None if host => unsafe { street.find(true, to.id) }?,
            _ => return None,
        };
        unsafe {
            let from = place_of(&hook::matrix(vehicle));
            if hook::model(handle) != to.model || apart(from, to.place) > HUNG {
                return None;
            }
            let riders = street.riders(host, vehicle);
            // Somebody of the street who drives has a will of their own.
            if !ours && !riders.is_empty() {
                return None;
            }
            let work = match solid::may(vehicle, handle, here, to.place) {
                true => Work::Roll(handle, vehicle, *to, riders),
                false => Work::Drive(vehicle, *to, riders),
            };
            Some((to.id, handle, work))
        }
    }

    /// Whether we drove it last.
    pub(crate) fn was_used(&self, car: u32) -> bool {
        self.used.contains(&car)
    }

    pub fn is_ours(&self, car: u32) -> bool {
        self.drove == Some(car)
    }

    fn get_in(&mut self, me: Option<Someone>, id: u32, car: Handle, seat: i8, out: &mut Shared) {
        if let Some(me) = me {
            self.getting = Some(Getting::new(id, seat, Instant::now()));
            out.getting = Some((id, seat));
            out.work.push(Work::Enter(me.handle, car, seat));
        }
    }

    unsafe fn car_of(
        &self,
        host: bool,
        id: u32,
        street: &mut Street,
    ) -> Option<(*const u8, Handle)> {
        match self.by_id(id) {
            Some(k) => Some((k.vehicle, k.handle)),
            None => unsafe { street.find(host, id) }.map(|(h, v)| (v, h)),
        }
    }

    /// The game does not always go for a car the friend's body drives, and then
    /// nothing at all happened. So the key itself counts, and what became of it
    /// is in the log. Whoever is out of the seat stays out: put back while the
    /// game still walks them out, the game crashed.
    #[expect(clippy::too_many_arguments)]
    unsafe fn by_key(
        &mut self,
        me: Option<Someone>,
        mine: Option<(*const u8, i8)>,
        wanted: Option<(*const u8, Handle, i8)>,
        friend: Option<&Player>,
        their_seat: Option<Seat>,
        pace: f32,
        out: &mut Shared,
    ) {
        let now = Instant::now();
        let drives = their_seat.filter(|s| s.1 == WHEEL).map(|s| s.0);
        let (Some(me), Some(friend), Some(id)) = (me, friend, drives) else {
            (self.tried, self.rode, self.key_down) = (None, None, false);
            return;
        };
        let place = |at| place_of(&unsafe { hook::matrix(at) });
        let here = place(me.person);
        let there = wanted.map_or(friend.place, |w| place(w.0));
        let away = apart(here, there);
        let close = mine.is_none() && away <= REACH && (here[2] - there[2]).abs() <= LEVEL;
        let looks = close || self.rode.is_some() || self.tried.is_some();
        let down = looks && hook::enter_key() && crate::game_in_front() && !crate::talk_open();
        // Also when it is up: else only the first press ever counts.
        let press = !std::mem::replace(&mut self.key_down, down) && down;

        let rides = out.seat.filter(|s| s.1 > WHEEL && s.0 == id);
        if let Some((id, seat)) = rides {
            self.tried = None;
            let rode = self.rode.take().filter(|r| r.id == id);
            let mut rode = rode.unwrap_or_else(|| {
                out.news
                    .push(format!("ride: we sit on seat {seat} of {id:x}"));
                Rode::new(id, seat, now)
            });
            rode.seat = seat;
            if let Some((car, _)) = mine {
                let at = unsafe { inside_of(car, me.person) };
                if let Some(far) = rode.moves(at, pace < SLOW, now) {
                    out.news.push(format!(
                        "ride: {far:.2} m off seat {seat} of {id:x}, the friend is told we climb \
                         out: {}",
                        rode.climbs
                    ));
                }
                out.climbs = rode.climbs;
            }
            if press {
                rode.key = Some(now);
            }
            self.rode = Some(rode);
            return;
        }
        if let Some(rode) = self.rode.take()
            && mine.is_none()
            && rode.id == id
        {
            let wish = rode.key.is_some_and(|t| now - t < KEY_LASTS);
            let dead = unsafe { hook::dead(me.person) };
            out.news.push(format!(
                "ride: out of seat {} of {id:x} after {:.1} s, key {wish}, dead {dead}, \
                 {away:.1} m from it, {pace:.1} m/s",
                rode.seat,
                (now - rode.since).as_secs_f32()
            ));
        }

        let busy = self.getting.is_some() || self.taking.is_some() || self.take || self.ride;
        if busy || mine.is_some() {
            if self.tried.take().is_some() {
                out.news.push("ride: the game went for it itself".into());
            }
            return;
        }
        if press && close {
            self.tried = Some((id, now));
            out.news.push(format!(
                "ride: key beside {id:x}, {away:.1} m, {pace:.1} m/s, the car is here: {}",
                wanted.is_some()
            ));
        }
        // Another car they mean, or one that is not here or goes, stays alone.
        let Some((asked, since)) = self.tried else {
            return;
        };
        if now - since < OWN_WAY {
            return;
        }
        self.tried = None;
        let target = unsafe { hook::entering(me.handle) };
        let why = match wanted {
            _ if asked != id => "the friend is in another car",
            None => "the friend's car is not here",
            Some((vehicle, ..)) if !target.is_null() && target != vehicle => {
                "we go for another car"
            }
            Some(_) if pace >= SLOW => "it drives",
            Some(_) if away > WALKS => "we are too far off",
            Some(_) => {
                self.ride = true;
                out.news
                    .push("ride: the game did not start, we ask for a seat".into());
                return;
            }
        };
        out.news.push(format!("ride: NOT DONE: {why}"));
    }

    /// We get into the friend's car.
    unsafe fn our_way(
        &mut self,
        host: bool,
        me: Option<Someone>,
        mine: Option<(*const u8, i8)>,
        their_seat: Option<Seat>,
        street: &mut Street,
        out: &mut Shared,
    ) {
        let Some(mut going) = self.getting.take() else {
            return;
        };
        let car = unsafe { self.car_of(host, going.id, street) };
        let (Some(me), Some((vehicle, car))) = (me, car) else {
            out.getting = Some((going.id, NOT));
            return;
        };
        if mine.is_some() {
            if mine.is_some_and(|m| m.0 != vehicle) {
                out.getting = Some((going.id, NOT));
            }
            return;
        }
        let target = unsafe { hook::entering(me.handle) };
        let entering = target == vehicle;
        if going.seat != WHEEL {
            let changed = !target.is_null() && !entering;
            let away = unsafe {
                apart(
                    place_of(&hook::matrix(me.person)),
                    place_of(&hook::matrix(vehicle)),
                )
            };
            if changed || away > WALKS || their_seat.is_none_or(|s| s.0 != going.id) {
                // Do not pull us back into a departed car or cancel a new task.
                if entering {
                    out.work.push(Work::LetBe(me.handle));
                }
                out.getting = Some((going.id, NOT));
                out.news
                    .push("ride: stopped, car or driver moved on".into());
                return;
            }
        }
        let now = Instant::now();
        let how = going.step(entering, unsafe { hook::jacking(me.handle) }, now);
        // Whoever only rides along never takes the car: the game may go for
        // the driver all the same, or give up at the door.
        let drags = going.seat != WHEEL
            && entering
            && unsafe {
                hook::jacking(me.handle)
                    || now - going.since >= TURNS && hook::seat_ahead(me.handle) == i32::from(WHEEL)
            };
        let gave_up = going.seat != WHEEL && how == How::Stopped && !hook::walks_off();
        if drags || gave_up || going.seat != WHEEL && how == How::Failed {
            out.work.push(Work::LetBe(me.handle));
            let reserved = their_seat.map_or(WHEEL, |s| s.1);
            let Some(seat) = (unsafe { hook::passenger_seat(car, reserved, going.seat) }) else {
                out.getting = Some((going.id, NOT));
                out.news.push("ride: no passenger seat left".into());
                return;
            };
            if seat != going.seat {
                out.getting = Some((going.id, seat));
                going.seat = seat;
            }
            out.work.push(Work::Sit(me.handle, car, seat));
            let why = if drags {
                "it went for the driver"
            } else {
                "it gave up"
            };
            let long = (now - going.since).as_secs_f32();
            out.news.push(format!(
                "put on seat {}: {why} after {long:.1} s",
                going.seat
            ));
        } else if how == How::Goes {
            self.getting = Some(going);
        } else if going.seat == WHEEL {
            // Without being dragged out, then: they put themselves out.
            out.getting = Some((going.id, NOT));
            self.taking = Some((going.id, Instant::now()));
            out.take = Some(going.id);
            out.news.push("taking the friend's car at once".into());
        } else {
            out.getting = Some((going.id, NOT));
            out.news.push("not getting in after all".into());
        }
    }

    /// The friend gets into a car of ours: their body does the same here.
    #[expect(clippy::too_many_arguments)]
    unsafe fn their_way(
        &mut self,
        host: bool,
        me: Option<Someone>,
        body: Option<Someone>,
        their_seat: Option<Seat>,
        sits: Option<(*const u8, i8)>,
        at_wheel: Option<u32>,
        street: &mut Street,
        out: &mut Shared,
    ) {
        let now = Instant::now();
        // A street entry can arrive before the car or the stand-in. Keep the
        // ID only, and resolve both handles fresh on every frame.
        let street_driver = |id| crate::crowd::is_car(id) && at_wheel != Some(id);
        // One of us had it before: the friend has it open over there, and their
        // body must not stand at a locked door here.
        if let Some((id, WHEEL..)) = self.heard
            && self.was_used(id)
            && let Some((vehicle, car)) = unsafe { self.car_of(host, id, street) }
        {
            out.work.push(Work::Unlock(car, vehicle));
        }
        if let Some((id, WHEEL)) = self.heard
            && street_driver(id)
        {
            self.heard = None;
            if !self
                .their_getting
                .as_ref()
                .is_some_and(|g| g.street && g.id == id)
            {
                self.their_getting = Some(Getting::street(id, now));
                out.news
                    .push(format!("steal: street entry {id:x} requested"));
            }
        } else if let Some((id, seat)) = self.heard.take() {
            if seat == NOT && self.their_getting.as_ref().is_some_and(|g| g.street) {
                if self
                    .their_getting
                    .as_ref()
                    .is_some_and(|g| g.id == id && g.sat.is_none())
                {
                    self.their_getting = None;
                    if let Some(body) = body {
                        out.work.push(Work::LetBe(body.handle));
                    }
                }
            } else {
                self.their_getting = None;
                let car = unsafe { self.car_of(host, id, street) };
                if let (Some(body), Some((vehicle, car)), WHEEL..) = (body, car, seat) {
                    self.their_getting = Some(Getting::new(id, seat, now));
                    if sits != Some((vehicle, seat)) && their_seat.is_none_or(|s| s == (id, seat)) {
                        out.work.push(unsafe {
                            body_enters(host, me, body, vehicle, car, seat, street)
                        });
                    }
                    out.news.push(format!("the friend gets in, seat {seat}"));
                }
            }
        }
        // The seat snapshot can overtake the entry message.
        if self.their_getting.is_none()
            && !self.entry.put
            && let Some((id, WHEEL)) = their_seat
            && street_driver(id)
        {
            self.their_getting = Some(Getting::street(id, now));
        }
        // In or not coming any more: it may go again.
        let comes = self.their_getting.as_ref().filter(|g| g.street);
        let comes = comes.filter(|g| g.sat.is_none() && their_seat.is_none_or(|s| s.0 != g.id));
        if let Some((id, since)) = self.halted
            && comes.is_none_or(|g| g.id != id)
        {
            self.halted = None;
            // By itself it does so after that time.
            if now - since < Duration::from_secs(HALTS.into())
                && let Some((_, car)) = unsafe { self.car_of(host, id, street) }
            {
                out.work.push(Work::Halt(car, None));
            }
        }
        let Some(mut going) = self.their_getting.take() else {
            return;
        };
        let car = unsafe { self.car_of(host, going.id, street) };
        if going.street
            && (!street_driver(going.id) || their_seat.is_some_and(|s| s != (going.id, WHEEL)))
        {
            if let Some(b) = body
                && going.tries > 0
                && sits.is_none()
            {
                out.work.push(Work::LetBe(b.handle));
            }
            return;
        }
        let (Some(body), Some((vehicle, handle))) = (body, car) else {
            if going.street
                && now - going.since < LONGEST
                && (going.tries > 0 || now - going.since < BEGINS)
            {
                out.seated = going.tries > 0;
                out.led = out.seated;
                self.their_getting = Some(going);
            }
            return;
        };
        // A passenger can enter through a different door. The seat they
        // actually occupy overrides the initial request, including on the host.
        if going.seat >= 0 && at_wheel == Some(going.id) {
            if let Some((id, actual)) = their_seat {
                if id != going.id || actual < 0 {
                    return;
                }
                if actual != going.seat {
                    going.seat = actual;
                    going.begun = false;
                    going.idle = None;
                }
            } else if going.sat.is_some() {
                // Already got out. Never retry a stale passenger command.
                out.work.push(Work::LetBe(body.handle));
                return;
            }
        }
        let there = their_seat == Some((going.id, going.seat));
        let here = sits == Some((vehicle, going.seat));
        let entering = unsafe { hook::entering(body.handle) } == vehicle;
        // In their game they may take a little longer than here.
        let asked = now - going.since;
        if there {
            going.sat.get_or_insert(now);
        }
        // In another one by now.
        let elsewhere = their_seat.is_some_and(|s| s.0 != going.id);
        let place = |at| place_of(&unsafe { hook::matrix(at) });
        let away = apart(place(body.person), place(vehicle));
        let drags = unsafe { hook::jacking(body.handle) };
        if going.street {
            // A local seat is sometimes reported before the pull-out finishes.
            if here && there && !drags && (!entering || asked >= LONGEST) {
                self.entry.put = true;
                out.news.push(format!(
                    "steal: native driver entry {:x} complete after {:.1}s",
                    going.id,
                    asked.as_secs_f32()
                ));
                return;
            }
            let active = entering || drags || here;
            // They sit for a while and their car is gone from here: there is
            // nothing left to get into.
            let drove_off = going.sat.is_some_and(|t| now - t >= SITS)
                && self
                    .their_car
                    .is_some_and(|c| c.0 == going.id && apart(c.1, place(vehicle)) > DRIVES_OFF);
            let action = match drove_off {
                true => Replay::Recover,
                false => going.replay(active, there, now),
            };
            match action {
                Replay::Cancel => {
                    out.work.push(Work::LetBe(body.handle));
                    return;
                }
                Replay::Recover => {
                    if active {
                        out.work.push(Work::LetBe(body.handle));
                    }
                    self.entry.put = true;
                    out.news.push(format!(
                        "steal: {:x} native entry stalled after {} tries, matching confirmed seat",
                        going.id, going.tries
                    ));
                    return;
                }
                Replay::Ask => {
                    // Release the indefinite stand-still order before asking for
                    // native entry. Never restart a live approach or drag.
                    out.work.push(Work::LetBe(body.handle));
                    // In the friend's game they are at the door already. Here
                    // its driver would go on, and drag the way in along.
                    if host && !there && self.halted.is_none_or(|h| h.0 != going.id) {
                        self.halted = Some((going.id, now));
                        out.work.push(Work::Halt(handle, Some(HALTS)));
                    }
                    out.work.push(Work::Enter(body.handle, handle, WHEEL));
                    out.news.push(format!(
                        "steal: native entry {:x} try {}, {away:.1} m",
                        going.id, going.tries
                    ));
                }
                Replay::Wait | Replay::Native => {}
            }
            out.follow_entry = !active && !there && !going.begun && sits.is_none();
            out.led = !out.follow_entry;
            out.seated = true;
            self.their_getting = Some(going);
            return;
        }
        let late = !here && (elsewhere || going.too_late(entering, drags, away, now));
        if at_wheel == Some(going.id)
            && going.seat >= 0
            && there
            && !here
            && (late || drags || (!entering && going.sat.is_some_and(|t| now - t >= TURNS)))
        {
            // Only correct the stand-in after the passenger is seated on
            // their own PC. Never force anybody out of an occupied seat.
            if unsafe { hook::passenger_seat(handle, WHEEL, going.seat) } == Some(going.seat) {
                out.work.push(Work::LetBe(body.handle));
                out.work.push(Work::Sit(body.handle, handle, going.seat));
                self.entry.put = true;
                out.news.push(format!(
                    "ride: matched friend's confirmed seat {}",
                    going.seat
                ));
            } else {
                self.entry.next = Some(now + RESTS);
            }
            (out.led, out.seated) = (true, true);
            return;
        }
        let mut on = !late && (here || going.step(entering, drags, now) == How::Goes);
        let slow = going.tries == 1 && !entering && !going.begun && asked >= ONCE_MORE;
        if !late && !here && (slow || !on) && going.tries < TRIES {
            going.once_more(now);
            on = true;
            out.work
                .push(unsafe { body_enters(host, me, body, vehicle, handle, going.seat, street) });
        }
        // Only wants a free seat, and goes for us at the wheel instead.
        let ours = unsafe { hook::vehicle_of(me.map_or(0, |m| m.id)) } == vehicle
            && me.is_some_and(|m| unsafe { hook::seat_of(m.person) } == i32::from(WHEEL));
        if drags && ours && going.seat != WHEEL && !here {
            on = false;
            self.entry.put = there;
            out.work.push(Work::LetBe(body.handle));
            out.news
                .push("steal: the friend's body went for our seat, stopped".into());
        }
        let long = asked.as_secs_f32();
        if there && here {
            out.news.push(format!(
                "steal: the friend got in by themselves, seat {}, {long:.1} s",
                going.seat
            ));
        } else if !on {
            out.news.push(format!(
                "steal: NOT DONE: the friend's body did not get in by itself, seat {}: begun {}, \
                 sits over there {there}, too late {late}, {away:.1} m from the car, try {}, \
                 {long:.1} s",
                going.seat, going.begun, going.tries
            ));
        }
        let lasts = drags || now - going.since < PATIENCE;
        if there && !here && !self.entry.put {
            // Did not work this time: it is tried again, or the car goes.
            // Never put there in the same step.
            (out.led, out.seated) = (away <= DRIVES_OFF, true);
            self.entry.next = Some(now + RESTS);
        }
        if !(there && here) && on && lasts {
            (out.led, out.seated) = (true, true);
            self.their_getting = Some(going);
        } else if let Some(me) = me
            && there
            && going.seat == WHEEL
            && at_wheel == Some(going.id)
        {
            // Both can't be at the wheel.
            out.work.push(Work::GetOut(me.person));
        }
    }

    /// Has the friend's car made here when it is missing.
    unsafe fn order(
        &mut self,
        host: bool,
        car: Option<Car>,
        street: &mut Street,
        out: &mut Shared,
    ) {
        let Some(car) = car.filter(|c| self.by_id(c.id).is_none()) else {
            return;
        };
        // One of the street that the friend drives now.
        if let Some((handle, vehicle)) = unsafe { street.find(host, car.id) } {
            street.give(car.id);
            self.list.push(Known {
                id: car.id,
                handle,
                vehicle,
                copy: !host,
                frozen: !host,
                preset: None,
            });
            return;
        }
        if hook::waits_for_loading()
            || self
                .refused
                .is_some_and(|r| r.0 == car.model && r.1.elapsed() < REFUSED)
            || self.ordered.is_some_and(|o| o.1.elapsed() < LATE)
        {
            return;
        }
        let [_, forward, ..] = crate::car::moved(&[[0.0; 4]; 4], car.place, car.turn);
        let heading = (-forward[0]).atan2(forward[1]);
        if unsafe { hook::order_car(car.id, &car, heading) } {
            self.ordered = Some((car.id, Instant::now()));
            out.news
                .push(format!("making the friend's car {:x}", car.model));
        } else {
            let again = self.refused.is_some_and(|r| r.0 == car.model);
            self.refused = Some((car.model, Instant::now()));
            if !again {
                out.news.push(format!(
                    "the game can't make the car {:x} now, it counts {} cars",
                    car.model,
                    hook::cars_counted()
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn street_driver_keeps_animating_after_seat_arrives() {
        let start = Instant::now();
        let mut g = Getting::street(7, start);
        assert_eq!(g.replay(false, false, start), Replay::Ask);
        assert_eq!(g.replay(true, true, start + STOPS), Replay::Native);
        assert_eq!(g.replay(true, true, start + HANGS), Replay::Native);
        assert_eq!(g.tries, 1);
        assert_eq!(g.replay(false, false, start + GIVES_UP), Replay::Cancel);
    }

    #[test]
    fn idle_street_entry_needs_confirmed_seat_to_recover() {
        let start = Instant::now();
        let mut g = Getting::street(7, start);
        for n in 0..3 {
            assert_eq!(g.replay(false, false, start + BEGINS * n), Replay::Ask);
        }
        assert_eq!(g.replay(false, false, start + FINISHES), Replay::Wait);
        assert_eq!(g.replay(false, true, start + PATIENCE), Replay::Wait);
        assert_eq!(
            g.replay(false, true, start + PATIENCE + SITS),
            Replay::Recover
        );
        assert_eq!(
            Getting::street(8, start).replay(false, false, start + LONGEST),
            Replay::Cancel
        );
    }

    #[test]
    fn time_to_drag_somebody_out() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut going = Getting::new(7, WHEEL, start);
        // They do not sit there themselves yet.
        assert!(!going.too_late(false, false, 50.0, at(9000)));
        going.sat = Some(start);
        // The body is still at it, and has given up.
        assert!(!going.too_late(true, false, 2.0, at(5000)));
        assert!(going.too_late(false, false, 2.0, at(5000)));
        assert!(going.too_late(true, false, 2.0, at(8000)));
        // Somebody is being dragged out: that is never cut short.
        assert!(!going.too_late(true, true, 2.0, at(20_000)));
        assert!(going.too_late(true, true, 2.0, at(30_000)));
        // The car is gone.
        assert!(going.too_late(true, false, 7.0, at(100)));
        assert_eq!(going.step(false, false, at(1500)), How::Failed);
        going.once_more(at(1500));
        assert_eq!(going.step(false, false, at(1600)), How::Goes);
        assert_eq!(going.tries, 2);
    }

    #[test]
    fn seen_getting_in_or_there_already() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let seat = Some((7, 0));
        // They walk about here, then sit: their body gets in by itself.
        let mut seen = Entry::default();
        seen.step(None, Some(5), at(0));
        seen.step(None, Some(5), at(1500));
        seen.step(seat, Some(5), at(1600));
        assert!(!seen.put);
        seen.step(seat, Some(5), at(9000));
        assert!(!seen.put);
        // Another body, another seat, or out of sight: put there.
        seen.step(seat, Some(6), at(9100));
        assert!(seen.put);
        // They sat there from the start.
        let mut late = Entry::default();
        late.step(seat, Some(5), at(0));
        assert!(late.put);
        // Out and in again.
        late.step(None, Some(5), at(100));
        late.step(None, Some(5), at(2000));
        late.step(seat, Some(5), at(2100));
        assert!(!late.put);
        late.step(seat, None, at(2200));
        assert!(late.put);
    }

    #[test]
    fn getting_in() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        // The game never starts.
        let mut refused = Getting::new(7, 0, start);
        assert_eq!(refused.step(false, false, at(1400)), How::Goes);
        assert_eq!(refused.step(false, false, at(1500)), How::Failed);
        // Starts, has a short gap, and is let be.
        let mut stopped = Getting::new(7, 0, start);
        assert_eq!(stopped.step(false, false, at(10)), How::Goes);
        assert_eq!(stopped.step(true, false, at(100)), How::Goes);
        assert_eq!(stopped.step(false, false, at(3000)), How::Goes);
        assert_eq!(stopped.step(true, false, at(3400)), How::Goes);
        assert_eq!(stopped.step(false, false, at(3500)), How::Goes);
        assert_eq!(stopped.step(false, false, at(4000)), How::Stopped);
        // Never ends.
        let mut stuck = Getting::new(7, WHEEL, start);
        assert_eq!(stuck.step(true, false, at(9900)), How::Goes);
        assert_eq!(stuck.step(true, false, at(10_000)), How::Failed);
    }

    #[test]
    fn pace_of_a_shown_car() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut pace = Pace::default();
        assert_eq!(pace.step(1, [0.0; 3], start), 0.0);
        assert_eq!(pace.step(1, [0.5, 0.0, 0.0], at(50)), 0.0);
        assert!((pace.step(1, [1.0, 0.0, 0.0], at(100)) - 10.0).abs() < 1e-3);
        assert_eq!(pace.step(2, [50.0, 0.0, 0.0], at(200)), 0.0, "another car");
    }
}
