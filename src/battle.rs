//! Hits, shots, explosions and damage, once a frame: tells the other side what
//! was caught here, and does here what they told.

use crate::broken::Broken;
use crate::car::{Lamps, place_of};
use crate::cash::Cash;
use crate::common::{self, Common};
use crate::crowd::{is_car, is_person};
use crate::dented::{self, Dented};
use crate::doors;
use crate::fight::{
    Causes, Dents, Event, Front, Glass, Hit, Hurt, KEPT, MINE, One, Shot, Song, YOURS,
};
use crate::garage::Someone;
use crate::hook::{self, Handle, Tuning};
use crate::lights::Lights;
use crate::link::Link;
use crate::map;
use crate::marks;
use crate::noise;
use crate::riding::{Inside, Riding};
use crate::shed::Sheds;
use crate::skeleton::apart;
use crate::stage;
use crate::store::Seen;
use crate::story::Obey;
use crate::talk;
use crate::trains;
use crate::voices::Voices;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// Metres from the friend up to which they hear of a shot or an explosion.
const SHOTS: f32 = 150.0;
const BLASTS: f32 = 250.0;
/// Metres around us that cars of the street are looked at for dents.
const DENTS: f32 = 120.0;
/// Shots shown in one frame.
const AT_ONCE: usize = 30;
/// Between two looks at a car the other side moves, and how many in a frame.
const LOOK: Duration = Duration::from_millis(250);
const LOOKS: usize = 3;
/// Metres to a car that we drive into, or kick.
const RAMS: f32 = 7.0;
/// A hit is told a little later than it was seen here.
const BLED_LATELY: Duration = Duration::from_millis(300);
/// So many lines a minute about hits that did not count.
const REFUSALS: u32 = 30;
const KICKS: f32 = 3.0;
/// What nobody survives.
const DEADLY: f32 = 2000.0;
/// The friend's health is set again after this long, also when it is the same.
const HEALTH: Duration = Duration::from_secs(1);
/// An explosion here that is only the picture of one the host told about.
const SAME: f32 = 3.0;
/// Metres from the middle of a burning car to where it goes up.
const PYRE: f32 = 6.0;
/// How often it is looked who says what, and how far that is heard.
const TALKS: Duration = Duration::from_millis(100);
const EARSHOT: f32 = 60.0;
/// Somebody who calls out is heard from here.
const CALLS: f32 = 40.0;
/// The game's list of people.
const PEOPLE: usize = 3;
const MUSIC_AGAIN: Duration = Duration::from_secs(1);
/// A lamp that did not do as asked is asked again.
const LAMPS_AGAIN: Duration = Duration::from_millis(500);
/// Until the other side has it open as well.
const UNLOCKED: Duration = Duration::from_secs(3);
/// Between two looks at the friend's body for fire and guns, and how long the
/// friend may take to burn as well.
const SKIN: Duration = Duration::from_millis(300);
const LIT: Duration = Duration::from_secs(2);
const ECHO: Duration = Duration::from_secs(2);

/// This frame.
pub struct Scene {
    /// A mission of the host's story runs here.
    pub mission: bool,
    pub host: bool,
    /// The street is the host's now.
    pub live: bool,
    pub me: Option<Someone>,
    /// The friend's body, if they are shown, and whether it was made for them.
    pub body: Option<(Someone, bool)>,
    /// Where the friend is and how well.
    pub friend: Option<([f32; 3], u8)>,
    /// Whom the friend aims at, by the host's number.
    pub aim: Option<u32>,
    pub burning: bool,
    /// The cars we and the friend are at the wheel of.
    pub ours: Option<u32>,
    pub theirs: Option<u32>,
    /// All cars of the two players in this game.
    pub cars: Vec<(u32, Handle, *const u8)>,
    /// Copies here, people and cars, with the host's numbers.
    pub copies: Vec<(*const u8, u32)>,
    /// The guest's side: those of the host's people whom this game runs.
    pub ours_now: Vec<(*const u8, u32)>,
    pub car_copies: Vec<(u32, Handle, *const u8)>,
    /// How the cars are that the other side moves.
    pub told: Vec<(u32, Hurt, Lamps)>,
    /// What the players hold or have dropped is told in a way of its own.
    pub things: Vec<*const u8>,
}

#[derive(Default)]
pub struct Counts {
    pub hits: [u32; 2],
    pub shots: [u32; 2],
    /// Silent ones among them, and those shown that had a gun to flash at.
    pub quiet: [u32; 2],
    pub flashes: u32,
    pub blasts: [u32; 2],
    pub losses: [u32; 2],
    pub bled: [u32; 2],
    /// Hits by hand, also those on people we have ourselves for now.
    pub blows: [u32; 3],
    /// Cars whose lock was made the same as over there.
    pub locks: u32,
    /// Alarms of cars: told, and set off for the other side.
    pub alarms: [u32; 2],
    /// Cars whose windows were rolled as over there.
    pub panes: u32,
    /// Sounds a gun makes that are no shots: told, played here, and those this
    /// game did not play.
    pub clicks: [u32; 3],
    /// Frames in which a jet of the friend's was shown.
    pub jets: u32,
}

/// The gun in this game that a shot shown again comes from: what we show in the
/// hand, or for somebody with a real one that. Null for none.
///
/// # Safety
/// In place of the game's scripts step, with a living shooter.
unsafe fn muzzle(shooter: Handle, from: [f32; 3]) -> *const u8 {
    let shown = crate::with_props(|p| unsafe { p.gun_at(from) });
    if !shown.is_null() {
        return shown;
    }
    let own = unsafe { hook::object(hook::gun(shooter, 0)) };
    if !own.is_null() && unsafe { hook::visible(own) } {
        return own;
    }
    std::ptr::null()
}

const OUT: usize = 0;
const IN: usize = 1;
const HERE: usize = 2;
/// How long somebody reels from a punch before they hit back.
const REELS: Duration = Duration::from_millis(700);
/// How long after a punch somebody who comes over still feels it.
const PUNCH_LASTS: Duration = Duration::from_millis(1500);

/// Whose side the friend's body is on in the host's game.
struct Side {
    id: u32,
    handle: Handle,
    /// What the game gave it: the player's allies.
    own: u32,
    ours: u32,
    ally: bool,
}

