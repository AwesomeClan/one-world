//! What goes over the network. Everything that comes in is checked here: the
//! rest of the mod only sees numbers in a sane range.

use crate::car::{self, Car, Seat};
use crate::skeleton::{Bone, Source};

/// Data per packet, so that no router has to split one.
pub const PART: usize = 1120;
/// Seconds.
pub const DAY: u32 = 86_400;
const MOST_PARTS: usize = 16;
const MOST_BONES: usize = 1024;
/// More seats than any vehicle has.
const MOST_SEAT: i8 = 31;
/// Metres per step of a bone's position: 0.2 mm, up to 6.5 m from the middle.
const STEP: f32 = 0.0002;

#[derive(Debug, PartialEq)]
pub enum Packet<'a> {
    /// Which build of the game the other side runs, and whether they decide
    /// who plays whom.
    Hello {
        game: u32,
        host: bool,
    },
    /// The sender's time, sent back as it is.
    Ping(u64),
    Pong(u64),
    /// A piece of a player.
    Part {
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
}

/// Says which set of saves it is, from its content.
pub type Id = [u8; 16];

/// One player at one moment.
#[derive(Clone)]
pub struct Player {
    pub place: [f32; 3],
    /// In radians.
    pub heading: f32,
    /// The car they drive or drove last.
    pub car: Option<Car>,
    pub seat: Option<Seat>,
    /// Who they play, as the game's number for the name.
    pub character: u32,
    /// The time of day in their game, in seconds.
    pub clock: u32,
    pub body: Source,
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (now, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*now)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take::<1>().map(|[b]| b)
    }

    /// Finite and not beyond `most`.
    fn float(&mut self, most: f32) -> Option<f32> {
        self.take()
            .map(f32::from_le_bytes)
            .filter(|v| v.abs() <= most)
    }
}

pub fn write(packet: &Packet) -> Vec<u8> {
    let mut out = Vec::with_capacity(PART + 16);
    match packet {
        Packet::Hello { game, host } => {
            out.push(0);
            out.extend(game.to_le_bytes());
            out.push((*host).into());
        }
        Packet::Ping(time) => {
            out.push(1);
            out.extend(time.to_le_bytes());
        }
        Packet::Pong(time) => {
            out.push(2);
            out.extend(time.to_le_bytes());
        }
        Packet::Part {
            number,
            sent,
            index,
            count,
            data,
        } => {
            out.push(3);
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
    }
    out
}

pub fn read(bytes: &[u8]) -> Option<Packet<'_>> {
    let mut r = Reader(bytes);
    match r.byte()? {
        0 => Some(Packet::Hello {
            game: u32::from_le_bytes(r.take()?),
            host: r.byte()? != 0,
        }),
        1 => r.take().map(|b| Packet::Ping(u64::from_le_bytes(b))),
        2 => r.take().map(|b| Packet::Pong(u64::from_le_bytes(b))),
        3 => part(r),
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
        _ => None,
    }
}

fn part(mut r: Reader<'_>) -> Option<Packet<'_>> {
    let number = u32::from_le_bytes(r.take()?);
    let sent = u64::from_le_bytes(r.take()?);
    let (index, count) = (r.byte()?, r.byte()?);
    let sane = index < count
        && usize::from(count) <= MOST_PARTS
        && (1..=PART).contains(&r.0.len())
        // Far beyond any play time; keeps sums of times in range.
        && sent < 1 << 50;
    sane.then_some(Packet::Part {
        number,
        sent,
        index,
        count,
        data: r.0,
    })
}

/// A player as bytes.
pub fn pack(p: &Player) -> Vec<u8> {
    let bones = p.body.base_bones.min(MOST_BONES);
    let mut out = Vec::with_capacity(20 + bones / 8 + bones * 12);
    for v in p.place.iter().chain([&p.heading]) {
        out.extend(v.to_le_bytes());
    }
    out.push(u8::from(p.car.is_some()) | u8::from(p.seat.is_some()) << 1);
    if let Some(c) = &p.car {
        out.extend(c.id.to_le_bytes());
        out.extend(c.model.to_le_bytes());
        for v in c.place.iter().chain(&c.turn) {
            out.extend(v.to_le_bytes());
        }
    }
    if let Some((id, seat)) = p.seat {
        out.extend(id.to_le_bytes());
        out.push(seat as u8);
    }
    out.extend(p.character.to_le_bytes());
    out.extend(p.clock.to_le_bytes());
    out.extend((bones as u16).to_le_bytes());
    let known = |bone: usize| {
        let slot = usize::try_from(*p.body.slots.get(bone)?).ok()?;
        p.body.pose.get(slot)
    };
    for eight in (0..bones).step_by(8) {
        let end = (eight + 8).min(bones);
        out.push(
            (eight..end)
                .filter(|b| known(*b).is_some())
                .fold(0, |m, b| m | 1 << (b - eight)),
        );
    }
    for bone in (0..bones).filter_map(known) {
        out.extend(&pack_turn([bone[0], bone[1], bone[2], bone[3]]).to_le_bytes()[..6]);
        for v in &bone[4..7] {
            out.extend(((v / STEP).round() as i16).to_le_bytes());
        }
    }
    out
}

pub fn unpack(bytes: &[u8]) -> Option<Player> {
    let mut r = Reader(bytes);
    let place = [r.float(30_000.0)?, r.float(30_000.0)?, r.float(30_000.0)?];
    let heading = r.float(10.0)?;
    let has = r.byte().filter(|b| *b < 4)?;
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
    let clock = u32::from_le_bytes(r.take()?);
    if clock >= DAY {
        return None;
    }
    let base_bones = usize::from(u16::from_le_bytes(r.take()?));
    if !(1..=MOST_BONES).contains(&base_bones) {
        return None;
    }
    let (mask, rest) = r.0.split_at_checked(base_bones.div_ceil(8))?;
    r.0 = rest;
    let mut slots = vec![-1i16; base_bones];
    let mut pose = Vec::with_capacity(base_bones);
    for (bone, slot) in slots.iter_mut().enumerate() {
        if mask[bone / 8] >> (bone % 8) & 1 == 0 {
            continue;
        }
        let mut turn = [0u8; 8];
        turn[..6].copy_from_slice(&r.take::<6>()?);
        let mut out: Bone = [0.0; 12];
        out[..4].copy_from_slice(&unpack_turn(u64::from_le_bytes(turn)));
        for v in &mut out[4..7] {
            *v = f32::from(i16::from_le_bytes(r.take()?)) * STEP;
        }
        *slot = pose.len() as i16;
        pose.push(out);
    }
    r.0.is_empty().then_some(Player {
        place,
        heading,
        car,
        seat,
        character,
        clock,
        body: Source {
            pose,
            slots,
            base_bones,
        },
    })
}

fn unpack_car(r: &mut Reader) -> Option<Car> {
    let car = Car {
        id: u32::from_le_bytes(r.take()?),
        model: u64::from_le_bytes(r.take()?),
        place: [r.float(30_000.0)?, r.float(30_000.0)?, r.float(30_000.0)?],
        turn: car::normal([r.float(1.1)?, r.float(1.1)?, r.float(1.1)?, r.float(1.1)?])?,
    };
    (car.id != 0 && car.model != 0).then_some(car)
}

/// The three smaller numbers of a turn in 15 bits each, and which one is left out.
fn pack_turn(q: [f32; 4]) -> u64 {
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

fn unpack_turn(bits: u64) -> [f32; 4] {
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
