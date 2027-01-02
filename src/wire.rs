//! What goes over the network. Everything that comes in is checked here: the
//! rest of the mod only sees numbers in a sane range.

use crate::car::{self, Car, Lamps, MOST_WHEELS, Motor, Seat, Slip};
use crate::fight::Hurt;
use crate::fits::Fit;
use crate::skeleton::{Bone, MOST_PIECES, Piece, SIZE, Source};
use crate::squeeze::{Moment, Run};
use crate::world::{MOST_GOAL, MOST_STARS, Sky, Weather, World};

/// Data per packet, so that no router has to split one.
pub const PART: usize = 1120;
/// Seconds.
pub const DAY: u32 = 86_400;
/// Of one message; more are refused. `crowd` sees to it that a street fits.
pub const MOST_PARTS: usize = 36;
/// A body has up to 600, and what they wear can have as many again.
const MOST_BONES: usize = 1536;
/// Steps of a bone's size, which is 1 as it was made and 16 at most.
const SIZES: f32 = 4096.0;
/// The body and the parts of a car, or of two bodies in a cutscene.
const MOST_TOGETHER: usize = 1792;
/// More seats than any vehicle has.
const MOST_SEAT: i8 = 31;
/// Metres per step of a bone's position: 0.2 mm, up to 6.5 m from the middle.
const STEP: f32 = 0.0002;
/// The same for a car: up to 16 m, for the longest ones.
const CAR_STEP: f32 = 0.0005;
/// The game itself takes no more.
pub const MOST_WORN: usize = 255;
pub const MOST_MARKS: usize = 64;
pub const MOST_THINGS: usize = 24;
/// Of parts on one car.
pub const MOST_FITTED: usize = 512;

#[derive(Debug, PartialEq)]
pub enum Packet<'a> {
    /// Which build of the game the other side runs, and whether they decide
    /// who plays whom, and what becomes of their log, see `diary::state`.
    Hello {
        game: u32,
        host: bool,
        log: u8,
    },
    /// The sender's time, sent back as it is.
    Ping(u64),
    /// The time that was sent, and what it is over there.
    Pong(u64, u64),
    /// A piece of a player, or of the people and cars around.
    Part {
        street: bool,
        number: u32,
        /// The sender's time, in millionths of a second.
        sent: u64,
        index: u8,
        count: u8,
        data: &'a [u8],
    },
    /// The host has this set of saves.
    Saves {
        id: Id,
        size: u32,
    },
    /// The guest wants piece `first`, and those after it whose bit is set.
    Want {
        id: Id,
        first: u32,
        more: u32,
    },
    Piece {
        id: Id,
        index: u32,
        data: &'a [u8],
    },
    /// What must arrive, sent again until the other side says it did: nothing
    /// before `oldest` comes any more.
    Events {
        oldest: u32,
        first: u32,
        count: u8,
        data: &'a [u8],
    },
    /// All events before `next` are here, and those after it whose bit is set.
    Got {
        next: u32,
        more: u64,
    },
    /// A moment came in whole and is of use.
    Took {
        street: bool,
        number: u32,
    },
    /// Shots to be seen and heard, see `shots`: nothing before `oldest` comes
    /// any more.
    Shots {
        oldest: u32,
        data: &'a [u8],
    },
    /// All shots before `next` are here, and those after it whose bit is set.
    GotShots {
        next: u32,
        more: u64,
    },
    /// A piece of the guest's log, see `diary`: which start of their game, and
    /// where in it the piece begins.
    Log {
        run: u32,
        at: u32,
        data: &'a [u8],
    },
    /// The log of that start is here up to this place.
    LogGot {
        run: u32,
        next: u32,
    },
    /// Health of whoever plays there, and how they are.
    Bars(crate::bars::Told),
    /// What the player calls themselves.
    Name(&'a [u8]),
}

/// Says which set of saves it is, from its content.
pub type Id = [u8; 16];

/// One player at one moment.
#[derive(Clone)]
pub struct Player {
    pub place: [f32; 3],
    /// In radians.
    pub heading: f32,
    /// The whole turn, for somebody who lies or falls.
    pub lean: Option<[f32; 4]>,
    /// 255 is all of their health, 0 is dead.
    pub health: u8,
    pub burning: bool,
    /// The car they drive or drove last.
    pub car: Option<Car>,
    pub trailer: Option<Car>,
    pub aim: Option<u32>,
    pub seat: Option<Seat>,
    /// Who they play, as the game's number for the name.
    pub character: u32,
    /// Whose body they are shown with, as the game's number for a model, and
    /// `clothes` are for that one. 0: the body of who they play.
    pub guise: u64,
    /// The time of day in their game, in seconds.
    pub clock: u32,
    pub body: Source,
    /// Where the parts of their car are: wheels, doors, steering wheel.
    pub parts: Option<Source>,
    /// The wheels of their car that slide or spin over the ground.
    pub slips: Vec<Slip>,
    /// What the engine of the car they drive does, for its sound.
    pub motor: Option<Motor>,
    pub clothes: Clothes,
    /// What they hold, carry or have dropped.
    pub things: Vec<Thing>,
    /// The train they are on.
    pub ride: Option<Ride>,
    /// Only the host says what the world is like.
    pub world: Option<World>,
    /// The same.
    pub shot: Option<Film>,
    /// The host's story has the screen black.
    pub dark: bool,
    /// Where they put their own marker on the map.
    pub marker: Option<[f32; 3]>,
    /// What a shop fitted to one of the cars, one car after the other.
    pub fitted: Option<Fit>,
}

