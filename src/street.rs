//! The people and cars around, in the game. The host reads their own; the
//! guest's game gets none of its own while it shows copies of the host's.

use crate::car::{Car, Seat, lean_of, place_of, turn_of};
use crate::crowd::{Held, Joints, Raw, RawCar, Seen, Shown, ShownCar, is_car};
use crate::fight::Looks;
use crate::garage::{Garage, Someone};
use crate::hook::{self, Dressing, Handle, List};
use crate::skeleton::{Skeleton, Source, seen_from};
use crate::wire::Clothes;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Between two messages about the street.
const EVERY: Duration = Duration::from_millis(55);
/// Metres around either player that are told about.
const AROUND: f32 = 120.0;
/// Copies are made up to here and kept up to there.
const MAKE: f32 = 130.0;
const KEEP: f32 = 160.0;
/// How often somebody's clothes are looked at.
const LOOK: Duration = Duration::from_secs(5);
/// Before getting in or out is asked for once more.
const AGAIN: Duration = Duration::from_millis(1500);
/// How old a look at a car's damage may get, and how many a message brings.
const HURT: Duration = Duration::from_millis(400);
const LOOKS: usize = 5;
/// Metres up to which wheels, doors and guns are told about.
const PARTS: f32 = 60.0;
/// How often the fire on a copy is looked at.
const FIRE: Duration = Duration::from_millis(500);
/// Something that was ordered, or clothes, and did not come.
const LATE: Duration = Duration::from_secs(10);
/// Orders on their way at the same time, and clothes.
const ORDERS: usize = 6;
const JOBS: usize = 3;
/// Between two looks for people and cars of the guest's own game, and how many
/// go at once.
const SWEEP: Duration = Duration::from_millis(250);
const AT_ONCE: usize = 12;

const CARS: usize = 2;
const PEOPLE: usize = 3;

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
    local_until: Option<Instant>,
    said: u32,
    put: Option<([f32; 3], f32, Option<[f32; 4]>)>,
    /// Nobody can bump into the dead.
    dead: bool,
    /// When the fire on them was looked at last.
    fire: Option<Instant>,
    asked_seat: Option<Instant>,
    wears: Option<Arc<Clothes>>,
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
    /// The street is the host's now.
    pub live: bool,
}

#[derive(Default)]
pub struct Street {
    pub(crate) reserved: Option<u32>,
    pub(crate) remote_seat: Option<Seat>,
    pub(crate) towed: Option<u32>,
    told: Option<Instant>,
    dressed: HashMap<u32, Dressed>,
    looks: Looks,
    cars: Vec<CarCopy>,
    people: Vec<PersonCopy>,
    ordered: Vec<Order>,
    number: u32,
    /// Cars the host told about last.
    wanted: HashSet<u32>,
    /// Models this game would not make.
    refused: HashSet<u64>,
    jobs: Vec<Job>,
    /// Clothes that did not go on somebody.
    misfits: HashMap<u32, Arc<Clothes>>,
    swept: Option<Instant>,
    /// Who was here at the last look already.
    strangers: HashSet<u32>,
    /// People and cars of this game that went away.
    pub removed: u32,
}

// SAFETY: the pointers are looked up again in every frame, and used only there.
unsafe impl Send for Street {}

/// Who is to be shown in which pose, by the number of their body here.
pub type Poses = Vec<(u32, Option<Arc<Joints>>)>;

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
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

unsafe fn seat(person: *const u8) -> Option<i8> {
    i8::try_from(unsafe { hook::seat_of(person) })
        .ok()
        .filter(|s| (-1..=31).contains(s))
}

fn again(since: &mut Option<Instant>) -> bool {
    let ready = since.is_none_or(|t| t.elapsed() >= AGAIN);
    if ready {
        *since = Some(Instant::now());
    }
    ready
}

impl Street {
    /// Nothing of ours is in the world.
    pub fn is_empty(&self) -> bool {
        self.cars.is_empty()
            && self.people.is_empty()
            && self.ordered.is_empty()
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
        let people = self.people.iter().map(|p| (p.person, p.id));
        people
            .chain(self.cars.iter().map(|c| (c.vehicle, c.id)))
            .collect()
    }

