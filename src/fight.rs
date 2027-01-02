//! Who may hurt whom, and what of it the other side has to hear. The host's
//! game decides about its people and cars, and each player's own game about
//! that player; whoever moves a car decides about its damage.

use crate::broken::{Broke, Knocked, MOST_PUSH, MOST_SPIN, Moved, Worn};
use crate::dented::Dent;
use crate::doors::Order;
use crate::lights::{self, Held, Light};
use crate::map::Change;
use crate::marks::{MOST_CHANGES, Mark};
use crate::shed::{MOST_GROUPS, Off};
use crate::skeleton::apart;
use crate::talk::{MOST_CAST, MOST_LINE, Talk};
use crate::trains::{self, Train};
use crate::wire::Reader;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// Somebody or something in a message: nobody, the player who sends it, the
/// one who gets it, or else the number the street has them by.
pub const NOBODY: u32 = 0;
pub const MINE: u32 = 1;
pub const YOURS: u32 = 2;
/// The attacker of a hit that is only written down here.
pub const KEPT: u32 = 3;

pub(crate) const MOST_PLACE: f32 = 30_000.0;
/// More than any weapon does at once.
const MOST_HARM: f32 = 100_000.0;
/// Kinds of explosions; the game has far fewer.
const MOST_KIND: i32 = 1000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub victim: u32,
    pub attacker: u32,
    /// Before armour and all that the victim's game works out. Below zero it is
    /// one player's blow on the other, which is felt and does no harm.
    pub amount: f32,
    pub weapon: u32,
    /// The game's number for the bone's name, 0 for none.
    pub bone: u32,
    pub flags: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blast {
    pub kind: i32,
    pub place: [f32; 3],
    pub scale: f32,
    pub shake: f32,
    pub heard: bool,
    pub unseen: bool,
    pub owner: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub shooter: u32,
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub weapon: u32,
    /// 0 for a loud one, 1 for one that is silent by itself, else the name of
    /// what is on the gun and makes it so.
    pub quiet: u32,
}

/// How a car is: body, engine and tank, 255 when whole, which tyres are flat
/// and which windows out. Also used for how much worse it got.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hurt {
    pub parts: [u8; 3],
    pub tyres: u8,
    pub windows: u8,
    /// Rolled down: that is no damage, but it is looked at together.
    pub down: u8,
    pub wrecked: bool,
    pub burning: bool,
}

impl Default for Hurt {
    fn default() -> Self {
        Hurt {
            parts: [255; 3],
            tyres: 0,
            windows: 0,
            down: 0,
            wrecked: false,
            burning: false,
        }
    }
}

impl Hurt {
    /// What happened between `self` and `now`; `None` when it is nothing bad.
    pub fn loss(&self, now: &Hurt) -> Option<Hurt> {
        let loss = Hurt {
            parts: [0, 1, 2].map(|i| self.parts[i].saturating_sub(now.parts[i])),
            tyres: now.tyres & !self.tyres,
            windows: now.windows & !self.windows,
            down: 0,
            wrecked: now.wrecked && !self.wrecked,
            burning: now.burning && !self.burning,
        };
        let more = loss.wrecked || loss.burning || loss.tyres != 0 || loss.windows != 0;
        let any = more || loss.parts.iter().any(|p| *p > 0);
        any.then_some(loss)
    }

    pub fn after(&self, loss: &Hurt) -> Hurt {
        Hurt {
            parts: [0, 1, 2].map(|i| self.parts[i].saturating_sub(loss.parts[i])),
            tyres: self.tyres | loss.tyres,
            windows: self.windows | loss.windows,
            down: self.down & !loss.windows,
            wrecked: self.wrecked || loss.wrecked,
            burning: self.burning || loss.burning,
        }
    }

    pub fn pack(&self) -> [u8; 7] {
        let [a, b, c] = self.parts;
        let how = u8::from(self.wrecked) | u8::from(self.burning) << 1;
        [a, b, c, self.tyres, self.windows, self.down, how]
    }

    pub(crate) fn read(r: &mut Reader) -> Option<Hurt> {
        let [a, b, c, tyres, windows, down, how] = r.take()?;
        (how < 4).then_some(Hurt {
            parts: [a, b, c],
            tyres,
            windows,
            down: down & !windows,
            wrecked: how & 1 != 0,
            burning: how & 2 != 0,
        })
    }
}

/// What somebody is about who goes over to the guest's game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum About {
    Nothing,
    /// They run from the guest.
    Flees,
    /// They are in a fight with the guest.
    Fights,
}

/// What must arrive, once and in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// What `common.rs` has to tell.
    Common(crate::common::Told),
    /// Bags in the boot of a car.
    Boot(crate::boot::Boot),
    /// What somebody does in a car: the radio, windows, the light inside.
    Ride(crate::riding::Told),
    /// Somebody groans or screams.
    Groan(u32, crate::voices::Pain),
    /// An item of ours that lay there was taken, by our own player.
    Gone(u32),
    /// What was taken under the first of the sender's friend's numbers is what
    /// the sender tells of under the second.
    Became(u32, u32),
    /// Whether the friend may take this thing of the sender's now. Only one of
    /// the two may at any time.
    Turn(u32, bool),
    /// The sender can not take this thing of the friend's any more, and has not.
    Freed(u32),
    /// The guest had this one around them when the two met.
    Bring(Box<crate::street::Bring>),
    /// The guest's number of it and the host's, 0 for none.
    Brought(u32, u32),
    /// The guest's player holds this one, or not any more.
    Grip(u32, bool),
    /// Which car hangs on the hook of ours, 0 for none any more.
    Hook(u32, u32),
    /// Native focus starts (zero) or the targeted NPC speaks.
    Contact(u32, u32),
    Hit(Hit),
    Blast(Blast),
    /// Something of ours made a car of theirs worse by this much.
    Loss(u32, Hurt),
    /// What the host's story does with the friend: into a seat, to a place
    /// (they themselves, or the car they drive), and how well they are.
    Sit(u32, i8),
    Go {
        car: bool,
        place: [f32; 3],
        heading: Option<f32>,
    },
    Health(u8),
    /// Something of the host's world set the friend on fire.
    Burn,
    /// A marker on the host's map, by the host's number, and one that is gone.
    Mark(u32, Mark),
    NoMark(u32),
    /// Something a mission of the host's put into the world, by the host's
    /// number; and that it is gone.
    Piece(u32, crate::stage::Piece),
    NoPiece(u32),
    /// A sound a script of the host's plays, by a number of theirs; and that it
    /// is over.
    Noise(u32, crate::noise::Sound),
    NoNoise(u32),
    /// A sound the gun in the friend's hand made that is no shot: a magazine, a
    /// click.
    Click(crate::hook::hook_click::Click),
    /// All fires on the ground there.
    Fires(Vec<[f32; 3]>),
    /// Who aims at the friend in the host's game, and where they are there.
    Aimed([f32; 3], Vec<u32>),
    /// A cutscene of the host's story that has its camera now, and one that is
    /// over, by the host's number.
    Scene(crate::scenes::Told),
    SceneOver(u32),
    /// The friend put one of ours out, with an extinguisher.
    Doused([f32; 3]),
    /// The host's story did something with a door; the number counts up.
    Door(u32, Order),
    /// How far one of us has pushed a door open, in hundredths.
    Swing(u64, i8),
    /// What Jason and Lucia have in the bank.
    /// `true`: what they carry, else what is in the bank.
    Cash(bool, crate::cash::Told),
    /// What a mission of the host does with its music.
    Music(u32),
    /// Something that is said in the host's game, and one that is over.
    Talk(Talk),
    NoTalk(u32),
    /// The host's scripts changed the map.
    Map(Change),
    /// Somebody said something, outside of conversations.
    Words(u32, u32),
    /// Something the host's mission sets for both main characters; without a
    /// value it is over.
    Flag(u16, Option<bool>),
    /// The host's mission hands the friend weapons: which ones, and why.
    Arm(u32, u32),
    /// A junction of the host's, and what its traffic lights do.
    Light(Light),
    /// What a station of the host's plays.
    Song(u32, Song),
    /// A train of the host's.
    Train(Train),
    /// A hit that bleeds: who, and where.
    Bleeds(u32, Bleeding),
    /// Blood on somebody.
    Blood(u32, Blood),
    /// Something hit a pane of glass.
    Glass(Glass),
    /// How marked, sweaty and wet (three times) somebody looks, in hundredths.
    Marked(u32, [u8; 5]),
    /// Something of the world broke.
    Broke(Broke),
    /// Something of the world was pushed and lies still again.
    Moved(Moved),
    /// Something of the world was knocked over, or a piece of it flew off.
    Knocked(Knocked),
    /// Something of the world was damaged and still holds together.
    Worn(Worn),
    /// Out of this car: whoever sends it takes the wheel.
    Take(u32),
    /// The host's game: this person is run by the guest's for now. With whom
    /// they are, how well, what they are about, and their weapon: which, 0 for
    /// none, and whether it is in the hand.
    Lend(u32, u32, u8, About, (u32, bool)),
    /// Whoever says so has them no more, or wants them back; how well.
    Back(u32, u8),
    /// Somebody the guest's game had died there: by which weapon, where it hit
    /// and what the game says of the hit, 0 for not by the guest.
    Died(u32, u32, u32, u64),
    /// The weapon that lay there under this number of theirs is ours now.
    Picked(u32),
    /// We are on the way into this car of theirs, to this seat; `garage::NOT`
    /// for no longer.
    Enter(u32, i8),
    /// Something typed in the chat.
    Say(String),
    /// How a car is dented, or a part of it.
    Dent(u32, Dent),
    /// These parts of a car are gone, and with `true` all others are there again.
    Shed(u32, bool, Off),
}