/// Where somebody stands or sits on a train, seen from the carriage: the
/// trains of the two games are never in quite the same place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ride {
    /// The host's number of the train.
    pub train: u32,
    pub carriage: u8,
    pub place: [f32; 3],
    pub turn: [f32; 4],
}

/// A cutscene of the story: what its camera sees.
#[derive(Clone)]
pub struct Film {
    pub place: [f32; 3],
    /// Around the three axes in radians, as the game's scripts have it.
    pub turn: [f32; 3],
    /// Degrees from top to bottom.
    pub wide: f32,
    /// The friend, if they have a part in it.
    pub you: Option<Actor>,
    /// The host's number of the scene, and how far it is, in seconds. Only for
    /// one the guest's game was told to play too, see `scenes.rs`.
    pub plays: Option<(u32, f32)>,
}

#[derive(Clone)]
pub struct Actor {
    pub place: [f32; 3],
    pub heading: f32,
    pub lean: Option<[f32; 4]>,
    pub body: Source,
}

/// Something in the world, known by its owner's number for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thing {
    pub id: u32,
    pub model: u64,
    pub place: [f32; 3],
    pub turn: [f32; 4],
    /// Its paint.
    pub tint: u8,
    /// How it is carried when somebody may pick it up now, 0 if not.
    pub carry: u32,
    /// How often it went from one to the other: the newest word counts.
    pub turns: u16,
    /// The number is from the one who gets this: their thing, which we have.
    pub yours: bool,
    /// The other one has it; this only repeats where.
    pub away: bool,
    /// What it is as a weapon, once it lies there for whoever takes it.
    pub gun: Option<Gun>,
    /// The same for one that somebody carries, without the bullets in it: only
    /// for what it looks like.
    pub arm: Option<Gun>,
    /// The light on it is on.
    pub lit: bool,
    /// What it sticks to.
    pub on: Option<On>,
}

/// The car something sticks to, by its number, and where on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct On {
    pub car: u32,
    pub place: [f32; 3],
    pub turn: [f32; 4],
}

/// Everything the game needs to make the same weapon once more.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gun {
    pub kind: u32,
    /// Bullets in it.
    pub loaded: u16,
    /// What is on it, 0 for nothing more.
    pub parts: [u32; GUN_PARTS],
}

pub const GUN_PARTS: usize = 12;

/// What someone wears, in the game's own numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clothes {
    /// Each piece and which version of it.
    pub items: Vec<[u32; 2]>,
    /// What is on the skin.
    pub marks: Vec<[u32; 3]>,
}

pub(crate) struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (now, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*now)
    }

    pub fn byte(&mut self) -> Option<u8> {
        self.take::<1>().map(|[b]| b)
    }

    pub fn words<const N: usize>(&mut self) -> Option<[u32; N]> {
        let mut out = [0; N];
        for v in &mut out {
            *v = u32::from_le_bytes(self.take()?);
        }
        Some(out)
    }

    /// Finite and not beyond `most`.
    pub fn float(&mut self, most: f32) -> Option<f32> {
        self.take()
            .map(f32::from_le_bytes)
            .filter(|v| v.abs() <= most)
    }
}

pub fn write(packet: &Packet) -> Vec<u8> {
    let mut out = Vec::with_capacity(PART + 16);
    match packet {
        Packet::Hello { game, host, log } => {
            out.push(0);
            out.extend(game.to_le_bytes());
            out.push((*host).into());
            out.push(*log);
        }
        Packet::Ping(time) => {
            out.push(1);
            out.extend(time.to_le_bytes());
        }
        Packet::Pong(time, now) => {
            out.push(2);
            out.extend(time.to_le_bytes());
            out.extend(now.to_le_bytes());
        }
        Packet::Part {
            street,
            number,
            sent,
            index,
            count,
            data,
        } => {
            out.push(if *street { 7 } else { 3 });
            out.extend(number.to_le_bytes());
            out.extend(sent.to_le_bytes());
            out.push(*index);
            out.push(*count);
            out.extend(*data);
        }
        Packet::Saves { id, size } => {
            out.push(4);
            out.extend(id);
            out.extend(size.to_le_bytes());
        }
        Packet::Want { id, first, more } => {
            out.push(5);
            out.extend(id);
            out.extend(first.to_le_bytes());
            out.extend(more.to_le_bytes());
        }
        Packet::Piece { id, index, data } => {
            out.push(6);
            out.extend(id);
            out.extend(index.to_le_bytes());
            out.extend(*data);
        }
        Packet::Events {
            oldest,
            first,
            count,
            data,
        } => {
            out.push(8);
            out.extend(oldest.to_le_bytes());
            out.extend(first.to_le_bytes());
            out.push(*count);
            out.extend(*data);
        }
        Packet::Got { next, more } => {
            out.push(9);
            out.extend(next.to_le_bytes());
            out.extend(more.to_le_bytes());
        }
        Packet::Took { street, number } => {
            out.push(16);
            out.push((*street).into());
            out.extend(number.to_le_bytes());
        }
        Packet::Shots { oldest, data } => {
            out.push(10);
            out.extend(oldest.to_le_bytes());
            out.extend(*data);
        }
        Packet::GotShots { next, more } => {
            out.push(15);
            out.extend(next.to_le_bytes());
            out.extend(more.to_le_bytes());
        }
        Packet::Log { run, at, data } => {
            out.push(11);
            out.extend(run.to_le_bytes());
            out.extend(at.to_le_bytes());
            out.extend(*data);
        }
        Packet::LogGot { run, next } => {
            out.push(12);
            out.extend(run.to_le_bytes());
            out.extend(next.to_le_bytes());
        }
        Packet::Bars((amounts, status)) => {
            out.push(13);
            amounts.iter().for_each(|v| out.extend(v.to_le_bytes()));
            out.push(*status);
        }
        Packet::Name(name) => {
            out.push(14);
            out.extend(*name);
        }
    }
    out
}

