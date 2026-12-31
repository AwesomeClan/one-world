//! Makes a moment of a player small: only what changed since one the other side
//! has for sure goes out, and small changes take few bits.
//!
//! Both sides go through a moment with the same `walk`, one writing bits and one
//! reading them, so they can't disagree about the order. What is still not right
//! in the end shows in a check of the whole moment.

use crate::wire::Reader;
use std::collections::VecDeque;
use std::sync::Arc;

/// Bones in the bytes of a player: where the first one begins, how many are the
/// body's and how many come from clothes. A turn of 48 bits and three numbers
/// for the place each, and those of clothes three more for the size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub at: usize,
    pub body: usize,
    pub worn: usize,
}

const BODY: usize = 12;
const WORN: usize = 18;
/// More than any player has.
const MOST_BYTES: usize = 40_000;
const MOST_RUNS: usize = 4;

impl Run {
    fn end(&self) -> usize {
        self.at + self.body * BODY + self.worn * WORN
    }
}

/// A player as bytes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moment {
    pub bytes: Vec<u8>,
    pub runs: Vec<Run>,
}

/// One chance in 2048 steps that a bit is 0.
type Odds = u16;
const EVEN: Odds = 1024;
const LEARNS: u32 = 4;

/// Writes a bit or reads one. What is given counts when writing, what comes
/// back when reading.
trait Way {
    fn bit(&mut self, odds: &mut Odds, bit: u32) -> u32;
    /// So many bits nothing is known about.
    fn raw(&mut self, value: u32, bits: u32) -> u32;
}

/// Writes: a range that gets smaller with each bit.
struct Writes {
    low: u64,
    range: u32,
    held: u8,
    holds: usize,
    out: Vec<u8>,
}

impl Writes {
    fn new(out: Vec<u8>) -> Writes {
        Writes {
            low: 0,
            range: u32::MAX,
            held: 0,
            holds: 1,
            out,
        }
    }

    fn shift(&mut self) {
        let over = (self.low >> 32) as u8;
        // Another carry could still come through a row of 0xFF.
        if (self.low as u32) < 0xFF00_0000 || over != 0 {
            self.out.push(self.held.wrapping_add(over));
            let row = std::mem::take(&mut self.holds) - 1;
            let row = std::iter::repeat_n(0xFFu8.wrapping_add(over), row);
            self.out.extend(row);
            self.held = (self.low >> 24) as u8;
        }
        self.holds += 1;
        self.low = (self.low & 0x00FF_FFFF) << 8;
    }

    fn fill(&mut self) {
        while self.range < 1 << 24 {
            self.range <<= 8;
            self.shift();
        }
    }

    fn done(mut self) -> Vec<u8> {
        (0..5).for_each(|_| self.shift());
        self.out
    }
}

impl Way for Writes {
    fn bit(&mut self, odds: &mut Odds, bit: u32) -> u32 {
        let bound = (self.range >> 11) * u32::from(*odds);
        if bit == 0 {
            self.range = bound;
        } else {
            self.low += u64::from(bound);
            self.range -= bound;
        }
        learn(odds, bit);
        self.fill();
        bit
    }

    fn raw(&mut self, value: u32, bits: u32) -> u32 {
        for at in (0..bits).rev() {
            self.range >>= 1;
            if value >> at & 1 == 1 {
                self.low += u64::from(self.range);
            }
            self.fill();
        }
        value
    }
}

fn learn(odds: &mut Odds, bit: u32) {
    if bit == 0 {
        *odds += (2048 - *odds) >> LEARNS;
    } else {
        *odds -= *odds >> LEARNS;
    }
}

/// Reads the same. Behind the end there are zeros: the check finds it.
struct Reads<'a> {
    code: u32,
    range: u32,
    rest: &'a [u8],
}

impl<'a> Reads<'a> {
    fn new(rest: &'a [u8]) -> Reads<'a> {
        let mut out = Reads {
            code: 0,
            range: u32::MAX,
            rest,
        };
        (0..5).for_each(|_| out.next());
        out
    }

    fn next(&mut self) {
        let byte = self.rest.split_off_first().copied().unwrap_or(0);
        self.code = self.code << 8 | u32::from(byte);
    }

    fn fill(&mut self) {
        while self.range < 1 << 24 {
            self.range <<= 8;
            self.next();
        }
    }
}

impl Way for Reads<'_> {
    fn bit(&mut self, odds: &mut Odds, _: u32) -> u32 {
        let bound = (self.range >> 11) * u32::from(*odds);
        let bit = u32::from(self.code >= bound);
        if bit == 0 {
            self.range = bound;
        } else {
            self.code -= bound;
            self.range -= bound;
        }
        learn(odds, bit);
        self.fill();
        bit
    }