/// In seconds; some stations play one mix for hours.
const LONGEST_SONG: f32 = 86_400.0;

/// A song (or the news, or an advert) by its kind and its own name.
pub type Track = [u32; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Song {
    /// Where it is and how long, in seconds.
    pub at: f32,
    pub long: f32,
    pub now: Track,
    /// What comes after it, once that is known.
    pub next: Option<Track>,
}

fn number(r: &mut Reader) -> Option<u32> {
    r.take().map(u32::from_le_bytes)
}

fn floats(out: &mut Vec<u8>, values: &[f32]) {
    values.iter().for_each(|v| out.extend(v.to_le_bytes()));
}

fn spot(r: &mut Reader) -> Option<[f32; 3]> {
    Some([
        r.float(MOST_PLACE)?,
        r.float(MOST_PLACE)?,
        r.float(MOST_PLACE)?,
    ])
}

impl Event {
    pub fn pack(&self, out: &mut Vec<u8>) {
        match self {
            Event::Common(told) => told.pack(out),
            Event::Boot(boot) => {
                out.push(45);
                boot.pack(out);
            }
            Event::Ride(told) => told.pack(out),
            Event::Groan(who, pain) => {
                out.push(49);
                out.extend(who.to_le_bytes());
                out.push(pain.kind);
                floats(out, &[pain.hurt]);
            }
            Event::Contact(id, words) => {
                out.push(35);
                out.extend(id.to_le_bytes());
                out.extend(words.to_le_bytes());
            }
            Event::Hit(h) => {
                out.push(0);
                for v in [h.victim, h.attacker, h.weapon, h.bone] {
                    out.extend(v.to_le_bytes());
                }
                floats(out, &[h.amount]);
                out.extend(h.flags.to_le_bytes());
            }
            Event::Blast(b) => {
                out.push(1);
                out.extend(b.kind.to_le_bytes());
                out.extend(b.owner.to_le_bytes());
                floats(out, &b.place);
                floats(out, &[b.scale, b.shake]);
                out.push(u8::from(b.heard) | u8::from(b.unseen) << 1);
            }
            Event::Loss(car, loss) => {
                out.push(2);
                out.extend(car.to_le_bytes());
                out.extend(loss.pack());
            }
            Event::Arm(which, why) => {
                out.push(26);
                out.extend(which.to_le_bytes());
                out.extend(why.to_le_bytes());
            }
            Event::Flag(which, on) => {
                out.push(25);
                out.extend(which.to_le_bytes());
                out.push(on.map_or(2, u8::from));
            }
            Event::Sit(car, seat) => {
                out.push(3);
                out.extend(car.to_le_bytes());
                out.push(*seat as u8);
            }
            Event::Go {
                car,
                place,
                heading,
            } => {
                out.push(4);
                out.push(u8::from(*car) | u8::from(heading.is_some()) << 1);
                floats(out, place);
                floats(out, &[heading.unwrap_or(0.0)]);
            }
            Event::Health(to) => out.extend([5, *to]),
            Event::Burn => out.push(6),
            Event::Mark(id, mark) => {
                out.push(7);
                for v in [*id, mark.style, mark.label, mark.sprite] {
                    out.extend(v.to_le_bytes());
                }
                floats(out, &[mark.scale, mark.round]);
                floats(out, &mark.place);
                out.push(mark.changes.len() as u8);
                for v in &mark.changes {
                    out.extend(v.to_le_bytes());
                }
            }
            Event::NoMark(id) => {
                out.push(8);
                out.extend(id.to_le_bytes());
            }
            Event::Piece(id, piece) => {
                out.push(72);
                out.extend(id.to_le_bytes());
                out.extend(piece.model.to_le_bytes());
                floats(out, &piece.place);
                floats(out, &piece.turn);
                out.push(piece.tint);
                out.extend(piece.on.to_le_bytes());
            }
            Event::NoPiece(id) => {
                out.push(73);
                out.extend(id.to_le_bytes());
            }
            Event::Noise(id, s) => {
                out.push(74);
                for v in [*id, s.set, s.name, s.on, s.source, s.more] {
                    out.extend(v.to_le_bytes());
                }
                out.extend(s.ways);
                floats(out, &s.place);
            }
            Event::NoNoise(id) => {
                out.push(75);
                out.extend(id.to_le_bytes());
            }
            Event::Aimed(at, who) => {
                let who = &who[..who.len().min(crate::aimed::MOST)];
                out.extend([79, who.len() as u8]);
                floats(out, at);
                who.iter().for_each(|w| out.extend(w.to_le_bytes()));
            }
            Event::Scene(told) => {
                use crate::scenes::Who;
                let made = &told.made;
                out.push(80);
                out.extend(told.own.to_le_bytes());
                out.extend(made.name.to_le_bytes());
                out.extend(made.flags.to_le_bytes());
                out.extend(made.list.to_le_bytes());
                floats(out, &made.place);
                floats(out, &made.turn);
                let parts = &told.parts[..told.parts.len().min(crate::scenes::MOST_PARTS)];
                out.push(parts.len() as u8);
                for part in parts {
                    let (kind, id) = match part.who {
                        Who::Host => (0, 0),
                        Who::Guest => (1, 0),
                        Who::Hosts(id) => (2, id),
                        Who::Guests(id) => (3, id),
                    };
                    out.extend(part.role.to_le_bytes());
                    out.extend([kind | u8::from(part.given) << 2, part.how]);
                    out.extend(id.to_le_bytes());
                }
            }
            Event::SceneOver(own) => {
                out.push(81);
                out.extend(own.to_le_bytes());
            }
            Event::Doused(place) => {
                out.push(78);
                floats(out, place);
            }
            Event::Click(click) => {
                out.push(77);
                out.extend(click.at.to_le_bytes());
                out.extend(click.size.to_le_bytes());
            }
            Event::Fires(places) => {
                let places = &places[..places.len().min(crate::noise::MOST_FIRES)];
                out.extend([76, places.len() as u8]);
                places.iter().for_each(|p| floats(out, p));
            }
            Event::Map(change) => {
                let [f, g] = change.flags;
                out.push(15);
                out.push(change.what);
                out.push(u8::from(f) | u8::from(g) << 1);
                out.extend(change.a.to_le_bytes());
                out.extend(change.b.to_le_bytes());
                floats(out, &change.place);
                floats(out, &[change.round]);
            }
            Event::Bleeds(who, b) => {
                out.push(41);
                out.extend(who.to_le_bytes());
                out.extend(b.bone.to_le_bytes());
                out.extend(b.ground.to_le_bytes());
                out.extend(b.with.to_le_bytes());
                out.extend([b.kind, b.end, u8::from(b.out) | u8::from(b.dry) << 1]);
                floats(out, &[b.amount]);
                [b.at, b.from, b.way, b.off, b.swing]
                    .iter()
                    .for_each(|v| floats(out, v));
            }
            Event::Blood(who, blood) => {
                out.push(21);
                out.extend(who.to_le_bytes());
                out.extend(blood.pack.to_le_bytes());
                floats(out, &blood.how);
                let [a, b, c] = blood.flags.map(u8::from);
                out.push(a | b << 1 | c << 2);
            }
            Event::Glass(glass) => {
                out.push(23);
                out.push(glass.how);
                floats(out, &glass.pane);
                floats(out, &glass.at);
                floats(out, &glass.push);
            }
            Event::Marked(who, level) => {
                out.push(22);
                out.extend(who.to_le_bytes());
                out.extend(level);
            }
            Event::Train(train) => {
                out.push(20);
                out.extend(train.id.to_le_bytes());
                out.extend(train.kind.to_le_bytes());
                floats(out, &train.place);
                floats(out, &[train.heading, train.speed]);
            }
            Event::Light(light) => {
                out.push(24);
                for v in [light.node, light.round, light.at] {
                    out.extend(v.to_le_bytes());
                }
                out.push(u8::from(light.held.is_some()));
                if let Some(held) = light.held {
                    out.extend(held.how);
                    out.extend(held.ways.to_le_bytes());
                    out.extend(held.left.to_le_bytes());
                }
            }
            Event::Song(station, song) => {
                out.push(19);
                out.extend(station.to_le_bytes());
                floats(out, &[song.at, song.long]);
                let all = song.now.iter().chain(song.next.iter().flatten());
                out.push(u8::from(song.next.is_some()));
                all.for_each(|v| out.extend(v.to_le_bytes()));
            }
            Event::Words(who, words) => {
                out.push(17);
                out.extend(who.to_le_bytes());
                out.extend(words.to_le_bytes());
            }
            Event::Moved(moved) => {
                out.push(18);
                out.extend(moved.model.to_le_bytes());
                floats(out, &moved.from);
                floats(out, &moved.place);
                out.extend(crate::wire::pack_turn(moved.turn).to_le_bytes());
            }
            Event::Knocked(knocked) => {
                out.push(31);
                out.extend(knocked.model.to_le_bytes());
                floats(out, &knocked.from);
                floats(out, &knocked.place);
                out.extend(crate::wire::pack_turn(knocked.turn).to_le_bytes());
                floats(out, &knocked.push);
                floats(out, &knocked.spin);
                out.push(u8::from(knocked.piece.is_some()));
                out.extend(knocked.piece.unwrap_or(0).to_le_bytes());
            }
            Event::Worn(worn) => {
                out.push(34);
                out.extend(worn.model.to_le_bytes());
                floats(out, &worn.place);
                out.extend(worn.parts.to_le_bytes());
            }
            Event::Broke(broke) => {
                out.push(16);
                out.extend(broke.model.to_le_bytes());
                floats(out, &broke.place);
                out.extend(broke.off.to_le_bytes());
            }
            Event::Talk(talk) => {
                let cast = &talk.cast[..talk.cast.len().min(MOST_CAST)];
                out.push(13);
                out.extend(talk.id.to_le_bytes());
                out.extend(talk.line.to_le_bytes());
                out.push(cast.len() as u8);
                for (role, who) in cast {
                    out.extend(role.to_le_bytes());
                    out.extend(who.to_le_bytes());
                }
            }
            Event::NoTalk(id) => {
                out.push(14);
                out.extend(id.to_le_bytes());
            }
            Event::Music(which) => {
                out.push(12);
                out.extend(which.to_le_bytes());
            }
            Event::Cash(wallet, told) => {
                out.push(11);
                out.push(u8::from(*wallet));
                let now = told.now.map(|now| now.unwrap_or(-1));
                let all = now.iter().chain(&told.sums);
                all.for_each(|a| out.extend(a.to_le_bytes()));
                out.extend(told.start.to_le_bytes());
            }
            Event::Enter(car, seat) => {
                out.push(33);
                out.extend(car.to_le_bytes());
                out.push(*seat as u8);
            }
            Event::Lend(id, group, health, about, (weapon, drawn)) => {
                out.push(37);
                out.extend(id.to_le_bytes());
                out.extend(group.to_le_bytes());
                out.push(*health);
                out.push(*about as u8);
                out.extend(weapon.to_le_bytes());
                out.push(u8::from(*drawn));
            }
            Event::Back(id, health) => {
                out.push(38);
                out.extend(id.to_le_bytes());
                out.push(*health);
            }
            Event::Died(id, weapon, bone, flags) => {
                out.push(39);
                for v in [id, weapon, bone] {
                    out.extend(v.to_le_bytes());
                }
                out.extend(flags.to_le_bytes());
            }
            Event::Hook(truck, car) => {
                out.push(51);
                out.extend(truck.to_le_bytes());
                out.extend(car.to_le_bytes());
            }
            Event::Became(old, new) => {
                out.push(52);
                out.extend(old.to_le_bytes());
                out.extend(new.to_le_bytes());
            }
            Event::Turn(id, yes) => {
                out.push(53);
                out.extend(id.to_le_bytes());
                out.push((*yes).into());
            }
            Event::Bring(what) => {
                out.push(56);
                out.extend(what.key.to_le_bytes());
                out.extend(what.model.to_le_bytes());
                let place = what.place.iter().chain(&what.turn);
                place.for_each(|v| out.extend(v.to_le_bytes()));
                out.push(what.look.is_some().into());
                let look = what.look.iter().flatten();
                look.for_each(|v| out.extend(v.to_le_bytes()));
                let (car, seat) = what.seat.unwrap_or_default();
                out.extend(car.to_le_bytes());
                out.extend(seat.to_le_bytes());
                out.push(what.clothes.items.len() as u8);
                let items = what.clothes.items.iter().flatten();
                let marks = what.clothes.marks.iter().flatten();
                let all = items.chain(marks);
                all.for_each(|v| out.extend(v.to_le_bytes()));
            }
            Event::Brought(key, id) => {
                out.push(57);
                out.extend(key.to_le_bytes());
                out.extend(id.to_le_bytes());
            }
            Event::Grip(id, holds) => {
                out.push(58);
                out.extend(id.to_le_bytes());
                out.push((*holds).into());
            }
            Event::Freed(id) => {
                out.push(54);
                out.extend(id.to_le_bytes());
            }
            Event::Gone(id) => {
                out.push(50);
                out.extend(id.to_le_bytes());
            }
            Event::Picked(id) => {
                out.push(36);
                out.extend(id.to_le_bytes());
            }
            Event::Take(car) => {
                out.push(29);
                out.extend(car.to_le_bytes());
            }
            Event::Say(text) => {
                out.push(28);
                out.extend((text.len() as u16).to_le_bytes());
                out.extend(text.as_bytes());
            }
            Event::Dent(car, dent) => {
                out.push(27);
                out.extend(car.to_le_bytes());
                out.extend(dent.points.to_le_bytes());
                out.extend(dent.first.to_le_bytes());
                floats(out, &[dent.step]);
                out.push(dent.moves.len() as u8);
                for (on, by) in &dent.moves {
                    out.push(*on);
                    out.extend(by.map(|v| v as u8));
                }
            }
            Event::Shed(car, anew, off) => {
                out.push(30);
                out.extend(car.to_le_bytes());
                out.push(*anew as u8);
                out.push(off.len() as u8);
                out.extend(off);
            }
            Event::Swing(door, open) => {
                out.push(10);
                out.extend(door.to_le_bytes());
                out.push(*open as u8);
            }
            Event::Door(number, order) => {
                out.push(9);
                out.extend(number.to_le_bytes());
                out.extend(order.door.to_le_bytes());
                out.push(order.what);
                for v in order.with {
                    out.extend(v.to_le_bytes());
                }
            }
        }
    }

    pub(crate) fn read(r: &mut Reader) -> Option<Event> {
        match r.byte()? {
            what @ 60..=69 => crate::common::Told::read(what, r).map(Event::Common),
            35 => {
                let [id, words] = r.words()?;
                crate::crowd::is_person(id).then_some(Event::Contact(id, words))
            }
            0 => {
                let [victim, attacker, weapon, bone] = r.words()?;
                let amount = r.float(MOST_HARM)?;
                let flags = u64::from_le_bytes(r.take()?);
                let felt = victim == YOURS && attacker == MINE;
                ((amount >= 0.0 || felt) && victim != NOBODY).then_some(Event::Hit(Hit {
                    victim,
                    attacker,
                    amount,
                    weapon,
                    bone,
                    flags,
                }))
            }
            1 => {
                let kind = i32::from_le_bytes(r.take()?);
                let owner = u32::from_le_bytes(r.take()?);
                let place = spot(r)?;
                let (scale, shake) = (r.float(100.0)?, r.float(100.0)?);
                let how = r.byte().filter(|b| *b < 4)?;
                ((0..MOST_KIND).contains(&kind)).then_some(Event::Blast(Blast {
                    kind,
                    place,
                    scale,
                    shake,
                    heard: how & 1 != 0,
                    unseen: how & 2 != 0,
                    owner,
                }))
            }
            2 => {
                let car = u32::from_le_bytes(r.take()?);
                let loss = Hurt::read(r)?;
                (car != 0).then_some(Event::Loss(car, loss))
            }
            3 => {
                let car = u32::from_le_bytes(r.take()?);
                let seat = r.byte()? as i8;
                (car != 0 && (-1..=31).contains(&seat)).then_some(Event::Sit(car, seat))
            }
            4 => {
                let how = r.byte().filter(|b| *b < 4)?;
                let place = spot(r)?;
                let heading = r.float(10.0)?;
                Some(Event::Go {
                    car: how & 1 != 0,
                    place,
                    heading: (how & 2 != 0).then_some(heading),
                })
            }
            5 => Some(Event::Health(r.byte()?)),
            6 => Some(Event::Burn),
            45 => crate::boot::Boot::read(r).map(Event::Boot),
            49 => {
                let (who, kind) = (number(r)?, r.byte()?);
                let hurt = r.float(100_000.0)?;
                (u32::from(kind) < crate::voices::KINDS)
                    .then_some(Event::Groan(who, crate::voices::Pain { kind, hurt }))
            }
            what @ (46..=48 | 70..=71) => crate::riding::Told::read(what, r).map(Event::Ride),
            7 => {
                let [id, style, label, sprite] = [number(r)?, number(r)?, number(r)?, number(r)?];
                let [scale, round] = [r.float(100.0)?, r.float(30_000.0)?];
                let place = [r.float(30_000.0)?, r.float(30_000.0)?, r.float(30_000.0)?];
                let count = r.byte().map(usize::from).filter(|c| *c <= MOST_CHANGES)?;
                let changes = (0..count).map(|_| number(r)).collect::<Option<_>>()?;
                (style != 0 && scale >= 0.0 && round >= 0.0).then_some(())?;
                Some(Event::Mark(
                    id,
                    Mark {
                        style,
                        label,
                        sprite,
                        changes,
                        scale,
                        round,
                        place,
                    },
                ))
            }
            8 => Some(Event::NoMark(number(r)?)),
            72 => {
                let id = number(r)?;
                let model = u64::from_le_bytes(r.take()?);
                let place = spot(r)?;
                let turn = [r.float(1.1)?, r.float(1.1)?, r.float(1.1)?, r.float(1.1)?];
                let piece = crate::stage::Piece {
                    model,
                    place,
                    turn: crate::car::normal(turn)?,
                    tint: r.byte()?,
                    on: number(r)?,
                };
                (model != 0).then_some(Event::Piece(id, piece))
            }
            73 => Some(Event::NoPiece(number(r)?)),
            74 => {
                let [id, set, name] = [number(r)?, number(r)?, number(r)?];
                let [on, source, more] = [number(r)?, number(r)?, number(r)?];
                let sound = crate::noise::Sound {
                    set,
                    name,
                    on,
                    source,
                    more,
                    ways: r.take()?,
                    place: spot(r)?,
                };
                (set != 0 && name != 0).then_some(Event::Noise(id, sound))
            }
            75 => Some(Event::NoNoise(number(r)?)),
            78 => Some(Event::Doused(spot(r)?)),
            80 => {
                use crate::scenes::{MOST_PARTS, Part, Told, Who};
                let own = number(r)?;
                let made = crate::hook::hook_scenes::Made {
                    name: number(r)?,
                    flags: u64::from_le_bytes(r.take()?),
                    list: number(r)?,
                    place: spot(r)?,
                    turn: [r.float(10.0)?, r.float(10.0)?, r.float(10.0)?],
                };
                let count = r.byte().map(usize::from).filter(|c| *c <= MOST_PARTS)?;
                let part = |r: &mut Reader| {
                    let role = number(r)?;
                    let [kind, how] = r.take()?;
                    let id = number(r)?;
                    let who = match kind & 3 {
                        0 => Who::Host,
                        1 => Who::Guest,
                        2 => Who::Hosts(id),
                        _ => Who::Guests(id),
                    };
                    let is = crate::crowd::is_person(id) || crate::crowd::is_car(id);
                    (kind < 8 && role != 0 && (kind & 3 < 2 || is)).then_some(Part {
                        role,
                        who,
                        how,
                        given: kind & 4 != 0,
                    })
                };
                let parts = (0..count).map(|_| part(r)).collect::<Option<_>>()?;
                (own != 0 && made.name != 0).then_some(Event::Scene(Told { own, made, parts }))
            }
            81 => Some(Event::SceneOver(number(r)?)),
            79 => {
                let count = r.byte().map(usize::from);
                let count = count.filter(|c| *c <= crate::aimed::MOST)?;
                let at = spot(r)?;
                let who = (0..count).map(|_| number(r)).collect::<Option<_>>()?;
                Some(Event::Aimed(at, who))
            }
            77 => {
                let (at, size) = (number(r)?, number(r)?);
                let click = crate::hook::hook_click::Click { at, size };
                (at != 0 && at < size).then_some(Event::Click(click))
            }
            76 => {
                let count = r.byte().map(usize::from);
                let count = count.filter(|c| *c <= crate::noise::MOST_FIRES)?;
                let places = (0..count).map(|_| spot(r)).collect::<Option<_>>()?;
                Some(Event::Fires(places))
            }
            9 => {
                let id = number(r)?;
                let order = Order {
                    door: u64::from_le_bytes(r.take()?),
                    what: r.byte()?,
                    with: r.words()?,
                };
                order.is_good().then_some(Event::Door(id, order))
            }
            13 => {
                let id = number(r)?;
                let line = u16::from_le_bytes(r.take()?);
                let count = r.byte().map(usize::from).filter(|c| *c <= MOST_CAST)?;
                let one = |_| Some((number(r)?, number(r)?));
                let cast = (0..count).map(one).collect::<Option<_>>()?;
                (id != 0 && line <= MOST_LINE).then_some(Event::Talk(Talk { id, line, cast }))
            }
            14 => Some(Event::NoTalk(number(r)?)),
            41 => {
                let who = number(r)?;
                let bone = number(r)?;
                let ground = u64::from_le_bytes(r.take()?);
                let with = number(r)?;
                let kind = r.byte().filter(|k| *k < 16)?;
                let end = r.byte().filter(|e| *e < 12)?;
                let bits = r.byte().filter(|b| *b < 4)?;
                let amount = r.float(MOST_HARM)?;
                let mut three = |most: f32| Some([r.float(most)?, r.float(most)?, r.float(most)?]);
                let told = Bleeding {
                    bone,
                    ground,
                    with,
                    kind,
                    end,
                    out: bits & 1 != 0,
                    dry: bits & 2 != 0,
                    amount,
                    // A hit is on the body, close to the bone.
                    at: three(5.0)?,
                    from: three(2000.0)?,
                    way: three(100.0)?,
                    off: three(100.0)?,
                    swing: three(100.0)?,
                };
                Some(Event::Bleeds(who, told))
            }
            21 => {
                let who = number(r)?;
                let pack = number(r)?;
                let how = [r.float(1000.0)?, r.float(1000.0)?];
                let flags = r.byte().filter(|b| *b < 8)?;
                let flags = [1, 2, 4].map(|bit| flags & bit != 0);
                Some(Event::Blood(who, Blood { pack, how, flags }))
            }
            23 => {
                let how = r.byte()?;
                Some(Event::Glass(Glass {
                    how,
                    pane: spot(r)?,
                    at: spot(r)?,
                    push: [r.float(1e6)?, r.float(1e6)?, r.float(1e6)?],
                }))
            }
            22 => {
                let who = number(r)?;
                let mut looks = [0; 5];
                for level in &mut looks {
                    *level = r.byte().filter(|l| *l <= 100)?;
                }
                Some(Event::Marked(who, looks))
            }
            20 => {
                let train = Train {
                    id: number(r)?,
                    kind: number(r)?,
                    place: spot(r)?,
                    heading: r.float(7.0)?,
                    speed: r.float(trains::FASTEST)?,
                };
                (train.kind != 0).then_some(Event::Train(train))
            }
            33 => {
                let car = u32::from_le_bytes(r.take()?);
                let [seat] = r.take::<1>()?.map(|s| s as i8);
                (crate::garage::NOT..16)
                    .contains(&seat)
                    .then_some(Event::Enter(car, seat))
            }
            30 => {
                let car = number(r)?;
                let anew = match r.byte()? {
                    0 => false,
                    1 => true,
                    _ => return None,
                };
                let count = r.byte()?;
                let one = |_| r.byte().filter(|g| *g < MOST_GROUPS);
                let off = (0..count).map(one).collect::<Option<Off>>()?;
                (car != 0 && (anew || count > 0)).then_some(Event::Shed(car, anew, off))
            }
            37 => {
                let [id, group] = r.words()?;
                let health = r.byte()?;
                let about = match r.byte()? {
                    0 => About::Nothing,
                    1 => About::Flees,
                    2 => About::Fights,
                    _ => return None,
                };
                let [weapon] = r.words()?;
                let arms = (weapon, r.byte()? != 0);
                let known = crate::crowd::is_person(id);
                known.then_some(Event::Lend(id, group, health, about, arms))
            }
            38 => {
                let [id] = r.words()?;
                let health = r.byte()?;
                crate::crowd::is_person(id).then_some(Event::Back(id, health))
            }
            39 => {
                let [id, weapon, bone] = r.words()?;
                let flags = u64::from_le_bytes(r.take()?);
                crate::crowd::is_person(id).then_some(Event::Died(id, weapon, bone, flags))
            }
            51 => {
                let [truck, car] = r.words()?;
                (truck != 0 && truck != car).then_some(Event::Hook(truck, car))
            }
            52 => {
                let [old, new] = r.words()?;
                Some(Event::Became(old, new))
            }
            53 => {
                let id = u32::from_le_bytes(r.take()?);
                let [yes] = r.take()?;
                Some(Event::Turn(id, yes != 0))
            }
            56 => {
                let key = u32::from_le_bytes(r.take()?);
                let model = u64::from_le_bytes(r.take()?);
                let mut place = [0.0; 3];
                for v in &mut place {
                    *v = r.float(MOST_PLACE)?;
                }
                let mut turn = [0.0; 4];
                for v in &mut turn {
                    *v = r.float(1.1)?;
                }
                let look = match r.byte()? {
                    0 => None,
                    1 => Some(r.words()?),
                    _ => return None,
                };
                let car = u32::from_le_bytes(r.take()?);
                let seat = i8::from_le_bytes(r.take()?);
                let many = usize::from(r.byte()?);
                let mut clothes = crate::wire::Clothes::default();
                for _ in 0..many {
                    clothes.items.push(r.words()?);
                }
                while !r.0.is_empty() {
                    clothes.marks.push(r.words()?);
                }
                (key != 0 && model != 0).then(|| {
                    Event::Bring(Box::new(crate::street::Bring {
                        key,
                        model,
                        place,
                        turn,
                        look,
                        seat: (car != 0).then_some((car, seat)),
                        clothes,
                    }))
                })
            }
            57 => {
                let [key, id] = r.words()?;
                Some(Event::Brought(key, id))
            }
            58 => {
                let [id] = r.words()?;
                let holds = r.byte()? != 0;
                crate::crowd::is_person(id).then_some(Event::Grip(id, holds))
            }
            54 => Some(Event::Freed(u32::from_le_bytes(r.take()?))),
            50 => Some(Event::Gone(u32::from_le_bytes(r.take()?))),
            36 => Some(Event::Picked(u32::from_le_bytes(r.take()?))),
            29 => Some(Event::Take(u32::from_le_bytes(r.take()?))),
            28 => {
                let long = usize::from(u16::from_le_bytes(r.take()?));
                if long > crate::chat::MOST_BYTES {
                    return None;
                }
                let (text, rest) = r.0.split_at_checked(long)?;
                r.0 = rest;
                let text = std::str::from_utf8(text).ok()?;
                (crate::chat::clean(text).as_deref() == Some(text))
                    .then(|| Event::Say(text.to_string()))
            }
            27 => {
                let car = number(r)?;
                let points = u16::from_le_bytes(r.take()?);
                let first = u16::from_le_bytes(r.take()?);
                let step = r.float(1.0)?;
                let count = r.byte()?;
                let one = |_| Some((r.byte()?, r.take::<3>()?.map(|v| v as i8)));
                let moves = (0..count).map(one).collect::<Option<_>>()?;
                let dent = Dent {
                    points,
                    first,
                    step,
                    moves,
                };
                (car != 0 && dent.is_good()).then_some(Event::Dent(car, dent))
            }
            26 => match (number(r)?, number(r)?) {
                (0, _) => None,
                (which, why) => Some(Event::Arm(which, why)),
            },
            25 => {
                let which = u16::from_le_bytes(r.take()?);
                let on = match r.byte()? {
                    0 => Some(false),
                    1 => Some(true),
                    2 => None,
                    _ => return None,
                };
                (which < crate::hook::FLAGS).then_some(Event::Flag(which, on))
            }
            24 => {
                let [node, round, at] = [number(r)?, number(r)?, number(r)?];
                let held = match r.byte()? != 0 {
                    true => Some(Held {
                        how: r.take()?,
                        ways: u16::from_le_bytes(r.take()?),
                        left: number(r)?,
                    }),
                    false => None,
                };
                let light = Light {
                    node,
                    round,
                    at,
                    held,
                };
                let fits = (1..=lights::LONGEST).contains(&round) && at < round;
                fits.then_some(Event::Light(light))
            }
            19 => {
                let station = number(r)?;
                let (at, long) = (r.float(LONGEST_SONG)?, r.float(LONGEST_SONG)?);
                let more = r.byte()? != 0;
                let now = [number(r)?, number(r)?];
                let next = match more {
                    true => Some([number(r)?, number(r)?]),
                    false => None,
                };
                Some(Event::Song(
                    station,
                    Song {
                        at,
                        long,
                        now,
                        next,
                    },
                ))
            }
            17 => Some(Event::Words(number(r)?, number(r)?)),
            18 => {
                let moved = Moved {
                    model: u64::from_le_bytes(r.take()?),
                    from: spot(r)?,
                    place: spot(r)?,
                    turn: crate::wire::unpack_turn(u64::from_le_bytes(r.take()?)),
                };
                (moved.model != 0).then_some(Event::Moved(moved))
            }
            31 => {
                let vector = |r: &mut Reader, most: f32| {
                    Some([r.float(most)?, r.float(most)?, r.float(most)?])
                };
                let knocked = Knocked {
                    model: u64::from_le_bytes(r.take()?),
                    from: spot(r)?,
                    place: spot(r)?,
                    turn: crate::wire::unpack_turn(u64::from_le_bytes(r.take()?)),
                    push: vector(r, MOST_PUSH)?,
                    spin: vector(r, MOST_SPIN)?,
                    piece: {
                        let piece = r.byte().filter(|p| *p < 2)? != 0;
                        let off = u64::from_le_bytes(r.take()?);
                        piece.then_some(off)
                    },
                };
                (knocked.model != 0).then_some(Event::Knocked(knocked))
            }
            34 => {
                let worn = Worn {
                    model: u64::from_le_bytes(r.take()?),
                    place: spot(r)?,
                    parts: u64::from_le_bytes(r.take()?),
                };
                (worn.model != 0 && worn.parts != 0).then_some(Event::Worn(worn))
            }
            16 => {
                let model = u64::from_le_bytes(r.take()?);
                let place = spot(r)?;
                let off = u64::from_le_bytes(r.take()?);
                let broke = Broke { model, place, off };
                (model != 0 && off != 0).then_some(Event::Broke(broke))
            }
            15 => {
                let what = r.byte()?;
                let flags = r.byte().filter(|f| *f < 4)?;
                let change = Change {
                    what,
                    flags: [flags & 1 != 0, flags & 2 != 0],
                    a: u64::from_le_bytes(r.take()?),
                    b: u64::from_le_bytes(r.take()?),
                    place: spot(r)?,
                    round: r.float(1_000.0)?,
                };
                change.is_good().then_some(Event::Map(change))
            }
            12 => Some(Event::Music(u32::from_le_bytes(r.take()?))),
            11 => {
                let wallet = r.byte().filter(|w| *w < 2)? == 1;
                let mut all = [0i64; 4];
                for amount in &mut all {
                    *amount = i64::from_le_bytes(r.take()?);
                }
                let [a, b, sums @ ..] = all;
                let good = [a, b].iter().all(|a| (-1..MOST_MONEY).contains(a))
                    && sums.iter().all(|a| a.abs() < MOST_MONEY);
                let start = u32::from_le_bytes(r.take()?);
                let told = crate::cash::Told {
                    now: [a, b].map(|a| (a >= 0).then_some(a)),
                    start,
                    sums,
                };
                good.then_some(Event::Cash(wallet, told))
            }
            10 => {
                let door = u64::from_le_bytes(r.take()?);
                let open = r.byte()? as i8;
                (door != 0 && (-100..=100).contains(&open)).then_some(Event::Swing(door, open))
            }
            _ => None,
        }
    }
}

const MOST_MONEY: i64 = crate::cash::MOST;

/// Events wait here until the other side has them.
#[derive(Default)]
pub struct Outbox {
    next: u32,
    waiting: VecDeque<Waiting>,
    /// How many events went out more than once, for the log.
    pub again: u32,
}

struct Waiting {
    number: u32,
    bytes: Vec<u8>,
    since: Instant,
    sent: Option<Instant>,
}

/// Events in one message: nothing before `oldest` comes any more, and the
/// first one here is `first`.
#[derive(Clone, Debug, PartialEq)]
pub struct Parcel {
    pub oldest: u32,
    pub first: u32,
    pub count: u8,
    pub data: Vec<u8>,
}

/// More than this can't be waiting: nobody is listening.
const MOST_WAITING: usize = 4096;
/// So far apart the numbers on the way may be. The other side keeps what comes
/// before its turn.
const SPAN: u32 = 1024;
/// Events in one message, so that their number fits.
const MOST_TOGETHER: u8 = 64;

/// Before each event stands how long it is.
const LENGTH: usize = 2;

fn read_whole(bytes: &[u8]) -> Option<Event> {
    let mut r = Reader(bytes);
    Event::read(&mut r).filter(|_| r.0.is_empty())
}

fn readable(bytes: &[u8]) -> bool {
    read_whole(bytes).is_some()
}

/// One for the log, but not all of a flood, and nothing of the chat.
fn unreadable(what: &str, bytes: &[u8]) {
    const MOST: u32 = 50;
    const CHAT: u8 = 28;
    static MANY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if MANY.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= MOST {
        return;
    }
    let kind = bytes.first().copied().unwrap_or(u8::MAX);
    let shown = if kind == CHAT { 0 } else { bytes.len().min(64) };
    let hex: String = bytes[..shown].iter().map(|b| format!("{b:02x}")).collect();
    crate::say(&format!(
        "TROUBLE: an event of kind {kind} can't be read, {what}, {} bytes: {hex}",
        bytes.len()
    ));
}

impl Outbox {
    /// False when there are too many already.
    pub fn add(&mut self, event: &Event) -> bool {
        if self.waiting.len() >= MOST_WAITING {
            return false;
        }
        let mut one = Vec::new();
        event.pack(&mut one);
        // The other side reads it with the same rules: what fails here would
        // fail there. Everything behind it would wait for it.
        if one.len() + LENGTH > crate::wire::PART || !readable(&one) {
            unreadable("not told", &one);
            return true;
        }
        let mut bytes = (one.len() as u16).to_le_bytes().to_vec();
        bytes.extend(one);
        self.waiting.push_back(Waiting {
            number: self.next,
            bytes,
            since: Instant::now(),
            sent: None,
        });
        self.next = self.next.wrapping_add(1);
        true
    }

    /// The other side has all before `next`, and those after it whose bit is
    /// set. Gives back the kind of each, and since when it was waiting.
    pub fn got(&mut self, next: u32, more: u64) -> Vec<(u8, Instant)> {
        let mut done = Vec::new();
        self.waiting.retain(|w| {
            // Below 0 when it is one of those before.
            let past = w.number.wrapping_sub(next) as i32;
            let here = past < 0 || (1..=64).contains(&past) && more >> (past - 1) & 1 == 1;
            if here {
                done.push((w.bytes[LENGTH], w.since));
            }
            !here
        });
        done
    }

    /// How many are on the way, and since when the oldest is.
    pub fn waits(&self) -> Option<(usize, Instant)> {
        let oldest = self.waiting.front()?.since;
        Some((self.waiting.len(), oldest))
    }

    /// Nobody is there. The numbers go on, so that the other side can tell old
    /// events from new ones when they are back.
    pub fn clear(&mut self) {
        self.waiting.clear();
    }

    /// The next message: events that never went out, or had no answer for
    /// `patience`. `None` when nothing is due; until then there may be more.
    pub fn send(&mut self, now: Instant, patience: Duration) -> Option<Parcel> {
        let oldest = self.waiting.front()?.number;
        let is_due = |w: &Waiting| w.sent.is_none_or(|t| now - t >= patience);
        let first = self.waiting.iter().position(is_due)?;
        let mut out = Parcel {
            oldest,
            first: self.waiting[first].number,
            count: 0,
            data: Vec::new(),
        };
        if out.first.wrapping_sub(oldest) >= SPAN {
            return None;
        }
        for (one, number) in self.waiting.iter_mut().skip(first).zip(out.first..) {
            // Their numbers go up by one each: the message has only the first.
            let fits = out.data.len() + one.bytes.len() <= crate::wire::PART - LENGTH;
            let goes = one.number == number && is_due(one) && out.count < MOST_TOGETHER;
            if !goes || !fits && out.count > 0 {
                break;
            }
            self.again += u32::from(one.sent.replace(now).is_some());
            out.data.extend(&one.bytes);
            out.count += 1;
        }
        Some(out)
    }
}

/// The other end of an `Outbox`.
#[derive(Default)]
pub struct Inbox {
    /// All before this one are in the list, or the sender gave them up.
    next: u32,
    /// Those that came before their turn.
    early: HashMap<u32, Vec<u8>>,
    list: Vec<Event>,
}

impl Inbox {
    /// What to answer with: all before the number are here, and those behind it
    /// whose bit is set. What can't be read is left out: nothing may hold up
    /// what comes behind it.
    pub fn add(&mut self, oldest: u32, first: u32, count: u8, bytes: &[u8]) -> (u32, u64) {
        self.give_up(oldest);
        let mut rest = Reader(bytes);
        let mut one = || {
            let long = usize::from(u16::from_le_bytes(rest.take()?));
            let (one, after) = rest.0.split_at_checked(long)?;
            rest.0 = after;
            Some(one)
        };
        for n in 0..u32::from(count) {
            let number = first.wrapping_add(n);
            let one = one().unwrap_or_default();
            // Below 0 when it was here before.
            match number.wrapping_sub(self.next) as i32 {
                0 => {
                    self.read(one);
                    self.go_on();
                }
                past if (1..2 * SPAN as i32).contains(&past) => {
                    self.early.entry(number).or_insert_with(|| one.to_vec());
                }
                _ => {}
            }
        }
        let next = self.next;
        let here = |n: &u32| self.early.contains_key(&next.wrapping_add(n + 1));
        let more = (0..64).filter(here).fold(0, |all, n| all | 1 << n);
        (next, more)
    }

    fn read(&mut self, one: &[u8]) {
        match read_whole(one) {
            Some(event) => self.list.push(event),
            None => unreadable("left out", one),
        }
    }

    /// `next` itself has been read: on to the first one that is not here.
    fn go_on(&mut self) {
        self.next = self.next.wrapping_add(1);
        while let Some(one) = self.early.remove(&self.next) {
            self.read(&one);
            self.next = self.next.wrapping_add(1);
        }
    }

    /// The sender does not wait for anything before `oldest` any more.
    fn give_up(&mut self, oldest: u32) {
        let by = oldest.wrapping_sub(self.next);
        if by == 0 || by >= 1 << 31 {
            return;
        }
        let from = self.next;
        let mut here: Vec<_> = self
            .early
            .extract_if(|n, _| n.wrapping_sub(from) < by)
            .collect();
        here.sort_by_key(|e| e.0.wrapping_sub(from));
        here.iter().for_each(|e| self.read(&e.1));
        self.next = oldest.wrapping_sub(1);
        self.go_on();
    }

    pub fn take(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.list)
    }
}