#[derive(Default)]
pub struct Battle {
    contact: Option<(u32, Instant)>,
    /// How we hit those of the host's who are ours for now, last.
    blows: HashMap<u32, Hit>,
    /// Whom of the host's we punched last, for when they come over just then.
    punched: Option<(Instant, Hit)>,
    /// What hit those who are on their way to us.
    early: Vec<Hit>,
    /// Whom of those we have we punched, and when: they hit back.
    riled: HashMap<u32, Instant>,
    /// The friend's body, and whose side it was on.
    side: Option<Side>,
    causes: Causes,
    dents: Dents,
    dented: Dented,
    sheds: Sheds,
    looked: HashMap<u32, Instant>,
    /// Whose health was set, to what and when.
    health: Option<(u32, u8, Instant)>,
    /// The guest's side: when their body was last brought back to life.
    raised: Option<Instant>,
    /// What the host's story wants of us.
    obey: Obey,
    /// The friend's body: when it was looked at, whether it burnt then, and
    /// since when the friend knows of a fire that began here.
    skin: Option<(u32, Instant, bool)>,
    lit: Option<Instant>,
    /// Where copies of cars burn: when they go up, the host's does too.
    pyres: Vec<[f32; 3]>,
    /// Explosions the host told about.
    shown: Vec<(Instant, [f32; 3])>,
    /// What was last asked of the lamps of a car, and when.
    lit_up: HashMap<u32, (Lamps, Instant)>,
    /// Locked cars of the other side that were opened here, and when.
    unlocked: HashMap<u32, Instant>,
    /// Cars of the other side whose alarm wails here: since when, and whether
    /// they have it from us.
    wailing: HashMap<u32, (Instant, bool)>,
    /// Cars whose brake lamps the game leaves to us.
    braked: Vec<u32>,
    /// Cars whose radio is asked for a station: which, how often, and when it
    /// was asked for the first and the last time.
    tuning: HashMap<u32, (u32, u32, [Instant; 2])>,
    /// What who rides along does in a car.
    riding: Riding,
    /// The cars it looks after, and others whose windows were rolled as over
    /// there: which are down there, and how often it was tried.
    sat: Vec<u32>,
    rolled: HashMap<u32, (u8, u8)>,
    voices: Voices,
    marks: marks::Told,
    copies: marks::Copies,
    stage: stage::Told,
    their_stage: stage::Copies,
    noise: noise::Noise,
    doors: doors::Told,
    their_doors: doors::Doors,
    swings: doors::Swings,
    played: Option<(u32, Instant)>,
    /// What the host has told of what is said, what we were told, and when
    /// that was last looked at.
    says: talk::Told,
    broken: Broken,
    shove: crate::shove::Shove,
    /// How well we were before the friend's last blow, and when that was.
    spared: Option<(u8, Instant)>,
    words: HashMap<u32, (u32, bool)>,
    listened: Option<Instant>,
    sung: Option<Instant>,
    /// The friend heard all music since they came.
    listens: bool,
    /// Hits on glass both games know of.
    glass: Vec<(Glass, Instant)>,
    /// How marked people look: when we looked, and what was told when.
    marked: Option<Instant>,
    told_marked: HashMap<u32, ([u8; 5], Instant)>,
    /// When we fired last, and when a jet of ours was told last.
    shot: Option<Instant>,
    jet: Option<Instant>,
    /// The jets of others, as they were told last.
    jets: Vec<(Shot, Instant)>,
    /// Weapons the log knows, and who fired them.
    seen: Vec<(u32, &'static str)>,
    /// Explosions of the host's that the log has.
    explosions: u32,
    /// What we bled in our own game just now.
    bled_here: Vec<(u32, Instant)>,
    /// Lines about hits that did not count, in this minute.
    refused: Option<(Instant, u32)>,
    trains: trains::Told,
    their_trains: trains::Shown,
    /// The host's traffic lights, as told or as heard.
    lights: Lights,
    /// The song that was moved last, and how often in a row.
    moved_song: (u32, u32, u8),
    map: map::Told,
    their_map: map::Waits,
    said: talk::Heard,
    talked: Option<Instant>,
    cash: Cash,
    store: Seen,
    pub common: Common,
    aimed: crate::aimed::Told,
    pub counts: Counts,
}

/// The car somebody sits in, null for none.
///
/// # Safety
/// `person` is alive in this frame, or null.
unsafe fn ridden(person: *const u8) -> *const u8 {
    if person.is_null() || unsafe { hook::seat_of(person) } < -1 {
        return std::ptr::null();
    }
    unsafe { hook::vehicle_of(person.add(0x9C).cast::<u32>().read()) }
}

/// A car of the two players that this game moves.
fn own_car(scene: &Scene, id: u32) -> Option<(Handle, *const u8)> {
    let theirs = scene.ours != Some(id) && scene.told.iter().any(|t| t.0 == id);
    let car = scene.cars.iter().find(|c| c.0 == id && !c.2.is_null());
    car.filter(|_| !theirs).map(|c| (c.1, c.2))
}

/// The host's street is not among the cars of a scene: the one that a lock was
/// opened of, or whose alarm went off.
unsafe fn street_car(scene: &Scene, told: crate::riding::Told) -> Option<(Handle, *const u8)> {
    let (crate::riding::Told::Opened(id) | crate::riding::Told::Alarm(id)) = told else {
        return None;
    };
    let theirs = scene.told.iter().any(|t| t.0 == id);
    let car = (scene.host && !theirs && crate::crowd::is_car(id))
        .then(|| unsafe { hook::by_number(id) })
        .filter(|v| !v.is_null())?;
    Some((unsafe { hook::handle(car) }, car))
}

fn differs(one: [u8; 5], other: [u8; 5]) -> bool {
    let mut both = one.iter().zip(other);
    both.any(|(a, b)| a.abs_diff(b) >= MARKED_MORE)
}

unsafe fn one(entity: *const u8) -> One {
    if entity.is_null() {
        return (0, 0);
    }
    unsafe { hook::number(entity) }.map_or((0, 0), |n| (entity as usize, n))
}

/// A sound our gun makes this close to a shot of ours is that shot, how far from
/// the friend others still count, in metres, and how many the log gets.
const CLICKS: Duration = Duration::from_millis(80);
const HANDLING: f32 = 45.0;
const CLICKS_SAID: u32 = 12;
/// A jet, like that of a fire extinguisher: how often it is told, for how long
/// it goes on without news, and how many weapons the log explains.
const JET: Duration = Duration::from_millis(60);
const JET_LASTS: Duration = Duration::from_millis(180);
const SORTS: usize = 40;
/// Blood further away from the friend than this is not told, in metres.
const BLOODY: f32 = 150.0;
/// A hit on glass is known as the same one for this long.
const GLASS: Duration = Duration::from_secs(2);
/// How often we look at how marked people are, what counts as a change, in
/// hundredths, and how often it is told again to one whose copy came later.
const MARKED: Duration = Duration::from_secs(1);
const MARKED_MORE: u8 = 5;
const MARKED_AGAIN: Duration = Duration::from_secs(10);
/// As near as this the friend's horn counts as ours, in metres.
const TOGETHER: f32 = 25.0;
/// How often the host says where its songs are, and what is close enough, in
/// seconds.
const SONGS: Duration = Duration::from_secs(2);
const IN_TUNE: f32 = 0.7;
const SONG_TRIES: u8 = 5;

impl Battle {
    /// Nothing is shared any more.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn stop(&mut self, link: Option<&Link>) {
        hook::set_front(None);
        hook::free_map();
        crate::aimed::clear();
        if let Some(link) = link {
            link.events();
            link.shots(usize::MAX);
        }
        unsafe {
            self.common.stop();
            self.copies.clear();
            self.their_stage.clear();
            self.stage = stage::Told::default();
            self.noise.clear();
            self.their_doors.clear();
            self.their_trains.clear();
            self.obey.let_go();
            self.take_sides(None, None);
            self.said
                .stop()
                .into_iter()
                .for_each(|id| hook::end_talk(id));
        }
        *self = Battle::default();
    }

    /// # Safety
    /// In place of the game's scripts step, with nothing locked that drawing
    /// needs; the pointers are of this frame.
    pub unsafe fn step(&mut self, link: &Link, scene: &Scene) {
        let Some((friend, health)) = scene.friend else {
            unsafe { self.stop(Some(link)) };
            return;
        };
        let now = Instant::now();
        self.causes.forget(now);
        self.shown.retain(|s| now - s.0 < ECHO);
        let person = |s: Someone| unsafe { hook::person(s.handle) };
        let me = scene.me.map_or(std::ptr::null(), person);
        let body = scene.body.map(|b| b.0);
        let their = body.map_or(std::ptr::null(), person);
        let car = |id: Option<u32>| {
            let known = scene.cars.iter().find(|c| Some(c.0) == id);
            known.map_or(std::ptr::null(), |c| c.2)
        };
        let (car, their_car) = (car(scene.ours), car(scene.theirs));
        unsafe {
            self.tell(link, scene, friend, [me, car, their]);
            self.obey(link, scene, [me, their], body);
            let common = common::Scene {
                host: scene.host,
                mission: scene.mission,
                me: scene.me,
                body,
                friend: Some(friend),
                aim: scene.aim,
            };
            self.common.step(link, &common);
            if let Some((body, own)) = scene.body
                && scene.host
                && !own
                && !their.is_null()
            {
                self.mirror(body, their, health);
            }
            // Their body died in the guest's game, they did not: a dead one
            // takes no seat and hangs beside the car.
            if let Some((body, _)) = scene.body
                && !scene.host
                && health != 0
                && !their.is_null()
                && hook::dead(their)
                && self.raised.is_none_or(|t| now - t >= HEALTH)
            {
                self.raised = Some(now);
                hook::set_health(their, body.handle, 255);
                hook::mirror_body(body.handle);
                if hook::vehicle_of(body.id).is_null() {
                    hook::stand_still(body.handle);
                }
                crate::say(&format!(
                    "body: the friend's was dead here, they are not ({health}): raised, dead now: {}",
                    hook::dead(their)
                ));
            }
            if scene.host {
                self.take_sides(scene.me.filter(|_| !me.is_null()), body);
            }
            if let Some((body, own)) = scene.body.filter(|_| !their.is_null()) {
                self.skin(link, scene, body, own, friend);
            }
            self.dents(link, scene, [me, car]);
            self.shapes(link, scene, [me, car]);
            self.ride(link, scene, me);
            self.lamps(link, scene, me);
            if scene.host && !me.is_null() {
                let ours = place_of(&hook::matrix(me));
                marks::tell(&mut self.marks, link, ours);
                doors::tell(&mut self.doors, link);
            }
            self.music(link, scene.host);
            if scene.host {
                let changes = self.map.step(&hook::map_changes(), now);
                changes.iter().for_each(|c| link.tell(c));
            } else {
                self.their_map.step();
            }
            self.talk(link, scene, me, their);
            self.groans(link, scene, me, their);
            self.clicks(link, scene, me);
            self.words(link, scene.host, me, their);
            self.blood(link, scene, me);
            self.hits_on_glass(link, scene);
            // Missions only ask whether our own player honks at somebody.
            let honks = |t: &(u32, Hurt, Lamps)| Some(t.0) == scene.theirs && t.2.horn;
            if scene.host && !me.is_null() && scene.told.iter().any(honks) {
                let ours = place_of(&hook::matrix(me));
                if apart(ours, friend) < TOGETHER {
                    hook::honks(me);
                }
            }
            if scene.host {
                self.songs(link, [car, their_car]);
                let players = [scene.me.map(|_| me), Some(their)].into_iter().flatten();
                let players = players.filter(|p| !p.is_null());
                let mut players: Vec<_> = players.map(|p| place_of(&hook::matrix(p))).collect();
                players.push(friend);
                self.trains.tell(link, &players);
                self.lights.tell(link);
                let theirs = Some(their).filter(|t| !t.is_null() && !hook::dead(*t));
                self.aimed.tell(link, me, theirs.filter(|_| scene.live));
            } else if scene.live {
                self.their_trains.step(me);
            } else {
                self.their_trains.clear();
            }
            if !scene.host {
                self.lights.step();
            }
            if !me.is_null() {
                crate::timed(crate::Share::Broken, || {
                    self.broken.step(
                        link,
                        scene.host,
                        place_of(&hook::matrix(me)),
                        friend,
                        // What we drive ourselves hits things by itself. Where we
                        // only sit beside the friend it is put where it goes, and
                        // goes through things.
                        if their_car == car && hook::seat_of(me) == i32::from(crate::car::WHEEL) {
                            std::ptr::null()
                        } else {
                            their_car
                        },
                        &scene.things,
                    )
                });
                let held = self.held(scene.host);
                self.swings
                    .step(link, place_of(&hook::matrix(me)), friend, &held);
                self.cash.step(link, scene.host, false);
                self.store.step(place_of(&hook::matrix(me)));
            }
            if let Some(me) = scene.me.filter(|_| !me.is_null()) {
                self.spare(me, me.person);
                let copies = scene.car_copies.iter().map(|c| c.2);
                let theirs = Some(their_car).filter(|c| *c != car);
                let cars: Vec<_> = copies.chain(theirs).collect();
                self.shove.step(me, &cars, their_car);
            }
            self.copies.step();
            let cars = [&scene.cars, &scene.car_copies];
            let cars = || cars.into_iter().flatten();
            let number = |c: *const u8| {
                let known = cars().find(|k| k.2 == c).map(|k| k.0);
                known.or_else(|| hook::number(c).filter(|n| crate::crowd::is_car(*n)))
            };
            let find = |id: u32| cars().find(|k| k.0 == id).map(|k| k.2);
            if scene.host {
                let mut spots = vec![friend];
                spots.extend(scene.me.map(|_| place_of(&hook::matrix(me))));
                self.stage.tell(link, &spots, &scene.things, number);
            } else {
                self.their_stage.step(&scene.things, find);
            }
            self.noise
                .step(link, scene.host, friend, number, find, &[me, their]);
            self.their_doors.step();
            let copies = scene.copies.iter();
            // Whom the guest's game has, feels our hits there.
            let away = crate::with_street(|s| s.lent_people());
            hook::set_front(Some(Front {
                host: scene.host,
                me: one(me),
                car: one(car),
                friend: one(their),
                friend_car: one(their_car),
                copies: copies
                    .clone()
                    .map(|c| (c.0 as usize, c.1))
                    .chain(away)
                    .collect(),
                numbers: copies
                    .filter_map(|c| Some((hook::number(c.0)?, c.1)))
                    .collect(),
                live: scene.live,
                lent: scene.ours_now.iter().map(|c| (c.0 as usize, c.1)).collect(),
                lent_numbers: scene
                    .ours_now
                    .iter()
                    .filter_map(|c| Some((hook::number(c.0)?, c.1)))
                    .collect(),
            }));
        }
    }