    fn raw(&mut self, _: u32, bits: u32) -> u32 {
        let mut out = 0;
        for _ in 0..bits {
            self.range >>= 1;
            let bit = u32::from(self.code >= self.range);
            self.code -= self.range * bit;
            out = out << 1 | bit;
            self.fill();
        }
        out
    }
}

/// Turns, places and sizes are not alike.
const KINDS: usize = 3;
/// A number has 0 to 16 bits.
const LONGS: usize = 17;

/// What was learned about this moment so far.
struct Known {
    /// For other bytes, by which of the two before were as expected.
    bytes: [[Odds; 256]; 4],
    /// How long a number is, by how long those next to it were.
    long: [[[Odds; 32]; LONGS]; KINDS],
    /// Its two highest bits behind the first one, by how long it is.
    top: [[[Odds; 4]; LONGS]; KINDS],
}

fn byte(way: &mut impl Way, odds: &mut [Odds; 256], value: u8) -> u8 {
    let mut at = 1;
    for n in (0..8).rev() {
        let bit = way.bit(&mut odds[at], u32::from(value) >> n & 1);
        at = at << 1 | bit as usize;
    }
    at as u8
}

/// A number around 0; `about` is how long it probably is.
fn number(way: &mut impl Way, known: &mut Known, kind: usize, about: usize, value: i16) -> i16 {
    // 0, -1, 1, -2 ...
    let folded = (value << 1 ^ value >> 15) as u16 as u32;
    let long = 32 - folded.leading_zeros();
    let odds = &mut known.long[kind][about];
    let mut at = 1usize;
    for n in (0..5).rev() {
        at = at << 1 | way.bit(&mut odds[at], long >> n & 1) as usize;
    }
    let long = (at as u32 & 31).min(16);
    if long < 2 {
        return unfold(long);
    }
    let mut out = 1;
    let mut rest = long - 1;
    let odds = &mut known.top[kind][long as usize];
    let mut at = 1usize;
    for _ in 0..rest.min(2) {
        rest -= 1;
        let bit = way.bit(&mut odds[at], folded >> rest & 1);
        at = at << 1 | bit as usize;
        out = out << 1 | bit;
    }
    let low = way.raw(folded & ((1 << rest) - 1), rest);
    unfold(out << rest | low)
}

fn unfold(v: u32) -> i16 {
    (v >> 1) as i16 ^ -((v & 1) as i16)
}

fn long(v: i16) -> u32 {
    let folded = (v << 1 ^ v >> 15) as u16;
    16 - folded.leading_zeros()
}

/// Bytes that are no bones, beside those that stood there before.
fn others(way: &mut impl Way, known: &mut Known, bytes: &mut [u8], was: &[u8]) {
    let mut lately = 0;
    for (at, now) in bytes.iter_mut().enumerate() {
        let was = was.get(at).copied().unwrap_or(0);
        let off = byte(way, &mut known.bytes[lately], now.wrapping_sub(was));
        *now = was.wrapping_add(off);
        lately = lately << 1 & 3 | usize::from(off != 0);
    }
}

/// The nine numbers of a bone. A turn has three of 15 bits and two that say
/// which one is left out: those are the highest of the first two here.
fn words(bone: &[u8]) -> [u16; 9] {
    let mut out = [0; 9];
    for (to, from) in out.iter_mut().zip(bone.as_chunks::<2>().0) {
        *to = u16::from_le_bytes(*from);
    }
    let turn = u64::from(out[0]) | u64::from(out[1]) << 16 | u64::from(out[2]) << 32;
    for (n, to) in out[..3].iter_mut().enumerate() {
        let part = (turn >> (30 - 15 * n)) as u16 & 0x7FFF;
        *to = part | ((turn >> (45 + n) & 1) as u16) << 15;
    }
    out
}