pub fn read(bytes: &[u8]) -> Option<Packet<'_>> {
    let mut r = Reader(bytes);
    match r.byte()? {
        0 => Some(Packet::Hello {
            game: u32::from_le_bytes(r.take()?),
            host: r.byte()? != 0,
            log: r.byte()?,
        }),
        1 => r.take().map(|b| Packet::Ping(u64::from_le_bytes(b))),
        2 => Some(Packet::Pong(
            u64::from_le_bytes(r.take()?),
            u64::from_le_bytes(r.take()?),
        )),
        kind @ (3 | 7) => part(r, kind == 7),
        4 => Some(Packet::Saves {
            id: r.take()?,
            size: u32::from_le_bytes(r.take()?),
        }),
        5 => Some(Packet::Want {
            id: r.take()?,
            first: u32::from_le_bytes(r.take()?),
            more: u32::from_le_bytes(r.take()?),
        }),
        6 => Some(Packet::Piece {
            id: r.take()?,
            index: u32::from_le_bytes(r.take()?),
            data: r.0,
        }),
        8 => Some(Packet::Events {
            oldest: u32::from_le_bytes(r.take()?),
            first: u32::from_le_bytes(r.take()?),
            count: r.byte()?,
            data: r.0,
        }),
        9 => Some(Packet::Got {
            next: u32::from_le_bytes(r.take()?),
            more: u64::from_le_bytes(r.take()?),
        }),
        16 => Some(Packet::Took {
            street: r.byte()? != 0,
            number: u32::from_le_bytes(r.take()?),
        }),
        10 => Some(Packet::Shots {
            oldest: u32::from_le_bytes(r.take()?),
            data: r.0,
        }),
        15 => Some(Packet::GotShots {
            next: u32::from_le_bytes(r.take()?),
            more: u64::from_le_bytes(r.take()?),
        }),
        11 => Some(Packet::Log {
            run: u32::from_le_bytes(r.take()?),
            at: u32::from_le_bytes(r.take()?),
            data: r.0,
        }),
        12 => Some(Packet::LogGot {
            run: u32::from_le_bytes(r.take()?),
            next: u32::from_le_bytes(r.take()?),
        }),
        13 => {
            let mut all = crate::bars::Amounts::default();
            for v in &mut all {
                *v = f32::from_le_bytes(r.take()?);
            }
            Some(Packet::Bars((all, r.byte()?)))
        }
        14 => Some(Packet::Name(r.0)),
        _ => None,
    }
}

