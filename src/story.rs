//! What the host's story does with the friend's body: it puts them into cars
//! and to other places, hurts and heals them. The friend has to follow, and
//! until they do, their body stays where the story wants it.

use crate::fight::Event;
use crate::garage::Someone;
use crate::hook::{self, Handle};
use crate::wire::Player;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long the friend's game may take to follow, with a place to load.
const PATIENCE: Duration = Duration::from_secs(8);
/// The same for no more than another number for their health.
const SOON: Duration = Duration::from_millis(1500);
/// Metres that still count as being there.
const THERE: f32 = 6.0;
/// An order again: nothing new.
const SAME: f32 = 1.0;
/// After a failed mission or a jump, before the friend is brought along.
const SETTLE: Duration = Duration::from_secs(3);
/// Metres the host moves from one frame to the next only when the story does it.
const JUMP: f32 = 60.0;
/// Those who changed characters are somewhere else too.
const CHANGED: Duration = Duration::from_secs(12);
/// Metres between the two at which nobody is brought along.
const TOGETHER: f32 = 25.0;
/// In a mission: when the friend is told to come closer, and until when. The
/// first missions that fail for it do so at about 50 metres.
const STRAYS: f32 = 40.0;
const CLOSE: f32 = 30.0;
/// The friend stands at the car they should get into for this long: the story
/// does not wait for ever, they are put in.
const BOARDS: Duration = Duration::from_secs(5);
const AT_CAR: f32 = 8.0;
/// The same weapons again within this time: a script that repeats itself.
const REARMS: Duration = Duration::from_secs(5);
/// The seat next to the driver.
const BESIDE: i8 = 0;

/// One thing a script of the host did, with the car's number for both games.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    Sit(u32, i8),
    /// They should get into that car themselves; -2 is any seat.
    Enter(u32, i8, Handle),
    Flag(u16, Option<bool>),
    /// Weapons, by which ones and why.
    Arm(u32, u32),
    /// The friend, or the car they drive.
    Go {
        car: bool,
        place: [f32; 3],
        heading: Option<f32>,
    },
    Health(u8),
    /// The mission failed, and its end is cleared away.
    Failed,
    Over,
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The host's side.
#[derive(Default)]
pub struct Led {
    /// For the friend themselves: a place or a seat, whichever came last.
    place: Option<(Instant, [f32; 3], Option<f32>)>,
    seat: Option<(Instant, u32, i8)>,
    /// The car to get into, the seat, and since when they stand there.
    enter: Option<(u32, i8, Handle, Option<Instant>)>,
    car: Option<(Instant, [f32; 3])>,
    health: Option<(Instant, u8)>,
    armed: Option<(Instant, (u32, u32))>,
    failed: bool,
    bring: Option<Instant>,
    strays: bool,
    /// Where we were, as whom, and since when.
    last: Option<([f32; 3], u32, Instant)>,
}

/// How we are in this frame.
#[derive(Clone, Copy)]
pub struct Us {
    pub place: [f32; 3],
    pub heading: f32,
    pub character: u32,
    /// A mission runs.
    pub mission: bool,
}

impl Led {
    /// What to tell the friend about it.
    pub fn hear(&mut self, order: Order, friend: &Player, now: Instant) -> Option<Event> {
        match order {
            Order::Enter(car, seat, handle) => {
                let sits = |s: (u32, i8)| s.0 == car && (seat == -2 || s.1 == seat);
                let again = self.enter.is_some_and(|e| (e.0, e.1) == (car, seat));
                if !again && !friend.seat.is_some_and(sits) {
                    self.enter = Some((car, seat, handle, None));
                }
                None
            }
            Order::Arm(which, why) => {
                let again = self.armed.is_some_and(|(at, a)| {
                    a == (which, why) && now.saturating_duration_since(at) < REARMS
                });
                if !again {
                    self.armed = Some((now, (which, why)));
                }
                (!again).then_some(Event::Arm(which, why))
            }
            Order::Flag(which, on) => Some(Event::Flag(which, on)),
            Order::Sit(car, seat) => {
                self.place = None;
                self.enter = None;
                let again = self.seat.is_some_and(|s| (s.1, s.2) == (car, seat));
                if again || friend.seat == Some((car, seat)) {
                    return None;
                }
                self.seat = Some((now, car, seat));
                Some(Event::Sit(car, seat))
            }
            Order::Go {
                car,
                place,
                heading,
            } => {
                let go = Event::Go {
                    car,
                    place,
                    heading,
                };
                if car {
                    let again = self.car.is_some_and(|c| flat(c.1, place) < SAME);
                    self.car = Some((now, place));
                    return (!again).then_some(go);
                }
                self.seat = None;
                self.enter = None;
                let again = self.place.is_some_and(|p| flat(p.1, place) < SAME);
                let there = friend.seat.is_none() && flat(friend.place, place) < SAME;
                if again || there {
                    return None;
                }
                self.place = Some((now, place, heading));
                Some(go)
            }
            Order::Health(to) => {
                if friend.health.abs_diff(to) <= 3 || self.health.is_some_and(|h| h.1 == to) {
                    return None;
                }
                self.health = Some((now, to));
                Some(Event::Health(to))
            }
            Order::Failed => {
                self.failed = true;
                self.enter = None;
                None
            }
            Order::Over => {
                self.failed = false;
                self.bring = Some(now);
                None
            }
        }
    }

