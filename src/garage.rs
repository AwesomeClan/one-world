//! The cars both have. Whoever drives a car, or drove it last, says where it
//! is; the other game shows it there, with its own car or with a copy.

use crate::car::{Car, PRESET, Seat, WHEEL, place_of, turn_of};
use crate::fight::{Hurt, Looks};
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

/// The key is held this long to take the car away from the friend.
const LONG: Duration = Duration::from_millis(500);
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
/// Getting into a car of the street takes no longer than this.
const HANGS: Duration = Duration::from_secs(4);
/// In place of a seat: they do not get in after all.
pub const NOT: i8 = -2;

/// Somebody on the way into a car, the game's own way. Into the seat of the
/// driver they drag out whoever has it.
struct Getting {
    id: u32,
    seat: i8,
    since: Instant,
    begun: bool,
    /// Since when the game does nothing about it.
    idle: Option<Instant>,
}

#[derive(Debug, PartialEq)]
enum How {
    Goes,
    /// They let it be.
    Stopped,
    /// The game does not get it done.
    Failed,
}

impl Getting {
    fn new(id: u32, seat: i8, now: Instant) -> Self {
        Getting {
            id,
            seat,
            since: now,
            begun: false,
            idle: None,
        }
    }

    fn step(&mut self, entering: bool, now: Instant) -> How {
        if entering {
            self.begun = true;
            self.idle = None;
        }
        let long = now - self.since;
        if long >= PATIENCE || !self.begun && long >= BEGINS {
            return How::Failed;
        }
        let idle = !entering && now - *self.idle.get_or_insert(now) >= STOPS;
        if self.begun && idle {
            How::Stopped
        } else {
            How::Goes
        }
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

/// The key at the door of the friend's car: short to ride along, long to take
/// it, whichever door it is.
#[derive(Default)]
pub struct Press(Option<Instant>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    Ride,
    Take,
}

impl Press {
    pub fn step(&mut self, at_door: bool, held: bool, now: Instant) -> Option<Wish> {
        if self.0.is_none() && !at_door {
            return None;
        }
        let since = *self.0.get_or_insert(now);
        if held && now - since < LONG {
            return None;
        }
        self.0 = None;
        Some(if held { Wish::Take } else { Wish::Ride })
    }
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

/// What has to be done in the game, in this order.
pub enum Work {
    GetOut(*const u8),
    Freeze(Handle, bool),
    Paint(Handle, u32),
    Drive(*const u8, Car, Vec<*const u8>),
    /// The same for one that goes there by its own weight.
    Roll(Handle, *const u8, Car, Vec<*const u8>),
    /// These two go through each other in this step.
    Through(Handle, Handle),
    /// It hangs on our hook, with the friend in it.
    Pulled(Handle),
    Sit(Handle, Handle, i8),
    /// Walks to the door and gets in.
    Enter(Handle, Handle, i8),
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
                Work::Drive(vehicle, to, riders) => hook::drive(vehicle, &to, &riders),
                Work::Roll(car, vehicle, to, riders) => {
                    solid::drive(car, vehicle, &to, &riders, false)
                }
                Work::Through(one, other) => hook::pass_through(one, other),
                Work::Pulled(car) => solid::pulled(car),
                Work::Sit(who, car, seat) => hook::sit(who, car, seat),
                Work::Enter(who, car, seat) => hook::get_in(who, car, seat),
                Work::Hurt(car, to) => {
                    if let Some(now) = hook::car_hurt(car) {
                        hook::set_car_hurt(car, &now, &to);
                    }
                }
                Work::Delete(car) => hook::delete_car(car),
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
    /// The same for us, when we get into the friend's car by hand.
    moved_me: Option<Instant>,
    /// Ride along with the friend, asked for by the player.
    pub ride: bool,
    press: Press,
    threatened: Option<(u32, Instant)>,
    /// What hangs on our car, and what of this game hangs on the friend's.
    tows: Option<u32>,
    hung: Option<u32>,
    /// What we drive, since when, and whether the log has it.
    wheel: Option<(u32, Instant, bool)>,
    /// The car of the street we are getting into, since when, and when that was
    /// last seen.
    jack: Option<(u32, Instant, Instant)>,
    /// Take the friend's car, asked for by the player.
    pub take: bool,
    /// The one we take, until the friend is out of it.
    taking: Option<(u32, Instant)>,
    /// The friend takes this one from us.
    pub robbed: Option<u32>,
    /// We are on the way into the friend's car.
    getting: Option<Getting>,
    /// The friend is on the way into ours, and what they said last about it.
    their_getting: Option<Getting>,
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
    /// `car` in this game, and the one the friend moves; null for none.
    pub ours: usize,
    pub theirs: usize,
    /// The friend's body is in a car or on the way into or out of one: it must
    /// not be put on its feet.
    pub seated: bool,
    /// This game moves the friend's body, its pose is not theirs for now.
    pub led: bool,
    /// The friend is to be told that we get into this car, or `NOT`.
    pub getting: Option<(u32, i8)>,
    /// The friend is to be told that we take this car.
    pub take: Option<u32>,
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
        self.list.is_empty() && self.ordered.is_none()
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
        if !host && me.is_some() && friend.is_some() {
            out.aim = street.aim_id(unsafe { hook::aimed_person() });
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
                    && !hook::mission_runs()
                {
                    hook::intimidate(hook::handle(target), source.handle);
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
        self.list.retain(|k| {
            let there = !k.vehicle.is_null();
            if !there && drives == Some(k.id) {
                out.news.push(format!(
                    "the game took the friend's car away, it counts {} cars",
                    hook::cars_counted()
                ));
            }
            there
        });

        let mine = me.and_then(|m| unsafe { self.sits(m) });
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
            out.seat = Some((id, seat));
            if seat == WHEEL {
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
        // A driver of the host's street who is dragged out is not put back, and
        // the host's game does the same with the real one.
        let their_seat = friend.and_then(|f| f.seat);
        let free = self.getting.is_none() && self.taking.is_none();
        let target = me
            .filter(|_| !host && friend.is_some() && mine.is_none() && free)
            .and_then(|m| unsafe {
                let v = hook::entering(m.handle);
                if v.is_null() {
                    return None;
                }
                let id = street.id_of(false, v)?;
                let wheel =
                    hook::seat_ahead(m.handle) == i32::from(WHEEL) || hook::jacking(m.handle);
                let place = |at| place_of(&hook::matrix(at));
                (wheel
                    && their_seat != Some((id, WHEEL))
                    && apart(place(m.person), place(v)) < WALKS)
                    .then_some((id, v, m.handle))
            });
        let now = Instant::now();
        if let Some((id, v, who)) = target {
            if self.jack.is_none_or(|j| j.0 != id) {
                self.jack = Some((id, now, now));
                out.getting = Some((id, WHEEL));
                out.news.push(format!("getting into {id:x} of the street"));
            }
            street.reserved = Some(id);
            if let Some((_, since, seen)) = &mut self.jack {
                *seen = now;
                if now - *since >= HANGS && again(&mut self.moved_me) {
                    let riders = unsafe { street.riders(false, v) };
                    let drives = |r: &*const u8| unsafe { hook::seat_of(*r) } == i32::from(WHEEL);
                    out.work
                        .extend(riders.into_iter().filter(drives).map(Work::GetOut));
                    out.work
                        .push(Work::Sit(who, unsafe { hook::handle(v) }, WHEEL));
                    out.news.push(format!("put at the wheel of {id:x}"));
                }
            }
        } else if let Some((id, since, seen)) = self.jack {
            let long = (now - since).as_secs_f32();
            if out.seat == Some((id, WHEEL)) {
                out.news
                    .push(format!("{id:x} of the street is ours after {long:.1} s"));
                (self.jack, street.reserved) = (None, None);
            } else if now - seen >= STOPS || friend.is_none() {
                out.getting = Some((id, NOT));
                out.news
                    .push(format!("left {id:x} alone after {long:.1} s"));
                (self.jack, street.reserved) = (None, None);
            }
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
        // Dragged out by us.
        let dragged = self
            .getting
            .as_ref()
            .is_some_and(|g| g.seat == WHEEL && (inside || their_seat == Some((g.id, WHEEL))));
        if dragged {
            (out.led, out.seated) = (true, true);
        }
        if let Some(body) = body.filter(|_| shown && !out.led) {
            match wanted {
                Some((vehicle, car, seat)) => {
                    out.seated = true;
                    let taken = mine == Some((vehicle, seat));
                    if sits != Some((vehicle, seat)) && !taken && again(&mut self.moved_seat) {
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
        } else if let Some(body) = body.filter(|_| !out.led)
            && sits.is_some_and(|s| self.list.iter().any(|k| k.copy && k.vehicle == s.0))
            && again(&mut self.moved_seat)
        {
            out.work.push(Work::GetOut(body.person));
        }

        // Whoever wants into the car the friend sits in by themselves: the game
        // would send them to the door of the friend's seat, for ever.
        // With the wheel free the game knows what to do by itself.
        let busy = self.taking.is_some() || self.getting.is_some();
        if let (Some(me), Some((vehicle, _, WHEEL)), None, false) = (me, wanted, out.seat, busy) {
            let at_door = unsafe { hook::entering(me.handle) } == vehicle;
            let started = self.press.0.is_some();
            if started || at_door && again(&mut self.moved_me) {
                let wish = self.press.step(at_door, hook::enter_held(), Instant::now());
                self.ride |= wish == Some(Wish::Ride);
                self.take |= wish == Some(Wish::Take);
            }
        } else {
            self.press = Press::default();
        }
        let pace = theirs.map_or(0.0, |c| self.pace.step(c.id, c.place, Instant::now()));
        let walks = |vehicle: *const u8| {
            let there = place_of(&unsafe { hook::matrix(vehicle) });
            pace < SLOW && near(there, WALKS)
        };
        unsafe { self.our_way(host, me, mine, street, &mut out) };
        let on_foot = out.seat.is_none() && self.getting.is_none();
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
        if std::mem::take(&mut self.ride) {
            let news = match (me, their_seat, wanted) {
                (_, None, _) => "the friend is not in a car",
                (Some(who), Some((id, _)), Some((vehicle, car, theirs))) if on_foot => {
                    // Next to the driver, or behind when somebody sits there.
                    let riders = unsafe { street.riders(host, vehicle) };
                    let sat = riders.iter().map(|r| unsafe { hook::seat_of(*r) });
                    let seat = i8::from(theirs == 0 || sat.into_iter().any(|s| s == 0));
                    if walks(vehicle) {
                        self.get_in(me, id, car, seat, &mut out);
                        "getting in"
                    } else {
                        out.work.push(Work::Sit(who.handle, car, seat));
                        "riding along"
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
            let to = theirs.filter(|c| {
                c.id == known.id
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
                if known.preset.replace(preset) != Some(preset)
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
            if host && k.copy && friend.is_some() {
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
                lamps: unsafe { hook::lamps(k.vehicle) },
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
        out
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

    /// We get into the friend's car.
    unsafe fn our_way(
        &mut self,
        host: bool,
        me: Option<Someone>,
        mine: Option<(*const u8, i8)>,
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
        let entering = unsafe { hook::entering(me.handle) } == vehicle;
        let now = Instant::now();
        let how = going.step(entering, now);
        // Whoever only rides along never takes the car: the game may go for
        // the driver all the same, or give up at the door.
        let drags = going.seat != WHEEL
            && entering
            && unsafe {
                hook::jacking(me.handle)
                    || now - going.since >= TURNS && hook::seat_ahead(me.handle) == i32::from(WHEEL)
            };
        let gave_up = going.seat != WHEEL && how == How::Stopped && !hook::walks_off();
        if drags || gave_up {
            out.work.push(Work::Sit(me.handle, car, going.seat));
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
        } else if how == How::Failed {
            out.work.push(Work::Sit(me.handle, car, going.seat));
            out.news.push("put on the seat".into());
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
        if let Some((id, seat)) = self.heard.take() {
            self.their_getting = None;
            let car = unsafe { self.car_of(host, id, street) };
            if let (Some(body), Some((_, car)), WHEEL..) = (body, car, seat) {
                self.their_getting = Some(Getting::new(id, seat, now));
                out.work.push(Work::Enter(body.handle, car, seat));
                out.news.push(format!("the friend gets in, seat {seat}"));
            }
        }
        let Some(mut going) = self.their_getting.take() else {
            return;
        };
        let car = unsafe { self.car_of(host, going.id, street) };
        let (Some(body), Some((vehicle, _))) = (body, car) else {
            return;
        };
        let there = their_seat == Some((going.id, going.seat));
        let here = sits == Some((vehicle, going.seat));
        let entering = unsafe { hook::entering(body.handle) } == vehicle;
        // In their game they may take a little longer than here.
        let on = here || going.step(entering, now) == How::Goes;
        if !(there && here) && on && now - going.since < PATIENCE {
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
    fn getting_in() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        // The game never starts.
        let mut refused = Getting::new(7, 0, start);
        assert_eq!(refused.step(false, at(1400)), How::Goes);
        assert_eq!(refused.step(false, at(1500)), How::Failed);
        // Starts, has a short gap, and is let be.
        let mut stopped = Getting::new(7, 0, start);
        assert_eq!(stopped.step(false, at(10)), How::Goes);
        assert_eq!(stopped.step(true, at(100)), How::Goes);
        assert_eq!(stopped.step(false, at(3000)), How::Goes);
        assert_eq!(stopped.step(true, at(3400)), How::Goes);
        assert_eq!(stopped.step(false, at(3500)), How::Goes);
        assert_eq!(stopped.step(false, at(4000)), How::Stopped);
        // Never ends.
        let mut stuck = Getting::new(7, WHEEL, start);
        assert_eq!(stuck.step(true, at(9900)), How::Goes);
        assert_eq!(stuck.step(true, at(10_000)), How::Failed);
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
