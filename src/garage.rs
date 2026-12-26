//! The cars both have. Whoever drives a car, or drove it last, says where it
//! is; the other game shows it there, with its own car or with a copy.

use crate::car::{Car, PRESET, Seat, WHEEL, place_of, turn_of};
use crate::fight::Looks;
use crate::hook::{self, Handle};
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
const LATE: Duration = Duration::from_secs(10);

/// The key is held this long to take the car away from the friend.
const LONG: Duration = Duration::from_millis(500);
/// They get out at once, or something is wrong.
const TAKES: Duration = Duration::from_secs(3);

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
    Sit(Handle, Handle, i8),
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
                Work::Sit(who, car, seat) => hook::sit(who, car, seat),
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
    /// The car we drove last, unless the friend took it over.
    drove: Option<u32>,
    ordered: Option<(u32, Instant)>,
    /// A model this game would not make.
    refused: Option<u64>,
    number: u32,
    looks: Looks,
    moved_seat: Option<Instant>,
    /// The same for us, when we get into the friend's car by hand.
    moved_me: Option<Instant>,
    /// Ride along with the friend, asked for by the player.
    pub ride: bool,
    press: Press,
    /// Take the friend's car, asked for by the player.
    pub take: bool,
    /// The one we take, until the friend is out of it.
    taking: Option<(u32, Instant)>,
    /// The friend takes this one from us.
    pub robbed: Option<u32>,
}

// SAFETY: the pointers are looked up again in every frame, and used only there.
unsafe impl Send for Garage {}

#[derive(Default)]
pub struct Shared {
    pub car: Option<Car>,
    pub seat: Option<Seat>,
    /// `car` in this game, and the one the friend moves; null for none.
    pub ours: usize,
    pub theirs: usize,
    /// The friend's body is in a car or on the way into or out of one: it must
    /// not be put on its feet.
    pub seated: bool,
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

    pub fn id_of(&self, vehicle: *const u8) -> Option<u32> {
        self.list
            .iter()
            .find(|k| k.vehicle == vehicle)
            .map(|k| k.id)
    }

    pub fn is_copy(&self, vehicle: *const u8) -> bool {
        self.list.iter().any(|k| k.copy && k.vehicle == vehicle)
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
        for (id, handle) in hook::made() {
            self.ordered.take_if(|o| o.0 == id);
            if theirs.is_some_and(|c| c.id == id) && self.by_id(id).is_none() {
                out.news.push("the friend's car is here".into());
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
        self.list.retain(|k| !k.vehicle.is_null());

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
            }
        }
        let at_wheel = out.seat.filter(|s| s.1 == WHEEL).map(|s| s.0);
        let their_seat = friend.and_then(|f| f.seat);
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

        // The friend's body, before any car goes away under it.
        let sits = body.and_then(|b| unsafe { self.sits(b) });
        let inside = body.is_some_and(|b| !unsafe { hook::vehicle_of(b.id) }.is_null());
        let wanted = their_seat.and_then(|(id, seat)| match self.by_id(id) {
            Some(k) => Some((k.vehicle, k.handle, seat)),
            None => unsafe { street.find(host, id) }.map(|(h, v)| (v, h, seat)),
        });
        let shown = friend.is_some_and(|f| near(f.place, sight));
        if let Some(body) = body.filter(|_| shown) {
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
                                .filter(|r| host && *r != body.person)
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
        } else if let Some(body) = body
            && sits.is_some_and(|s| self.list.iter().any(|k| k.copy && k.vehicle == s.0))
            && again(&mut self.moved_seat)
        {
            out.work.push(Work::GetOut(body.person));
        }

        // Whoever wants into the car the friend sits in by themselves: the game
        // would send them to the door of the friend's seat, for ever.
        // With the wheel free the game knows what to do by itself.
        if let (Some(me), Some((vehicle, _, WHEEL)), None, None) =
            (me, wanted, out.seat, self.taking)
        {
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
        if std::mem::take(&mut self.take) {
            match (their_seat, wanted) {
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
                (Some(me), Some(_), Some((_, car, theirs))) if out.seat.is_none() => {
                    // Next to the driver, or behind when the friend sits there.
                    let seat = i8::from(theirs == 0);
                    out.work.push(Work::Sit(me.handle, car, seat));
                    "riding along"
                }
                (_, _, None) => "the friend's car is not here yet",
                _ => "you are in a car already",
            };
            out.news.push(news.into());
        }

        // Cars go where the friend has them, the others belong to the game.
        for known in &mut self.list {
            let to = theirs.filter(|c| {
                c.id == known.id
                    && at_wheel != Some(known.id)
                    && self.drove != Some(known.id)
                    && near(c.place, GONE)
            });
            if known.frozen != to.is_some() {
                known.frozen = to.is_some();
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
                out.work.push(Work::Drive(known.vehicle, to, riders));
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
            if !used
                && !occupied
                && k.copy
                && !street.take_back(k.id, k.handle, k.vehicle, unsafe { hook::model(k.handle) })
            {
                gone.push(Work::Delete(k.handle));
            }
            used || occupied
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
        out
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
            || self.refused == Some(car.model)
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
            self.refused = Some(car.model);
            out.news
                .push(format!("the game can't make the car {:x}", car.model));
        }
    }
}