fn unwords(mut words: [u16; 9], bone: &mut [u8]) {
    let mut turn = 0u64;
    for (n, word) in words[..3].iter().enumerate() {
        turn |= u64::from(word & 0x7FFF) << (30 - 15 * n) | u64::from(word >> 15) << (45 + n);
    }
    for (n, word) in words[..3].iter_mut().enumerate() {
        *word = (turn >> (16 * n)) as u16;
    }
    for (to, from) in bone.as_chunks_mut::<2>().0.iter_mut().zip(words) {
        *to = from.to_le_bytes();
    }
}

fn bones(
    way: &mut impl Way,
    known: &mut Known,
    (bytes, run): (&mut [u8], Run),
    was: Option<(&[u8], Run)>,
) {
    // What the bone before did: those next to each other move alike.
    let mut before = [0i16; 9];
    let mut longs = [8u32; 9];
    // How well it goes for each kind with that and without.
    let mut costs = [[0u32; 2]; KINDS];
    let was = was.filter(|w| (w.1.body, w.1.worn) == (run.body, run.worn));
    let mut at = 0;
    for bone in 0..run.body + run.worn {
        let wide = if bone < run.body { BODY } else { WORN };
        let old = was.map_or([0; 9], |(all, r)| words(&all[r.at + at..][..wide]));
        let here = &mut bytes[run.at + at..][..wide];
        let mut now = words(here);
        let mut beside = longs[0];
        for n in 0..wide / 2 {
            let kind = n / 3;
            let guess = match costs[kind][1] < costs[kind][0] {
                true => before[n],
                false => 0,
            };
            let about = (longs[n] + beside).div_ceil(2) as usize;
            let expected = old[n].wrapping_add_signed(guess);
            let off = now[n].wrapping_sub(expected) as i16;
            let off = number(way, known, kind, about, off);
            now[n] = expected.wrapping_add_signed(off);
            let moved = now[n].wrapping_sub(old[n]) as i16;
            for (cost, off) in costs[kind]
                .iter_mut()
                .zip([moved, moved.wrapping_sub(before[n])])
            {
                *cost = *cost - *cost / 8 + long(off) * 16;
            }
            before[n] = moved;
            longs[n] = long(off);
            beside = longs[n];
        }
        unwords(now, here);
        at += wide;
    }
}

fn walk(way: &mut impl Way, bytes: &mut [u8], runs: &[Run], was: Option<&Moment>) {
    let mut known = Box::new(Known {
        bytes: [[EVEN; 256]; 4],
        long: [[[EVEN; 32]; LONGS]; KINDS],
        top: [[[EVEN; 4]; LONGS]; KINDS],
    });
    let old = was.map_or(&[][..], |w| &w.bytes);
    let olds = was.map_or(&[][..], |w| &w.runs);
    let (mut at, mut old_at) = (0, 0);
    for (n, run) in runs.iter().enumerate() {
        let before = olds.get(n).copied();
        let old_end = before.map_or(old.len(), |r| r.at);
        others(
            way,
            &mut known,
            &mut bytes[at..run.at],
            &old[old_at..old_end],
        );
        bones(way, &mut known, (bytes, *run), before.map(|r| (old, r)));
        (at, old_at) = (run.end(), before.map_or(old.len(), |r| r.end()));
    }
    others(way, &mut known, &mut bytes[at..], &old[old_at..]);
}

fn check(bytes: &[u8]) -> u32 {
    let mix = |all: u32, word: u32| (all ^ word).wrapping_mul(0x0100_0193).rotate_left(5);
    let (words, rest) = bytes.as_chunks::<4>();
    let all = words.iter().fold(bytes.len() as u32, |all, w| {
        mix(all, u32::from_le_bytes(*w))
    });
    rest.iter().fold(all, |all, b| mix(all, u32::from(*b)))
}

/// How it goes out: as it is, or squeezed.
const PLAIN: u8 = 0;
const SQUEEZED: u8 = 1;

/// `was` is one the other side has, and by how much its number is lower.
fn write(now: &Moment, was: Option<(u16, &Moment)>, how: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(now.bytes.len() / 2 + 64);
    out.push(how);
    out.extend(was.map_or(0, |w| w.0).to_le_bytes());
    out.extend((now.bytes.len() as u16).to_le_bytes());
    out.extend(check(&now.bytes).to_le_bytes());
    out.push(now.runs.len() as u8);
    for run in &now.runs {
        for v in [run.at, run.body, run.worn] {
            out.extend((v as u16).to_le_bytes());
        }
    }
    if how == PLAIN {
        out.extend(&now.bytes);
        return out;
    }
    let mut way = Writes::new(out);
    walk(
        &mut way,
        &mut now.bytes.clone(),
        &now.runs,
        was.map(|w| w.1),
    );
    way.done()
}

