//! The people and cars around both players, as the host's game has them. The
//! host tells about all of them some times a second, but of a body only the
//! joints that moved; the guest plays that back a moment late.

use crate::car::{self, Car, Lamps, Look, Motor, Seat, turn_between};
use crate::fight::Hurt;
use crate::pace::{self, Pace};
use crate::skeleton::{Body, Joint, Source, joints, reach};
use crate::wire::{Clothes, MOST_MARKS, MOST_WORN, Reader, unpack_lean};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// The guest's game makes none of its own meanwhile. It counts at most 100 cars,
/// and there are those of the two players, trailers, and what the guest parked.
pub const MOST_CARS: usize = 84;
pub const MOST_PEOPLE: usize = 60;
const MOST_JOINTS: usize = 1024;
/// Bytes for joints in one message, for all people together.
const BUDGET: usize = 9_000;
/// The same for models and clothes.
const LOOKS: usize = 6_000;
/// The same for models and paint of cars, and what one takes: many come at once
/// when the two meet.
const CAR_LOOKS: usize = 4_000;
const CAR_LOOK: usize = 8 + 19 * 4;
/// What a car and a person take at most without those: place, turn, damage,
/// lamps, engine; what somebody holds.
const CAR_ALONE: usize = 74;
const PERSON_ALONE: usize = 130;
/// The fullest street has to fit, or the guest gets nothing of it.
const _: () = assert!(
    2 + MOST_CARS * CAR_ALONE
        + MOST_PEOPLE * PERSON_ALONE
        + BUDGET
        + LOOKS
        + CAR_BUDGET
        + CAR_LOOKS
        <= crate::wire::MOST_PARTS * crate::wire::PART
);
/// How often something new is told, since messages get lost.
const TIMES: u8 = 3;
/// Between two times that everything about somebody is told, in messages.
const AGAIN: u32 = 32;
/// Bytes of those for joints that did not move: while all messages come in, and
/// after one got lost.
const REFRESH: [usize; 2] = [500, 5_000];
/// The same two for the parts of cars: wheels, doors, steering wheel.
const CAR_BUDGET: usize = 2_500;
const CAR_REFRESH: [usize; 2] = [100, 800];
/// In so many messages all joints were told again after one got lost.
const REPAIR: u32 = 30;
/// Metres per step of a joint's place.
const STEP: f32 = 0.0002;
/// How much later than the friend the crowd is shown, in millionths of a second,
/// until it is known how late their messages come.
const LATER: f64 = 80_000.0;
/// How much slower or faster than life that may change.
const CHANGES: f64 = 0.04;
/// Without news for this long nobody is there any more.
const SILENT: f64 = 2_000_000.0;
/// Farther than this between two messages is a jump.
const JUMP: f32 = 12.0;
/// News that put somebody elsewhere than they were shown on their way: up to
/// so many metres the difference fades, in about this time, and is not jumped.
const EASES: f32 = 3.0;
const EASE: f32 = 0.1;
/// Less than this nobody sees.
const SEEN_OFF: f32 = 0.05;

pub type Joints = Vec<Option<Joint>>;

/// A car one of the players had, with a number of the mod's own.
pub fn is_parked(number: u32) -> bool {
    number & 0x3E_0000 == 0x3E_0000
}

/// Numbers of the host's people and cars are the game's own: what kind it is,
/// which place in the list, and how often that was used.
pub fn is_car(number: u32) -> bool {
    number & 0x3E_0000 == 0x4_0000
}

pub fn is_person(number: u32) -> bool {
    number & 0x3E_0000 == 0x6_0000
}

/// What somebody has to do with the player whose game runs them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum With {
    #[default]
    Nothing,
    /// They talk, are aimed at or have just been.
    Deals,
    Flees,
    Fights,
}

impl With {
    fn read(byte: u8) -> Option<With> {
        [With::Nothing, With::Deals, With::Flees, With::Fights]
            .get(usize::from(byte))
            .copied()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CarNews {
    pub id: u32,
    pub place: [f32; 3],
    pub turn: [f32; 4],
    pub hurt: Hurt,
    pub lamps: Lamps,
    pub what: Option<(u64, Look)>,
    /// What its engine does, of those near enough to be heard.
    pub motor: Option<Motor>,
    pub pose: Moves,
}

/// What moved of a body or a car since the last message.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moves {
    /// Another one means that all joints are told anew.
    pub epoch: u8,
    /// Bones there are, and how many of them have a joint.
    pub bones: u16,
    pub total: u16,
    /// Which bone, its turn, and its place if that is another one too.
    pub moved: Vec<(u16, [f32; 4], Option<[f32; 3]>)>,
}

/// A gun in somebody's hands, as it stands to the person themselves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub model: u64,
    pub place: [f32; 3],
    pub turn: [f32; 4],
}

/// So many other things of one person are told.
pub const MOST_HOLDS: usize = 3;
/// How far from the person a thing may be, metres.
pub const HOLDS_REACH: f32 = 4.0;