    /// In the host's game everybody likes or hates the friend's body as they do
    /// our own player; it gets its own side back afterwards. And while they
    /// drive and we are close: that side is the one of the player's allies.
    /// With a driver of any other side our player goes for the wheel, and gets
    /// out again after some seconds on another seat.
    unsafe fn take_sides(&mut self, me: Option<Someone>, body: Option<Someone>) {
        const NEAR: f32 = 12.0;
        const FAR: f32 = 16.0;
        if self.side.as_ref().map(|s| s.id) != body.map(|b| b.id) {
            if let Some(side) = self.side.take()
                && !unsafe { hook::person(side.handle) }.is_null()
            {
                unsafe { hook::set_group(side.handle, side.own) };
            }
            let (Some(me), Some(body)) = (me, body) else {
                return;
            };
            unsafe {
                if hook::person(body.handle).is_null() {
                    return;
                }
                let (ours, own) = (hook::group(me.handle), hook::group(body.handle));
                if ours == 0 {
                    return;
                }
                hook::set_group(body.handle, ours);
                self.side = Some(Side {
                    id: body.id,
                    handle: body.handle,
                    own,
                    ours,
                    ally: false,
                });
                crate::say(&format!(
                    "street: the friend's body is with {ours:x}, was {own:x}"
                ));
            }
        }
        let (Some(side), Some(me), Some(body)) = (&mut self.side, me, body) else {
            return;
        };
        unsafe {
            if hook::person(body.handle).is_null() {
                return;
            }
            let car = hook::vehicle_of(body.id);
            let drives =
                !car.is_null() && hook::seat_of(body.person) == i32::from(crate::car::WHEEL);
            let ally = drives && {
                let place = |at| place_of(&hook::matrix(at));
                let most = if side.ally { FAR } else { NEAR };
                hook::vehicle_of(me.id) == car || apart(place(me.person), place(car)) < most
            };
            if ally != side.ally {
                side.ally = ally;
                let to = if ally { side.own } else { side.ours };
                hook::set_group(side.handle, to);
                crate::say(&format!(
                    "ride: the friend's body is with {to:x} now, our ally at the wheel: {ally}"
                ));
            }
        }
    }

    /// What the host's people say, and the same here.
    unsafe fn talk(&mut self, link: &Link, scene: &Scene, me: *const u8, their: *const u8) {
        let now = Instant::now();
        if self.talked.is_some_and(|t| now - t < TALKS) || me.is_null() {
            return;
        }
        if !scene.host && self.said.is_empty() {
            return;
        }
        self.talked = Some(now);
        let here = unsafe { hook::talks() };
        if scene.host {
            let place = |one: *const u8| place_of(&unsafe { hook::matrix(one) });
            let ours = place(me);
            let said = here.into_iter().filter_map(|t| {
                let speaks = matches!(t.now.state, talk::SPEAKS | talk::PAUSED);
                // A telephone has nobody in it.
                let near =
                    t.cast.is_empty() || t.cast.iter().any(|c| apart(place(c.1), ours) < EARSHOT);
                (speaks && near && t.now.id != 0 && t.now.line <= talk::MOST_LINE).then(|| {
                    let who = |body: *const u8| match body {
                        b if b == me => Some(talk::HOST),
                        b if b == their => Some(talk::FRIEND),
                        b => unsafe { hook::number(b) },
                    };
                    let cast = t.cast.iter().filter_map(|c| Some((c.0, who(c.1)?)));
                    talk::Talk {
                        id: t.now.id,
                        line: t.now.line,
                        cast: cast.collect(),
                    }
                })
            });
            for event in self.says.step(said.collect(), now) {
                link.tell(&event);
            }
            return;
        }
        let here: Vec<_> = here.into_iter().map(|t| t.now).collect();
        for act in self.said.step(&here, now) {
            unsafe {
                match act {
                    talk::Act::Make(talk) => {
                        let body = |who: u32| match who {
                            talk::HOST => their,
                            talk::FRIEND => me,
                            who => {
                                let copy = scene.copies.iter().find(|c| c.1 == who);
                                copy.map_or(std::ptr::null(), |c| c.0)
                            }
                        };
                        let cast = talk.cast.iter().map(|c| (c.0, body(c.1)));
                        let cast: Vec<_> = cast
                            .filter(|c| !c.1.is_null())
                            .map(|c| (c.0, hook::handle(c.1)))
                            .collect();
                        if hook::make_talk(talk.id, &cast) {
                            hook::run_talk(talk.id);
                        }
                    }
                    talk::Act::Run(id) => hook::run_talk(id),
                    talk::Act::Go(id, line) => hook::go_in_talk(id, line),
                    talk::Act::End(id) => hook::end_talk(id),
                }
            }
        }
    }

    /// What people call out. The host tells of everybody, the guest of their
    /// own body; who is in a conversation is told with that.
    unsafe fn words(&mut self, link: &Link, host: bool, me: *const u8, their: *const u8) {
        if self.listened.is_some_and(|t| t.elapsed() < TALKS) || me.is_null() {
            return;
        }
        self.listened = Some(Instant::now());
        let mut people = vec![(if host { talk::HOST } else { talk::FRIEND }, me)];
        if host {
            let place = |one: *const u8| place_of(&unsafe { hook::matrix(one) });
            let ears: Vec<_> = [me, their]
                .into_iter()
                .filter(|p| !p.is_null())
                .map(place)
                .collect();
            let near = |one: *const u8| ears.iter().any(|e| apart(place(one), *e) < CALLS);
            let all = unsafe { hook::everyone(PEOPLE) }.into_iter();
            people.extend(all.filter(|p| p.1 != me && p.1 != their && near(p.1)));
        }
        let talks = unsafe { hook::talks() };
        let busy = |one: *const u8| talks.iter().any(|t| t.cast.iter().any(|c| c.1 == one));
        let mut known = HashMap::new();
        for (who, body) in people {
            let one = unsafe { hook::handle(body) };
            let (words, speaks) = unsafe { (hook::last_words(one), hook::speaks(one)) };
            // The same once more counts too, but a groan is no word.
            let number = unsafe { hook::number_of(body) };
            let again = speaks && !self.voices.just(number);
            let known_one = self.words.get(&who);
            let new = known_one.is_some_and(|w| w.0 != words || again && !w.1);
            if new && words != 0 && !busy(body) {
                link.tell(&Event::Words(who, words));
            }
            known.insert(who, (words, speaks));
        }
        self.words = known;
    }

    /// Groans and screams of those this game decides about.
    unsafe fn groans(&mut self, link: &Link, scene: &Scene, me: *const u8, their: *const u8) {
        let now = Instant::now();
        let mine = if scene.host { talk::HOST } else { talk::FRIEND };
        for (number, pain) in hook::take_groans() {
            let person = unsafe { hook::by_number(number) };
            if person.is_null() {
                continue;
            }
            let there = place_of(&unsafe { hook::matrix(person) });
            let near = scene.friend.is_some_and(|f| apart(there, f.0) < BLOODY);
            let who = if !near || person == their {
                None
            } else if person == me {
                Some(mine)
            } else if scene.host {
                let lent = crate::with_street(|s| s.is_lent(number));
                (!lent).then_some(number)
            } else {
                scene.ours_now.iter().find(|p| p.0 == person).map(|p| p.1)
            };
            if self.voices.groaned(number, who, pain, now)
                && let Some(who) = who
            {
                link.tell(&Event::Groan(who, pain));
            }
        }
        unsafe { self.voices.step(now) };
    }

    /// For the log, once for each weapon: how it fires and what it does.
    fn sorts(&mut self, weapon: u32, who: &'static str) {
        if self.seen.len() < SORTS && !self.seen.contains(&(weapon, who)) {
            self.seen.push((weapon, who));
            let (fires, harms) = unsafe { hook::hook_fire::sort(weapon) };
            crate::say(&format!(
                "weapon: {who} {weapon:x}, it fires as {fires}, its harm is {harms}"
            ));
        }
    }

    /// What the gun in our hand let hear: the friend's copy of us does not
    /// handle it by itself.
    unsafe fn clicks(&mut self, link: &Link, scene: &Scene, me: *const u8) {
        let us = scene.me.filter(|_| !me.is_null());
        unsafe {
            match us {
                Some(us) => {
                    hook::hook_click::listen(hook::number_of(me), hook::gun(us.handle, 0));
                }
                None => hook::hook_click::listen(0, [0, 0]),
            }
        }
        let made = hook::hook_click::take_clicks(CLICKS);
        let Some((friend, _)) = scene.friend.filter(|_| us.is_some()) else {
            return;
        };
        if made.is_empty() || apart(place_of(&unsafe { hook::matrix(me) }), friend) > HANDLING {
            return;
        }
        for one in made {
            // The shot itself, which the friend hears from the shot we told.
            let with = |t: &Instant| {
                let (a, b) = (*t.min(&one.when), *t.max(&one.when));
                b - a < CLICKS
            };
            if one.alone && self.shot.as_ref().is_some_and(with) {
                continue;
            }
            self.counts.clicks[OUT] += 1;
            if self.counts.clicks[OUT] <= CLICKS_SAID {
                crate::say(&format!(
                    "gun: ours made the sound {:x} of {:x}{}, told",
                    one.click.at,
                    one.click.size,
                    if one.alone { " by itself" } else { "" }
                ));
            }
            link.tell(&Event::Click(one.click));
        }
    }