    pub(crate) fn aim_id(&self, person: *const u8) -> Option<u32> {
        self.people
            .iter()
            .find(|p| !p.dead && p.person == person && !person.is_null())
            .map(|p| p.id)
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
        let away = |entity: *const u8| {
            let place = place_of(&unsafe { hook::matrix(entity) });
            let away = spots.iter().map(|s| flat(*s, place));
            away.fold(f32::INFINITY, f32::min)
        };
        let near = |kind: usize, most: usize| {
            let mut list: Vec<(f32, u32, *const u8)> = unsafe { hook::everyone(kind) }
                .into_iter()
                .map(|(id, entity)| (away(entity), id, entity))
                .filter(|e| e.0 <= AROUND && unsafe { hook::visible(e.2) })
                .collect();
            list.sort_by(|a, b| a.0.total_cmp(&b.0));
            list.truncate(most);
            list
        };
        let mut near_cars = near(CARS, crate::crowd::MOST_CARS + 2);
        near_cars.retain(|c| !cars_not.contains(&(c.2 as usize)) && !garage.is_copy(c.2));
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
        let cars = near_cars
            .into_iter()
            .filter_map(|(away, id, vehicle)| {
                let matrix = unsafe { hook::matrix(vehicle) };
                let model = unsafe { hook::entity_model(vehicle) };
                let car = (model != 0 && !unsafe { hook::is_train(model) }).then(|| Car {
                    id,
                    model,
                    place: place_of(&matrix),
                    turn: turn_of(&matrix),
                    look: unsafe { hook::look(vehicle) },
                    hurt: self.looks.last(id).unwrap_or_default(),
                    lamps: unsafe { hook::lamps(vehicle) },
                })?;
                let seen = (away <= PARTS).then_some(vehicle);
                let parts = seen.and_then(|v| unsafe { Skeleton::read(hook::skeleton_of(v)) });
                let parts = parts.map(|s| unsafe { (source(&s), s.parents()) });
                Some(RawCar { car, away, parts })
            })
            .take(crate::crowd::MOST_CARS)
            .collect();
        let mut fresh = 2;
        let mut people = Vec::new();
        for (away, id, person) in near(PEOPLE, crate::crowd::MOST_PEOPLE + 2) {
            if not.contains(&person) || people.len() == crate::crowd::MOST_PEOPLE {
                continue;
            }
            let model = unsafe { hook::entity_model(person) };
            let skeleton = unsafe { Skeleton::read(hook::skeleton_of(person)) };
            let (Some(skeleton), true) = (skeleton, model != 0) else {
                continue;
            };
            let matrix = unsafe { hook::matrix(person) };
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
            people.push(Raw {
                seen: Seen {
                    id,
                    place: place_of(&matrix),
                    heading: matrix[0][1].atan2(matrix[1][1]),
                    lean: lean_of(&matrix).filter(|_| seat.is_none()),
                    dead: unsafe { hook::dead(person) },
                    seat,
                    model,
                    clothes: unsafe { self.clothes(id, person, &mut fresh) },
                    held: (away <= PARTS).then(|| unsafe { gun_of(person) }).flatten(),
                    burning: unsafe {
                        hook::spare_handle(person).is_some_and(|h| hook::burning(h))
                    },
                    joints: Vec::new(),
                    away,
                },
                body: unsafe { source(&skeleton) },
                parents: unsafe { skeleton.parents() },
            });
        }
        self.dressed
            .retain(|id, _| people.iter().any(|p| p.seen.id == *id));
        Some((cars, people))
    }

    /// Reading them is slow: only `fresh` people at a time.
    unsafe fn clothes(&mut self, id: u32, person: *const u8, fresh: &mut u32) -> Clothes {
        let known = self.dressed.get_mut(&id);
        if *fresh > 0 && known.as_ref().is_none_or(|k| k.looked.elapsed() >= LOOK) {
            *fresh -= 1;
            let Some(handle) = (unsafe { hook::spare_handle(person) }) else {
                return known.map(|k| k.clothes.clone()).unwrap_or_default();
            };
            let now = unsafe { hook::worn(handle) }.unwrap_or_default();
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
                .filter(|c| scene.live && away(c.place) <= KEEP)
                .collect();
            // Also those a player has now: they may be left at any time.
            self.wanted = cars.iter().map(|c| c.id).collect();
            let cars: Vec<&Car> = cars.into_iter().filter(|c| !theirs(c.id)).collect();
            let people: Vec<&Shown> = people
                .iter()
                .filter(|p| scene.live && away(p.place) <= KEEP)
                .collect();
            self.arrivals(&cars, &people);
            self.remove(&cars, &people, scene);
            hook::calm_streets(scene.live);
            if scene.live {
                hook::empty_streets();
                self.order(&cars, &people, &away);
                self.sweep(scene);
            } else {
                self.strangers.clear();
            }
            self.move_cars(&cars, scene);
            self.move_people(&people, scene);
            self.dress(&people);
            let parts = self.cars.iter().map(|c| {
                let shown = all.iter().find(|s| s.car.id == c.id);
                let joints = shown.and_then(|s| s.joints.clone());
                (part_number(c.vehicle), joints)
            });
            let bodies = self
                .people
                .iter()
                .filter(|p| p.local_until.is_none())
                .map(|p| {
                    let shown = people.iter().find(|s| s.id == p.id);
                    (p.own, shown.and_then(|s| s.joints.clone()))
                });
            parts.chain(bodies).collect()
        }
    }