impl Held {
    /// From how it was to how it is.
    fn between(was: &Held, now: &Held, part: f32) -> Held {
        let part = part.min(1.0);
        Held {
            model: now.model,
            place: [0, 1, 2].map(|i| was.place[i] + (now.place[i] - was.place[i]) * part),
            turn: turn_between(was.turn, now.turn, part),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PersonNews {
    pub id: u32,
    pub place: [f32; 3],
    pub heading: f32,
    /// The whole turn, for somebody who lies or falls.
    pub lean: Option<[f32; 4]>,
    pub dead: bool,
    pub seat: Option<Seat>,
    pub what: Option<(u64, Clothes)>,
    pub held: Option<Held>,
    /// Anything else on them, like a phone.
    pub holds: Vec<Held>,
    pub burning: bool,
    /// A dead body that the player of that game carries, or has just let go.
    pub carried: bool,
    pub with: With,
    pub pose: Moves,
}

/// Everyone and every car at one moment. Who is not in it is gone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct News {
    pub cars: Vec<CarNews>,
    pub people: Vec<PersonNews>,
}

fn small_turn(q: [f32; 4]) -> u32 {
    let q = car::normal(q).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let left = (0..4)
        .max_by(|a, b| q[*a].abs().total_cmp(&q[*b].abs()))
        .unwrap_or(3);
    let sign = q[left].signum();
    let mut out = left as u32;
    for i in (0..4).filter(|i| *i != left) {
        let whole = (q[i] * sign * std::f32::consts::FRAC_1_SQRT_2 + 0.5).clamp(0.0, 1.0);
        out = out << 10 | (whole * 1023.0).round() as u32;
    }
    out
}

fn from_small(bits: u32) -> [f32; 4] {
    let left = (bits >> 30) as usize;
    let mut q = [0.0; 4];
    let mut rest = 1.0f32;
    for (n, i) in (0..4).filter(|i| *i != left).enumerate() {
        let whole = (bits >> (20 - 10 * n) & 0x3FF) as f32 / 1023.0;
        q[i] = (whole - 0.5) * std::f32::consts::SQRT_2;
        rest -= q[i] * q[i];
    }
    q[left] = rest.max(0.0).sqrt();
    car::normal(q).unwrap_or([0.0, 0.0, 0.0, 1.0])
}

const PLACE_TOO: u16 = 0x8000;

pub fn pack(news: &News) -> Vec<u8> {
    let mut out = Vec::with_capacity(BUDGET * 2);
    let floats = |out: &mut Vec<u8>, v: &[f32]| v.iter().for_each(|v| out.extend(v.to_le_bytes()));
    let cars = &news.cars[..news.cars.len().min(MOST_CARS)];
    let people = &news.people[..news.people.len().min(MOST_PEOPLE)];
    out.extend([cars.len() as u8, people.len() as u8]);
    for c in cars {
        out.extend(c.id.to_le_bytes());
        out.push(u8::from(c.what.is_some()) | u8::from(c.motor.is_some()) << 1);
        floats(&mut out, &c.place);
        floats(&mut out, &c.turn);
        out.extend(c.hurt.pack());
        c.lamps.pack(&mut out);
        if let Some((model, look)) = &c.what {
            out.extend(model.to_le_bytes());
            look.iter().for_each(|v| out.extend(v.to_le_bytes()));
        }
        if let Some(motor) = &c.motor {
            motor.pack(&mut out);
        }
        pack_moves(&mut out, &c.pose);
    }
    for p in people {
        let holds = &p.holds[..p.holds.len().min(MOST_HOLDS)];
        let more = p.with as u8 | (holds.len() as u8) << 4;
        out.extend(p.id.to_le_bytes());
        out.push(
            u8::from(p.what.is_some())
                | u8::from(p.seat.is_some()) << 1
                | u8::from(p.lean.is_some()) << 2
                | u8::from(p.dead) << 3
                | u8::from(p.held.is_some()) << 4
                | u8::from(p.burning) << 5
                | u8::from(p.carried) << 6
                | u8::from(more != 0) << 7,
        );
        if more != 0 {
            out.push(more);
        }
        floats(&mut out, &p.place);
        floats(&mut out, &[p.heading]);
        floats(&mut out, p.lean.as_ref().map_or(&[], |l| l));
        if let Some((car, seat)) = p.seat {
            out.extend(car.to_le_bytes());
            out.push(seat as u8);
        }
        if let Some((model, clothes)) = &p.what {
            out.extend(model.to_le_bytes());
            let items = &clothes.items[..clothes.items.len().min(MOST_WORN)];
            let marks = &clothes.marks[..clothes.marks.len().min(MOST_MARKS)];
            out.extend([items.len() as u8, marks.len() as u8]);
            for v in items.iter().flatten().chain(marks.iter().flatten()) {
                out.extend(v.to_le_bytes());
            }
        }
        if let Some(held) = &p.held {
            out.extend(held.model.to_le_bytes());
            floats(&mut out, &held.place);
            out.extend(small_turn(held.turn).to_le_bytes());
        }
        for held in holds {
            out.extend(held.model.to_le_bytes());
            for v in held.place {
                let v = (v / HOLDS_REACH).clamp(-1.0, 1.0) * f32::from(i16::MAX);
                out.extend((v.round() as i16).to_le_bytes());
            }
            out.extend(small_turn(held.turn).to_le_bytes());
        }
        pack_moves(&mut out, &p.pose);
    }
    out
}

/// The same, but read back first: one wrong number would have the other side
/// throw all of the street away. Who can't be read stays here.
pub fn sure_pack(mut news: News) -> Vec<u8> {
    let whole = pack(&news);
    if unpack(&whole).is_some() {
        return whole;
    }
    let car = |c: &CarNews| {
        let one = News {
            cars: vec![c.clone()],
            people: Vec::new(),
        };
        unpack(&pack(&one)).is_some()
    };
    let person = |p: &PersonNews| {
        let one = News {
            cars: Vec::new(),
            people: vec![p.clone()],
        };
        unpack(&pack(&one)).is_some()
    };
    let bad: Vec<u32> = (news.cars.iter().filter(|c| !car(c)).map(|c| c.id))
        .chain(news.people.iter().filter(|p| !person(p)).map(|p| p.id))
        .collect();
    crate::wire::unsure(&format!(
        "TROUBLE: of our street {bad:x?} can't be read, left out"
    ));
    news.cars.retain(car);
    news.people.retain(person);
    pack(&news)
}

fn pack_moves(out: &mut Vec<u8>, pose: &Moves) {
    out.push(pose.epoch);
    for v in [pose.bones, pose.total, pose.moved.len() as u16] {
        out.extend(v.to_le_bytes());
    }
    for (bone, turn, place) in &pose.moved {
        let flag = if place.is_some() { PLACE_TOO } else { 0 };
        out.extend((bone | flag).to_le_bytes());
        out.extend(small_turn(*turn).to_le_bytes());
        for v in place.iter().flatten() {
            out.extend(((v / STEP).round() as i16).to_le_bytes());
        }
    }
}

fn unpack_moves(r: &mut Reader) -> Option<Moves> {
    let epoch = r.byte()?;
    let mut number = || r.take().map(u16::from_le_bytes);
    let (bones, total, count) = (number()?, number()?, number()?);
    let sane = usize::from(bones) <= MOST_JOINTS && total <= bones && count <= total;
    sane.then_some(())?;
    let moved = (0..count)
        .map(|_| {
            let bone = u16::from_le_bytes(r.take()?);
            let turn = from_small(u32::from_le_bytes(r.take()?));
            let place = if bone & PLACE_TOO != 0 {
                let mut place = [0.0; 3];
                for v in &mut place {
                    *v = f32::from(i16::from_le_bytes(r.take()?)) * STEP;
                }
                Some(place)
            } else {
                None
            };
            let bone = bone & !PLACE_TOO;
            (bone < bones).then_some((bone, turn, place))
        })
        .collect::<Option<_>>()?;
    Some(Moves {
        epoch,
        bones,
        total,
        moved,
    })
}

pub fn unpack(bytes: &[u8]) -> Option<News> {
    let mut r = Reader(bytes);
    let (cars, people) = (r.byte()?, r.byte()?);
    if usize::from(cars) > MOST_CARS || usize::from(people) > MOST_PEOPLE {
        return None;
    }
    let cars = (0..cars)
        .map(|_| unpack_car(&mut r))
        .collect::<Option<_>>()?;
    let people = (0..people)
        .map(|_| unpack_person(&mut r))
        .collect::<Option<_>>()?;
    r.0.is_empty().then_some(News { cars, people })
}

fn spot(r: &mut Reader) -> Option<[f32; 3]> {
    Some([r.float(30_000.0)?, r.float(30_000.0)?, r.float(30_000.0)?])
}

fn unpack_car(r: &mut Reader) -> Option<CarNews> {
    let id = u32::from_le_bytes(r.take()?);
    let has = r.byte().filter(|b| *b < 4)?;
    let place = spot(r)?;
    let turn = car::normal([r.float(1.1)?, r.float(1.1)?, r.float(1.1)?, r.float(1.1)?])?;
    let hurt = Hurt::read(r)?;
    let lamps = Lamps::read(r)?;
    let what = if has & 1 != 0 {
        let model = u64::from_le_bytes(r.take()?);
        (model != 0).then_some(())?;
        Some((model, r.words()?))
    } else {
        None
    };
    let motor = match has & 2 {
        0 => None,
        _ => Some(Motor::read(r)?),
    };
    let pose = unpack_moves(r)?;
    (is_car(id) || is_parked(id)).then_some(CarNews {
        id,
        place,
        turn,
        hurt,
        lamps,
        what,
        motor,
        pose,
    })
}

fn unpack_person(r: &mut Reader) -> Option<PersonNews> {
    let id = u32::from_le_bytes(r.take()?);
    let has = r.byte()?;
    let more = if has & 128 != 0 { r.byte()? } else { 0 };
    let with = With::read(more & 15)?;
    let many = usize::from(more >> 4);
    (many <= MOST_HOLDS).then_some(())?;
    let place = spot(r)?;
    let heading = r.float(10.0)?;
    let lean = if has & 4 != 0 {
        Some(unpack_lean(r)?)
    } else {
        None
    };
    let seat = if has & 2 != 0 {
        let car = u32::from_le_bytes(r.take()?);
        let seat = r.byte()? as i8;
        (car != 0 && (-1..=31).contains(&seat)).then_some(())?;
        Some((car, seat))
    } else {
        None
    };
    let what = if has & 1 != 0 {
        let model = u64::from_le_bytes(r.take()?);
        let (items, marks) = (r.byte()?, r.byte()?);
        (model != 0 && usize::from(marks) <= MOST_MARKS).then_some(())?;
        let clothes = Clothes {
            items: (0..items).map(|_| r.words()).collect::<Option<_>>()?,
            marks: (0..marks).map(|_| r.words()).collect::<Option<_>>()?,
        };
        Some((model, clothes))
    } else {
        None
    };
    let held = if has & 16 != 0 {
        let model = u64::from_le_bytes(r.take()?);
        let place = [r.float(5.0)?, r.float(5.0)?, r.float(5.0)?];
        let turn = from_small(u32::from_le_bytes(r.take()?));
        (model != 0).then_some(())?;
        Some(Held { model, place, turn })
    } else {
        None
    };
    let mut holds = Vec::with_capacity(many);
    for _ in 0..many {
        let model = u64::from_le_bytes(r.take()?);
        let mut place = [0.0; 3];
        for v in &mut place {
            let step = f32::from(i16::from_le_bytes(r.take()?));
            *v = step / f32::from(i16::MAX) * HOLDS_REACH;
        }
        let turn = from_small(u32::from_le_bytes(r.take()?));
        (model != 0).then_some(())?;
        holds.push(Held { model, place, turn });
    }
    let pose = unpack_moves(r)?;
    is_person(id).then_some(PersonNews {
        id,
        place,
        heading,
        lean,
        dead: has & 8 != 0,
        seat,
        what,
        held,
        holds,
        burning: has & 32 != 0,
        carried: has & 64 != 0,
        with,
        pose,
    })
}

/// Somebody in the host's game now.
pub struct Seen {
    pub id: u32,
    pub place: [f32; 3],
    pub heading: f32,
    pub lean: Option<[f32; 4]>,
    pub dead: bool,
    pub seat: Option<Seat>,
    pub model: u64,
    pub clothes: Clothes,
    pub held: Option<Held>,
    pub holds: Vec<Held>,
    pub burning: bool,
    /// A dead body that the player of that game carries, or has just let go.
    pub carried: bool,
    pub with: With,
    pub joints: Joints,
    /// How far the body goes on after each bone, in m. Empty when not known.
    pub reach: Vec<f32>,
    /// Metres from whoever looks.
    pub away: f32,
}

/// Somebody as they were read from the game, for `Seen::from`.
pub struct Raw {
    pub seen: Seen,
    pub body: Source,
    pub parents: Vec<i16>,
}

impl From<Raw> for Seen {
    fn from(raw: Raw) -> Seen {
        let body = Body {
            pose: &raw.body.pose,
            slots: &raw.body.slots,
            parents: &raw.parents,
            pieces: &[],
            follows: &[],
            rests: &[],
            moved: false,
            base_bones: raw.body.base_bones,
        };
        let joints = joints(&body);
        Seen {
            reach: reach(&joints, &raw.parents),
            joints,
            ..raw.seen
        }
    }
}

/// A car as it was read from the game, with its parts where they matter.
pub struct RawCar {
    pub car: Car,
    pub away: f32,
    pub motor: Option<Motor>,
    pub parts: Option<(Source, Vec<i16>)>,
}

impl From<Car> for RawCar {
    fn from(car: Car) -> RawCar {
        RawCar {
            car,
            away: 0.0,
            motor: None,
            parts: None,
        }
    }
}

/// A car of the host's now.
pub struct SeenCar {
    pub car: Car,
    pub away: f32,
    pub motor: Option<Motor>,
    /// None at all when nobody could see them move.
    pub joints: Joints,
}

impl From<RawCar> for SeenCar {
    fn from(raw: RawCar) -> SeenCar {
        let parts = raw.parts.as_ref().map(|(body, parents)| {
            joints(&Body {
                pose: &body.pose,
                slots: &body.slots,
                parents,
                base_bones: body.base_bones,
                pieces: &[],
                follows: &[],
                rests: &[],
                moved: false,
            })
        });
        SeenCar {
            car: raw.car,
            motor: raw.motor,
            away: raw.away,
            joints: parts.unwrap_or_default(),
        }
    }
}

/// What does not change often, and how many more times it is to be told.
struct Owed<T> {
    what: Option<T>,
    times: u8,
}

impl<T: PartialEq + Clone> Owed<T> {
    /// What goes into message `number`, if it fits into what is left.
    fn next(&mut self, now: &T, id: u32, number: u32, size: usize, left: &mut usize) -> Option<T> {
        if self.what.as_ref() != Some(now) {
            self.what = Some(now.clone());
            self.times = TIMES;
        } else if self.times == 0 && number.wrapping_add(id).is_multiple_of(AGAIN) {
            self.times = 1;
        }
        if self.times == 0 || size > *left {
            return None;
        }
        *left -= size;
        self.times -= 1;
        Some(now.clone())
    }
}

struct Told {
    joints: Joints,
    epoch: u8,
    /// The last message with joints.
    posed: u32,
    cursor: usize,
}

/// The host's side: what the guest was told already.
#[derive(Default)]
pub struct Teller {
    people: HashMap<u32, Told>,
    parts: HashMap<u32, Told>,
    cars: HashMap<u32, Owed<(u64, Look)>>,
    looks: HashMap<u32, Owed<(u64, Clothes)>>,
    number: u32,
    /// Messages left in which much is told again.
    repair: u32,
}

fn degrees(a: [f32; 4], b: [f32; 4]) -> f32 {
    let same: f32 = (0..4).map(|i| a[i] * b[i]).sum();
    (2.0 * same.abs().min(1.0).acos()).to_degrees()
}

/// Somebody or something with joints: number, metres away, joints.
type Limbs<'a> = (u32, f32, &'a Joints, &'a [f32]);

/// A bone the body goes on after for so long, in m, has to be right. One with
/// less behind it may be off by more degrees, up to so many times.
const LONG: f32 = 0.45;
const SLACK: f32 = 8.0;

/// Picks what goes into message `number`: `budget` bytes for what moved, and
/// up to `refresh` for some of the rest.
fn moves(
    told: &mut HashMap<u32, Told>,
    all: &[Limbs],
    number: u32,
    budget: usize,
    refresh: usize,
) -> Vec<Moves> {
    told.retain(|id, _| all.iter().any(|a| a.0 == *id));
    // Those who waited longest and are nearest get their joints first.
    let mut order: Vec<usize> = (0..all.len()).collect();
    let urgent = |(id, away, ..): &Limbs| {
        let waited = told.get(id).map_or(8, |t| number.wrapping_sub(t.posed));
        waited as f32 / away.max(5.0)
    };
    order.sort_by(|a, b| urgent(&all[*b]).total_cmp(&urgent(&all[*a])));
    let mut out = vec![Moves::default(); all.len()];
    let mut left = budget;
    for i in order {
        let (id, away, joints, reach) = all[i];
        let told = told.entry(id).or_insert_with(|| Told {
            joints: vec![None; joints.len()],
            epoch: 0,
            posed: number,
            cursor: 0,
        });
        // Another body, or bones that came or went.
        let same = told.joints.len() == joints.len()
            && told
                .joints
                .iter()
                .zip(joints)
                .all(|(t, n)| t.is_none() || n.is_some());
        if !same {
            told.joints = vec![None; joints.len()];
            told.epoch = told.epoch.wrapping_add(1);
        }
        let before = left;
        let most = 1.0 + away * 0.04;
        for (bone, now) in joints.iter().enumerate() {
            if left < 12 {
                break;
            }
            let Some(now) = *now else { continue };
            let was = told.joints[bone];
            let slack = reach
                .get(bone)
                .map_or(1.0, |r| (LONG / r.max(0.01)).clamp(1.0, SLACK));
            let turned = was.is_none_or(|w| degrees(w.turn, now.turn) > most * slack);
            let shifted = was
                .is_none_or(|w| (0..3).any(|n| (w.place[n] - now.place[n]).abs() > 0.004 * most));
            if !turned && !shifted {
                continue;
            }
            left -= if shifted { 12 } else { 6 };
            let place = was.filter(|_| !shifted).map_or(now.place, |w| w.place);
            told.joints[bone] = Some(Joint {
                turn: now.turn,
                place,
            });
            out[i]
                .moved
                .push((bone as u16, now.turn, shifted.then_some(now.place)));
        }
        if left < before {
            told.posed = number;
        }
    }
    // Then some that did not move, in turn: messages get lost.
    let mut left = left.min(refresh);
    let each = (refresh / 12 / all.len().max(1)).clamp(1, 32);
    for ((id, _, joints, _), out) in all.iter().zip(&mut out) {
        let Some(told) = told.get_mut(id) else {
            continue;
        };
        let bones = joints.len();
        let mut again = 0;
        for _ in 0..bones {
            if left < 12 || again == each {
                break;
            }
            let bone = told.cursor % bones;
            told.cursor = bone + 1;
            let (Some(now), Some(_)) = (joints[bone], told.joints[bone]) else {
                continue;
            };
            if out.moved.iter().any(|m| usize::from(m.0) == bone) {
                continue;
            }
            left -= 12;
            again += 1;
            told.joints[bone] = Some(now);
            out.moved.push((bone as u16, now.turn, Some(now.place)));
        }
        out.epoch = told.epoch;
        out.bones = bones as u16;
        out.total = joints.iter().flatten().count() as u16;
    }
    out
}

impl Teller {
    /// A message did not get there: what it told has to be told again.
    pub fn lost(&mut self) {
        self.repair = REPAIR;
    }

    pub fn tell(&mut self, cars: Vec<SeenCar>, people: Vec<Seen>) -> News {
        self.number = self.number.wrapping_add(1);
        let number = self.number;
        let much = usize::from(self.repair > 0);
        self.repair = self.repair.saturating_sub(1);
        self.cars
            .retain(|id, _| cars.iter().any(|c| c.car.id == *id));
        self.looks
            .retain(|id, _| people.iter().any(|p| p.id == *id));
        let limbs: Vec<Limbs> = cars
            .iter()
            .map(|c| (c.car.id, c.away, &c.joints, &[][..]))
            .collect();
        let parts = moves(
            &mut self.parts,
            &limbs,
            number,
            CAR_BUDGET,
            CAR_REFRESH[much],
        );
        let limbs: Vec<Limbs> = people
            .iter()
            .map(|p| (p.id, p.away, &p.joints, &p.reach[..]))
            .collect();
        let poses = moves(&mut self.people, &limbs, number, BUDGET, REFRESH[much]);
        let mut room = CAR_LOOKS;
        let cars = cars
            .into_iter()
            .zip(parts)
            .map(|(SeenCar { car: c, motor, .. }, pose)| {
                let owed = self.cars.entry(c.id).or_insert(Owed {
                    what: None,
                    times: 0,
                });
                CarNews {
                    id: c.id,
                    place: c.place,
                    turn: c.turn,
                    hurt: c.hurt,
                    lamps: c.lamps,
                    what: owed.next(&(c.model, c.look), c.id, number, CAR_LOOK, &mut room),
                    motor,
                    pose,
                }
            })
            .collect();
        let mut room = LOOKS;
        let people = people
            .into_iter()
            .zip(poses)
            .map(|(p, pose)| {
                let owed = self.looks.entry(p.id).or_insert(Owed {
                    what: None,
                    times: 0,
                });
                let size = 10 + p.clothes.items.len() * 8 + p.clothes.marks.len() * 12;
                PersonNews {
                    id: p.id,
                    place: p.place,
                    heading: p.heading,
                    lean: p.lean,
                    dead: p.dead,
                    seat: p.seat,
                    what: owed.next(&(p.model, p.clothes), p.id, number, size, &mut room),
                    held: p.held,
                    holds: p.holds,
                    burning: p.burning,
                    carried: p.carried,
                    with: p.with,
                    pose,
                }
            })
            .collect();
        News { cars, people }
    }
}

/// Somebody as they are to be shown now.
#[derive(Clone)]
pub struct Shown {
    pub id: u32,
    pub place: [f32; 3],
    pub heading: f32,
    pub lean: Option<[f32; 4]>,
    pub dead: bool,
    pub seat: Option<Seat>,
    pub model: u64,
    pub clothes: Arc<Clothes>,
    pub held: Option<Held>,
    pub holds: Vec<Held>,
    pub burning: bool,
    /// A dead body that the player of that game carries, or has just let go.
    pub carried: bool,
    pub with: With,
    /// `None` until all of the body is known.
    pub joints: Option<Arc<Joints>>,
}

/// The same for a car.
#[derive(Clone)]
pub struct ShownCar {
    pub car: Car,
    pub motor: Option<Motor>,
    pub joints: Option<Arc<Joints>>,
}

/// All that is known of a body or of the parts of a car, and what it was one
/// message before.
struct Pose {
    epoch: u8,
    total: u16,
    now: Arc<Joints>,
    was: Arc<Joints>,
    known: usize,
}

impl Pose {
    fn next(old: Option<&Pose>, news: Moves) -> Pose {
        let bones = usize::from(news.bones);
        let was = old
            .filter(|o| o.epoch == news.epoch && o.now.len() == bones)
            .map_or_else(|| Arc::new(vec![None; bones]), |o| o.now.clone());
        let mut joints = Joints::clone(&was);
        for (bone, turn, place) in news.moved {
            let joint = &mut joints[usize::from(bone)];
            // Without a place it is one whose first message got lost.
            if let Some(place) = place.or(joint.map(|j| j.place)) {
                *joint = Some(Joint { turn, place });
            }
        }
        Pose {
            epoch: news.epoch,
            total: news.total,
            known: joints.iter().flatten().count(),
            now: Arc::new(joints),
            was,
        }
    }

    /// `None` until all of it is known.
    fn at(&self, part: f32, smooth: bool) -> Option<Arc<Joints>> {
        if self.known == 0 || self.known != usize::from(self.total) {
            return None;
        }
        if !smooth {
            return Some(self.now.clone());
        }
        let part = part.min(1.0);
        let between = |(a, b): (&Option<Joint>, &Option<Joint>)| {
            let (Some(a), Some(b)) = (a, b) else {
                return *b;
            };
            if a == b {
                return Some(*b);
            }
            Some(Joint {
                turn: turn_between(a.turn, b.turn, part),
                place: [0, 1, 2].map(|i| a.place[i] + (b.place[i] - a.place[i]) * part),
            })
        };
        let all = self.was.iter().zip(self.now.iter());
        Some(Arc::new(all.map(between).collect()))
    }
}

struct Figure {
    news: PersonNews,
    before: ([f32; 3], f32, Option<[f32; 4]>),
    /// What they had in the hands then.
    had: (Option<Held>, Vec<Held>),
    /// How far they are still shown from where the news have them, and how
    /// much further turned.
    off: ([f32; 3], f32),
    what: Option<(u64, Arc<Clothes>)>,
    pose: Pose,
}

struct Ride {
    news: CarNews,
    before: ([f32; 3], [f32; 4]),
    what: Option<(u64, Look)>,
    pose: Pose,
}

/// The short way from one heading to another.
fn turn(from: f32, to: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (to - from + PI).rem_euclid(TAU) - PI
}

impl Figure {
    /// Where the news have them, and which way they look.
    fn told(&self, part: f32) -> ([f32; 3], f32) {
        let (place, heading) = (self.news.place, self.news.heading);
        let (was, was_turned, _) = self.before;
        if far(was, place) {
            return (place, heading);
        }
        (
            [0, 1, 2].map(|i| was[i] + (place[i] - was[i]) * part),
            was_turned + turn(was_turned, heading) * part.min(1.0),
        )
    }

    fn shown(&self, part: f32) -> ([f32; 3], f32) {
        let (place, heading) = self.told(part);
        let (off, turned) = self.off;
        ([0, 1, 2].map(|i| place[i] + off[i]), heading + turned)
    }

    /// Whoever lies or falls turns from one message to the next as well.
    fn lean(&self, part: f32) -> Option<[f32; 4]> {
        let to = self.news.lean?;
        let (was, heading, lean) = self.before;
        if far(was, self.news.place) {
            return Some(to);
        }
        let (sin, cos) = (heading / 2.0).sin_cos();
        let from = lean.unwrap_or([0.0, 0.0, sin, cos]);
        Some(turn_between(from, to, part.min(1.0)))
    }

    /// What they have in the hands moves along with them, not a message ahead.
    fn held(&self, part: f32) -> (Option<Held>, Vec<Held>) {
        let (gun, had) = &self.had;
        let one = |now: &Held, was: Option<&Held>| {
            was.filter(|w| w.model == now.model)
                .map_or(*now, |w| Held::between(w, now, part))
        };
        let gun = self.news.held.map(|now| one(&now, gun.as_ref()));
        let rest = self.news.holds.iter().enumerate();
        (gun, rest.map(|(i, now)| one(now, had.get(i))).collect())
    }

    /// New news: they go on from where they were shown.
    fn ease(&mut self, from: ([f32; 3], f32), part: f32, sums: &mut Sums) {
        let (place, heading) = self.told(part);
        let off = [0, 1, 2].map(|i| from.0[i] - place[i]);
        let long = off.iter().map(|v| v * v).sum::<f32>().sqrt();
        if long > EASES {
            sums.jumps += 1;
            self.off = Default::default();
            return;
        }
        if long > SEEN_OFF {
            sums.eased += 1;
            sums.most = sums.most.max(long);
        }
        self.off = (off, turn(heading, from.1));
    }

    fn fade(&mut self, left: f32) {
        // What nobody can see is nothing: whoever stands is then left alone.
        let faded = |v: f32| if v.abs() < 1e-3 { 0.0 } else { v * left };
        self.off = (self.off.0.map(faded), faded(self.off.1));
    }
}

/// How well the people of the other game could be shown, since the last look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sums {
    /// Frames, and those of them after the newest news.
    pub frames: u32,
    pub guessed: u32,
    /// How often somebody was elsewhere by the news than they were shown, the
    /// farthest in metres, and how often it was too far to be faded.
    pub eased: u32,
    pub most: f32,
    pub jumps: u32,
}

/// The guest's side: plays back what the host told.
#[derive(Default)]
pub struct Stage {
    pub sums: Sums,
    coming: VecDeque<(f64, News)>,
    people: HashMap<u32, Figure>,
    cars: HashMap<u32, Ride>,
    /// The two moments between which it is now.
    from: f64,
    to: f64,
    time: f64,
    /// How late the messages come, how much later than the friend they are to
    /// be shown because of that, and how much later they are now.
    pace: Pace,
    wanted: Option<f64>,
    later: Option<f64>,
}

fn far(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>() > JUMP * JUMP
}

impl Stage {
    /// Moment `number` came in, by our clock at `now`.
    pub fn came(&mut self, now: u64, sent: u64, number: u32) {
        self.pace.add(now as f64, sent as f64, number);
    }