    /// One of the friend's gun, heard where they are.
    unsafe fn click(&mut self, click: hook::hook_click::Click, their: *const u8) {
        if their.is_null() {
            self.counts.clicks[HERE] += 1;
            return;
        }
        let plays = unsafe {
            let place = place_of(&hook::matrix(their));
            let gun = crate::with_props(|p| p.gun_at(place));
            hook::hook_click::play_click(their, gun, place, click)
        };
        let which = if plays { IN } else { HERE };
        self.counts.clicks[which] += 1;
        if self.counts.clicks[which] <= CLICKS_SAID {
            crate::say(&format!(
                "gun: the friend's made the sound {:x} of {:x}, {}",
                click.at,
                click.size,
                if plays {
                    "played"
                } else {
                    "this game can't play it now"
                }
            ));
        }
    }

    fn hits_on_glass(&mut self, link: &Link, scene: &Scene) {
        self.glass.retain(|(_, since)| since.elapsed() < GLASS);
        for hit in hook::take_glass() {
            let near = |f: &([f32; 3], u8)| apart(hit.pane, f.0) < BLOODY;
            if scene.friend.as_ref().is_some_and(near) && self.is_new(&hit) {
                link.tell(&Event::Glass(hit));
            }
        }
    }

    /// Both games show each shot, so a pane can be hit in both by itself.
    fn is_new(&mut self, hit: &Glass) -> bool {
        let new = !self.glass.iter().any(|(known, _)| known.is_same(hit));
        if new {
            self.glass.push((*hit, Instant::now()));
        }
        new
    }

    /// Hits of ours that bled, on anybody whom both games know.
    unsafe fn sprays(&mut self, link: &Link, scene: &Scene, me: *const u8) {
        let new = unsafe { hook::take_sprays() };
        let Some(friend) = scene.friend.filter(|_| !me.is_null()) else {
            return;
        };
        let body = scene.body.map(|b| unsafe { hook::person(b.0.handle) });
        let (mine, theirs) = match scene.host {
            true => (talk::HOST, talk::FRIEND),
            false => (talk::FRIEND, talk::HOST),
        };
        for (person, told) in new {
            if apart(place_of(&unsafe { hook::matrix(person) }), friend.0) > BLOODY {
                continue;
            }
            let who = if person == me {
                Some(mine)
            } else if Some(person) == body {
                Some(theirs)
            } else if scene.host {
                unsafe { hook::number(person) }
            } else {
                let mut all = scene.ours_now.iter().chain(&scene.copies);
                all.find(|c| c.0 == person).map(|c| c.1)
            };
            if let Some(who) = who {
                self.counts.bled[OUT] += 1;
                link.tell(&Event::Bleeds(who, told));
            }
        }
    }

    /// Blood on those this game decides about: ourselves, and in the host's
    /// game everybody else but the friend.
    unsafe fn blood(&mut self, link: &Link, scene: &Scene, me: *const u8) {
        let new = hook::take_blood();
        unsafe { self.sprays(link, scene, me) };
        let look = self.marked.is_none_or(|t| t.elapsed() >= MARKED);
        if new.is_empty() && !look || me.is_null() {
            return;
        }
        let near = |one: *const u8| {
            let there = place_of(&unsafe { hook::matrix(one) });
            scene
                .friend
                .is_some_and(|friend| apart(there, friend.0) < BLOODY)
        };
        let body = scene.body.map(|b| unsafe { hook::person(b.0.handle) });
        let mut ours = vec![(if scene.host { talk::HOST } else { talk::FRIEND }, me)];
        if scene.host {
            let others = unsafe { hook::everyone(PEOPLE) };
            let others = others.into_iter();
            ours.extend(others.filter(|p| p.1 != me && Some(p.1) != body && near(p.1)));
        } else {
            ours.extend(scene.ours_now.iter().map(|p| (p.1, p.0)));
        }
        for (person, blood) in new {
            if person == me as usize {
                self.bled_here.push((blood.pack, Instant::now()));
            }
            if let Some(who) = ours.iter().find(|p| p.1 as usize == person) {
                link.tell(&Event::Blood(who.0, blood));
            } else if scene.host && blood.pack != 0 && body.is_some_and(|b| b as usize == person) {
                // Their own game knows of no hit, only of what it cost them.
                link.tell(&Event::Blood(talk::FRIEND, blood));
            }
        }
        if !look {
            return;
        }
        self.marked = Some(Instant::now());
        let known: HashSet<u32> = ours.iter().map(|p| p.0).collect();
        self.told_marked.retain(|who, _| known.contains(who));
        for (who, person) in ours {
            let Some(level) = (unsafe { hook::marked(person) }) else {
                continue;
            };
            let told = self.told_marked.get(&who);
            let more = differs(level, told.map_or([0; 5], |t| t.0));
            let again =
                differs(level, [0; 5]) && told.is_some_and(|t| t.1.elapsed() >= MARKED_AGAIN);
            if more || again {
                link.tell(&Event::Marked(who, level));
                self.told_marked.insert(who, (level, Instant::now()));
            }
        }
    }

    /// Where the songs are that the two of us hear.
    unsafe fn songs(&mut self, link: &Link, cars: [*const u8; 2]) {
        if self.sung.is_some_and(|t| t.elapsed() < SONGS) {
            return;
        }
        let [ours, theirs] = cars.map(|car| match car.is_null() {
            true => 0,
            false => unsafe { hook::radio(car) },
        });
        if [ours, theirs] == [0, 0] {
            return;
        }
        self.sung = Some(Instant::now());
        let other = if theirs == ours { 0 } else { theirs };
        for station in [ours, other].into_iter().filter(|s| *s != 0) {
            if let Some(song) = unsafe { hook::song(station) } {
                link.tell(&Event::Song(station, song));
            }
        }
    }

    /// Our station plays what the host's does: it goes on with the same songs,
    /// and one that is somewhere else in its programme jumps there.
    unsafe fn sing(&mut self, station: u32, told: Song) {
        unsafe { hook::plan_song(station, told) };
        let Some(own) = (unsafe { hook::song(station) }) else {
            return;
        };
        let same = own.now[1] == told.now[1];
        if same && (own.at - told.at).abs() < IN_TUNE {
            self.moved_song = (0, 0, 0);
            return;
        }
        let (which, track, times) = self.moved_song;
        let times = match which == station && track == told.now[1] {
            true => times,
            false => 0,
        };
        // One that will not move is left alone, it would only stutter.
        if times >= SONG_TRIES {
            return;
        }
        let rest = (own.long - own.at).max(0.0);
        if same {
            if told.at >= own.long {
                return;
            }
            unsafe { hook::move_song(station, told.at) };
        } else {
            // The one after this is the right one, or has to go first: what is
            // chosen after that comes from the plan.
            let Some(next) = own.next else {
                return;
            };
            let into = if next[1] == told.now[1] { told.at } else { 0.5 };
            unsafe { hook::skip_song(station, rest + into) };
        }
        self.moved_song = (station, told.now[1], times + 1);
    }

    /// The music of the host's mission. One that says the same again within a
    /// moment is a script that asks in every frame.
    fn music(&mut self, link: &Link, host: bool) {
        let new = hook::take_music();
        // Who comes in the middle of it hears what plays now, not all of it.
        let new = match std::mem::replace(&mut self.listens, true) {
            true => new,
            false => unsafe { hook::music_now() }.into_iter().collect(),
        };
        for which in new {
            let again = |m: &(u32, Instant)| m.0 == which && m.1.elapsed() < MUSIC_AGAIN;
            if host && !self.played.as_ref().is_some_and(again) {
                link.tell(&Event::Music(which));
            }
            self.played = Some((which, Instant::now()));
        }
    }

    /// A blow of the friend's: our player reels from it as from any other, and
    /// is as well as before.
    unsafe fn feel(&mut self, us: Someone, me: *const u8, their: *const u8, hit: Hit) {
        /// Of the health there is: nobody dies of it.
        const MOST: f32 = 0.2;
        const LEAST: f32 = 0.5;
        let id = unsafe { me.add(0x9C).cast::<u32>().read() };
        if unsafe { hook::dead(me) || !hook::vehicle_of(id).is_null() } {
            return;
        }
        let (before, [has, _]) = unsafe { (hook::health(me), hook::health_of(me)) };
        let amount = (-hit.amount).min(has * MOST);
        if amount >= LEAST {
            self.spared = Some((before, Instant::now()));
            unsafe {
                hook::hurt(me, their, &Hit { amount, ..hit });
                self.spare(us, me);
            }
        }
        crate::say(&format!(
            "the friend hits us by hand, weapon {:x}, {:.1}: felt as {amount:.1} of {has:.0}, \
             health {before} and now {}",
            hit.weapon,
            -hit.amount,
            unsafe { hook::health(me) }
        ));
    }

    /// Takes back the harm of a blow that is only to be felt, also when the
    /// game does it a little later.
    unsafe fn spare(&mut self, us: Someone, me: *const u8) {
        const LATE: Duration = Duration::from_millis(150);
        let Some((before, when)) = self.spared else {
            return;
        };
        unsafe {
            if hook::dead(me) || when.elapsed() > LATE {
                self.spared = None;
            } else if hook::health(me) < before {
                hook::set_health(me, us.handle, before);
            }
        }
    }

    /// Doors that a mission of the host has a say in: hands off.
    fn held(&self, host: bool) -> Vec<u64> {
        if host {
            hook::door_orders().iter().map(|o| o.1.door).collect()
        } else {
            self.their_doors.held()
        }
    }