/// One of this game: where it is in memory, and the game's own number for it.
pub type One = (usize, u32);

/// Who is who in this frame, for hits that come at any time.
#[derive(Clone, Default)]
pub struct Front {
    pub host: bool,
    pub me: One,
    /// The car we drive.
    pub car: One,
    pub friend: One,
    pub friend_car: One,
    /// Everybody the other game decides about, with the host's number.
    pub copies: HashMap<usize, u32>,
    /// The same by this game's own numbers, cars too.
    pub numbers: HashMap<u32, u32>,
    /// The street is the host's now.
    pub live: bool,
    /// Those of the host's whom this game runs for now, in memory and by this
    /// game's own number, with the host's number.
    pub lent: HashMap<usize, u32>,
    pub lent_numbers: HashMap<u32, u32>,
}

/// A hit on a pane of glass: where the pane is, what kind of hit the game says
/// it was, where, and which way it went.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glass {
    pub pane: [f32; 3],
    pub how: u8,
    pub at: [f32; 3],
    pub push: [f32; 3],
}

impl Glass {
    /// The same hit, seen in both games.
    pub fn is_same(&self, other: &Glass) -> bool {
        apart(self.pane, other.pane) < 0.1 && apart(self.at, other.at) < 0.3
    }
}

/// What the game makes the wound, the stain and the spray of one hit from. All
/// places and ways are seen from the bone that was hit: people do not stand
/// quite alike in both games.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bleeding {
    /// The game's number for the bone's name.
    pub bone: u32,
    /// What was hit there, such as skin or cloth.
    pub ground: u64,
    /// The kind of bullet or blade.
    pub with: u32,
    pub kind: u8,
    /// How it ended for them: hurt, dead and so on.
    pub end: u8,
    /// Where it came out again.
    pub out: bool,
    /// Without a wound.
    pub dry: bool,
    pub amount: f32,
    pub at: [f32; 3],
    pub from: [f32; 3],
    pub way: [f32; 3],
    pub off: [f32; 3],
    pub swing: [f32; 3],
}