    /// The friend is shown so much later than now.
    pub fn keep_up(&mut self, behind: f64) {
        let wanted = self.pace.wanted();
        self.wanted = wanted.map(|w| (w - behind).clamp(0.0, pace::MOST));
    }

    /// False when it comes too late to be shown.
    pub fn add(&mut self, sent: u64, news: News) -> bool {
        let sent = sent as f64;
        if sent <= self.to {
            return false;
        }
        let at = self.coming.partition_point(|c| c.0 < sent);
        if self.coming.get(at).is_none_or(|c| c.0 != sent) {
            self.coming.insert(at, (sent, news));
        }
        while self.coming.len() > 32 {
            self.take_next();
        }
        true
    }

    /// `time` is the moment of the friend that is shown now.
    pub fn go(&mut self, time: f64) {
        let mut later = self.later.unwrap_or(LATER);
        let passed = (time - later - self.time).max(0.0);
        if let Some(wanted) = self.wanted {
            later += (wanted - later).clamp(-CHANGES * passed, CHANGES * passed);
            self.later = Some(later);
        }
        self.time = time - later;
        let left = (-passed as f32 / 1_000_000.0 / EASE).exp();
        self.people.values_mut().for_each(|f| f.fade(left));
        if self.time > self.to && !self.coming.is_empty() {
            // Where everybody would be now if nothing had come.
            let part = self.part();
            let shown: Vec<_> = self
                .people
                .iter()
                .map(|(id, f)| (*id, f.shown(part)))
                .collect();
            while self.time > self.to && !self.coming.is_empty() {
                self.take_next();
            }
            let part = self.part();
            for (id, from) in shown {
                if let Some(figure) = self.people.get_mut(&id) {
                    figure.ease(from, part, &mut self.sums);
                }
            }
        }
        if self.is_told() {
            self.sums.frames += 1;
            self.sums.guessed += u32::from(self.time > self.to);
        }
        if self.time - self.to > SILENT && !crate::bars::friend_waits() {
            *self = Stage {
                sums: self.sums,
                pace: std::mem::take(&mut self.pace),
                ..Stage::default()
            };
        }
    }