    /// What happened here since the last frame.
    unsafe fn tell(
        &mut self,
        link: &Link,
        scene: &Scene,
        friend: [f32; 3],
        [me, car, their]: [*const u8; 3],
    ) {
        let now = Instant::now();
        let (hits, mut shots, blasts) = hook::take_caught();
        for hit in hook::take_refused() {
            let (since, many) = self.refused.get_or_insert((now, 0));
            if now - *since > Duration::from_secs(60) {
                (*since, *many) = (now, 0);
            }
            *many += 1;
            if *many <= REFUSALS {
                crate::say(&format!("a hit does not count here: {hit}"));
            }
        }
        for hit in hits {
            if hit.attacker == KEPT {
                if hit.flags & hook::BY_HAND != 0 {
                    self.counts.blows[HERE] += 1;
                    self.riled.entry(hit.victim).or_insert(now);
                }
                self.blows.insert(hit.victim, hit);
                continue;
            }
            self.counts.hits[OUT] += 1;
            if hit.amount < 0.0 {
                crate::say(&format!(
                    "we hit the friend by hand, weapon {:x}, {:.1}: they feel it",
                    hit.weapon, -hit.amount
                ));
                link.tell(&Event::Hit(hit));
                continue;
            }
            if hit.flags & hook::BY_HAND != 0 {
                self.counts.blows[OUT] += 1;
                self.punched = Some((now, hit));
            }
            link.tell(&Event::Hit(hit));
        }
        let due: Vec<u32> = self
            .riled
            .extract_if(|_, when| when.elapsed() >= REELS)
            .map(|r| r.0)
            .collect();
        for id in due {
            let one = scene.ours_now.iter().find(|p| p.1 == id);
            if let (Some((person, _)), Some(us)) = (one, scene.me.filter(|_| !me.is_null())) {
                unsafe {
                    if hook::dead(*person) || hook::dead(me) {
                        continue;
                    }
                    let who = hook::handle(*person);
                    if !hook::is_after(who, us.handle) {
                        hook::fight(who, us.handle);
                        crate::say(&format!("street: {id} hits back"));
                    }
                }
            }
        }
        for id in crate::with_street(|s| s.take_fallen()) {
            let blow = self.blows.remove(&id);
            let (weapon, bone, flags) = blow.map_or((0, 0, 0), |b| (b.weapon, b.bone, b.flags));
            crate::say(&format!("street: {id} died here, by weapon {weapon:x}"));
            link.tell(&Event::Died(id, weapon, bone, flags));
        }
        let us = |who: usize| who != 0 && (who == me as usize || who == car as usize);
        let lent = |who: usize| {
            let one = scene.ours_now.iter().find(|p| p.0 as usize == who);
            one.map(|p| p.1)
        };
        // A jet is a shot in every frame: less often is enough to show it.
        shots.retain(|s| {
            if !us(s.shooter) {
                return true;
            }
            self.sorts(s.weapon, "we fire");
            if !unsafe { hook::hook_fire::is_jet(s.weapon) } {
                return true;
            }
            self.noise.jet = Some(now);
            let due = self.jet.is_none_or(|t| now - t >= JET);
            if due {
                self.jet = Some(now);
            }
            due
        });
        for shot in shots.iter().filter(|s| us(s.shooter)) {
            self.shot = Some(now);
            crate::notice::local_shot(shot.weapon, apart(shot.from, friend) < SHOTS);
        }
        shots.retain(|s| {
            // What the guest's game makes of its copies is not real.
            (scene.host || us(s.shooter) || lent(s.shooter).is_some())
                && s.shooter != their as usize
        });
        for s in &shots {
            self.causes.shot(now, s.from, s.to);
        }
        shots.retain(|s| apart(s.from, friend) < SHOTS);
        let everyone = if shots.iter().any(|s| !us(s.shooter)) {
            // Looked up and not touched: they may be gone since the shot.
            unsafe { [hook::everyone(3), hook::everyone(2)].concat() }
        } else {
            Vec::new()
        };
        let shots: Vec<Shot> = shots
            .iter()
            .filter_map(|s| {
                let known = everyone.iter().find(|e| e.1 as usize == s.shooter);
                let shooter = match lent(s.shooter) {
                    _ if us(s.shooter) => MINE,
                    Some(id) => id,
                    None => known?.0,
                };
                // The guest's game has them now: what they fire here is only
                // what it told us, and would go back to it as a new shot.
                if scene.host
                    && shooter != MINE
                    && crate::with_street(|street| street.is_lent(shooter))
                {
                    return None;
                }
                Some(Shot {
                    shooter,
                    from: s.from,
                    to: s.to,
                    weapon: s.weapon,
                    quiet: s.quiet,
                })
            })
            .collect();
        self.counts.shots[OUT] += shots.len() as u32;
        self.counts.quiet[OUT] += shots.iter().filter(|s| s.quiet != 0).count() as u32;
        link.tell_shots(shots);
        for caught in blasts {
            let place = caught.blast.place;
            if !caught.refused {
                self.causes.blast(now, place);
            }
            let tells = if scene.host {
                apart(place, friend) < BLASTS
            } else {
                // Ours, or something that belongs to nobody: not what comes of
                // a copy, and not the picture of one that was told.
                let echo = || {
                    self.shown.iter().any(|s| apart(s.1, place) < SAME)
                        || self.pyres.iter().any(|p| apart(*p, place) < PYRE)
                };
                caught.refused && (us(caught.owner) || caught.owner == 0 && !echo())
            };
            if tells {
                self.counts.blasts[OUT] += 1;
                let mut blast = caught.blast;
                blast.owner = if us(caught.owner) { MINE } else { 0 };
                link.tell(&Event::Blast(blast));
            }
        }
    }

    /// The guest's side: whoever the host gave us and who is ready is ours.
    unsafe fn arrive(&mut self, link: &Link, scene: &Scene, me: *const u8) {
        let us = scene.me.filter(|_| !me.is_null()).map(|m| m.handle);
        for (lent, here) in crate::with_street(|s| unsafe { s.who_came(us) }) {
            let id = lent.id;
            if !here {
                link.tell(&Event::Back(id, u8::MAX));
                continue;
            }
            crate::say(&format!("street: {id} is ours now, {:?}", lent.about));
            // The punch they came over for: they have to feel it.
            let blow = self
                .punched
                .take_if(|(when, hit)| hit.victim == id && when.elapsed() < PUNCH_LASTS);
            let who = scene.copies.iter().find(|c| c.1 == id).map(|c| c.0);
            if let (Some((_, hit)), Some(who)) = (blow, who)
                && !me.is_null()
                && !unsafe { hook::dead(who) }
            {
                unsafe { hook::hurt(who, me, &hit) };
                self.riled.entry(id).or_insert_with(Instant::now);
            }
        }
    }