/// One of the game's ready-made sets of wounds and stains, with the numbers it
/// was asked for; 0 for all of it washed off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blood {
    pub pack: u32,
    pub how: [f32; 2],
    pub flags: [bool; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Pass,
    Refuse,
    /// It counts here, by us on somebody the host will want to know about.
    Keep(u32),
    /// Not here: the other side's game decides.
    Tell {
        victim: u32,
        attacker: u32,
    },
}

/// The game's number for no entity.
pub const NONE: u32 = 0x1_FFFF;

impl Front {
    fn is(&self, one: One, number: u32) -> bool {
        one.0 != 0 && one.1 == number
    }

    /// Whether our player hits the friend themselves, not with a car.
    pub fn between_us(&self, victim: usize, attacker: u32) -> bool {
        victim != 0
            && victim == self.friend.0
            && attacker & NONE != NONE
            && self.is(self.me, attacker)
    }

    /// In the guest's game: whether what an explosion does to them is up to the
    /// host, who has the real one. Here it is only seen.
    pub fn only_seen(&self, victim: usize, attacker: u32) -> bool {
        !self.host
            && attacker & NONE == NONE
            && victim != 0
            && (victim == self.me.0 || victim == self.car.0 || self.lent.contains_key(&victim))
    }

    /// `blast`: something blew up near them just now.
    pub fn judge(&self, victim: usize, attacker: u32, blast: bool) -> Verdict {
        let nobody = attacker & NONE == NONE;
        let by_me = !nobody && (self.is(self.me, attacker) || self.is(self.car, attacker));
        let by_friend =
            !nobody && (self.is(self.friend, attacker) || self.is(self.friend_car, attacker));
        if let Some(id) = self.lent.get(&victim) {
            return match (by_me, by_friend) {
                (true, _) => Verdict::Keep(*id),
                // Only shown: the host's game has the real one.
                (_, true) => Verdict::Refuse,
                _ => Verdict::Pass,
            };
        }
        if victim != 0 && victim == self.friend.0 {
            if let Some(id) = self.lent_numbers.get(&attacker) {
                return Verdict::Tell {
                    victim: YOURS,
                    attacker: *id,
                };
            }
            // The guest's game knows no better than the host's own word.
            let told = self.host && !by_me && (blast || !nobody && !by_friend);
            return match told {
                true => Verdict::Tell {
                    victim: YOURS,
                    attacker: if nobody || by_friend {
                        NOBODY
                    } else {
                        attacker
                    },
                },
                false => Verdict::Refuse,
            };
        }
        // The friend's explosions are real in the host's game, but the players
        // do not hurt each other.
        if by_friend && self.host && blast && victim != self.me.0 {
            return Verdict::Pass;
        }
        // Bullets that are only shown: the real hit comes as a message.
        if by_friend || self.numbers.contains_key(&attacker) {
            return Verdict::Refuse;
        }
        match self.copies.get(&victim) {
            Some(id) if by_me => Verdict::Tell {
                victim: *id,
                attacker: MINE,
            },
            Some(_) if !self.host => Verdict::Refuse,
            _ => Verdict::Pass,
        }
    }
}