fn read(bytes: &[u8], known: impl Fn(u16) -> Option<Arc<Moment>>) -> Option<Moment> {
    let mut r = Reader(bytes);
    let how = r.byte()?;
    let back = u16::from_le_bytes(r.take()?);
    let size = usize::from(u16::from_le_bytes(r.take()?));
    let sum = u32::from_le_bytes(r.take()?);
    let many = r.byte().filter(|n| usize::from(*n) <= MOST_RUNS)?;
    let mut runs = Vec::new();
    let mut end = 0;
    for _ in 0..many {
        let [at, body, worn] = [r.take()?, r.take()?, r.take()?].map(u16::from_le_bytes);
        let [at, body, worn] = [at, body, worn].map(usize::from);
        let run = Run { at, body, worn };
        (run.at >= end).then_some(())?;
        end = run.end();
        runs.push(run);
    }
    (end <= size && size <= MOST_BYTES).then_some(())?;
    let bytes = match how {
        PLAIN => r.0.to_vec(),
        SQUEEZED => {
            let was = match back {
                0 => None,
                back => Some(known(back)?),
            };
            let mut bytes = vec![0; size];
            walk(&mut Reads::new(r.0), &mut bytes, &runs, was.as_deref());
            bytes
        }
        _ => return None,
    };
    (bytes.len() == size && check(&bytes) == sum).then_some(Moment { bytes, runs })
}

/// So far back a moment may be that others are told from. They are counted
/// together with those of the street.
const REACH: u32 = 60;
/// As many of our own moments, which is further.
const KEPT: usize = 64;
/// No answer to so many: they go out as they are.
const UNHEARD: u32 = 90;

/// The sender's side.
#[derive(Default)]
pub struct Told {
    sent: VecDeque<(u32, Arc<Moment>)>,
    /// The newest the other side has.
    base: Option<(u32, Arc<Moment>)>,
    unheard: u32,
}

/// What a moment is written with, so that nobody waits for it.
pub struct Plan {
    was: Option<(u16, Arc<Moment>)>,
    plain: bool,
}

impl Plan {
    pub fn write(&self, now: &Moment) -> Vec<u8> {
        if !self.plain {
            let was = self.was.as_ref().map(|(back, was)| (*back, &**was));
            let out = write(now, was, SQUEEZED);
            if out.len() < now.bytes.len() {
                return out;
            }
        }
        write(now, None, PLAIN)
    }

    /// It stands for itself.
    pub fn is_whole(&self) -> bool {
        self.plain || self.was.is_none()
    }
}

impl Told {
    /// For moment `number`, which goes out next.
    pub fn plan(&mut self, number: u32, now: &Arc<Moment>) -> Plan {
        self.unheard = self.unheard.saturating_add(1);
        self.sent.push_back((number, now.clone()));
        if self.sent.len() > KEPT {
            self.sent.pop_front();
        }
        let near = |b: &&(u32, Arc<Moment>)| (1..=REACH).contains(&number.wrapping_sub(b.0));
        let was = self.base.as_ref().filter(near);
        Plan {
            was: was.map(|(of, was)| (number.wrapping_sub(*of) as u16, was.clone())),
            plain: self.unheard > UNHEARD,
        }
    }

    /// The other side has that one.
    pub fn took(&mut self, number: u32) {
        let Some(at) = self.sent.iter().position(|s| s.0 == number) else {
            return;
        };
        // Those before it are of no use any more.
        self.base = self.sent.drain(..=at).next_back();
        self.unheard = 0;
    }
}

/// The other end of it.
#[derive(Default)]
pub struct Heard(VecDeque<(u32, Arc<Moment>)>);

impl Heard {
    /// `None` for what is broken, or told from a moment that never came.
    pub fn read(&mut self, number: u32, bytes: &[u8]) -> Option<Arc<Moment>> {
        let of = |back: u16| {
            let wanted = number.wrapping_sub(back.into());
            let mut all = self.0.iter().rev();
            all.find(|m| m.0 == wanted).map(|m| m.1.clone())
        };
        let now = Arc::new(read(bytes, of)?);
        self.0.push_back((number, now.clone()));
        if self.0.len() > KEPT {
            self.0.pop_front();
        }
        Some(now)
    }
}