    /// Copies that were ordered and are here now.
    unsafe fn arrivals(&mut self, cars: &[&Car], people: &[&Shown]) {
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
                _ => unsafe { hook::delete_car(handle) },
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
                        self.people.push(PersonCopy {
                            id: o.id,
                            handle,
                            person,
                            own: unsafe { part_number(person) },
                            model: o.model,
                            ready: false,
                            available: false,
                            local_until: None,
                            said: 0,
                            put: None,
                            dead: false,
                            fire: None,
                            asked_seat: None,
                            wears: None,
                        });
                    }
                }
                _ => unsafe { hook::delete_person(handle) },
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
            let stays = people.iter().any(|s| s.id == p.id && s.model == p.model);
            if !stays {
                unsafe { hook::delete_person(p.handle) };
            }
            stays
        });
        self.cars.retain(|c| {
            // Not from under anyone: their turn comes when it is empty.
            let stays = self.towed == Some(c.id)
                || used.contains(&c.vehicle)
                || cars.iter().any(|s| s.id == c.id && s.model == c.model);
            if !stays {
                unsafe { hook::delete_car(c.handle) };
            }
            stays
        });
        let gone: HashSet<u32> = people.iter().map(|p| p.id).collect();
        self.misfits.retain(|id, _| gone.contains(id));
    }

    /// Has the nearest one made that is missing, of each kind.
    unsafe fn order(&mut self, cars: &[&Car], people: &[&Shown], away: &dyn Fn([f32; 3]) -> f32) {
        let missing = |id: u32, model: u64, place: [f32; 3]| {
            away(place) <= MAKE
                && !self.refused.contains(&model)
                && !self.ordered.iter().any(|o| o.id == id)
        };
        let car = cars
            .iter()
            .filter(|c| missing(c.id, c.model, c.place) && !self.cars.iter().any(|k| k.id == c.id))
            .min_by(|a, b| away(a.place).total_cmp(&away(b.place)));
        let person = people
            .iter()
            .filter(|p| {
                missing(p.id, p.model, p.place) && !self.people.iter().any(|k| k.id == p.id)
            })
            .min_by(|a, b| away(a.place).total_cmp(&away(b.place)));
        let mut order = |id: u32, model: u64, car: bool, send: &dyn Fn(u32) -> bool| {
            if self.ordered.len() >= ORDERS {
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
                self.refused.insert(model);
                crate::say(&format!("street: the game can't make {model:x}"));
            }
        };
        if let Some(c) = car {
            let [_, forward, ..] = crate::car::moved(&[[0.0; 4]; 4], c.place, c.turn);
            let heading = (-forward[0]).atan2(forward[1]);
            order(c.id, c.model, true, &|number| unsafe {
                hook::order_street_car(number, c, heading)
            });
        }
        if let Some(p) = person {
            if unsafe { hook::model_loaded(p.model) } {
                order(p.id, p.model, false, &|number| unsafe {
                    hook::order_street_person(number, p.model, p.place)
                });
            } else {
                unsafe { hook::load_model(p.model) };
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
        for copy in &mut self.cars {
            if self.towed == Some(copy.id) {
                if std::mem::take(&mut copy.frozen) {
                    unsafe { hook::freeze(copy.handle, false) }
                }
                copy.put = None;
                continue;
            }
            let Some(to) = cars.iter().find(|c| c.id == copy.id) else {
                continue;
            };
            if !std::mem::replace(&mut copy.frozen, true) {
                unsafe { hook::freeze(copy.handle, true) };
            }
            // Parked ones cost nothing.
            if copy.put.replace((to.place, to.turn)) == Some((to.place, to.turn)) {
                continue;
            }
            let inside: Vec<*const u8> = riders
                .iter()
                .filter(|r| r.0 == copy.vehicle)
                .map(|r| r.1)
                .collect();
            unsafe { hook::drive(copy.vehicle, to, &inside) };
        }
    }

    unsafe fn move_people(&mut self, people: &[&Shown], scene: &Scene) {
        let (focus, aim) = if scene.live && scene.me.is_some() && !self.people.is_empty() {
            unsafe { (hook::focused_person(), hook::aimed_person()) }
        } else {
            (std::ptr::null(), std::ptr::null())
        };
        let cars = &self.cars;
        let car = |id: u32| {
            let own = cars.iter().map(|c| (c.id, c.handle, c.vehicle));
            own.chain(scene.cars.iter().copied()).find(|c| c.0 == id)
        };
        for copy in &mut self.people {
            let Some(to) = people.iter().find(|p| p.id == copy.id) else {
                continue;
            };
            let near = scene
                .here
                .is_some_and(|pos| crate::skeleton::apart(pos, to.place) < 18.);
            let available =
                scene.live && near && to.seat.is_none() && !to.dead && scene.me.is_some();
            let target = available && (focus == copy.person || aim == copy.person);
            let was_local = copy.local_until.is_some();
            if target && copy.ready {
                copy.local_until = Some(Instant::now() + Duration::from_secs(3));
            } else if !available || copy.local_until.is_some_and(|end| Instant::now() >= end) {
                copy.local_until = None;
            }
            if (was_local && copy.local_until.is_none()) || (copy.available && !available) {
                copy.ready = false;
                copy.put = None;
            }
            if !std::mem::replace(&mut copy.ready, true) {
                unsafe {
                    hook::mirror_body(copy.handle);
                    hook::stand_still(copy.handle);
                }
            }
            if available && (!copy.available || copy.put.is_none() && !was_local && !target) {
                unsafe { hook::available(copy.handle) };
            }
            copy.available = available;
            if copy.local_until.is_some() {
                // Release the standing task once. Never clear a conversation
                // every frame or replace the animation with the host's pose.
                if !was_local {
                    unsafe { hook::release_copy(copy.handle) };
                    crate::say(&format!("street: local interaction with {}", copy.id));
                }
                let words = unsafe { hook::last_words(copy.handle) };
                if let Some(link) = crate::LINK.get() {
                    if !was_local {
                        link.tell(&crate::fight::Event::Contact(copy.id, 0));
                    } else if words != 0 && words != copy.said {
                        link.tell(&crate::fight::Event::Contact(copy.id, words));
                    }
                }
                copy.said = words;
                copy.put = None;
                continue;
            }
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
            let now = (to.place, to.heading, to.lean);
            if copy.put.replace(now) == Some(now) {
                continue;
            }
            let from = place_of(&unsafe { hook::matrix(copy.person) });
            let far = flat(from, to.place) >= 20.0 || (from[2] - to.place[2]).abs() >= 20.0;
            unsafe {
                hook::place(copy.person, to.place, to.heading, far);
                if let Some(lean) = to.lean {
                    hook::lay(copy.person, to.place, lean);
                }
            }
        }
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
                self.misfits.insert(id, job.clothes);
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
                || self.misfits.get(&copy.id) == Some(&to.clothes);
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
                    self.misfits.insert(copy.id, to.clothes.clone());
                }
            }
        }
    }

    /// Takes this game's own street away: only what it made by chance and no
    /// script holds on to, and only what was here at the last look too.
    unsafe fn sweep(&mut self, scene: &Scene) {
        if self.swept.is_some_and(|t| t.elapsed() < SWEEP) {
            return;
        }
        self.swept = Some(Instant::now());
        let mut ours: HashSet<*const u8> = self.people.iter().map(|p| p.person).collect();
        ours.extend(self.cars.iter().map(|c| c.vehicle));
        ours.extend(scene.cars.iter().map(|c| c.2));
        ours.extend([scene.me, scene.body].iter().flatten().map(|p| p.person));
        ours.insert(scene.other);
        let everyone = unsafe { hook::everyone(PEOPLE) };
        let taken: HashSet<*const u8> = everyone
            .iter()
            .map(|p| unsafe { hook::vehicle_of(part_number(p.1)) })
            .collect();
        let stranger =
            |e: &(u32, *const u8)| !ours.contains(&e.1) && unsafe { hook::by_chance(e.1) };
        let people: Vec<_> = everyone.into_iter().filter(stranger).collect();
        // Those with somebody in them have to wait until they are gone.
        let cars: Vec<_> = unsafe { hook::everyone(CARS) }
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