    /// The car the friend should get into.
    pub fn boards(&self) -> Option<Handle> {
        self.enter.map(|e| e.2)
    }

    /// Puts the friend into the car they stand at. `car` is where it is now,
    /// `ours` the seat we have in it.
    pub fn board(
        &mut self,
        friend: &Player,
        car: Option<[f32; 3]>,
        ours: Option<i8>,
        mission: bool,
        now: Instant,
    ) -> Option<Event> {
        let (id, seat, handle, since) = self.enter?;
        let inside = friend.seat.filter(|s| s.0 == id).map(|s| s.1);
        let Some(place) = car.filter(|_| mission) else {
            self.enter = None;
            return None;
        };
        if inside.is_some_and(|s| seat == -2 || s == seat) {
            self.enter = None;
            return None;
        }
        let near = flat(friend.place, place) < AT_CAR && (friend.place[2] - place[2]).abs() < 4.0;
        let ready = friend.health != 0 && (inside.is_some() || friend.seat.is_none() && near);
        let since = since.filter(|_| ready).unwrap_or(now);
        self.enter = Some((id, seat, handle, ready.then_some(since)));
        if now - since < BOARDS {
            return None;
        }
        let taken = seat == -2 || ours == Some(seat);
        let seat = match (taken, ours) {
            (false, _) => seat,
            (true, Some(BESIDE)) => -1,
            (true, _) => BESIDE,
        };
        self.hear(Order::Sit(id, seat), friend, now)
    }

    /// Whether the friend is brought to us now: the story moves only one.
    pub fn bring(&mut self, us: &Us, friend: &Player, now: Instant) -> Option<Event> {
        let last = self.last;
        let since = match last {
            Some((_, who, since)) if who == us.character => since,
            Some(_) => now,
            // Whoever just came has nothing behind them.
            None => now - CHANGED.min(now.elapsed()),
        };
        self.last = Some((us.place, us.character, since));
        let jumped = last.is_some_and(|l| l.1 == us.character && flat(l.0, us.place) > JUMP);
        if jumped && us.mission && now - since > CHANGED {
            self.bring = Some(now);
        }
        // Not while something else is on its way, nor to those who are dead.
        let busy = self.failed || self.place.is_some() || self.seat.is_some();
        if busy || friend.health == 0 || self.bring.is_none_or(|b| now - b < SETTLE) {
            return None;
        }
        self.bring = None;
        if flat(friend.place, us.place) <= TOGETHER {
            return None;
        }
        self.call(us, friend, now)
    }

    /// The host wants the friend next to them, however near they are.
    pub fn call(&mut self, us: &Us, friend: &Player, now: Instant) -> Option<Event> {
        if friend.health == 0 {
            return None;
        }
        // They may have been here before.
        self.place = None;
        // Behind us, not into us.
        let (sin, cos) = us.heading.sin_cos();
        let [x, y, z] = us.place;
        let place = [x + 1.5 * sin, y - 1.5 * cos, z];
        let heading = Some(us.heading);
        let go = Order::Go {
            car: false,
            place,
            heading,
        };
        self.hear(go, friend, now)
    }

    /// The friend as the story wants them, until they are so themselves.
    /// `body` is where their body is.
    pub fn bend(&mut self, friend: &mut Player, body: Option<[f32; 3]>, now: Instant) {
        self.place.take_if(|(since, place, _)| {
            now - *since > PATIENCE || friend.seat.is_none() && flat(friend.place, *place) < THERE
        });
        self.seat.take_if(|(since, car, seat)| {
            now - *since > PATIENCE || friend.seat == Some((*car, *seat))
        });
        self.car.take_if(|(since, place)| {
            now - *since > PATIENCE
                || friend
                    .car
                    .is_none_or(|c| flat(c.place, *place) < 2.0 * THERE)
        });
        self.health.take_if(|(since, to)| {
            let wait = if *to == 0 { PATIENCE } else { SOON };
            now - *since > wait || friend.health.abs_diff(*to) <= 3
        });
        if let Some((_, place, heading)) = self.place {
            (friend.place, friend.seat, friend.lean) = (place, None, None);
            friend.heading = heading.unwrap_or(friend.heading);
        }
        if let Some((_, car, seat)) = self.seat {
            friend.seat = Some((car, seat));
            friend.lean = None;
            friend.place = body.unwrap_or(friend.place);
        }
        if let Some((_, place)) = self.car
            && let Some(car) = &mut friend.car
        {
            car.place = place;
            friend.place = place;
        }
        if let Some((_, to)) = self.health {
            friend.health = to;
        }
    }