    /// What the other side told.
    unsafe fn obey(
        &mut self,
        link: &Link,
        scene: &Scene,
        [me, their]: [*const u8; 2],
        body: Option<Someone>,
    ) {
        let copy = |id: u32| {
            if scene.host && is_person(id) {
                // One of ours whom the guest's game has.
                return Some(unsafe { hook::by_number(id) }).filter(|p| !p.is_null());
            }
            scene.copies.iter().find(|c| c.1 == id).map(|c| c.0)
        };
        let whose = |who: u32| match who {
            talk::HOST | talk::FRIEND if (who == talk::HOST) != scene.host => their,
            who => copy(who).unwrap_or(std::ptr::null()),
        };
        let early = std::mem::take(&mut self.early);
        for event in early.into_iter().map(Event::Hit).chain(link.events()) {
            match event {
                Event::Lend(id, group, health, about, arms) if !scene.host => {
                    crate::with_street(|s| {
                        s.comes(crate::street::Lent {
                            id,
                            group,
                            health,
                            about,
                            arms,
                        });
                    });
                    unsafe { self.arrive(link, scene, me) };
                }
                Event::Back(id, health) => {
                    crate::with_street(|s| {
                        if scene.host {
                            let friend = body.filter(|_| !their.is_null()).map(|b| b.handle);
                            unsafe { s.end_loan(id, Some(health), friend) };
                        } else {
                            s.returned(id);
                        }
                    });
                }
                Event::Died(id, weapon, bone, flags) if scene.host => unsafe {
                    crate::with_street(|s| s.end_loan(id, None, None));
                    let victim = hook::by_number(id);
                    if victim.is_null()
                        || victim == me
                        || victim == their
                        || hook::is_player(id)
                        || hook::dead(victim)
                    {
                        continue;
                    }
                    self.counts.hits[IN] += 1;
                    if weapon != 0 && !their.is_null() {
                        // By the friend, so that whoever saw it knows.
                        let hit = Hit {
                            victim: id,
                            attacker: MINE,
                            amount: DEADLY,
                            weapon,
                            bone,
                            flags,
                        };
                        hook::hurt(victim, their, &hit);
                    }
                    if !hook::dead(victim) {
                        hook::set_health(victim, hook::handle(victim), 0);
                    }
                },
                Event::Lend(..) | Event::Died(..) => {}
                Event::Contact(id, words)
                    if scene.host
                        && if words != 0 {
                            crate::with_street(|s| s.is_lent(id))
                        } else {
                            crate::with_street(|s| unsafe { s.lend(link, id, true, [me, their]) })
                        } =>
                {
                    if words != 0
                        && let Some(person) = copy(id)
                    {
                        unsafe { hook::say_words(hook::handle(person), words) };
                        self.words.insert(id, (words, true));
                    }
                }
                Event::Contact(id, words) => {
                    if scene.host
                        && is_person(id)
                        && !their.is_null()
                        && let Some(source) = body
                        && id != source.id
                        && scene.me.is_some_and(|m| m.id != id)
                    {
                        unsafe {
                            let p = hook::by_number(id);
                            if p.is_null()
                                || hook::is_player(id)
                                || hook::dead(p)
                                || !hook::vehicle_of(id).is_null()
                                || apart(place_of(&hook::matrix(p)), place_of(&hook::matrix(their)))
                                    > 20.
                                || hook::mission_runs()
                            {
                                continue;
                            }
                            let h = hook::handle(p);
                            if !hook::can_notice(h, source.handle) {
                                continue;
                            }
                            if words == 0 {
                                if self.contact.is_none_or(|c| c.0 != id) {
                                    crate::say(&format!("street: the friend has to do with {id}"));
                                }
                                self.contact = Some((id, Instant::now()));
                                if !hook::surrendered(h)
                                    && !hook::upset(h)
                                    && link.friend().is_some_and(|f| f.aim != Some(id))
                                {
                                    hook::face_guest(h, source.handle);
                                }
                            } else if self.contact.is_some_and(|c| {
                                c.0 == id && c.1.elapsed() < Duration::from_secs(45)
                            }) {
                                hook::say_words(h, words);
                                self.words.insert(id, (words, true));
                            }
                        }
                    }
                }
                Event::Hit(hit) if hit.amount < 0.0 => {
                    if let Some(us) = scene.me.filter(|_| !me.is_null() && !their.is_null()) {
                        self.counts.hits[IN] += 1;
                        unsafe { self.feel(us, me, their, hit) };
                    }
                }
                // It waits for them, as they are not ready here yet.
                Event::Hit(hit)
                    if !scene.host && crate::with_street(|s| s.is_coming(hit.victim)) =>
                {
                    self.early.push(hit);
                }
                // On the way when they went over: the guest's game does it there.
                Event::Hit(hit)
                    if scene.host
                        && hit.flags & hook::BY_HAND != 0
                        && crate::with_street(|s| s.is_lent(hit.victim)) =>
                {
                    self.counts.blows[IN] += 1;
                }
                // The same for a shot, but over there it was not counted.
                Event::Hit(hit)
                    if scene.host
                        && hit.attacker != YOURS
                        && crate::with_street(|s| s.is_lent(hit.victim)) =>
                {
                    let attacker = YOURS;
                    link.tell(&Event::Hit(Hit { attacker, ..hit }));
                }
                Event::Hit(hit) => {
                    let (victim, attacker) = if scene.host && hit.victim == YOURS {
                        // By one of our people whom the guest's game has.
                        (Some(me), copy(hit.attacker))
                    } else if scene.host {
                        let known = is_person(hit.victim);
                        let who = known.then(|| unsafe { hook::by_number(hit.victim) });
                        (who.filter(|w| *w != me && *w != their), Some(their))
                    } else if let Some(one) = scene.ours_now.iter().find(|p| p.1 == hit.victim) {
                        // The host's player hit somebody who is ours for now, or
                        // we did just before they were.
                        let by = if hit.attacker == YOURS { me } else { their };
                        (Some(one.0).filter(|p| !unsafe { hook::dead(*p) }), Some(by))
                    } else {
                        if hit.attacker == YOURS && is_person(hit.victim) {
                            // Ours, sent on to somebody who did not come: theirs
                            // to count after all.
                            let attacker = MINE;
                            link.tell(&Event::Hit(Hit { attacker, ..hit }));
                        }
                        let who = (hit.victim == YOURS).then_some(me);
                        (who, copy(hit.attacker))
                    };
                    if let Some(victim) = victim.filter(|v| !v.is_null()) {
                        self.counts.hits[IN] += 1;
                        self.counts.blows[IN] += u32::from(hit.flags & hook::BY_HAND != 0);
                        // The game takes the distance from the attacker, and with
                        // none a hit is out of reach.
                        let attacker = attacker.filter(|a| !a.is_null()).unwrap_or(victim);
                        unsafe { hook::hurt(victim, attacker, &hit) };
                    }
                }
                Event::Blast(blast) => {
                    self.counts.blasts[IN] += 1;
                    if scene.host {
                        let owner = body.filter(|_| !their.is_null()).map(|b| b.handle);
                        unsafe { hook::explode(owner, &blast) };
                    } else {
                        self.shown.push((Instant::now(), blast.place));
                        if self.explosions < SORTS as u32 {
                            self.explosions += 1;
                            crate::say(&format!(
                                "explosion: the host's, kind {}, is seen here at its full size {:.2}",
                                blast.kind, blast.scale
                            ));
                        }
                        // The host's game decides what it does.
                        unsafe { hook::explode(None, &blast) };
                    }
                }
                Event::Sit(..) | Event::Go { .. } | Event::Flag(..) if !scene.host => {
                    self.obey.hear(&event)
                }
                Event::Health(to) => {
                    if let Some(us) = scene.me.filter(|_| !scene.host && !me.is_null())
                        && !unsafe { hook::dead(me) }
                    {
                        unsafe { hook::set_health(me, us.handle, to) };
                    }
                }
                Event::Sit(..) | Event::Go { .. } | Event::Flag(..) => {}
                Event::Arm(which, why) => {
                    if let Some(us) = scene.me.filter(|_| !scene.host && !me.is_null())
                        && !unsafe { hook::dead(me) }
                    {
                        unsafe { hook::hand_weapons(us.handle, which, why) };
                    }
                }
                Event::Burn => {
                    if let Some(us) = scene.me.filter(|_| !scene.host && !me.is_null()) {
                        unsafe { hook::set_burning(us.handle, true) };
                    }
                }
                Event::Mark(id, mark) if !scene.host => unsafe { self.copies.show(id, mark) },
                Event::NoMark(id) if !scene.host => unsafe { self.copies.hide(id) },
                Event::Piece(id, piece) if !scene.host => unsafe {
                    self.their_stage.show(id, piece)
                },
                Event::NoPiece(id) if !scene.host => self.their_stage.hide(id),
                Event::Noise(id, sound) if !scene.host => unsafe { self.noise.heard(id, sound) },
                Event::NoNoise(id) if !scene.host => unsafe { self.noise.ended(id) },
                Event::Fires(places) => self.noise.heard_fires(places),
                Event::Click(click) => unsafe { self.click(click, their) },
                Event::Aimed(at, who) if !scene.host => crate::aimed::heard(at, who),
                Event::Scene(told) if !scene.host => crate::scenes::heard(told),
                Event::SceneOver(own) if !scene.host => crate::scenes::heard_over(own),
                Event::Doused(place) => unsafe { self.noise.doused(place) },
                Event::Door(number, order) if !scene.host => self.their_doors.told(number, order),
                // What each carries is their own, in their own game.
                Event::Cash(true, _) => {}
                Event::Cash(false, told) => self.cash.heard(told, scene.host),
                Event::Music(which) if !scene.host => unsafe { hook::play_music(which) },
                Event::Train(train) if !scene.host => self.their_trains.heard(train),
                Event::Light(light) if !scene.host => self.lights.heard(light, Instant::now()),
                Event::Song(station, song) if !scene.host => unsafe { self.sing(station, song) },
                Event::Talk(talk) if !scene.host => self.said.talk(talk, Instant::now()),
                Event::NoTalk(id) if !scene.host => self.said.over(id, Instant::now()),
                Event::Common(told) => unsafe { self.common.heard(told) },
                Event::Say(text) => crate::talk_heard(&text),
                Event::Take(car) => crate::robbed(car),
                Event::Boot(boot) => crate::boot_heard(boot, link),
                Event::Ride(told) => unsafe {
                    let own = own_car(scene, told.car()).or_else(|| street_car(scene, told));
                    self.riding.heard(told, own)
                },
                Event::Picked(id) => crate::picked(id),
                Event::Gone(id) => crate::item_gone(id),
                Event::Became(old, new) => crate::with_props(|p| p.became(old, new)),
                Event::Turn(id, yes) => crate::with_props(|p| p.turn(id, yes)),
                Event::Bring(what) if crate::is_host() => crate::with_street(|s| s.bring(*what)),
                Event::Brought(key, id) if !crate::is_host() => {
                    crate::with_street(|s| s.brought(key, id))
                }
                Event::Bring(_) | Event::Brought(..) => {}
                Event::Freed(id) => crate::with_props(|p| p.freed(id)),
                Event::Grip(id, holds) if scene.host => {
                    crate::with_street(|s| s.gripped(id, holds));
                }
                Event::Grip(..) => {}
                Event::Enter(car, seat) => crate::gets_in(car, seat),
                Event::Hook(truck, car) => crate::hooks(truck, car),
                Event::Dent(car, dent) => self.dented.heard(car, &dent),
                Event::Shed(car, anew, off) => self.sheds.heard(car, anew, &off),
                Event::Broke(_) | Event::Moved(_) | Event::Knocked(_) | Event::Worn(_) => {
                    self.broken.heard(event)
                }
                Event::Glass(hit) => {
                    if self.is_new(&hit) {
                        unsafe { hook::hit_glass(&hit) };
                    }
                }
                Event::Marked(who, level) => {
                    let body = whose(who);
                    if !body.is_null() {
                        let now = unsafe { hook::marked(body) };
                        if now.is_some_and(|now| differs(now, level)) {
                            unsafe { hook::mark(body, level) };
                        }
                    }
                }
                Event::Bleeds(who, told) => {
                    let us = if scene.host { talk::HOST } else { talk::FRIEND };
                    let body = if who == us { me } else { whose(who) };
                    if !body.is_null() {
                        self.counts.bled[IN] += 1;
                        unsafe { hook::bleed_from(body, their, &told) };
                    }
                }
                Event::Blood(who, blood) => {
                    let us = !scene.host && who == talk::FRIEND;
                    self.bled_here.retain(|b| b.1.elapsed() < BLED_LATELY);
                    // What we saw ourselves is there already.
                    if us && self.bled_here.iter().any(|b| b.0 == blood.pack) {
                        continue;
                    }
                    let body = if us { me } else { whose(who) };
                    if !body.is_null() {
                        unsafe { hook::bleed(body, &blood) };
                    }
                }
                Event::Groan(who, pain) => {
                    let body = whose(who);
                    if !body.is_null() {
                        let number = unsafe { hook::number_of(body) };
                        self.voices.heard(number, who, pain, Instant::now());
                    }
                }
                Event::Words(who, words) => {
                    let body = whose(who);
                    if !body.is_null() {
                        unsafe { hook::say_words(hook::handle(body), words) };
                    }
                }
                Event::Map(change) if !scene.host => self.their_map.told(change),
                // Only the host tells those.
                Event::Mark(..)
                | Event::NoMark(_)
                | Event::Piece(..)
                | Event::NoPiece(_)
                | Event::Noise(..)
                | Event::NoNoise(_)
                | Event::Door(..)
                | Event::Music(_)
                | Event::Song(..)
                | Event::Light(_)
                | Event::Train(_)
                | Event::Talk(_)
                | Event::Map(_)
                | Event::Aimed(..)
                | Event::Scene(_)
                | Event::SceneOver(_)
                | Event::NoTalk(_) => {}
                Event::Swing(door, open) => {
                    let held = self.held(scene.host);
                    unsafe { self.swings.swing(door, open, scene.host, &held) };
                }
                Event::Loss(id, loss) => {
                    let own = scene.cars.iter().find(|c| c.0 == id).map(|c| c.1);
                    let car = if Some(id) == scene.theirs {
                        None
                    } else if own.is_some() || !scene.host || !is_car(id) {
                        own
                    } else {
                        let car = unsafe { hook::by_number(id) };
                        (!car.is_null()).then(|| unsafe { hook::handle(car) })
                    };
                    let was = car.and_then(|car| Some((car, unsafe { hook::car_hurt(car) }?)));
                    if let Some((car, was)) = was {
                        self.counts.losses[IN] += 1;
                        unsafe { hook::set_car_hurt(car, &was, &was.after(&loss)) };
                    }
                }
            }
        }
        if let Some(me) = scene.me.filter(|_| !scene.host && !me.is_null()) {
            let cars = [&scene.cars[..], &scene.car_copies].concat();
            let ours = scene.cars.iter().find(|c| Some(c.0) == scene.ours);
            unsafe { self.obey.step(me, &cars, ours.map(|c| c.1)) };
        }
        for one in link.shots(AT_ONCE) {
            let mut shot = one.shot;
            if !scene.host
                && let Some(who) = copy(shot.shooter)
            {
                crate::aimed::bend(&mut shot, place_of(&unsafe { hook::matrix(who) }));
            }
            let shooter = if shot.shooter == MINE {
                body.filter(|_| !their.is_null()).map(|b| b.handle)
            } else {
                copy(shot.shooter).map(|c| unsafe { hook::handle(c) })
            };
            let now = link.time() as u32;
            if shot.shooter == MINE {
                crate::notice::incoming_shot(shot.weapon, Some(shooter.is_some()));
                let what = match shooter.is_some() {
                    true => "shown",
                    false => "NO-BODY",
                };
                crate::notice::shot(what, Some(one.id), one.at, now, &shot);
            }
            if let Some(shooter) = shooter {
                self.counts.shots[IN] += 1;
                if let Some(age) = crate::shots::age(one.at, now) {
                    crate::meter::meters().shown.add(age);
                }
                self.counts.quiet[IN] += u32::from(shot.quiet != 0);
                if shot.shooter == MINE {
                    self.sorts(shot.weapon, "the friend fires");
                }
                if unsafe { hook::hook_fire::is_jet(shot.weapon) } {
                    self.jets.retain(|j| j.0.shooter != shot.shooter);
                    self.jets.push((shot, Instant::now()));
                    continue;
                }
                let rocket = unsafe { hook::hook_fire::launches(shot.weapon) };
                if rocket && scene.host && shot.shooter != MINE {
                    // It would go off here; it is seen as a thing that flies.
                    continue;
                }
                if rocket {
                    hook::rocket_shown();
                }
                let gun = unsafe { muzzle(shooter, shot.from) };
                self.counts.flashes += u32::from(!gun.is_null());
                unsafe { hook::fire(shooter, &shot, gun) };
                if rocket {
                    let who = unsafe { hook::person(shooter) } as usize;
                    crate::with_rockets(|r| r.fired(who, shot.weapon));
                }
            }
        }
        // One of those goes on until the next is here, or it is over.
        self.jets.retain(|j| j.1.elapsed() < JET_LASTS);
        for (jet, _) in &self.jets {
            let shooter = if jet.shooter == MINE {
                body.filter(|_| !their.is_null()).map(|b| b.handle)
            } else {
                copy(jet.shooter).map(|c| unsafe { hook::handle(c) })
            };
            let Some(shooter) = shooter else {
                continue;
            };
            unsafe {
                let gun = muzzle(shooter, jet.from);
                if gun.is_null() {
                    continue;
                }
                self.counts.jets += 1;
                hook::fire(shooter, jet, gun);
            }
        }
        // After what hit them: that waits until they are among ours.
        if !scene.host {
            unsafe { self.arrive(link, scene, me) };
        }
    }