/// What was going on just now, to tell real damage to a car from what comes
/// of moving copies about.
#[derive(Default)]
pub struct Causes {
    shots: Vec<(Instant, [f32; 3], [f32; 3])>,
    blasts: Vec<(Instant, [f32; 3])>,
}

const JUST_NOW: Duration = Duration::from_millis(1200);
/// Metres from a car's middle to a bullet's way, and to an explosion.
const PASSES: f32 = 5.0;
const BLOWS: f32 = 25.0;

/// From a place to the line between two others.
fn from_line(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let way = [0, 1, 2].map(|i| b[i] - a[i]);
    let long: f32 = way.iter().map(|v| v * v).sum();
    let along: f32 = (0..3).map(|i| (p[i] - a[i]) * way[i]).sum();
    let part = if long > 0.0 {
        (along / long).clamp(0.0, 1.0)
    } else {
        0.0
    };
    apart(p, [0, 1, 2].map(|i| a[i] + way[i] * part))
}

impl Causes {
    pub fn shot(&mut self, now: Instant, from: [f32; 3], to: [f32; 3]) {
        self.shots.push((now, from, to));
    }

    pub fn blast(&mut self, now: Instant, place: [f32; 3]) {
        self.blasts.push((now, place));
    }

    pub fn forget(&mut self, now: Instant) {
        self.shots.retain(|s| now - s.0 < JUST_NOW);
        self.blasts.retain(|b| now - b.0 < JUST_NOW);
    }