    /// The goal the friend reads: the story's own, unless there is something
    /// they have to know first.
    pub fn goal(&mut self, own: Vec<u8>, us: &Us, name: &str, friend: [f32; 3]) -> Vec<u8> {
        if self.failed {
            return b"Mission failed".to_vec();
        }
        let away = flat(us.place, friend);
        let most = if self.strays { CLOSE } else { STRAYS };
        self.strays = us.mission && away > most;
        if self.strays {
            return format!("Stay close to {name}").into_bytes();
        }
        if self.enter.is_some() {
            return b"Get in the vehicle".to_vec();
        }
        own
    }
}

/// The guest's side: does what the host's story wants of us.
#[derive(Default)]
pub struct Obey {
    go: Option<(Instant, [f32; 3], Option<f32>)>,
    drive: Option<(Instant, [f32; 3], Option<f32>)>,
    sit: Option<(Instant, u32, i8)>,
    tried: Option<Instant>,
    /// What the mission wants set for us, and how it was before, by person.
    flags: HashMap<u16, bool>,
    before: HashMap<(Handle, u16), (bool, bool)>,
}

/// Between two tries.
const AGAIN: Duration = Duration::from_millis(700);
/// Metres from which on the place has to be loaded first.
const FAR: f32 = 50.0;

impl Obey {
    pub fn hear(&mut self, event: &Event) {
        let now = Instant::now();
        match *event {
            Event::Go {
                car,
                place,
                heading,
            } => {
                if car {
                    self.drive = Some((now, place, heading));
                } else {
                    (self.go, self.sit) = (Some((now, place, heading)), None);
                }
            }
            Event::Sit(car, seat) => (self.sit, self.go) = (Some((now, car, seat)), None),
            Event::Flag(which, on) => {
                match on {
                    Some(on) => self.flags.insert(which, on),
                    None => self.flags.remove(&which),
                };
                return;
            }
            _ => return,
        }
        self.tried = None;
    }

    /// Everything as it was before the host's missions.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn let_go(&mut self) {
        self.flags.clear();
        for ((who, which), (was, _)) in self.before.drain() {
            unsafe { hook::put_flag(who, which, was) };
        }
    }

    unsafe fn set_flags(&mut self, me: Handle) {
        let wanted = &self.flags;
        self.before.retain(|(who, which), (was, _)| {
            let stays = wanted.contains_key(which);
            if !stays {
                unsafe { hook::put_flag(*who, *which, *was) };
            }
            stays
        });
        for (&which, &on) in wanted {
            let known = self.before.get(&(me, which)).copied();
            if known.is_some_and(|k| k.1 == on) {
                continue;
            }
            let was = known.map_or_else(|| unsafe { hook::flag(me, which) }, |k| k.0);
            unsafe { hook::put_flag(me, which, on) };
            self.before.insert((me, which), (was, on));
        }
    }

    /// `cars`: all shared cars here; `ours`: the one we drive.
    ///
    /// # Safety
    /// In place of the game's scripts step, with pointers of this frame.
    pub unsafe fn step(
        &mut self,
        me: Someone,
        cars: &[(u32, Handle, *const u8)],
        ours: Option<Handle>,
    ) {
        unsafe { self.set_flags(me.handle) };
        let late = |since: Instant| since.elapsed() > PATIENCE;
        self.go.take_if(|g| late(g.0));
        self.sit.take_if(|s| late(s.0));
        self.drive.take_if(|d| late(d.0));
        let matrix = unsafe { hook::matrix(me.person) };
        let heading = matrix[0][1].atan2(matrix[1][1]);
        let inside = unsafe { hook::vehicle_of(me.id) };
        if let Some((_, car, seat)) = self.sit {
            let known = cars.iter().find(|c| c.0 == car);
            let sits = known.is_some_and(|c| c.2 == inside)
                && unsafe { hook::seat_of(me.person) } == i32::from(seat);
            if sits {
                self.sit = None;
            } else if let Some((_, handle, _)) = known
                && self.again()
            {
                unsafe { hook::sit(me.handle, *handle, seat) };
            }
        }
        if let Some((_, place, turned)) = self.go {
            if !inside.is_null() {
                if self.again() {
                    unsafe { hook::get_out(me.person) };
                }
            } else {
                self.go = None;
                let heading = turned.unwrap_or(heading);
                if flat(crate::car::place_of(&matrix), place) > FAR {
                    crate::travel(place);
                } else {
                    unsafe { hook::place(me.person, place, heading, true, false) };
                }
            }
        }
        if let Some(car) = ours
            && let Some((_, place, turned)) = self.drive.take()
        {
            unsafe { hook::put(car, place, turned.unwrap_or(heading)) };
        }
    }

    fn again(&mut self) -> bool {
        let ready = self.tried.is_none_or(|t| t.elapsed() >= AGAIN);
        if ready {
            self.tried = Some(Instant::now());
        }
        ready
    }
}