fn part(mut r: Reader<'_>, street: bool) -> Option<Packet<'_>> {
    let number = u32::from_le_bytes(r.take()?);
    let sent = u64::from_le_bytes(r.take()?);
    let (index, count) = (r.byte()?, r.byte()?);
    let sane = index < count
        && usize::from(count) <= MOST_PARTS
        && (1..=PART).contains(&r.0.len())
        // Far beyond any play time; keeps sums of times in range.
        && sent < 1 << 50;
    sane.then_some(Packet::Part {
        street,
        number,
        sent,
        index,
        count,
        data: r.0,
    })
}

/// A player as bytes.
pub fn pack(p: &Player) -> Vec<u8> {
    moment(p).bytes
}

/// The same, with where the bones are in it.
pub fn moment(p: &Player) -> Moment {
    let mut runs = Vec::new();
    let bones = |s: &Source| s.slots.len() * 13;
    let mut out = Vec::with_capacity(256 + bones(&p.body) + p.parts.as_ref().map_or(0, bones));
    for v in p.place.iter().chain([&p.heading]) {
        out.extend(v.to_le_bytes());
    }
    // More bones than this together would not go out in one piece.
    let fits = |s: &&Source| sent(s) + sent(&p.body) <= MOST_TOGETHER;
    let parts = p
        .parts
        .as_ref()
        .filter(|s| p.car.is_some() && p.shot.is_none() && fits(s));
    out.push(
        u8::from(p.car.is_some())
            | u8::from(p.seat.is_some()) << 1
            | u8::from(parts.is_some()) << 2
            | u8::from(p.world.is_some()) << 3
            | u8::from(p.lean.is_some()) << 4
            | u8::from(p.burning) << 5
            | u8::from(p.shot.is_some()) << 6
            | u8::from(p.dark) << 7,
    );
    out.push(p.health);
    for v in p.lean.iter().flatten() {
        out.extend(v.to_le_bytes());
    }
    if let Some(c) = &p.car {
        out.extend(c.id.to_le_bytes());
        out.extend(c.model.to_le_bytes());
        for v in c.place.iter().chain(&c.turn) {
            out.extend(v.to_le_bytes());
        }
        for v in &c.look {
            out.extend(v.to_le_bytes());
        }
        out.extend(c.hurt.pack());
        c.lamps.pack(&mut out);
    }
    if let Some((id, seat)) = p.seat {
        out.extend(id.to_le_bytes());
        out.push(seat as u8);
    }
    out.extend(p.character.to_le_bytes());
    out.extend(p.guise.to_le_bytes());
    out.extend(p.clock.to_le_bytes());
    let items = &p.clothes.items[..p.clothes.items.len().min(MOST_WORN)];
    let marks = &p.clothes.marks[..p.clothes.marks.len().min(MOST_MARKS)];
    out.push(items.len() as u8);
    out.push(marks.len() as u8);
    for v in items.iter().flatten().chain(marks.iter().flatten()) {
        out.extend(v.to_le_bytes());
    }
    let things = &p.things[..p.things.len().min(MOST_THINGS)];
    out.push(things.len() as u8);
    things.iter().for_each(|t| pack_thing(&mut out, t));
    out.push(u8::from(p.ride.is_some()));
    if let Some(ride) = &p.ride {
        out.extend(ride.train.to_le_bytes());
        out.push(ride.carriage);
        for v in ride.place.iter().chain(&ride.turn) {
            out.extend(v.to_le_bytes());
        }
    }
    out.push(p.marker.is_some().into());
    for v in p.marker.iter().flatten() {
        out.extend(v.to_le_bytes());
    }
    let fitted = p.fitted.as_ref();
    let fitted = fitted.filter(|f| f.on.len() <= MOST_FITTED && f.off.len() <= MOST_FITTED);
    out.push(fitted.map_or(0, |f| if f.all { 1 } else { 2 }));
    if let Some(fit) = fitted {
        out.extend(fit.car.to_le_bytes());
        for names in [&fit.on, &fit.off] {
            out.extend((names.len() as u16).to_le_bytes());
            for name in names {
                out.extend(name.to_le_bytes());
            }
        }
    }
    let slips = &p.slips[..p.slips.len().min(MOST_WHEELS)];
    out.push(slips.len() as u8);
    for slip in slips {
        slip.pack(&mut out);
    }
    out.push(p.motor.is_some().into());
    if let Some(motor) = &p.motor {
        motor.pack(&mut out);
    }
    if let Some(world) = &p.world {
        out.push(world.weather.is_some().into());
        if let Some(w) = world.weather {
            out.extend(w.from.to_le_bytes());
            out.extend(w.to.to_le_bytes());
            out.extend(w.part.to_le_bytes());
        }
        out.extend(world.pace.to_le_bytes());
        out.push(world.stars);
        let sky = &world.sky;
        for v in [sky.rain, sky.wind, sky.water, sky.waves]
            .iter()
            .chain(&sky.wet)
        {
            out.extend(v.to_le_bytes());
        }
        for v in sky.date {
            out.extend((v.min(u16::MAX.into()) as u16).to_le_bytes());
        }
        let goal = &world.goal[..world.goal.len().min(MOST_GOAL)];
        out.extend((goal.len() as u16).to_le_bytes());
        out.extend(goal);
    }
    runs.push(pack_pose(&mut out, &p.body, STEP));
    if let Some(parts) = parts {
        runs.push(pack_pose(&mut out, parts, CAR_STEP));
    }
    if let Some(shot) = &p.shot {
        let you = shot.you.as_ref().filter(|y| fits(&&y.body));
        let lean = you.and_then(|y| y.lean);
        for v in shot.place.iter().chain(&shot.turn).chain([&shot.wide]) {
            out.extend(v.to_le_bytes());
        }
        let plays = shot.plays;
        out.push(
            u8::from(you.is_some())
                | u8::from(lean.is_some()) << 1
                | u8::from(plays.is_some()) << 2,
        );
        if let Some((own, seconds)) = plays {
            out.extend(own.to_le_bytes());
            out.extend(seconds.to_le_bytes());
        }
        if let Some(you) = you {
            for v in you
                .place
                .iter()
                .chain([&you.heading])
                .chain(lean.iter().flatten())
            {
                out.extend(v.to_le_bytes());
            }
            runs.push(pack_pose(&mut out, &you.body, STEP));
        }
    }
    if let Some(id) = p.aim {
        out.push(0x41);
        out.extend(id.to_le_bytes());
    }
    if let Some(c) = p.trailer {
        out.push(0x54);
        out.extend(c.id.to_le_bytes());
        out.extend(c.model.to_le_bytes());
        for v in c.place.iter().chain(&c.turn) {
            out.extend(v.to_le_bytes());
        }
    }
    Moment { bytes: out, runs }
}

/// What can go without the rest being wrong, with its name for the log.
type Leave = (&'static str, fn(&mut Player));
const LEAVES: [Leave; 11] = [
    ("things", |p| p.things.retain(is_thing)),
    ("marker", |p| p.marker = None),
    ("parts fitted", |p| p.fitted = None),
    ("trailer", |p| p.trailer = None),
    ("aim", |p| p.aim = None),
    ("ride", |p| p.ride = None),
    ("wheels", |p| p.slips.clear()),
    ("engine", |p| p.motor = None),
    ("world", |p| p.world = None),
    ("picture", |p| p.shot = None),
    ("car", |p| {
        (p.car, p.seat, p.parts, p.trailer) = (None, None, None, None);
        p.slips.clear();
        p.motor = None;
    }),
];

fn is_thing(thing: &Thing) -> bool {
    let mut one = Vec::new();
    pack_thing(&mut one, thing);
    unpack_thing(&mut Reader(&one)).is_some()
}

/// The same as `moment`, but read back first, by the rules of the other side:
/// one wrong number would have them throw all of it away. What is wrong stays
/// here, the rest goes. `false` when nothing helps.
pub fn sure_moment(mut p: Player) -> (Moment, bool) {
    let good = |m: &Moment| unpack(&m.bytes).is_some();
    let whole = moment(&p);
    if good(&whole) {
        return (whole, true);
    }
    // One alone, if that is enough, or else one after the other.
    let mut left: Vec<&str> = Vec::new();
    let mut out = LEAVES.iter().find_map(|(name, leave)| {
        let mut less = p.clone();
        leave(&mut less);
        let less = moment(&less);
        good(&less).then(|| {
            left.push(name);
            less
        })
    });
    if out.is_none() {
        for (name, leave) in &LEAVES {
            leave(&mut p);
            left.push(name);
            let less = moment(&p);
            if good(&less) {
                out = Some(less);
                break;
            }
        }
    }
    let told = out.is_some();
    unsure(&match told {
        true => format!("TROUBLE: ours can't be read as it is, left out: {left:?}"),
        false => "TROUBLE: ours can't be read at all".into(),
    });
    (out.unwrap_or(whole), told)
}

/// For the log, but not all of a flood.
pub(crate) fn unsure(what: &str) {
    const MOST: u32 = 40;
    static MANY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if MANY.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < MOST {
        crate::say(what);
    }
}

/// How many bones of it go out: those of clothes and hair only all together.
fn sent(from: &Source) -> usize {
    if from.complete() && from.slots.len() <= MOST_BONES {
        from.slots.len()
    } else {
        from.base_bones.min(MOST_BONES)
    }
}

fn pack_pose(out: &mut Vec<u8>, from: &Source, step: f32) -> Run {
    let bones = sent(from);
    out.extend((bones as u16).to_le_bytes());
    out.extend((from.base_bones.min(bones) as u16).to_le_bytes());
    let pieces = match bones > from.base_bones {
        true => &from.pieces[..],
        false => &[],
    };
    out.push(pieces.len() as u8);
    for piece in pieces {
        out.extend(piece.kind.to_le_bytes());
        out.extend(piece.bones.to_le_bytes());
    }
    let known = |bone: usize| {
        let slot = usize::try_from(*from.slots.get(bone)?).ok()?;
        from.pose.get(slot)
    };
    for eight in (0..bones).step_by(8) {
        let end = (eight + 8).min(bones);
        out.push(
            (eight..end)
                .filter(|b| known(*b).is_some())
                .fold(0, |m, b| m | 1 << (b - eight)),
        );
    }
    let mut run = Run {
        at: out.len(),
        body: 0,
        worn: 0,
    };
    for (at, bone) in (0..bones).filter_map(|b| Some((b, known(b)?))) {
        out.extend(&pack_turn([bone[0], bone[1], bone[2], bone[3]]).to_le_bytes()[..6]);
        for v in &bone[4..7] {
            out.extend(((v / step).round() as i16).to_le_bytes());
        }
        // Cloth stretches.
        if at >= from.base_bones {
            for v in &bone[SIZE] {
                out.extend(((v * SIZES).round() as u16).to_le_bytes());
            }
            run.worn += 1;
        } else {
            run.body += 1;
        }
    }
    run
}

pub fn unpack(bytes: &[u8]) -> Option<Player> {
    let mut r = Reader(bytes);
    let place = [r.float(30_000.0)?, r.float(30_000.0)?, r.float(30_000.0)?];
    let heading = r.float(10.0)?;
    let has = r.byte()?;
    let health = r.byte()?;
    let lean = if has & 16 != 0 {
        Some(unpack_lean(&mut r)?)
    } else {
        None
    };
    let car = if has & 1 != 0 {
        Some(unpack_car(&mut r)?)
    } else {
        None
    };
    let seat = if has & 2 != 0 {
        let id = u32::from_le_bytes(r.take()?);
        let seat = r.byte()? as i8;
        (id != 0 && (-1..=MOST_SEAT).contains(&seat)).then_some(())?;
        Some((id, seat))
    } else {
        None
    };
    let character = u32::from_le_bytes(r.take()?);
    let guise = u64::from_le_bytes(r.take()?);
    let clock = u32::from_le_bytes(r.take()?);
    if clock >= DAY {
        return None;
    }
    let (items, marks) = (r.byte()?, r.byte()?);
    if usize::from(marks) > MOST_MARKS {
        return None;
    }
    let clothes = Clothes {
        items: (0..items).map(|_| r.words()).collect::<Option<_>>()?,
        marks: (0..marks).map(|_| r.words()).collect::<Option<_>>()?,
    };
    let things = r.byte().filter(|n| usize::from(*n) <= MOST_THINGS)?;
    let things = (0..things)
        .map(|_| unpack_thing(&mut r))
        .collect::<Option<_>>()?;
    let ride = match r.byte()? {
        0 => None,
        1 => Some(unpack_ride(&mut r)?),
        _ => return None,
    };
    let marker = match r.byte()? {
        0 => None,
        1 => Some([r.float(30_000.0)?, r.float(30_000.0)?, r.float(30_000.0)?]),
        _ => return None,
    };
    let fitted = match r.byte()? {
        0 => None,
        what @ (1 | 2) => {
            let car = u32::from_le_bytes(r.take()?);
            let mut names = || {
                let many = r.take().map(u16::from_le_bytes);
                let many = many.filter(|n| usize::from(*n) <= MOST_FITTED)?;
                (0..many)
                    .map(|_| Some(u32::from_le_bytes(r.take()?)))
                    .collect::<Option<Vec<u32>>>()
            };
            let (on, off) = (names()?, names()?);
            Some(Fit {
                car,
                all: what == 1,
                on,
                off,
            })
        }
        _ => return None,
    };
    let slips = r.byte().filter(|n| usize::from(*n) <= MOST_WHEELS)?;
    let slips = (0..slips)
        .map(|_| Slip::read(&mut r))
        .collect::<Option<_>>()?;
    let motor = match r.byte()? {
        0 => None,
        1 => Some(Motor::read(&mut r)?),
        _ => return None,
    };
    let world = if has & 8 != 0 {
        Some(unpack_world(&mut r)?)
    } else {
        None
    };
    let body = unpack_pose(&mut r, STEP)?;
    let parts = if has & 4 != 0 {
        car?;
        Some(unpack_pose(&mut r, CAR_STEP)?)
    } else {
        None
    };
    let shot = if has & 64 != 0 {
        Some(unpack_film(&mut r)?)
    } else {
        None
    };
    let aim = if r.0.first() == Some(&0x41) {
        r.byte()?;
        let id = u32::from_le_bytes(r.take()?);
        Some(crate::crowd::is_person(id).then_some(id)?)
    } else {
        None
    };
    let trailer = if r.0.is_empty() {
        None
    } else {
        (r.byte()? == 0x54).then_some(())?;
        let truck = car?;
        let t = Car {
            id: u32::from_le_bytes(r.take()?),
            model: u64::from_le_bytes(r.take()?),
            place: [r.float(30000.)?, r.float(30000.)?, r.float(30000.)?],
            turn: unpack_lean(&mut r)?,
            ..truck
        };
        (t.id != 0 && t.model != 0).then_some(())?;
        (seat == Some((truck.id, car::WHEEL))
            && t.id != truck.id
            && crate::skeleton::apart(t.place, truck.place) < 35.)
            .then_some(t)?
            .into()
    };
    r.0.is_empty().then_some(Player {
        trailer,
        aim,
        place,
        heading,
        lean,
        health,
        burning: has & 32 != 0,
        car,
        seat,
        character,
        guise,
        clock,
        body,
        parts,
        slips,
        motor,
        clothes,
        things,
        world,
        shot,
        dark: has & 128 != 0,
        ride,
        marker,
        fitted,
    })
}

fn unpack_film(r: &mut Reader) -> Option<Film> {
    let place = [r.float(30_000.0)?, r.float(30_000.0)?, r.float(30_000.0)?];
    let turn = [r.float(10.0)?, r.float(10.0)?, r.float(10.0)?];
    let wide = r.float(180.0).filter(|w| *w > 0.0)?;
    let how = r.byte()?;
    let plays = match how & 4 {
        0 => None,
        _ => Some((
            u32::from_le_bytes(r.take()?),
            r.float(crate::scenes::MOST_SECONDS).filter(|s| *s >= 0.0)?,
        )),
    };
    let you = match how & !4 {
        0 => None,
        how @ (1 | 3) => Some(Actor {
            place: [r.float(30_000.0)?, r.float(30_000.0)?, r.float(30_000.0)?],
            heading: r.float(10.0)?,
            lean: if how == 3 {
                Some(unpack_lean(r)?)
            } else {
                None
            },
            body: unpack_pose(r, STEP)?,
        }),
        _ => return None,
    };
    Some(Film {
        place,
        turn,
        wide,
        you,
        plays,
    })
}

pub(crate) fn unpack_lean(r: &mut Reader) -> Option<[f32; 4]> {
    car::normal([r.float(1.1)?, r.float(1.1)?, r.float(1.1)?, r.float(1.1)?])
}

fn unpack_world(r: &mut Reader) -> Option<World> {
    let part = |r: &mut Reader| r.float(1.0).filter(|v| *v >= 0.0);
    let weather = if r.byte()? != 0 {
        Some(Weather {
            from: u32::from_le_bytes(r.take()?),
            to: u32::from_le_bytes(r.take()?),
            part: part(r)?,
        })
    } else {
        None
    };
    let pace = part(r)?;
    let stars = r.byte().filter(|s| *s <= MOST_STARS)?;
    let sky = unpack_sky(r)?;
    let long = usize::from(u16::from_le_bytes(r.take()?));
    let (goal, rest) = r.0.split_at_checked(long)?;
    r.0 = rest;
    (long <= MOST_GOAL && !goal.contains(&0)).then(|| World {
        weather,
        pace,
        goal: goal.to_vec(),
        stars,
        sky,
    })
}

fn unpack_sky(r: &mut Reader) -> Option<Sky> {
    let [rain, wind, water, waves] = [
        r.float(100.0)?,
        r.float(100.0)?,
        r.float(100.0)?,
        r.float(100.0)?,
    ];
    let wet = [r.float(100.0)?, r.float(100.0)?];
    let mut date = [0; 3];
    for v in &mut date {
        *v = u16::from_le_bytes(r.take()?).into();
    }
    let sky = Sky {
        rain,
        wind,
        water,
        waves,
        wet,
        date,
    };
    Some(sky.sane())
}

fn unpack_ride(r: &mut Reader) -> Option<Ride> {
    Some(Ride {
        train: u32::from_le_bytes(r.take()?),
        carriage: r.byte()?,
        // No carriage is longer.
        place: [r.float(60.0)?, r.float(60.0)?, r.float(60.0)?],
        turn: car::normal([r.float(1.1)?, r.float(1.1)?, r.float(1.1)?, r.float(1.1)?])?,
    })
}

fn pack_thing(out: &mut Vec<u8>, t: &Thing) {
    out.extend(t.id.to_le_bytes());
    out.extend(t.model.to_le_bytes());
    for v in t.place.iter().chain(&t.turn) {
        out.extend(v.to_le_bytes());
    }
    out.extend(t.carry.to_le_bytes());
    out.extend(t.turns.to_le_bytes());
    out.push(t.tint);
    out.push(
        u8::from(t.yours)
            | u8::from(t.away) << 1
            | u8::from(t.gun.is_some()) << 2
            | u8::from(t.arm.is_some()) << 3
            | u8::from(t.lit) << 4
            | u8::from(t.on.is_some()) << 5,
    );
    for gun in [&t.gun, &t.arm].into_iter().flatten() {
        pack_gun(out, gun);
    }
    if let Some(on) = &t.on {
        out.extend(on.car.to_le_bytes());
        for v in on.place.iter().chain(&on.turn) {
            out.extend(v.to_le_bytes());
        }
    }
}

fn pack_gun(out: &mut Vec<u8>, gun: &Gun) {
    out.extend(gun.kind.to_le_bytes());
    out.extend(gun.loaded.to_le_bytes());
    let count = gun.parts.iter().rposition(|p| *p != 0).map_or(0, |i| i + 1);
    out.push(count as u8);
    for part in &gun.parts[..count] {
        out.extend(part.to_le_bytes());
    }
}

fn unpack_gun(r: &mut Reader) -> Option<Gun> {
    let mut gun = Gun {
        kind: u32::from_le_bytes(r.take()?),
        loaded: u16::from_le_bytes(r.take()?),
        ..Gun::default()
    };
    let count = r.byte().filter(|n| usize::from(*n) <= GUN_PARTS)?;
    for part in &mut gun.parts[..count.into()] {
        *part = u32::from_le_bytes(r.take()?);
    }
    Some(gun)
}

fn unpack_thing(r: &mut Reader) -> Option<Thing> {
    let mut thing = Thing {
        id: u32::from_le_bytes(r.take()?),
        model: u64::from_le_bytes(r.take()?),
        place: [r.float(30_000.0)?, r.float(30_000.0)?, r.float(30_000.0)?],
        turn: car::normal([r.float(1.1)?, r.float(1.1)?, r.float(1.1)?, r.float(1.1)?])?,
        carry: u32::from_le_bytes(r.take()?),
        turns: u16::from_le_bytes(r.take()?),
        tint: r.byte()?,
        yours: false,
        away: false,
        gun: None,
        arm: None,
        lit: false,
        on: None,
    };
    let what = r.byte()?;
    (thing.yours, thing.away, thing.lit) = (what & 1 != 0, what & 2 != 0, what & 16 != 0);
    if what & 4 != 0 {
        thing.gun = Some(unpack_gun(r)?).filter(|g| g.kind != 0);
    }
    if what & 8 != 0 {
        thing.arm = Some(unpack_gun(r)?).filter(|g| g.kind != 0);
    }
    if what & 32 != 0 {
        thing.on = Some(On {
            car: u32::from_le_bytes(r.take()?),
            // No car is longer.
            place: [r.float(60.0)?, r.float(60.0)?, r.float(60.0)?],
            turn: car::normal([r.float(1.1)?, r.float(1.1)?, r.float(1.1)?, r.float(1.1)?])?,
        });
    }
    (thing.id != 0 && thing.model != 0).then_some(thing)
}

fn unpack_pose(r: &mut Reader, step: f32) -> Option<Source> {
    let bones = usize::from(u16::from_le_bytes(r.take()?));
    let base_bones = usize::from(u16::from_le_bytes(r.take()?));
    if !(1..=MOST_BONES).contains(&bones) || !(1..=bones).contains(&base_bones) {
        return None;
    }
    let pieces = r.byte().filter(|n| usize::from(*n) < MOST_PIECES)?;
    let pieces: Vec<Piece> = (0..pieces)
        .map(|_| {
            Some(Piece {
                kind: u32::from_le_bytes(r.take()?),
                bones: u16::from_le_bytes(r.take()?),
            })
        })
        .collect::<Option<_>>()?;
    let worn: usize = pieces.iter().map(|p| usize::from(p.bones)).sum();
    if base_bones + worn != bones {
        return None;
    }
    let (mask, rest) = r.0.split_at_checked(bones.div_ceil(8))?;
    r.0 = rest;
    let mut slots = vec![-1i16; bones];
    let mut pose = Vec::with_capacity(bones);
    for (bone, slot) in slots.iter_mut().enumerate() {
        if mask[bone / 8] >> (bone % 8) & 1 == 0 {
            continue;
        }
        let mut turn = [0u8; 8];
        turn[..6].copy_from_slice(&r.take::<6>()?);
        let mut out: Bone = [0.0; 12];
        out[..4].copy_from_slice(&unpack_turn(u64::from_le_bytes(turn)));
        for v in &mut out[4..7] {
            *v = f32::from(i16::from_le_bytes(r.take()?)) * step;
        }
        if bone >= base_bones {
            for v in &mut out[SIZE] {
                *v = f32::from(u16::from_le_bytes(r.take()?)) / SIZES;
            }
        }
        *slot = pose.len() as i16;
        pose.push(out);
    }
    Some(Source {
        pose,
        slots,
        base_bones,
        pieces,
    })
}

fn unpack_car(r: &mut Reader) -> Option<Car> {
    let car = Car {
        id: u32::from_le_bytes(r.take()?),
        model: u64::from_le_bytes(r.take()?),
        place: [r.float(30_000.0)?, r.float(30_000.0)?, r.float(30_000.0)?],
        turn: car::normal([r.float(1.1)?, r.float(1.1)?, r.float(1.1)?, r.float(1.1)?])?,
        look: r.words()?,
        hurt: Hurt::read(r)?,
        lamps: Lamps::read(r)?,
    };
    (car.id != 0 && car.model != 0).then_some(car)
}

/// The three smaller numbers of a turn in 15 bits each, and which one is left out.
pub(crate) fn pack_turn(q: [f32; 4]) -> u64 {
    let size = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    let q = if size.is_finite() && size > 1e-6 {
        q.map(|v| v / size)
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    let left = (0..4)
        .max_by(|a, b| q[*a].abs().total_cmp(&q[*b].abs()))
        .unwrap_or(3);
    let sign = q[left].signum();
    let mut out = left as u64;
    for (_, v) in q.iter().enumerate().filter(|(i, _)| *i != left) {
        let whole = (v * sign * std::f32::consts::SQRT_2 * 0.5 + 0.5).clamp(0.0, 1.0);
        out = out << 15 | (whole * 32767.0).round() as u64;
    }
    out
}

pub(crate) fn unpack_turn(bits: u64) -> [f32; 4] {
    let left = (bits >> 45 & 3) as usize;
    let mut q = [0.0; 4];
    let mut rest = 1.0f32;
    for (n, i) in (0..4).filter(|i| *i != left).enumerate() {
        let whole = (bits >> (30 - 15 * n) & 0x7FFF) as f32 / 32767.0;
        q[i] = (whole - 0.5) * std::f32::consts::SQRT_2;
        rest -= q[i] * q[i];
    }
    q[left] = rest.max(0.0).sqrt();
    // Three numbers can be too large together in a broken packet.
    let size = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    q.map(|v| v / size)
}

/// Puts the parts of players together again.
#[derive(Default)]
pub struct Assembler {
    open: Vec<Open>,
    /// Players that never became whole.
    pub lost: u32,
}

struct Open {
    number: u32,
    sent: u64,
    parts: Vec<Option<Vec<u8>>>,
}

impl Assembler {
    /// Returns a player's time and bytes with the last missing part.
    pub fn add(
        &mut self,
        number: u32,
        sent: u64,
        index: u8,
        count: u8,
        data: &[u8],
    ) -> Option<(u64, Vec<u8>)> {
        let at = match self.open.iter().position(|o| o.number == number) {
            Some(at) => at,
            None => {
                if self.open.len() == 4 {
                    self.open.remove(0);
                    self.lost += 1;
                }
                self.open.push(Open {
                    number,
                    sent,
                    parts: vec![None; count.into()],
                });
                self.open.len() - 1
            }
        };
        let open = &mut self.open[at];
        if open.sent != sent || open.parts.len() != usize::from(count) {
            return None;
        }
        *open.parts.get_mut(usize::from(index))? = Some(data.to_vec());
        if open.parts.iter().any(Option::is_none) {
            return None;
        }
        let done = self.open.remove(at);
        Some((
            done.sent,
            done.parts.into_iter().flatten().flatten().collect(),
        ))
    }
}