    pub fn near(&self, car: [f32; 3]) -> bool {
        self.shots.iter().any(|s| from_line(car, s.1, s.2) < PASSES)
            || self.blasts.iter().any(|b| apart(b.1, car) < BLOWS)
    }
}

/// How cars are, looked at now and then: it takes a dozen calls for each.
#[derive(Default)]
pub struct Looks(HashMap<u32, (Instant, Hurt)>);

impl Looks {
    /// The last look at it, or a new one when that is older than `most`. What
    /// can't be looked at now stays as it was; one never seen counts as whole.
    pub fn at(&mut self, car: u32, most: Duration, look: impl FnOnce() -> Option<Hurt>) -> Hurt {
        let last = self.0.get(&car).copied();
        if let Some((when, hurt)) = last
            && when.elapsed() < most
        {
            return hurt;
        }
        let hurt = look().or(last.map(|l| l.1)).unwrap_or_default();
        self.0.insert(car, (Instant::now(), hurt));
        hurt
    }

    pub fn last(&self, car: u32) -> Option<Hurt> {
        self.0.get(&car).map(|l| l.1)
    }

    pub fn age(&self, car: u32) -> Duration {
        self.0.get(&car).map_or(Duration::MAX, |l| l.0.elapsed())
    }

    pub fn keep(&mut self, cars: impl Fn(u32) -> bool) {
        self.0.retain(|id, _| cars(*id));
    }
}

