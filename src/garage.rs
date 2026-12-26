//! The cars both have. Whoever drives a car, or drove it last, says where it
//! is; the other game shows it there, with its own car or with a copy.

use crate::car::{Car, Seat, WHEEL, place_of, turn_of};
use crate::hook::{self, Handle};
use crate::wire::Player;
use std::time::{Duration, Instant};

/// Farther away than this a copy is taken out of the world again.
const GONE: f32 = 250.0;
/// Before getting in or out is asked for once more.
const AGAIN: Duration = Duration::from_millis(1500);
/// A car that was ordered and did not come.
const LATE: Duration = Duration::from_secs(10);

struct Known {
    id: u32,
    handle: Handle,
    vehicle: *const u8,
    /// Made by the mod.
    copy: bool,
    frozen: bool,
}

/// What has to be done in the game, in this order.
pub enum Work {
    GetOut(*const u8),
    Freeze(Handle, bool),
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
    moved_seat: Option<Instant>,
    /// Ride along with the friend, asked for by the player.
    pub ride: bool,
}

// SAFETY: the pointers are looked up again in every frame, and used only there.
unsafe impl Send for Garage {}

#[derive(Default)]
pub struct Shared {
    pub car: Option<Car>,
    pub seat: Option<Seat>,
    /// The friend's body is in a car or on the way into or out of one: it must
    /// not be put on its feet.
    pub seated: bool,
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

    fn by_id(&self, id: u32) -> Option<&Known> {
        self.list.iter().find(|k| k.id == id)
    }

    /// Numbers of the two sides never meet, nor those of an earlier start.
    fn new_number(&mut self, host: bool) -> u32 {
        if self.number == 0 {
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_secs() as u32);
            self.number = time << 8 | u32::from(host);
        }
        self.number = self.number.wrapping_add(2);
        self.number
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
    ) -> Shared {
        let mut out = Shared::default();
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
                Some(k) => k.id,
                None => {
                    let id = self.new_number(host);
                    self.list.push(Known {
                        id,
                        handle: unsafe { hook::handle(vehicle) },
                        vehicle,
                        copy: false,
                        frozen: false,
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
        unsafe { self.order(theirs.filter(|c| near(c.place, sight)), &mut out) };

        // The friend's body, before any car goes away under it.
        let sits = body.and_then(|b| unsafe { self.sits(b) });
        let inside = body.is_some_and(|b| !unsafe { hook::vehicle_of(b.id) }.is_null());
        let wanted =
            their_seat.and_then(|(id, seat)| self.by_id(id).map(|k| (k.vehicle, k.handle, seat)));
        let shown = friend.is_some_and(|f| near(f.place, sight));
        if let Some(body) = body.filter(|_| shown) {
            match wanted {
                Some((vehicle, car, seat)) => {
                    out.seated = true;
                    let taken = mine == Some((vehicle, seat));
                    if sits != Some((vehicle, seat)) && !taken && again(&mut self.moved_seat) {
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
                let riders = [(me, mine), (body, sits)]
                    .into_iter()
                    .filter(|r| r.1.is_some_and(|s| s.0 == known.vehicle))
                    .filter_map(|r| r.0.map(|p| p.person))
                    .collect();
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
            if !used && !occupied && k.copy {
                gone.push(Work::Delete(k.handle));
            }
            used || occupied
        });
        out.work.extend(gone);

        out.car = self.drove.and_then(|id| self.by_id(id)).map(|k| {
            let matrix = unsafe { hook::matrix(k.vehicle) };
            Car {
                id: k.id,
                model: unsafe { hook::model(k.handle) },
                place: place_of(&matrix),
                turn: turn_of(&matrix),
            }
        });
        // Without the car the other side could do nothing with a seat in it.
        out.car.take_if(|c| c.model == 0);
        out
    }

    /// Has the friend's car made here when it is missing.
    unsafe fn order(&mut self, car: Option<Car>, out: &mut Shared) {
        let Some(car) = car.filter(|c| self.by_id(c.id).is_none()) else {
            return;
        };
        if self.refused == Some(car.model) || self.ordered.is_some_and(|o| o.1.elapsed() < LATE) {
            return;
        }
        let [_, forward, ..] = crate::car::moved(&[[0.0; 4]; 4], car.place, car.turn);
        let heading = (-forward[0]).atan2(forward[1]);
        if unsafe { hook::order_car(car.id, car.model, car.place, heading) } {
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