    fn take_next(&mut self) {
        let Some((sent, news)) = self.coming.pop_front() else {
            return;
        };
        self.from = if self.to == 0.0 { sent } else { self.to };
        self.to = sent;
        let mut cars = std::mem::take(&mut self.cars);
        for mut c in news.cars {
            let old = cars.remove(&c.id);
            let before = old
                .as_ref()
                .map_or((c.place, c.turn), |o| (o.news.place, o.news.turn));
            let what = c.what.or(old.as_ref().and_then(|o| o.what));
            let pose = std::mem::take(&mut c.pose);
            let ride = Ride {
                news: c,
                before,
                what,
                pose: Pose::next(old.as_ref().map(|o| &o.pose), pose),
            };
            self.cars.insert(ride.news.id, ride);
        }
        let mut people = std::mem::take(&mut self.people);
        for mut p in news.people {
            let old = people.remove(&p.id);
            let before = old.as_ref().map_or((p.place, p.heading, p.lean), |o| {
                (o.news.place, o.news.heading, o.news.lean)
            });
            let what = p
                .what
                .take()
                .map(|(model, clothes)| (model, Arc::new(clothes)))
                .or_else(|| old.as_ref().and_then(|o| o.what.clone()));
            let pose = std::mem::take(&mut p.pose);
            let had = old.as_ref();
            let had = had.map(|o| (o.news.held, o.news.holds.clone()));
            let figure = Figure {
                news: p,
                before,
                had: had.unwrap_or_default(),
                off: Default::default(),
                what,
                pose: Pose::next(old.as_ref().map(|o| &o.pose), pose),
            };
            self.people.insert(figure.news.id, figure);
        }
    }