    /// The friend's body in the host's game is as well as the friend.
    unsafe fn mirror(&mut self, body: Someone, person: *const u8, health: u8) {
        let same = |h: &(u32, u8, Instant)| (h.0, h.1) == (body.id, health);
        if self
            .health
            .as_ref()
            .is_some_and(|h| same(h) && h.2.elapsed() < HEALTH)
        {
            return;
        }
        self.health = Some((body.id, health, Instant::now()));
        unsafe {
            if hook::set_health(person, body.handle, health) {
                hook::mirror_body(body.handle);
                hook::stand_still(body.handle);
            }
        }
    }

    /// Fire on the friend's body, and the gun the story gave it: what the friend
    /// holds is shown as a thing of its own.
    unsafe fn skin(
        &mut self,
        link: &Link,
        scene: &Scene,
        body: Someone,
        own: bool,
        friend: [f32; 3],
    ) {
        let known = self.skin.filter(|s| s.0 == body.id);
        if known.is_some_and(|s| s.1.elapsed() < SKIN) {
            return;
        }
        let burns = unsafe { hook::burning(body.handle) };
        // It began here and nothing of ours did it: they burn as well.
        let caught = scene.host && known.is_some_and(|s| !s.2) && burns && !scene.burning;
        if caught && !self.causes.near(friend) {
            self.lit = Some(Instant::now());
            link.tell(&Event::Burn);
        }
        self.lit.take_if(|t| scene.burning || t.elapsed() >= LIT);
        let wanted = scene.burning || self.lit.is_some();
        unsafe {
            if burns != wanted {
                hook::set_burning(body.handle, wanted);
            }
            if !own {
                let gun = hook::object(hook::gun(body.handle, 0));
                if !gun.is_null() && hook::visible(gun) {
                    hook::show_gun(body.handle, false);
                }
                // What the friend wears is shown as things.
                for place in hook::HOLSTERS {
                    let gun = hook::object(hook::gun(body.handle, place));
                    if !gun.is_null() && hook::visible(gun) {
                        hook::show_holster(body.handle, place, false);
                    }
                }
            }
        }
        self.skin = Some((body.id, Instant::now(), wanted));
    }

    /// The windows of the cars that the two of us sit in.
    unsafe fn ride(&mut self, link: &Link, scene: &Scene, me: *const u8) {
        let mine = unsafe { ridden(me) };
        let both = scene.cars.iter().chain(&scene.car_copies);
        let sat = both.filter(|c| {
            !c.2.is_null() && (c.2 == mine || [scene.ours, scene.theirs].contains(&Some(c.0)))
        });
        let mut inside: Vec<Inside> = sat
            .map(|(id, handle, vehicle)| Inside {
                id: *id,
                handle: *handle,
                vehicle: *vehicle,
                theirs: scene.ours != Some(*id) && scene.told.iter().any(|t| t.0 == *id),
                me: *vehicle == mine,
            })
            .collect();
        inside.sort_by_key(|c| c.id);
        inside.dedup_by_key(|c| c.id);
        self.sat = inside.iter().map(|c| c.id).collect();
        unsafe { self.riding.windows(link, &inside) };
    }

    /// The lamps and sirens of cars that the other side moves.
    /// Whether the alarm of a car of the other side is to wail here. One that
    /// went off by itself, because somebody here broke in or hit it, is told,
    /// and wails on until the other game had the time to do it too.
    unsafe fn alarm(&mut self, link: &Link, id: u32, car: *const u8, there: bool) -> bool {
        const TAKES: Duration = Duration::from_secs(3);
        if there {
            if self.wailing.insert(id, (Instant::now(), false)).is_none() {
                self.counts.alarms[IN] += 1;
                crate::say(&format!("alarm: car {id:x} wails over there, here too now"));
            }
            return true;
        }
        let here = unsafe { hook::hook_locks::wails(car) };
        match self.wailing.get(&id) {
            None if here => {
                self.wailing.insert(id, (Instant::now(), true));
                self.counts.alarms[OUT] += 1;
                crate::say(&format!("alarm: car {id:x} of theirs went off here: told"));
                link.tell(&crate::riding::Told::Alarm(id).into());
                true
            }
            Some((since, true)) if here && since.elapsed() < TAKES => true,
            Some(_) => {
                self.wailing.remove(&id);
                false
            }
            None => false,
        }
    }