/// Cars the other side moves, as they are damaged here.
#[derive(Default)]
pub struct Dents(HashMap<u32, Harm>);

struct Harm {
    told: Hurt,
    /// At the last look; `None` right after it was changed.
    own: Option<Hurt>,
}

/// What a look at one car leads to.
#[derive(Debug, Default, PartialEq)]
pub struct Mend {
    pub set: Option<Hurt>,
    pub tell: Option<Hurt>,
}

/// Parts that come back a little different from what was set.
const ROUNDED: u8 = 2;

impl Dents {
    /// `ours`: something of this game may have done it.
    pub fn look(&mut self, car: u32, told: Hurt, now: Hurt, ours: bool) -> Mend {
        let dent = self.0.entry(car).or_insert(Harm {
            told: now,
            own: Some(now),
        });
        let news = std::mem::replace(&mut dent.told, told) != told;
        let own = dent.own.replace(now).unwrap_or(now);
        let loss = own.loss(&now);
        let tell = loss.filter(|_| ours);
        // Told of something new, or damage that nobody did.
        let wrong = news || (loss.is_some() && tell.is_none());
        let apart = (0..3).any(|i| told.parts[i].abs_diff(now.parts[i]) > ROUNDED)
            || told.tyres != now.tyres
            || told.windows != now.windows
            || told.burning != now.burning
            || told.wrecked && !now.wrecked;
        // What was just told is not in their word yet.
        let set = (wrong && apart).then(|| match &tell {
            Some(loss) => told.after(loss),
            None => told,
        });
        if set.is_some() {
            dent.own = None;
        }
        Mend { set, tell }
    }

    pub fn keep(&mut self, cars: impl Fn(u32) -> bool) {
        self.0.retain(|id, _| cars(*id));
    }
}