    fn part(&self) -> f32 {
        let long = self.to - self.from;
        if long <= 0.0 {
            return 1.0;
        }
        // A little further when the next message is late.
        ((self.time - self.from) / long).clamp(0.0, 1.5) as f32
    }

    /// How much later than the friend they are shown, in milliseconds.
    pub fn later(&self) -> f64 {
        self.later.unwrap_or(LATER) / 1000.0
    }

    /// The host tells about the street now.
    pub fn is_told(&self) -> bool {
        self.to > 0.0
    }

    /// `smooth` as for `people`.
    pub fn cars(&self, smooth: impl Fn([f32; 3]) -> bool) -> Vec<ShownCar> {
        let part = self.part();
        let shown = |r: &Ride| {
            let (model, look) = r.what?;
            let (mut place, mut turn) = (r.news.place, r.news.turn);
            let (was, was_turned) = r.before;
            if !far(was, place) {
                place = [0, 1, 2].map(|i| was[i] + (place[i] - was[i]) * part);
                turn = turn_between(was_turned, turn, part.min(1.0));
            }
            let car = Car {
                id: r.news.id,
                model,
                place,
                turn,
                look,
                hurt: r.news.hurt,
                lamps: r.news.lamps,
            };
            let joints = r.pose.at(part, smooth(place));
            let motor = r.news.motor;
            Some(ShownCar { car, motor, joints })
        };
        let mut cars: Vec<ShownCar> = self.cars.values().filter_map(shown).collect();
        cars.sort_by_key(|c| c.car.id);
        cars
    }

    /// `smooth` says for whom the joints between two messages are worth it.
    pub fn people(&self, smooth: impl Fn([f32; 3]) -> bool) -> Vec<Shown> {
        let part = self.part();
        let shown = |f: &Figure| {
            let (model, clothes) = f.what.clone()?;
            let (place, heading) = f.shown(part);
            let (held, holds) = f.held(part);
            Some(Shown {
                id: f.news.id,
                place,
                heading,
                lean: f.lean(part),
                dead: f.news.dead,
                seat: f.news.seat,
                model,
                clothes,
                held,
                holds,
                burning: f.news.burning,
                carried: f.news.carried,
                with: f.news.with,
                joints: f.pose.at(part, smooth(place)),
            })
        };
        let mut people: Vec<Shown> = self.people.values().filter_map(shown).collect();
        people.sort_by_key(|p| p.id);
        people
    }
}