    unsafe fn lamps(&mut self, link: &Link, scene: &Scene, me: *const u8) {
        let cars = || scene.cars.iter().chain(&scene.car_copies);
        let mine = unsafe { ridden(me) };
        let mut along = false;
        let told = scene.told.iter().filter(|t| Some(t.0) != scene.ours);
        let opened = crate::with_street(|s| s.opened());
        self.unlocked.retain(|_, t| t.elapsed() < UNLOCKED);
        let mut braked = Vec::with_capacity(self.braked.len());
        for (id, _, lamps) in told {
            let car = cars().find(|c| c.0 == *id && !c.2.is_null());
            let mut lamps = *lamps;
            // Somebody gets into it: the window they broke and the lock they
            // opened stay so, and the other side is told.
            if lamps.locks != 0
                && opened.contains(id)
                && let Some((_, _, vehicle)) = car
            {
                let here = unsafe { hook::hook_locks::locks(*vehicle) };
                if here == 0 && self.unlocked.insert(*id, Instant::now()).is_none() {
                    crate::say(&format!(
                        "lock: car {id:x} is open here, over there it is locked {}: told",
                        lamps.locks
                    ));
                    link.tell(&crate::riding::Told::Opened(*id).into());
                }
                lamps.locks = here;
            }
            if self.unlocked.contains_key(id) {
                lamps.locks = 0;
            }
            if let Some((_, _, vehicle)) = car {
                lamps.alarm = unsafe { self.alarm(link, *id, *vehicle, lamps.alarm) };
            }
            // What we do in it ourselves stays, until they did it too.
            if let Some((_, _, vehicle)) = car.filter(|c| c.2 == mine) {
                along = true;
                let here = unsafe { hook::lamps(*vehicle) };
                let mask = unsafe { hook::lamps_inside(*vehicle) };
                let [dial, inside] = self.riding.along(link, *id, &here, &lamps, mask);
                if dial {
                    lamps.radio = here.radio;
                }
                if inside {
                    lamps.on = lamps.on & !mask | here.on & mask;
                }
            }
            if let Some((_, _, vehicle)) = car {
                unsafe { hook::hook_locks::brake_lamps_by_us(*vehicle, true) };
                braked.push(*id);
            }
            let lamps = &lamps;
            // What this game doesn't do at once is not asked in every frame.
            let asked = self.lit_up.get(id);
            if asked.is_some_and(|(was, when)| was == lamps && when.elapsed() < LAMPS_AGAIN) {
                continue;
            }
            let Some((_, handle, vehicle)) = car else {
                continue;
            };
            let now = unsafe { hook::lamps(*vehicle) };
            unsafe { self.tune(*id, *handle, *vehicle, [now.radio, lamps.radio]) };
            let radio = lamps.radio;
            if (Lamps { radio, ..now }) != *lamps {
                self.counts.locks += u32::from(now.locks != lamps.locks);
                unsafe { hook::set_lamps(*handle, *vehicle, lamps) };
                self.lit_up.insert(*id, (*lamps, Instant::now()));
            }
        }
        // The ones that are ours again brake by their own pedal.
        for id in std::mem::replace(&mut self.braked, braked) {
            if self.braked.contains(&id) {
                continue;
            }
            let known = cars().find(|c| c.0 == id).map(|c| c.2);
            let real = || (scene.host && is_car(id)).then(|| unsafe { hook::by_number(id) });
            if let Some(car) = known.or_else(real).filter(|c| !c.is_null()) {
                unsafe { hook::hook_locks::brake_lamps_by_us(car, false) };
            }
        }
        if !along {
            self.riding.alone();
        }
        // What somebody who rides along with us wants to hear.
        let wanted = self.riding.wanted();
        for (id, station) in &wanted {
            let Some((handle, vehicle)) = own_car(scene, *id) else {
                continue;
            };
            let now = unsafe { hook::radio(vehicle) };
            unsafe { self.tune(*id, handle, vehicle, [now, *station]) };
            if now == *station {
                self.riding.plays(*id);
            }
        }
        self.lit_up
            .retain(|id, _| scene.told.iter().any(|t| t.0 == *id));
        self.wailing
            .retain(|id, _| scene.told.iter().any(|t| t.0 == *id));
        self.tuning.retain(|id, _| {
            scene.told.iter().any(|t| t.0 == *id) || wanted.iter().any(|w| w.0 == *id)
        });
    }

    /// The other side's station in a car. One the game doesn't take is asked for
    /// in other ways, and the log says which one did it.
    ///
    /// # Safety
    /// The car is alive in this frame. In place of the game's scripts step.
    unsafe fn tune(&mut self, id: u32, handle: Handle, vehicle: *const u8, [now, to]: [u32; 2]) {
        /// It takes a frame or two, so the first time is no sign of trouble.
        const TROUBLE: u32 = 2;
        const SLOWER: u32 = 12;
        const SLOW: Duration = Duration::from_secs(5);
        if now == to {
            if let Some((_, times, [since, _])) = self.tuning.remove(&id)
                && times > TROUBLE
            {
                crate::say(&format!(
                    "radio: car {id:x} plays {to:08x} now, asked {times} times in {:.1} s",
                    since.elapsed().as_secs_f32()
                ));
            }
            return;
        }
        let new = (to, 0, [Instant::now(); 2]);
        let known = self.tuning.get(&id).copied().filter(|t| t.0 == to);
        let (_, times, [since, last]) = known.unwrap_or(new);
        let wait = if times < SLOWER { LAMPS_AGAIN } else { SLOW };
        if times > 0 && last.elapsed() < wait {
            return;
        }
        let how = match times {
            0 | 1 => Tuning::Ask,
            n if n % 4 == 2 && to != 0 => Tuning::Off,
            n if n % 4 == 0 => Tuning::Alone,
            _ => Tuning::Ask,
        };
        if (TROUBLE..=SLOWER).contains(&times) {
            let what = unsafe { hook::tuned(vehicle) };
            let what = what.map_or("it has no radio".into(), |t| t.to_string());
            crate::say(&format!(
                "radio: car {id:x} should play {to:08x}, asked {times} times, but: {what}; next: {how:?}"
            ));
        }
        unsafe { hook::tune(handle, vehicle, to, how) };
        self.tuning
            .insert(id, (to, times + 1, [since, Instant::now()]));
    }

    /// Something of ours may have damaged the car `id`.
    fn did(
        &self,
        scene: &Scene,
        id: u32,
        there: [f32; 3],
        [me, car]: [Option<[f32; 3]>; 2],
    ) -> bool {
        // Two players who ram each other: each game sees to its own car.
        let street = Some(id) != scene.theirs;
        self.causes.near(there)
            || street && car.is_some_and(|car| apart(car, there) < RAMS)
            || car.is_none() && me.is_some_and(|me| apart(me, there) < KICKS)
    }

    /// The dents of all cars around: ours are told, and the others get theirs.
    unsafe fn shapes(&mut self, link: &Link, scene: &Scene, us: [*const u8; 2]) {
        let place = |entity: *const u8| place_of(&unsafe { hook::matrix(entity) });
        let us = us.map(|entity| (!entity.is_null()).then(|| place(entity)));
        let known = scene.cars.iter().chain(&scene.car_copies);
        let known = known.filter(|c| !c.2.is_null());
        let mut cars: Vec<dented::One> = known
            .map(|(id, _, vehicle)| dented::One {
                id: *id,
                vehicle: *vehicle,
                mine: Some(*id) == scene.ours || scene.host && Some(*id) != scene.theirs,
                ours: self.did(scene, *id, place(*vehicle), us),
            })
            .collect();
        if let (true, Some(me)) = (scene.host, us[0]) {
            let street = unsafe { hook::everyone(2) };
            let street = street.into_iter().filter(|(_, vehicle)| {
                apart(place(*vehicle), me) < DENTS && !cars.iter().any(|c| c.vehicle == *vehicle)
            });
            let street: Vec<_> = street.collect();
            cars.extend(street.into_iter().map(|(id, vehicle)| dented::One {
                id,
                vehicle,
                mine: true,
                ours: true,
            }));
        }
        unsafe {
            self.sheds.step(link, &cars);
            self.dented.step(link, &cars);
        }
    }

    /// Damage to cars that the other side moves: what we did is told, and the
    /// rest is as they say.
    unsafe fn dents(&mut self, link: &Link, scene: &Scene, [me, car]: [*const u8; 2]) {
        let place = |entity: *const u8| place_of(&unsafe { hook::matrix(entity) });
        let at = |entity: *const u8| (!entity.is_null()).then(|| place(entity));
        let known = |id: u32| {
            let cars = scene.cars.iter().chain(&scene.car_copies);
            cars.copied().find(|c| c.0 == id && !c.2.is_null())
        };
        let mut due: Vec<_> = scene
            .told
            .iter()
            .filter(|t| Some(t.0) != scene.ours)
            .filter_map(|(id, told, _)| Some((self.looked.get(id).copied(), *told, known(*id)?)))
            .filter(|d| d.0.is_none_or(|t| t.elapsed() >= LOOK))
            .collect();
        // Never looked at comes first, then the longest ago.
        due.sort_by_key(|d| d.0);
        for (_, told, (id, handle, vehicle)) in due.into_iter().take(LOOKS) {
            self.looked.insert(id, Instant::now());
            let there = place(vehicle);
            let ours = self.did(scene, id, there, [me, car].map(at));
            let Some(now) = (unsafe { hook::car_hurt(handle) }) else {
                continue;
            };
            let mend = self.dents.look(id, told, now, ours);
            if let Some(mut to) = mend.set {
                // The game says that a car burns when only its engine or tank
                // does. All we can light is the whole car.
                let [_, engine, tank] = to.parts;
                if to.burning && !now.burning && !to.wrecked {
                    to.burning = engine != 0 && tank != 0;
                    let how = if to.burning {
                        "lit here"
                    } else {
                        "only a part of it, not lit here"
                    };
                    crate::say(&format!(
                        "fire: car {id:x} burns in the friend's game, engine {engine}, \
                         tank {tank}: {how}"
                    ));
                }
                unsafe { hook::set_car_hurt(handle, &now, &to) };
            } else if !self.sat.contains(&id) {
                unsafe { self.roll(id, handle, &told, &now) };
            }
            if let Some(loss) = mend.tell {
                self.counts.losses[OUT] += 1;
                link.tell(&Event::Loss(id, loss));
            }
        }
        self.pyres = scene
            .told
            .iter()
            .filter(|t| t.1.burning && Some(t.0) != scene.ours)
            .filter_map(|t| Some(place(known(t.0)?.2)))
            .collect();
        let told = |id: u32| scene.told.iter().any(|t| t.0 == id);
        self.dents.keep(told);
        self.looked.retain(|id, _| told(*id));
        self.rolled.retain(|id, _| told(*id));
    }

    /// People in the street have their windows down or not, by chance and in
    /// each game for itself: here as in the other one.
    unsafe fn roll(&mut self, id: u32, handle: Handle, told: &Hurt, now: &Hurt) {
        const TRIES: u8 = 3;
        let which = (told.down ^ now.down) & !(told.windows | now.windows);
        if which == 0 {
            return;
        }
        let tried = self.rolled.entry(id).or_insert((told.down, 0));
        if tried.0 != told.down {
            *tried = (told.down, 0);
        }
        tried.1 = tried.1.saturating_add(1);
        match tried.1 {
            ..=TRIES => {
                self.counts.panes += 1;
                unsafe { crate::riding::roll(handle, which, told.down) };
            }
            n if n == TRIES + 1 => crate::say(&format!(
                "windows: car {id:x} has {:08b} down there and {:08b} here, and they don't move",
                told.down, now.down
            )),
            _ => {}
        }
    }
}
