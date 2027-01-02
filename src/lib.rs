//! Two players in one world. The friend is the other main character here: their
//! body is moved to the friend's place every frame and takes their pose. The
//! host decides who plays whom; the guest always gets the other one.
//!
//! F6 turns it on and off, F7 goes to the friend, F8 gets into their car, and
//! with F5 the host has the friend come to them.

pub mod aimed;
pub mod arms;
pub mod bars;
pub mod battle;
pub mod boot;
pub mod broken;
pub mod car;
pub mod cash;
pub mod chat;
pub mod clock;
pub mod common;
pub mod crowd;
pub mod dented;
pub mod diary;
pub mod doors;
pub mod drawn;
pub mod effect;
pub mod fight;
mod film_log;
pub mod fits;
pub mod gaps;
pub mod garage;
mod grips;
pub mod hook;
pub mod law;
pub mod lead;
pub mod lights;
pub mod link;
pub mod looks;
pub mod map;
pub mod marks;
pub mod menu;
pub mod meter;
pub mod names;
pub mod noise;
pub mod notice;
pub mod overlay;
pub mod pace;
pub mod playback;
pub mod props;
pub mod riding;
pub mod rockets;
pub mod saves;
pub mod scenes;
pub mod seal;
pub mod second;
pub mod seen;
pub mod setup;
pub mod shed;
pub mod shots;
pub mod shove;
pub mod skeleton;
pub mod solid;
pub mod squeeze;
pub mod stage;
pub mod stand_in;
pub mod store;
pub mod story;
pub mod street;
pub mod swap;
pub mod talk;
pub mod trains;
pub mod twin;
pub mod typing;
mod tyres;
pub mod voices;
pub mod wardrobe;
pub mod wire;
pub mod world;

use car::{Car, Seat};
use garage::{Garage, Someone, Work};
use link::Link;
use skeleton::{Body, Bone, Skeleton, Source};
use std::collections::HashMap;
use std::ffi::c_void;
use std::io::Write;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use street::{Scene, Street};
use wardrobe::Wardrobe;
use wire::{Clothes, Player, Thing};
use world::{Act, Follow, World};

/// Farther away the friend is not shown: nothing is loaded there.
const IN_SIGHT: f32 = 150.0;
/// Once the host's street is shown it stays up to here.
const STREET_ENDS: f32 = 200.0;
/// Up to here people move smoothly between two messages.
const SMOOTH: f32 = 40.0;
/// This close the friend sees the scenes of a mission in which neither of the
/// two has a part.
const SCENE_WITH: f32 = 60.0;
/// Moves from here on are another kind for the game.
/// The longest the screen is black for the host's story.
const DARKEST: Duration = Duration::from_secs(20);
const FAR: f32 = 20.0;
/// A player not drawn for this long is somewhere between two places.
const FRESH: Duration = Duration::from_secs(3);
/// How long a change of characters or a new body may take before asking again.
const PATIENCE: Duration = Duration::from_secs(8);
/// Before the friend gets another body.
const SURE: Duration = Duration::from_secs(1);
/// The same while a change of characters is on its way.
const CHANGING: Duration = Duration::from_secs(5);
/// How far the clocks may be apart, in seconds of the game's day.
const CLOCK_APART: u32 = 90;

static ON: AtomicBool = AtomicBool::new(false);
/// The host pressed F5.
static CALLED: AtomicBool = AtomicBool::new(false);
/// This side decides who plays whom and what time it is.
static HOST: AtomicBool = AtomicBool::new(false);
static MODULE: AtomicUsize = AtomicUsize::new(0);
/// A cutscene runs or the screen is black.
static FILMED: AtomicBool = AtomicBool::new(false);
static LOW_MEMORY: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<Option<State>> = Mutex::new(None);
static LINK: OnceLock<Link> = OnceLock::new();

/// The body that is the friend here.
struct Target {
    id: u32,
    handle: hook::Handle,
    /// Where the last move put them.
    put: Option<([f32; 3], f32)>,
    pose: Source,
    /// On their feet, with nothing of their own to do.
    still: bool,
    /// This game moves them for now, with a pose of its own.
    led: bool,
    /// Made for the friend.
    own: bool,
    /// The body is somebody else's than the pose: it keeps its own face.
    guise: bool,
}

/// Which bones of a body are which of ours. Worked out anew when one of the two
/// is another.
struct Like {
    own: Arc<skeleton::Layout>,
    from: Arc<skeleton::Layout>,
    how: Option<skeleton::Likeness>,
}

impl Like {
    /// For a body with this layout and a pose of a body like ours.
    fn of<'a>(
        known: &'a mut Option<Like>,
        whose: &str,
        own: &Arc<skeleton::Layout>,
        from: &Arc<skeleton::Layout>,
    ) -> Option<&'a skeleton::Likeness> {
        if own.names.is_empty() || from.names.is_empty() {
            return None;
        }
        known.take_if(|l| !Arc::ptr_eq(&l.own, own) || !Arc::ptr_eq(&l.from, from));
        let new = || {
            let how = skeleton::likeness(own, from);
            let (own, from) = (own.clone(), from.clone());
            say(&format!(
                "{whose} is not who is played: {} bones for a pose of {}, both have {:?}; \
                 the face stays its own",
                own.names.len(),
                from.names.len(),
                how.as_ref().map(skeleton::Likeness::count),
            ));
            Like { own, from, how }
        };
        known.get_or_insert_with(new).how.as_ref()
    }
}

/// A pose in place of the game's.
struct Posed {
    skeleton: usize,
    own: Vec<Bone>,
    written: Vec<Bone>,
    /// Bones of clothes that stand as over there, and all that are only
    /// carried along with the body.
    worn: usize,
    along: usize,
}

/// A lift or a digger's arm that the friend raised in the host's game and left
/// that way: the copy here never raised its own.
struct Arm {
    entity: usize,
    /// The same number is the same car, the place in memory may be another's.
    /// Not known until it is drawn, soon after `since`.
    number: Option<u32>,
    since: Instant,
    parts: Source,
    posed: Option<Posed>,
}

impl Arm {
    const MOST: usize = 4;

    /// The highest that a part stands above where the game here has it.
    fn raised(posed: &Posed) -> f32 {
        /// Up, in the place of a bone.
        const UP: usize = 6;
        let both = posed.own.iter().zip(&posed.written);
        both.map(|(own, now)| (own[UP] - now[UP]).abs())
            .fold(0.0, f32::max)
    }
}

/// One of the host's people.
#[derive(Default)]
struct Passer {
    joints: Option<Arc<crowd::Joints>>,
    /// The body put together from those joints.
    pose: Option<(Arc<crowd::Joints>, Source)>,
    posed: Option<Posed>,
}

impl Passer {
    /// Puts them into their pose for the picture; says whether it fits.
    ///
    /// # Safety
    /// The skeleton is alive.
    unsafe fn show(&mut self, skel: &Skeleton, at: usize) -> bool {
        if let Some(joints) = &self.joints
            && self
                .pose
                .as_ref()
                .is_none_or(|p| !Arc::ptr_eq(&p.0, joints))
        {
            let layout = unsafe { skel.layout() };
            self.pose = Some((joints.clone(), skeleton::assembled(joints, &layout.parents)));
        }
        let pose = self.pose.as_ref().map(|p| &p.1);
        unsafe { pose_as(skel, at, &mut self.posed, pose) == Some(true) }
    }
}

/// Smallest things kept about a row of distances.
#[derive(Default)]
struct Spread {
    count: u32,
    sum: f32,
    most: f32,
}

impl Spread {
    fn add(&mut self, v: f32) {
        self.count += 1;
        self.sum += v;
        self.most = self.most.max(v);
    }
}

impl std::fmt::Display for Spread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mean = self.sum / self.count.max(1) as f32;
        write!(f, "{mean:.3} on average, {:.3} at most", self.most)
    }
}

#[derive(Default)]
struct Counts {
    steps: u32,
    moved: u32,
    /// From where they were put to where they are drawn.
    drawn: Spread,
    drawn_turned: Spread,
    /// How far the friend goes from frame to frame.
    stride: Spread,
    /// Frames in a car.
    seated: u32,
    posed: u32,
    /// The friend's bones the last time, see `Posed`.
    worn: (usize, usize),
    /// From where the friend's car was put to where it is drawn, and from there
    /// to our own player who rides in it.
    car_drawn: Spread,
    rides: Spread,
    /// The same for the friend's car.
    car_posed: u32,
    /// The same for people of the street, and those without a pose.
    passers: u32,
    passers_not: u32,
    /// Bones of clothes that the game's copy for the picture left out: those of
    /// the friend in the last frame, and all of the street's people.
    left_out: usize,
    passers_left_out: u32,
    other_body: u32,
    errors: u32,
    /// The longest time from one frame to the next, in seconds.
    longest: f32,
}

#[derive(Default)]
struct State {
    /// The player's place, and when it was drawn.
    player: Option<([f32; 3], Instant)>,
    /// The player as drawn last, not sent yet: place, heading, pose.
    drawn: Option<([f32; 3], f32, Source)>,
    played: u32,
    clock: u32,
    /// Our car and seat, for the friend.
    car: Option<Car>,
    seat: Option<Seat>,
    /// Our car in memory, only to be recognised, and its parts when it was
    /// drawn last.
    ours: usize,
    parts: Option<Source>,
    /// The same for the friend's.
    theirs: usize,
    their_parts: Option<Source>,
    /// The side doors of that car, while it is slow, and which move here.
    door_bones: Vec<usize>,
    doors: skeleton::Doors,
    doors_kept: usize,
    clothes: Clothes,
    target: Option<Target>,
    posed: Option<Posed>,
    car_posed: Option<Posed>,
    arms: Vec<Arm>,
    /// Cars whose parts were shown since the last step, for their tyres.
    wheels: HashMap<usize, tyres::Shown>,
    /// The host's people here, by the number of their body.
    street: HashMap<u32, Passer>,
    /// The street is the host's.
    street_live: bool,
    counts: Counts,
    time: clock::Clock,
    /// The body that we see in place of ours, and how it was drawn.
    twin: Option<twin::Drawn>,
    twin_posed: Option<Posed>,
    twin_like: Option<Like>,
    twin_fits: Option<bool>,
    /// Our own pose in this frame, for that body.
    mine: Option<Source>,
    /// How the friend's car goes here, for the log.
    glide: clock::Glide,
    asked_switch: Option<Instant>,
    effect: effect::Effect,
    swap: swap::Swap,
    stand_in: stand_in::StandIn,
    /// Whose body the friend is to show us with, and what that one wears, while
    /// the host is our character.
    guise: Option<(u64, Clothes)>,
    /// How our own body is made, and how the friend's is like it while they are
    /// shown with somebody else's.
    our_layout: Option<Arc<skeleton::Layout>>,
    like: Option<Like>,
    /// Since when that body does not take their pose.
    misfit: Option<Instant>,
    follow: Follow,
    law: law::Law,
    /// The friend has a body of their own, not the other main character's.
    apart: bool,
    /// Since when there is nobody to change to.
    no_one: Option<Instant>,
    /// Since when it should be the other way round.
    unlike: Option<Instant>,
    /// The log says already that no change is possible.
    no_change: bool,
    /// Since when both are there and a character is played.
    ready: Option<Instant>,
    asked_body: Option<Instant>,
    set_clock: Option<Instant>,
    /// What the story does with the friend's body.
    led: story::Led,
    /// The friend's body has a part in a scene here, and how it was drawn.
    actor: Option<u32>,
    acted: Option<wire::Actor>,
    /// Since when the host's story has our screen black, and whether that was
    /// long enough.
    dark: Option<(Instant, bool)>,
    /// How the host's scene has us.
    acts: Option<Source>,
    acts_posed: Option<Posed>,
    /// Why the friend is not to be seen, for the log.
    hidden: &'static str,
    /// Where we are and what we do, for the log.
    brief: String,
    stepped: Option<Instant>,
    /// When the log last said who and what is around us.
    around: Option<Instant>,
    /// When the log last said where both players are, and those places.
    both: Option<(Instant, [[f32; 3]; 2])>,
    notices: notice::Notices,
}

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Something in the mod went wrong. One lost frame is no reason to part the
/// two, but an error that keeps coming back turns the mod off.
fn failed() {
    const MOST: usize = 5;
    const WITHIN: Duration = Duration::from_secs(60);
    static LATELY: Mutex<Vec<Instant>> = Mutex::new(Vec::new());
    state().get_or_insert_default().counts.errors += 1;
    let mut lately = LATELY.lock().unwrap_or_else(PoisonError::into_inner);
    lately.retain(|t| t.elapsed() < WITHIN);
    lately.push(Instant::now());
    if lately.len() < MOST {
        return;
    }
    lately.clear();
    if ON.swap(false, Ordering::Relaxed) {
        JOIN.store(2, Ordering::Relaxed);
        trials::GAVE_UP.store(true, Ordering::Relaxed);
        say("too many errors, off now. F6 turns it on again");
    }
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn degrees_apart(a: f32, b: f32) -> f32 {
    let turn = (a - b).rem_euclid(std::f32::consts::TAU);
    turn.min(std::f32::consts::TAU - turn).to_degrees()
}

/// The id of an entity that is a person.
unsafe fn car_id(entity: *const u8) -> Option<u32> {
    let kind = unsafe { entity.add(0x30).read() };
    (kind == 2).then(|| unsafe { entity.add(0x9C).cast::<u32>().read() })
}

unsafe fn person_id(entity: *const u8) -> Option<u32> {
    let (kind, id) = unsafe {
        (
            entity.add(0x30).read(),
            entity.add(0x9C).cast::<u32>().read(),
        )
    };
    (kind == 3 && id & 0x3E_0000 == 0x6_0000).then_some(id)
}

unsafe fn place_of(entity: *const u8) -> [f32; 3] {
    skeleton::metres(unsafe { entity.add(0x70).cast::<[f32; 4]>().read() })
}

/// As the game works it out in `0x440D80`, in radians.
unsafe fn heading_of(entity: *const u8) -> f32 {
    let [y, x] = [0x44, 0x54].map(|at| unsafe { entity.add(at).cast::<f32>().read() });
    y.atan2(x)
}

/// In place of the game's function: one entity, about to be drawn.
unsafe extern "system" fn drawn(drawable: *const u8, flags: u8) {
    let own = |step: unsafe fn(*const u8)| {
        if !drawable.is_null()
            && std::panic::catch_unwind(|| hook::busy(|| unsafe { step(drawable) })).is_err()
        {
            failed();
        }
    };
    own(look);
    unsafe { hook::draw(drawable, flags) };
    own(dress);
}

/// After the game's copy for the picture: it leaves out some bones of clothes.
/// Those are put where we want them, and read where they are for our own.
unsafe fn dress(drawable: *const u8) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let mut guard = state();
    let st = guard.get_or_insert_default();
    let (at, picture) = unsafe { (hook::skeleton(drawable), hook::picture(drawable)) };
    if at == picture {
        return;
    }
    let both = unsafe { Skeleton::read(at).zip(Skeleton::read(picture)) };
    let Some((skel, picture)) = both else {
        return;
    };
    // The skeleton points at the matrix inside its entity.
    let Some(id) = (unsafe { person_id(skel.parent.sub(0x40)) }) else {
        return;
    };
    let player = unsafe { hook::is_player(id) };
    if !player && st.actor == Some(id) {
        return;
    }
    if let Some(twin) = st.twin_posed.as_ref().filter(|p| p.skeleton == at as usize) {
        unsafe { skeleton::dress(&skel, &twin.written, &picture) };
        return;
    }
    let passer = st.street.get(&id).filter(|_| !player);
    let posed = match passer {
        Some(passer) => &passer.posed,
        None if player => &st.acts_posed,
        None => &st.posed,
    };
    let Some(posed) = posed.as_ref().filter(|p| p.skeleton == at as usize) else {
        return;
    };
    let left_out = unsafe { skeleton::dress(&skel, &posed.written, &picture) };
    if passer.is_some() {
        st.counts.passers_left_out += left_out as u32;
    } else if !player {
        st.counts.left_out = left_out;
    }
}

unsafe fn look(drawable: *const u8) {
    let on = ON.load(Ordering::Relaxed);
    let mut guard = state();
    let st = guard.get_or_insert_default();
    if !on
        && st.posed.is_none()
        && st.car_posed.is_none()
        && st.acts_posed.is_none()
        && st.twin_posed.is_none()
        && st.arms.is_empty()
    {
        return;
    }
    let at = unsafe { hook::skeleton(drawable) };
    let Some(skel) = (unsafe { Skeleton::read(at) }) else {
        return;
    };
    // The skeleton points at the matrix inside its entity.
    let entity = unsafe { skel.parent.sub(0x40) };
    if on && entity as usize == st.ours {
        st.parts = Some(unsafe { source_of(&skel) });
    }
    let theirs = entity as usize == st.theirs;
    if theirs && let Some(put) = st.glide.put() {
        let drawn = skeleton::apart(put, unsafe { place_of(entity) });
        st.counts.car_drawn.add(drawn);
    }
    if theirs
        || st
            .car_posed
            .as_ref()
            .is_some_and(|p| p.skeleton == at as usize)
    {
        let parts = st.their_parts.as_ref().filter(|_| on && theirs);
        if unsafe { pose_as(&skel, at as usize, &mut st.car_posed, parts) } == Some(true) {
            st.counts.car_posed += 1;
            // A door somebody opens here is not open in the friend's game yet.
            if theirs
                && !st.door_bones.is_empty()
                && let Some(posed) = &mut st.car_posed
            {
                let (slots, layout) = unsafe { (skel.slots(), skel.layout()) };
                let kept = st.doors.keep(
                    &st.door_bones,
                    &posed.own,
                    &mut posed.written,
                    &slots,
                    &layout.parents,
                    Instant::now(),
                );
                if kept > 0 {
                    unsafe { skel.write(&posed.written) };
                }
                if std::mem::replace(&mut st.doors_kept, kept) != kept {
                    say(&format!(
                        "door: {kept} of the friend's car shown as they move here"
                    ));
                }
            }
            unsafe { st.wheels.extend(wheels_of(entity, st.car_posed.as_ref())) };
        }
        return;
    }
    if let Some(i) = st.arms.iter().position(|a| a.entity == entity as usize) {
        let arm = &mut st.arms[i];
        let number = unsafe { hook::number_of(entity) };
        let soon = arm.since.elapsed() < Duration::from_secs(1);
        if arm.number.is_none() && soon {
            arm.number = Some(number);
        }
        let same = arm.number == Some(number);
        // Whoever sits in it moves it from here on.
        let stays = on && same && entity as usize != st.ours;
        let parts = stays.then_some(&arm.parts);
        unsafe { pose_as(&skel, at as usize, &mut arm.posed, parts) };
        if !stays {
            st.arms.remove(i);
            say(&format!("arm: {number:x} stands as our game has it again"));
        }
        return;
    }
    if on && let Some(car) = unsafe { car_id(entity) }.and_then(|id| st.street.get_mut(&id)) {
        if unsafe { car.show(&skel, at as usize) } {
            st.counts.car_posed += 1;
            unsafe { st.wheels.extend(wheels_of(entity, car.posed.as_ref())) };
        }
        return;
    }
    let Some(id) = (unsafe { person_id(entity) }) else {
        return;
    };
    let place = unsafe { place_of(entity) };
    if unsafe { hook::is_player(id) } {
        if st.seat.is_some() && st.car.is_none() && st.theirs != 0 {
            let car = unsafe { place_of(st.theirs as *const u8) };
            st.counts.rides.add(skeleton::apart(place, car));
        }
        if on && st.drawn.is_none() {
            let heading = unsafe { heading_of(entity) };
            // In a scene of the host's the picture shows another pose.
            let body = match st.acts {
                None => unsafe { dressed(&skel, drawable) },
                Some(_) => unsafe { source_of(&skel) },
            };
            st.mine = st.twin.is_some().then(|| body.clone());
            st.drawn = Some((place, heading, body));
            st.our_layout = Some(unsafe { skel.layout() });
        }
        st.player = Some((place, Instant::now()));
        // Someone who became the player keeps the game's pose.
        st.posed.take_if(|p| p.skeleton == at as usize);
        let acts = st.acts.as_ref().filter(|_| on);
        unsafe { pose_as(&skel, at as usize, &mut st.acts_posed, acts) };
        return;
    }
    if let Some(twin) = st.twin.filter(|t| t.id == id) {
        unsafe { look_twin(st, on, twin, &skel, at as usize, entity) };
        return;
    }

    if on && st.actor == Some(id) {
        // The scene moves them. A pose of the friend's may still be there.
        unsafe { pose_as(&skel, at as usize, &mut st.posed, None) };
        st.acted = Some(wire::Actor {
            place,
            heading: unsafe { heading_of(entity) },
            lean: car::lean_of(&unsafe { hook::matrix(entity) }),
            body: unsafe { dressed(&skel, drawable) },
        });
        return;
    }
    if let Some(passer) = st.street.get_mut(&id).filter(|_| on) {
        if unsafe { passer.show(&skel, at as usize) } {
            st.counts.passers += 1;
        } else {
            st.counts.passers_not += 1;
        }
        return;
    }
    let target = st.target.as_ref().filter(|t| on && t.id == id);
    if let Some((put, turned)) = target.and_then(|t| t.put) {
        st.counts.drawn.add(flat(put, place));
        st.counts
            .drawn_turned
            .add(degrees_apart(turned, unsafe { heading_of(entity) }));
    }
    let pose = target.filter(|t| !t.led).map(|t| &t.pose);
    let guise = target.is_some_and(|t| t.guise);
    // Both play the same character, so the pose is of a body like ours.
    let like = match &st.our_layout {
        Some(ours) if guise && pose.is_some() => {
            let layout = unsafe { skel.layout() };
            Like::of(&mut st.like, "the friend's body", &layout, ours)
        }
        _ => None,
    };
    let shown = unsafe { pose_on(&skel, at as usize, &mut st.posed, pose, like) };
    if guise && shown == Some(false) {
        const MISFITS: Duration = Duration::from_secs(3);
        if st.misfit.get_or_insert_with(Instant::now).elapsed() >= MISFITS {
            st.misfit = None;
            st.stand_in.refuse("it does not take their pose");
        }
    } else if shown.is_some() {
        st.misfit = None;
    }
    match shown {
        Some(true) => {
            st.counts.posed += 1;
            st.counts.worn = st.posed.as_ref().map_or((0, 0), |p| (p.worn, p.along));
        }
        Some(false) => st.counts.other_body += 1,
        None => {}
    }
}

/// The body that we see in place of our own, about to be drawn: it has our pose,
/// and is where we are, also if the game moved us since it was put there.
///
/// # Safety
/// The skeleton and its entity are alive.
unsafe fn look_twin(
    st: &mut State,
    on: bool,
    twin: twin::Drawn,
    skel: &Skeleton,
    at: usize,
    entity: *const u8,
) {
    let me = twin.me as *const u8;
    if !on || unsafe { person_id(me) } != Some(twin.me_id) {
        unsafe { pose_as(skel, at, &mut st.twin_posed, None) };
        return;
    }
    let mine = st.mine.take().or_else(|| {
        // It comes before us in this frame.
        let own = unsafe { Skeleton::read(hook::skeleton_drawn(me)) }?;
        st.our_layout = Some(unsafe { own.layout() });
        Some(unsafe { source_of(&own) })
    });
    let Some(mut pose) = mine else { return };
    // The friend needs it also if the game does not draw who is not seen.
    let place = unsafe { place_of(me) };
    st.player = Some((place, Instant::now()));
    if st.drawn.is_none() {
        st.drawn = Some((place, unsafe { heading_of(me) }, pose.clone()));
    }
    let [here, there] = [entity, me].map(|e| unsafe { hook::matrix(e) });
    let [here, there] = [here, there].map(|m| (car::place_of(&m), car::turn_of(&m)));
    let (place, turn) = skeleton::seen_from(here, there.0, there.1);
    skeleton::move_all(&mut pose.pose, place, turn);
    let layout = unsafe { skel.layout() };
    let like = match &st.our_layout {
        Some(ours) => Like::of(&mut st.twin_like, "our twin", &layout, ours),
        None => None,
    };
    st.twin_fits = unsafe { pose_on(skel, at, &mut st.twin_posed, Some(&pose), like) };
}

/// # Safety
/// The skeleton is alive.
unsafe fn source_of(skel: &Skeleton) -> Source {
    Source {
        pose: unsafe { skel.pose() },
        slots: unsafe { skel.slots() },
        base_bones: skel.base_bones,
        pieces: unsafe { skel.layout() }.pieces.clone(),
    }
}

/// The same with the clothes as the game has moved them, which are only in the
/// picture.
///
/// # Safety
/// Both are alive, and the game has not made its copy yet.
unsafe fn dressed(skel: &Skeleton, drawable: *const u8) -> Source {
    let mut body = unsafe { source_of(skel) };
    if let Some(picture) = unsafe { Skeleton::read(hook::picture(drawable)) } {
        unsafe { skeleton::as_drawn(skel, &mut body.pose, &picture) };
    }
    body
}

/// Bones of clothes that this game's own cloth has moved, for the log.
static FLOWN: AtomicU32 = AtomicU32::new(0);

/// Puts something into another pose for the picture, or back into its own.
/// Says whether the pose fits, if there is one.
///
/// # Safety
/// The skeleton is alive.
unsafe fn wheels_of(entity: *const u8, posed: Option<&Posed>) -> Option<(usize, tyres::Shown)> {
    let posed = posed?;
    let shown = tyres::Shown {
        number: unsafe { hook::number_of(entity) },
        own: posed.own.clone(),
        shown: posed.written.clone(),
    };
    Some((entity as usize, shown))
}

/// The friend got out of a car: what they raised on it stays up.
fn left_raised(st: &mut State, car: usize) {
    /// Metres. A door or a wheel is no lift.
    const RAISED: f32 = 0.4;
    st.arms.retain(|a| a.entity != st.theirs);
    let (Some(parts), Some(posed)) = (&st.their_parts, &st.car_posed) else {
        return;
    };
    if car == 0 || !HOST.load(Ordering::Relaxed) {
        return;
    }
    let up = Arm::raised(posed);
    if up < RAISED {
        return;
    }
    say(&format!(
        "arm: the friend left a car with a part {up:.1} m from where our game has it, kept"
    ));
    if st.arms.len() >= Arm::MOST {
        st.arms.remove(0);
    }
    st.arms.push(Arm {
        entity: car,
        number: None,
        since: Instant::now(),
        parts: parts.clone(),
        posed: st.car_posed.take(),
    });
}

unsafe fn pose_as(
    skel: &Skeleton,
    at: usize,
    posed: &mut Option<Posed>,
    to: Option<&Source>,
) -> Option<bool> {
    unsafe { pose_on(skel, at, posed, to, None) }
}

/// `like`: the pose is of another body than this one.
///
/// # Safety
/// See `pose_as`.
unsafe fn pose_on(
    skel: &Skeleton,
    at: usize,
    posed: &mut Option<Posed>,
    to: Option<&Source>,
    like: Option<&skeleton::Likeness>,
) -> Option<bool> {
    let before = posed.take_if(|p| p.skeleton == at);
    if before.is_none() && to.is_none() {
        return None;
    }
    let now = unsafe { skel.pose() };
    // Still the last write: the game made no new pose, use the old one.
    let own = match before {
        Some(p) if skeleton::same(&p.written, &now) => p.own,
        _ => now,
    };
    let (slots, layout) = unsafe { (skel.slots(), skel.layout()) };
    // The skeleton points at the matrix inside its entity.
    let entity = (skel.parent as usize).wrapping_sub(0x40);
    let body = Body {
        pose: &own,
        slots: &slots,
        parents: &layout.parents,
        base_bones: skel.base_bones,
        pieces: &layout.pieces,
        follows: &layout.follows,
        rests: &layout.rests,
        moved: hook::hangs(entity),
    };
    let render = |to| match like {
        Some(like) => skeleton::render_guise(&body, to, like),
        None => skeleton::render_pose(&body, to),
    };
    let Some(new) = to.and_then(render) else {
        unsafe { skel.write(&own) };
        hook::hook_shapes::drawn_as(at, None);
        return to.map(|_| false);
    };
    unsafe { skel.write(&new.pose) };
    // SAFETY: it is drawn right now.
    if unsafe { person_id(entity as *const u8) }.is_some() {
        hook::hook_shapes::drawn_as(at, Some(&new.pose));
    }
    // Only people wear something, and what they wear moves by itself.
    if skel.bones > skel.base_bones {
        hook::posed(entity, skeleton::stance(&body, &new.pose));
    }
    FLOWN.fetch_add(new.flown as u32, Ordering::Relaxed);
    *posed = Some(Posed {
        skeleton: at,
        own,
        written: new.pose,
        worn: new.worn,
        along: new.along,
    });
    Some(true)
}

/// The game may read its saves: from now on they stay as they are.
static SAVES_OPEN: Mutex<bool> = Mutex::new(false);
/// Nothing newer is on its way from the host.
static SAVES_SETTLED: AtomicBool = AtomicBool::new(false);
/// The longest the game's start is held for the host's save.
const HOLD: Duration = Duration::from_secs(20);

/// Before the game's first scripts, long before a save can be loaded: waits for
/// one that is on its way. After that the files stay as they are.
fn hold_for_saves() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    let start = Instant::now();
    while !SAVES_SETTLED.load(Ordering::Acquire) && start.elapsed() < HOLD {
        std::thread::sleep(Duration::from_millis(10));
    }
    *SAVES_OPEN.lock().unwrap_or_else(PoisonError::into_inner) = true;
    say(&format!(
        "the game runs its scripts, held for {:.1} s; saves stay as they are now",
        start.elapsed().as_secs_f32()
    ));
}

/// How far joining by itself has come: 0 waits for both, 2 is done.
static JOIN: AtomicU32 = AtomicU32::new(0);
/// After loading, before anything is done by itself.
const CALM: Duration = Duration::from_secs(5);

/// Closer than this to the last place there is nowhere to go.
const TOGETHER: f32 = 15.0;

/// Turns the mod on when both are there. Nobody is moved: F7 and F5 do that.
unsafe fn join() {
    let Some(link) = LINK.get().filter(|_| JOIN.load(Ordering::Relaxed) == 0) else {
        return;
    };
    let ready = link.connected() && hook::other_than(unsafe { hook::played() }).is_some();
    let mut guard = state();
    let st = guard.get_or_insert_default();
    if !ready {
        st.ready = None;
        return;
    }
    if st.ready.get_or_insert_with(Instant::now).elapsed() < CALM {
        return;
    }
    st.ready = None;
    drop(guard);
    JOIN.store(2, Ordering::Relaxed);
    ON.store(true, Ordering::Relaxed);
    say("on by itself: you are both there");
    // The host's save has us where the host was. Back to our own last place.
    if !HOST.load(Ordering::Relaxed)
        && let Some(to) = with_me(|m| m.place())
        && let Some(me) = unsafe { someone(hook::facts().me as *const u8) }
        && flat(to, unsafe { place_of(me.person) }) > TOGETHER
    {
        say("back to where you were the last time");
        travel(to);
    }
}

/// In place of the game's step: its scripts, then ours, so ours is the last word.
/// When the game was last seen going on, in thousandths of a second since
/// `GOES_SINCE`; 0 before that.
static LAST_STEP: AtomicU64 = AtomicU64::new(0);
static GOES_SINCE: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// How long the game has not gone on.
fn stands_still() -> Duration {
    match (GOES_SINCE.get(), LAST_STEP.load(Ordering::Relaxed)) {
        (Some(since), last) if last != 0 => {
            since.elapsed().saturating_sub(Duration::from_millis(last))
        }
        _ => Duration::ZERO,
    }
}

unsafe extern "system" fn after_scripts() {
    let since = GOES_SINCE.get_or_init(Instant::now).elapsed();
    let last = LAST_STEP.swap(since.as_millis().max(1) as u64, Ordering::Relaxed);
    if last != 0 {
        let whole = since.saturating_sub(Duration::from_millis(last));
        let mut took = TOOK.lock().unwrap_or_else(PoisonError::into_inner);
        took.whole(whole.as_secs_f32() * 1000.0);
    }
    hook::frame_seen(since.saturating_sub(Duration::from_millis(last)));
    hook::hook_stuck::goes_on();
    hold_for_saves();
    hook::hook_keep::let_all_go();
    unsafe { hook::scripts() };
    let began = Instant::now();
    let own = || unsafe {
        join();
        orders();
    };
    if std::panic::catch_unwind(|| hook::busy(own)).is_err() {
        failed();
    }
    let joined = Instant::now();
    let mut looked = joined;
    // Our lock is free again before any of the game's functions run: those may
    // draw someone at once.
    match std::panic::catch_unwind(|| hook::busy(|| unsafe { next_steps() })) {
        Ok(mut steps) => {
            // After the cars are where they belong.
            steps.push(Step::Tyres(std::mem::take(
                &mut state().get_or_insert_default().wheels,
            )));
            looked = Instant::now();
            let full = hook::waits_for_loading();
            for step in steps.into_iter().filter(|s| !full || !s.loads()) {
                hook::busy(|| unsafe { step.run() });
            }
        }
        Err(_) => failed(),
    }
    let done = Instant::now();
    hook::busy(|| unsafe {
        hook::hook_menus::step();
        solid::tidy();
        seen::step();
    });
    let parts = [
        joined - began,
        looked - joined,
        done - looked,
        done.elapsed(),
    ];
    let mut took = TOOK.lock().unwrap_or_else(PoisonError::into_inner);
    let shares = SHARES.with(|s| s.replace([0.0; 3]));
    took.add(parts.map(|p| p.as_secs_f32() * 1000.0), shares);
}

/// What is timed by itself, to find out what makes the game stand still.
#[derive(Clone, Copy)]
enum Share {
    Broken,
    Items,
    Street,
}

thread_local! {
    /// Milliseconds each of them took since the frame began.
    static SHARES: std::cell::Cell<[f32; 3]> = const { std::cell::Cell::new([0.0; 3]) };
    static TIMED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// One inside of another counts for the outer one alone, so that the three
/// can be added up.
fn timed<T>(what: Share, work: impl FnOnce() -> T) -> T {
    struct Over(Share, Instant);
    impl Drop for Over {
        fn drop(&mut self) {
            SHARES.with(|s| {
                let mut all = s.get();
                all[self.0 as usize] += self.1.elapsed().as_secs_f32() * 1000.0;
                s.set(all);
            });
            TIMED.with(|t| t.set(false));
        }
    }
    let _over = (!TIMED.with(|t| t.replace(true))).then(|| Over(what, Instant::now()));
    work()
}

/// The longest frame of the whole game, and what the mod did in that very one.
#[derive(Clone, Copy)]
struct Slow {
    whole: f32,
    /// By the host's clock, which both games know: 0 without a friend.
    clock: u64,
    parts: [f32; 4],
    shares: [f32; 3],
}

/// How long the mod itself keeps the game waiting, for the log.
struct Took {
    frames: u32,
    sum: f32,
    /// The longest frame, and what its time went to.
    most: [f32; 4],
    /// The frame that has just been.
    last: Option<([f32; 4], [f32; 3], u64)>,
    slow: Option<Slow>,
}

static TOOK: Mutex<Took> = Mutex::new(Took {
    frames: 0,
    sum: 0.0,
    most: [0.0; 4],
    last: None,
    slow: None,
});

impl Took {
    /// From the beginning of the frame before to this one.
    fn whole(&mut self, whole: f32) {
        if let Some((parts, shares, clock)) = self.last.take()
            && self.slow.is_none_or(|s| whole > s.whole)
        {
            self.slow = Some(Slow {
                whole,
                clock,
                parts,
                shares,
            });
        }
    }

    fn add(&mut self, parts: [f32; 4], shares: [f32; 3]) {
        let clock = LINK.get().map_or(0, |l| l.time());
        self.last = Some((parts, shares, clock));
        let all: f32 = parts.iter().sum();
        self.frames += 1;
        self.sum += all;
        if all > self.most.iter().sum() {
            self.most = parts;
        }
    }

    fn told(&mut self) -> String {
        let old = std::mem::replace(
            self,
            Took {
                frames: 0,
                sum: 0.0,
                most: [0.0; 4],
                last: self.last,
                slow: None,
            },
        );
        let slow = old.slow.map_or(String::new(), |s| {
            let mods: f32 = s.parts.iter().sum();
            let [broken, items, street] = s.shares;
            let [joins, looks, does, tidies] = s.parts;
            format!(
                "\n  slowest frame: {:.0} ms, at {} by the host's clock; the mod had {mods:.1} ms \
                 of that very one: broken things {broken:.1}, items {items:.1}, street \
                 {street:.1}, all else {:.1}; or joining {joins:.1}, looking {looks:.1}, doing \
                 {does:.1}, tidying and counting {tidies:.1}",
                s.whole,
                s.clock,
                (mods - broken - items - street).max(0.0)
            )
        });
        let [joins, looks, does, logs] = old.most;
        format!(
            "  the mod itself: {:.1} ms a frame, at most {:.1} ms: joining {joins:.1}, looking \
             {looks:.1}, doing {does:.1}, tidying and counting {logs:.1}{slow}",
            old.sum / old.frames.max(1) as f32,
            old.most.iter().sum::<f32>(),
        )
    }
}

enum Step {
    /// The tyres of the cars that were drawn go to their wheels.
    Tyres(HashMap<usize, tyres::Shown>),
    /// What is the guest's own.
    Me(looks::Now),
    /// How we see ourselves. `None`: as the game has us.
    Twin(Option<twin::Now>),
    /// Where the friend's dot on the map is, if they are there.
    Dot(Option<[f32; 3]>),
    /// The marker the friend put on their map.
    Marker(Option<[f32; 3]>),
    /// Somebody's stars.
    Stars(hook::Handle, u8),
    /// The friend's body, if it may be a player for the game, and whether the
    /// police are ours.
    Second(Option<Someone>, bool),
    /// The police want nothing from them any more.
    Forgive(hook::Handle),
    Move {
        person: *const u8,
        to: [f32; 3],
        heading: f32,
        lean: Option<[f32; 4]>,
        far: bool,
        /// Nothing of this game moves them until the next step.
        stays: bool,
    },
    Protect(hook::Handle, bool),
    StandStill(hook::Handle),
    OwnLife(hook::Handle),
    /// Lives again, in case they died as the friend.
    Revive(hook::Handle),
    /// Hits, shots and damage, after everybody is where they belong.
    Battle(battle::Scene),
    /// The camera of the host's scene.
    Film(Option<([f32; 3], [f32; 3], f32)>),
    /// The guest gets ready for one.
    Cameras,
    /// The guest's game plays the host's scene itself: the host's time in it,
    /// we, and the friend's body.
    Play(Option<(u32, f32)>, [Option<Someone>; 2]),
    NoPlay,
    Dark(bool),
    Peace,
    Car(Work),
    Bring(usize),
    Body(stand_in::Make),
    Sweep(hook::Handle, hook::Handle),
    Sky([f32; 3], [f32; 3]),
    Down,
    StopEffect,
    Switch(u32),
    Clock(u32),
    World(Act),
    /// The host's street.
    Street(Vec<crowd::ShownCar>, Vec<crowd::Shown>, Scene),
    /// The host's side: those of its people whom the guest's game has.
    /// Whether this is the host, and our own player: whose body do they carry?
    Hands(bool, Option<hook::Handle>),
    Share(Vec<crowd::Shown>, street::Players),
    /// The friend's things.
    Things(Vec<Thing>),
    /// Clothes: us, and the friend's body, whether it was made for them, and
    /// what they wear.
    Dress(Option<Someone>, Option<(Someone, bool, Clothes)>),
}

impl Step {
    /// Asks the game for something it has to load. Not while the game stands
    /// still to load a place: it would wait for ours as well.
    fn loads(&self) -> bool {
        use stand_in::Make;
        matches!(
            self,
            Step::Body(Make::Load(_) | Make::Order(..))
                | Step::Street(..)
                | Step::Things(_)
                | Step::Dress(..)
                | Step::Me(_)
                | Step::Twin(Some(_))
        )
    }

    /// # Safety
    /// In the frame it was made in, in place of the game's scripts step.
    unsafe fn run(self) {
        unsafe {
            match self {
                Step::Move {
                    person,
                    to,
                    heading,
                    lean,
                    far,
                    stays,
                } => {
                    if hook::place(person, to, heading, far) {
                        if let Some(lean) = lean {
                            hook::lay(person, to, lean);
                        }
                        if stays {
                            hook::hook_keep::hold(person, to, heading, lean.is_some());
                        }
                    }
                }
                Step::Protect(who, true) => hook::mirror_body(who),
                Step::Protect(who, false) => hook::protect(who, false),
                Step::StandStill(who) => hook::stand_still(who),
                Step::OwnLife(who) => {
                    hook::own_life(who);
                    hook::show_gun(who, true);
                    for place in hook::HOLSTERS {
                        hook::show_holster(who, place, true);
                    }
                }
                Step::Revive(who) => {
                    let person = hook::person(who);
                    if !person.is_null() && hook::dead(person) {
                        hook::set_health(person, who, 255);
                    }
                }
                Step::Battle(mut scene) => {
                    scene.cars = their_cars();
                    (scene.copies, scene.car_copies, scene.ours_now) = with_street(|s| {
                        s.refresh();
                        (s.copies(), s.car_copies(), s.ours())
                    });
                    if let Some(link) = LINK.get() {
                        with_battle(|b| b.step(link, &scene));
                    }
                }
                Step::Film(shot) => {
                    hook::film(shot);
                    // Who watches a scene does not walk or drive on blindly.
                    if shot.is_some() && hook::films() {
                        hook::no_controls();
                    }
                }
                Step::Cameras => hook::ready_cameras(),
                Step::Play(film, who) => {
                    let find = |who| actor_of(who);
                    scenes::step(&scenes::Now {
                        film,
                        who,
                        find: &find,
                    });
                }
                Step::NoPlay => scenes::stop(),
                Step::Dark(on) => hook::set_dark(on),
                Step::Peace => with_battle(|b| b.stop(LINK.get())),
                Step::Car(work) => work.run(),
                Step::Tyres(drawn) => TYRES
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get_or_insert_default()
                    .step(drawn),
                Step::Bring(character) => hook::bring(character),
                Step::Body(work) => work.run(),
                Step::Sweep(from, to) => hook::sweep(from, to),
                Step::Sky(from, to) => hook::sky(from, to),
                Step::Down => hook::come_down(),
                Step::StopEffect => hook::stop_effect(),
                Step::Switch(name) => {
                    say(&format!("changing to {}", name_of(name)));
                    hook::switch(name);
                }
                Step::Clock(clock) => hook::set_clock(clock),
                Step::Stars(who, to) => hook::put_stars(who, to),
                Step::Second(body, host) => second::step(body, host),
                Step::Forgive(who) => second::forgive(who),
                Step::World(act) => match act {
                    Act::Weather(to) => hook::set_weather(to),
                    Act::FreeWeather => hook::free_weather(),
                    Act::Pace(pace) => hook::set_pace(pace),
                    Act::Goal(words) => hook::show_goal(&words),
                    Act::NoGoal => hook::hide_goal(),
                    Act::Stars(to) => hook::set_stars(to),
                    Act::Sky(to) => {
                        // It dries and rains all the time.
                        if !matches!(to, world::SkyAct::Wet(_)) {
                            say(&format!("sky: {to:?}, as over there"));
                        }
                        hook::hook_screens::set_sky(to);
                    }
                },
                Step::Street(cars, people, scene) => {
                    let (poses, mut here) =
                        with_street(|s| (s.show(&cars, &people, &scene), s.here()));
                    pose_street(poses);
                    here[0].extend(scene.cars.iter().map(|c| (c.0, c.2)));
                    with_gaps(|g| g.guest(&here, (&cars, &people), &scene));
                }
                Step::Share(people, who) => {
                    if let Some(link) = LINK.get() {
                        pose_street(with_street(|s| s.share(link, &people, &who)));
                        let cars: Vec<_> = their_cars().iter().map(|c| (c.0, c.2)).collect();
                        let lent = with_street(|s| s.over_there(&people));
                        if who.friend.is_some() {
                            with_gaps(|g| g.host(who.car.as_ref(), &cars, &lent));
                        }
                    }
                }
                Step::Me(now) => {
                    let mut wardrobe = WARDROBE.lock().unwrap_or_else(PoisonError::into_inner);
                    let guise = with_me(|m| {
                        m.step(now, wardrobe.get_or_insert_default());
                        // After a respawn it takes some seconds to be sure: who
                        // we were for the friend stays until then.
                        (m.is_other() || now.doubled == Some(false)).then(|| m.guise(now.character))
                    });
                    drop(wardrobe);
                    let mut guard = state();
                    let st = guard.get_or_insert_default();
                    if let Some(guise) = guise.filter(|g| *g != st.guise) {
                        say(&match &guise {
                            Some((model, on)) => format!(
                                "me: the friend sees us as {model:x} with {} pieces on",
                                on.items.len()
                            ),
                            None => "me: the friend sees us as who we play".into(),
                        });
                        st.guise = guise;
                    }
                }
                Step::Twin(now) => {
                    let (guise, fits) = {
                        let mut guard = state();
                        let st = guard.get_or_insert_default();
                        (st.guise.clone(), st.twin_fits.take())
                    };
                    let (drawn, gone) =
                        with_twin(|t| (t.step(now, guise.as_ref(), fits), t.is_idle()));
                    let mut guard = state();
                    let st = guard.get_or_insert_default();
                    (st.twin, st.mine) = (drawn, None);
                    if gone {
                        (st.twin_posed, st.twin_like) = (None, None);
                    }
                }
                Step::Dot(place) => with_dot(|d| d.show(place)),
                Step::Marker(place) => with_marker(|d| d.show(place)),
                Step::Hands(host, me) => with_street(|s| s.note_hands(host, me)),
                Step::Things(mut things) => {
                    put_on_cars(&mut things);
                    with_props(|p| p.show(&things));
                }
                Step::Dress(me, friend) => {
                    let friend = friend.as_ref().map(|(who, own, on)| (*who, *own, on));
                    let clothes = WARDROBE
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .get_or_insert_default()
                        .step(me, friend);
                    state().get_or_insert_default().clothes = clothes;
                }
            }
        }
    }
}

/// Who of the street is to be shown in a pose of the other game's.
fn pose_street(poses: street::Poses) {
    let mut guard = state();
    let st = guard.get_or_insert_default();
    st.street
        .retain(|id, _| poses.iter().any(|(own, _)| own == id));
    for (own, joints) in poses {
        st.street.entry(own).or_default().joints = joints;
    }
}

fn name_of(character: u32) -> &'static str {
    match character {
        hook::JASON => "Jason",
        hook::LUCIA => "Lucia",
        _ => "someone else",
    }
}

/// Seconds between two times of day, the short way round.
pub fn clock_apart(a: u32, b: u32) -> u32 {
    let apart = a.abs_diff(b) % wire::DAY;
    apart.min(wire::DAY - apart)
}

fn waited(since: &mut Option<Instant>) -> bool {
    let ready = since.is_none_or(|t| t.elapsed() >= PATIENCE);
    if ready {
        *since = Some(Instant::now());
    }
    ready
}

/// Only the scripts step takes it, so the game may draw meanwhile.
static TYRES: Mutex<Option<tyres::Tyres>> = Mutex::new(None);
static GARAGE: Mutex<Option<Garage>> = Mutex::new(None);
static WARDROBE: Mutex<Option<Wardrobe>> = Mutex::new(None);
static PROPS: Mutex<Option<props::Props>> = Mutex::new(None);

/// The friend picked up what we had lying around.
fn picked(id: u32) {
    with_props(|p| unsafe { p.picked(id) });
}

/// The friend picked up what we had lying around.
fn item_gone(id: u32) {
    with_props(|p| unsafe { p.gone(id) });
}

fn with_rockets<T>(act: impl FnOnce(&mut rockets::Rockets) -> T) -> T {
    static ROCKETS: Mutex<Option<rockets::Rockets>> = Mutex::new(None);
    let mut rockets = ROCKETS.lock().unwrap_or_else(PoisonError::into_inner);
    act(rockets.get_or_insert_default())
}

fn with_props<T>(act: impl FnOnce(&mut props::Props) -> T) -> T {
    timed(Share::Items, || {
        let mut props = PROPS.lock().unwrap_or_else(PoisonError::into_inner);
        act(props.get_or_insert_default())
    })
}

static STREET: Mutex<Option<Street>> = Mutex::new(None);

fn with_twin<T>(work: impl FnOnce(&mut twin::Twin) -> T) -> T {
    static TWIN: Mutex<Option<twin::Twin>> = Mutex::new(None);
    let mut twin = TWIN.lock().unwrap_or_else(PoisonError::into_inner);
    work(twin.get_or_insert_default())
}

fn with_me<T>(work: impl FnOnce(&mut looks::Me) -> T) -> T {
    static ME: Mutex<Option<looks::Me>> = Mutex::new(None);
    let mut me = ME.lock().unwrap_or_else(PoisonError::into_inner);
    work(me.get_or_insert_default())
}

fn with_dot<T>(work: impl FnOnce(&mut marks::Dot) -> T) -> T {
    static DOT: Mutex<marks::Dot> = Mutex::new(marks::Dot::new());
    work(&mut DOT.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Where the friend put a marker on their map.
fn with_marker<T>(work: impl FnOnce(&mut marks::Dot) -> T) -> T {
    static MARKER: Mutex<marks::Dot> = Mutex::new(marks::Dot::marker());
    work(&mut MARKER.lock().unwrap_or_else(PoisonError::into_inner))
}

fn is_host() -> bool {
    HOST.load(Ordering::Relaxed)
}

fn with_street<T>(act: impl FnOnce(&mut Street) -> T) -> T {
    timed(Share::Street, || {
        let mut street = STREET.lock().unwrap_or_else(PoisonError::into_inner);
        act(street.get_or_insert_default())
    })
}

fn with_gaps<T>(act: impl FnOnce(&mut gaps::Gaps) -> T) -> T {
    static GAPS: Mutex<Option<gaps::Gaps>> = Mutex::new(None);
    let mut gaps = GAPS.lock().unwrap_or_else(PoisonError::into_inner);
    act(gaps.get_or_insert_default())
}

static BATTLE: Mutex<Option<battle::Battle>> = Mutex::new(None);

fn with_battle<T>(act: impl FnOnce(&mut battle::Battle) -> T) -> T {
    let mut battle = BATTLE.lock().unwrap_or_else(PoisonError::into_inner);
    act(battle.get_or_insert_default())
}

/// The cars of the two players in this game.
fn their_cars() -> Vec<(u32, hook::Handle, *const u8)> {
    let garage = GARAGE.lock().unwrap_or_else(PoisonError::into_inner);
    garage.as_ref().map(Garage::cars).unwrap_or_default()
}

/// Every car both games know, by its number, and where it is here.
fn known_cars() -> Vec<(u32, *const u8)> {
    let cars = their_cars()
        .into_iter()
        .chain(with_street(|s| s.car_copies()));
    cars.map(|c| (c.0, c.2))
        .filter(|c| !c.1.is_null())
        .collect()
}

/// Who has a part in the host's scene in this game.
///
/// # Safety
/// In place of the game's scripts step.
unsafe fn actor_of(who: scenes::Who) -> Option<(hook::Handle, *const u8)> {
    use scenes::Who;
    match who {
        Who::Hosts(id) if crowd::is_person(id) => with_street(|s| s.actor(id)),
        Who::Hosts(id) => {
            let shared = their_cars().into_iter().find(|c| c.0 == id);
            let shared = shared.map(|c| (c.1, c.2)).filter(|c| !c.1.is_null());
            shared.or_else(|| with_street(|s| unsafe { s.find(false, id) }))
        }
        Who::Guests(id) => {
            let own = unsafe { hook::by_number(id) };
            (!own.is_null()).then(|| (unsafe { hook::handle(own) }, own))
        }
        Who::Host | Who::Guest => None,
    }
}

/// Which of these stick to a car, like a charge that was thrown at it, and where
/// on it.
///
/// # Safety
/// In place of the game's scripts step.
unsafe fn sticks_to(things: &[hook::Handle]) -> Vec<(hook::Handle, wire::On)> {
    let stuck: Vec<_> = things
        .iter()
        .filter_map(|t| unsafe { hook::hook_stage::car_under(*t) }.map(|c| (*t, c)))
        .collect();
    if stuck.is_empty() {
        return Vec::new();
    }
    let known = known_cars();
    let number = |car: *const u8| {
        let ours = HOST.load(Ordering::Relaxed);
        let known = known.iter().find(|k| k.1 == car).map(|k| k.0);
        known.or_else(|| unsafe { hook::number(car) }.filter(|_| ours))
    };
    stuck
        .into_iter()
        .filter_map(|(thing, car)| {
            let id = number(car)?;
            let (its, at) = unsafe { (hook::matrix(car), hook::matrix(hook::object(thing))) };
            let [its, at] = [its, at].map(|m| (car::place_of(&m), car::turn_of(&m)));
            let (place, turn) = skeleton::seen_from(its, at.0, at.1);
            Some((
                thing,
                wire::On {
                    car: id,
                    place,
                    turn,
                },
            ))
        })
        .collect()
}

/// What sticks to a car is put where that car is here, not where it was there.
///
/// # Safety
/// In place of the game's scripts step.
unsafe fn put_on_cars(things: &mut [Thing]) {
    if things.iter().all(|t| t.on.is_none()) {
        return;
    }
    let known = known_cars();
    for thing in things {
        let Some(on) = thing.on else {
            continue;
        };
        let here = known.iter().find(|k| k.0 == on.car).map(|k| k.1);
        let here = here.or_else(|| {
            let ours = HOST.load(Ordering::Relaxed) && crowd::is_car(on.car);
            ours.then(|| unsafe { hook::by_number(on.car) })
        });
        if let Some(car) = here.filter(|c| !c.is_null()) {
            let its = unsafe { hook::matrix(car) };
            let its = (car::place_of(&its), car::turn_of(&its));
            (thing.place, thing.turn) = skeleton::put_to(its, on.place, on.turn);
            STUCK_ON.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Frames in which something of the friend's was put on a car it sticks to.
static STUCK_ON: AtomicU32 = AtomicU32::new(0);

/// The host tells about everyone and every car around the two players.
///
/// # Safety
/// In place of the game's scripts step.
unsafe fn tell_street(
    link: &Link,
    me: Option<Someone>,
    body: Option<Someone>,
    cars: [usize; 2],
    friend: &Player,
) {
    let mut spots = vec![friend.place];
    spots.extend(me.map(|m| unsafe { place_of(m.person) }));
    let not = [me, body].map(|p| p.map_or(std::ptr::null(), |p| p.person));
    let mut garage = GARAGE.lock().unwrap_or_else(PoisonError::into_inner);
    let garage = garage.get_or_insert_default();
    let told = with_street(|s| unsafe { s.tell(garage, not, cars, &spots) });
    if let Some((cars, people)) = told {
        link.send_street(cars, people);
    }
}

unsafe fn share_cars(
    me: Option<Someone>,
    body: Option<Someone>,
    friend: Option<&Player>,
) -> garage::Shared {
    let mut garage = GARAGE.lock().unwrap_or_else(PoisonError::into_inner);
    let host = HOST.load(Ordering::Relaxed);
    let mut street = STREET.lock().unwrap_or_else(PoisonError::into_inner);
    let street = street.get_or_insert_default();
    let shared = unsafe {
        garage
            .get_or_insert_default()
            .step(host, me, body, friend, IN_SIGHT, street)
    };
    if let (Some(car), Some(link)) = (shared.take, LINK.get()) {
        link.tell(&fight::Event::Take(car));
    }
    if let (Some((car, seat)), Some(link)) = (shared.getting, LINK.get()) {
        link.tell(&fight::Event::Enter(car, seat));
    }
    for line in &shared.news {
        say(&format!("cars: {line}"));
    }
    shared
}

/// # Safety
/// In place of the game's scripts step; null or a living entity.
unsafe fn someone(person: *const u8) -> Option<Someone> {
    if person.is_null() {
        return None;
    }
    let id = unsafe { person_id(person) }?;
    let handle = unsafe { hook::handle(person) };
    Some(Someone { person, id, handle })
}

/// What somebody in the host's street has in the hands, each as a thing of its
/// own. Another model is another thing.
fn in_hands(who: &crowd::Shown) -> Vec<Thing> {
    let whose = street::stance(who.place, who.heading, who.lean);
    let thing = |held: &crowd::Held, id: u32| {
        let (place, turn) = skeleton::put_to(whose, held.place, held.turn);
        Thing {
            id,
            model: held.model,
            place,
            turn,
            tint: 0,
            carry: 0,
            turns: 0,
            yours: false,
            away: false,
            gun: None,
            arm: None,
            lit: false,
            on: None,
        }
    };
    let number = |model: u64, same: usize| {
        let model = (model ^ model >> 32) as u32;
        let more = (same as u32).wrapping_mul(0x51ED_270B);
        who.id.wrapping_mul(0x9E37_79B1) ^ model ^ more
    };
    let gun = who
        .held
        .iter()
        .map(|h| thing(h, number(h.model, 0) & !HOLDS | GUNS));
    let rest = who.holds.iter().enumerate().map(|(i, h)| {
        let same = who.holds[..i].iter().filter(|o| o.model == h.model).count();
        thing(h, number(h.model, same) | HOLDS | GUNS)
    });
    gun.chain(rest).collect()
}

const FILM_WAITS: Duration = Duration::from_secs(3);

/// Set in the numbers of those; the friend counts their own things from 1.
pub(crate) const GUNS: u32 = 1 << 31;
/// Set too when it is no gun.
pub(crate) const HOLDS: u32 = 1 << 29;

/// Whose body the friend has: the other main character's while the story lets
/// us have them, or else one of their own.
///
/// # Safety
/// In place of the game's scripts step.
unsafe fn body_of(
    friend: Option<&Player>,
    facts: &hook::Facts,
    real: Option<Someone>,
) -> (Option<Someone>, Vec<stand_in::Make>) {
    let mut guard = state();
    let st = guard.get_or_insert_default();
    let here = st.player.filter(|p| p.1.elapsed() < FRESH).map(|p| p.0);
    let friend = friend.filter(|_| hook::other_than(facts.played).is_some());
    let other = friend.is_some_and(|f| f.character != facts.played);
    let apart = friend.is_some() && !(other && facts.available);
    if apart == st.apart || friend.is_none() {
        st.unlike = None;
    } else {
        // A moment, since the story changes its mind; longer while somebody is
        // about to become the other one.
        let wait = if apart && facts.available {
            CHANGING
        } else {
            SURE
        };
        if st.unlike.get_or_insert_with(Instant::now).elapsed() >= wait {
            st.apart = apart;
            st.unlike = None;
        }
    }
    let wanted = friend
        .filter(|f| st.apart && here.is_some_and(|h| flat(f.place, h) <= IN_SIGHT))
        .map(|f| {
            let model = match st.stand_in.can_be(f.guise) {
                true => f.guise,
                false => unsafe { hook::model_of(f.character) },
            };
            (model, f.place)
        });
    let unsure = st.apart && (friend.is_none() || here.is_none());
    if st.stand_in.waits(unsure, Instant::now()) {
        return (None, Vec::new());
    }
    let (own, work) = unsafe { st.stand_in.step(wanted) };
    let body = if st.apart {
        unsafe { someone(own) }
    } else {
        // One the story has just taken back is not picked up anew.
        let keep = |b: &Someone| st.target.as_ref().is_some_and(|t| t.id == b.id);
        real.filter(|b| other && (facts.available || keep(b)))
    };
    (body, work)
}

/// The same while the story has them locked. They come to us first.
///
/// # Safety
/// In place of the game's scripts step.
unsafe fn change_locked(
    st: &mut State,
    other: u32,
    [me, real]: [Option<Someone>; 2],
    facts: &hook::Facts,
) -> Option<Step> {
    if facts.character == 0 {
        st.swap.is_hopeless();
        return None;
    }
    let both = me.zip(real);
    match both {
        Some((me, real)) => {
            st.no_one = None;
            if let (false, step) = st.swap.bring(me, real) {
                return step;
            }
        }
        // If they do not come, the game has to do it alone.
        None if st.no_one.get_or_insert_with(Instant::now).elapsed() < CHANGING => {
            return waited(&mut st.asked_body).then_some(Step::Bring(facts.character));
        }
        None => st.no_one = None,
    }
    if !st.swap.begin(me, facts.played, other) {
        return None;
    }
    if let Some((me, real)) = both
        && let [from, to] = [me, real].map(|p| unsafe { place_of(p.person) })
        && unsafe { hook::near_for_effect(from, to) }
    {
        st.effect.begin(other, true, Instant::now());
        return Some(Step::Sweep(me.handle, real.handle));
    }
    Some(Step::Switch(other))
}

/// Makes us the other main character, with the game's own effect.
///
/// # Safety
/// In place of the game's scripts step.
unsafe fn change(
    st: &mut State,
    other: u32,
    me: Option<Someone>,
    real: Option<Someone>,
    facts: &hook::Facts,
) -> Option<Step> {
    let (Some(me), Some(real)) = (me, real) else {
        // Nobody to go to yet: they are brought in, and if that does not
        // help, it goes without the effect.
        if facts.character != 0 && st.no_one.get_or_insert_with(Instant::now).elapsed() < CHANGING {
            return waited(&mut st.asked_body).then_some(Step::Bring(facts.character));
        }
        st.no_one = None;
        return waited(&mut st.asked_switch).then_some(Step::Switch(other));
    };
    st.no_one = None;
    if !waited(&mut st.asked_switch) {
        return None;
    }
    let [from, to] = [me, real].map(|p| unsafe { place_of(p.person) });
    let near = unsafe { hook::near_for_effect(from, to) };
    st.effect.begin(other, near, Instant::now());
    Some(if near {
        Step::Sweep(me.handle, real.handle)
    } else {
        Step::Sky(from, to)
    })
}

/// The host's scripts moved the friend's body: they are told, and until they
/// follow, `friend` is as the story wants them.
///
/// # Safety
/// In place of the game's scripts step.
unsafe fn lead(
    friend: Option<&mut Player>,
    us: Option<&story::Us>,
    me: Option<Someone>,
    real: Option<Someone>,
    called: bool,
) {
    let told = hook::take_story();
    let (Some(friend), Some(link)) = (friend, LINK.get()) else {
        hook::set_partner(0, 0);
        hook::forget_flags();
        state().get_or_insert_default().led = story::Led::default();
        return;
    };
    let now = Instant::now();
    let orders: Vec<story::Order> = told
        .into_iter()
        .filter_map(|told| {
            Some(match told {
                hook::Told::Sit(car, seat) => {
                    let car = car as *const u8;
                    let garage = GARAGE.lock().unwrap_or_else(PoisonError::into_inner);
                    let known = garage.as_ref().and_then(|g| g.id_of(car));
                    story::Order::Sit(known.or_else(|| unsafe { hook::number(car) })?, seat)
                }
                hook::Told::Enter(car, seat) => {
                    let at = unsafe { hook::vehicle(car) };
                    if at.is_null() {
                        return None;
                    }
                    let garage = GARAGE.lock().unwrap_or_else(PoisonError::into_inner);
                    let known = garage.as_ref().and_then(|g| g.id_of(at));
                    let id = known.or_else(|| unsafe { hook::number(at) })?;
                    story::Order::Enter(id, seat, car)
                }
                hook::Told::Arm(which, why) => story::Order::Arm(which, why),
                hook::Told::Flag(which, on) => story::Order::Flag(which, on),
                hook::Told::Go {
                    car,
                    place,
                    heading,
                } => story::Order::Go {
                    car,
                    place,
                    heading,
                },
                hook::Told::Health(to) => story::Order::Health(to),
                hook::Told::Failed => story::Order::Failed,
                hook::Told::Over => story::Order::Over,
            })
        })
        .collect();
    let body = real.map(|r| unsafe { place_of(r.person) });
    let mut guard = state();
    let st = guard.get_or_insert_default();
    for order in orders {
        let event = st.led.hear(order, friend, now);
        if event.is_some() || matches!(order, story::Order::Failed | story::Order::Over) {
            say(&format!("the story: {order:?}"));
        }
        event.iter().for_each(|e| link.tell(e));
    }
    if let Some(event) = us
        .filter(|_| called)
        .and_then(|us| st.led.call(us, friend, now))
    {
        say("the host calls the friend over");
        link.tell(&event);
    }
    if let Some(car) = st.led.boards() {
        let car = Some(unsafe { hook::vehicle(car) }).filter(|c| !c.is_null());
        let ours = car.and_then(|car| unsafe {
            let sits = me.filter(|m| hook::vehicle_of(m.id) == car)?;
            i8::try_from(hook::seat_of(sits.person)).ok()
        });
        let place = car.map(|car| unsafe { place_of(car) });
        let mission = us.is_some_and(|us| us.mission);
        if let Some(event) = st.led.board(friend, place, ours, mission, now) {
            say(&format!("the story waits for the friend: {event:?}"));
            link.tell(&event);
        }
    }
    st.led.bend(friend, body, now);
    // Listened to from now on. The friend's own body is nothing scripts know.
    let person = real.filter(|_| !st.apart).map_or(0, |r| r.person as usize);
    hook::set_partner(person, st.theirs);
}

/// Gives a body back to the game.
///
/// # Safety
/// In place of the game's scripts step.
unsafe fn release(target: &Target) -> Vec<Step> {
    let mut steps = vec![Step::Protect(target.handle, false)];
    // Whoever is played now is moved by their player.
    if !target.own && !unsafe { hook::is_player(target.id) } {
        steps.push(Step::Revive(target.handle));
        steps.push(Step::OwnLife(target.handle));
    }
    steps
}

/// Which moment this frame is, learned from a car that we drive ourselves.
///
/// # Safety
/// In place of the game's scripts step.
unsafe fn keep_time(link: &Link, me: Option<Someone>) {
    let drives = me.and_then(|m| unsafe {
        let car = hook::vehicle_of(m.id);
        let ours = !car.is_null() && hook::seat_of(m.person) == i32::from(car::WHEEL);
        ours.then(|| Some((car_id(car)?, place_of(car))))?
    });
    let game = unsafe { hook::game_time() };
    let mut guard = state();
    let clock = &mut guard.get_or_insert_default().time;
    link.frame(clock.step(link.now(), game, drives));
}

/// Follows the host's black screen, but not for ever.
fn darken(ours: &mut Option<(Instant, bool)>, wanted: bool) -> Option<Step> {
    match (&mut *ours, wanted) {
        (None, true) => {
            *ours = Some((Instant::now(), false));
            Some(Step::Dark(true))
        }
        (Some((since, over)), true) if !*over && since.elapsed() >= DARKEST => {
            *over = true;
            Some(Step::Dark(false))
        }
        (Some((_, over)), false) => {
            let over = *over;
            *ours = None;
            (!over).then_some(Step::Dark(false))
        }
        _ => None,
    }
}

/// Makes this world like the host's, or gives it back to this game.
///
/// # Safety
/// In place of the game's scripts step.
unsafe fn follow(host: Option<&World>, me: Option<Someone>) -> Vec<Step> {
    if host.is_none() && state().get_or_insert_default().follow.is_idle() {
        return Vec::new();
    }
    let here = unsafe { hook::world(me) };
    let mut guard = state();
    let acts = guard.get_or_insert_default().follow.step(host, &here);
    acts.into_iter().map(Step::World).collect()
}

unsafe fn next_steps() -> Vec<Step> {
    let mut steps = Vec::new();
    let busy = state().get_or_insert_default().effect.busy();
    if busy {
        // Also when it was turned off: the camera has to come back.
        let view = unsafe { hook::effect() };
        let mut st = state();
        let acts = st.get_or_insert_default().effect.step(view, Instant::now());
        steps.extend(acts.into_iter().map(|act| match act {
            effect::Act::Change(name) => Step::Switch(name),
            effect::Act::Down => Step::Down,
            effect::Act::Stop => Step::StopEffect,
        }));
    }
    if !ON.load(Ordering::Relaxed) {
        FILMED.store(false, Ordering::Relaxed);
        hook::hold_missions(false);
        hook::set_partner(0, 0);
        hook::forget_flags();
        hook::take_story();
        bars::screen_is(bars::Screen::Game);
        state().get_or_insert_default().led = story::Led::default();
        steps.push(Step::Second(None, false));
        steps.push(Step::Peace);
        if scenes::wanted() {
            steps.push(Step::NoPlay);
        }
        steps.push(Step::Film(None));
        steps.extend(darken(&mut state().get_or_insert_default().dark, false));
        if with_me(|m| m.is_fetching()) {
            unsafe { with_me(|m| m.stop()) };
        }
        if with_twin(|t| !t.is_idle()) {
            steps.push(Step::Twin(None));
        }
        if with_dot(|d| d.is_there()) {
            steps.push(Step::Dot(None));
        }
        if with_marker(|d| d.is_there()) {
            steps.push(Step::Marker(None));
        }
        let left = GARAGE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|g| !g.is_empty());
        if left {
            // Copies go away, but not from under anyone.
            let facts = unsafe { hook::facts() };
            let [me, body] = [facts.me, facts.person].map(|p| unsafe { someone(p as _) });
            let cars = unsafe { share_cars(me, body, None) };
            steps.extend(cars.work.into_iter().map(Step::Car));
        }
        let before = state().get_or_insert_default().target.take();
        steps.extend(before.iter().map(|t| Step::Forgive(t.handle)));
        steps.extend(before.into_iter().flat_map(|t| unsafe { release(&t) }));
        if with_street(|s| s.lends()) {
            steps.push(Step::Share(Vec::new(), street::Players::default()));
        }
        if with_street(|s| !s.is_empty()) {
            let facts = unsafe { hook::facts() };
            let [me, body] = [facts.me, facts.person].map(|p| unsafe { someone(p as _) });
            let scene = Scene {
                here: None,
                me,
                body,
                other: std::ptr::null(),
                cars: their_cars(),
                theirs: None,
                live: false,
            };
            steps.push(Step::Street(Vec::new(), Vec::new(), scene));
        }
        let (_, work) = unsafe { state().get_or_insert_default().stand_in.step(None) };
        steps.extend(work.into_iter().map(Step::Body));
        steps.extend(unsafe { follow(None, someone(hook::facts().me as *const u8)) });
        let mut guard = state();
        let st = guard.get_or_insert_default();
        (st.ours, st.theirs, st.drawn) = (0, 0, None);
        (st.parts, st.their_parts) = (None, None);
        (st.actor, st.acted, st.acts) = (None, None, None);
        st.street_live = false;
        let dressed = WARDROBE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|w| !w.is_idle());
        if dressed {
            steps.push(Step::Dress(None, None));
        }
        if with_props(|p| !p.is_idle()) {
            steps.push(Step::Things(Vec::new()));
        }
        return steps;
    }
    let mut facts = unsafe { hook::facts() };
    let me = unsafe { someone(facts.me as *const u8) };
    if let Some(link) = LINK.get() {
        unsafe { keep_time(link, me) };
    }
    let mut friend = LINK.get().and_then(Link::friend);
    hook::hook_menus::together(friend.is_some());
    let real =
        unsafe { someone(facts.person as *const u8) }.filter(|b| !unsafe { hook::is_player(b.id) });
    let host = HOST.load(Ordering::Relaxed);
    if let Some(friend) = &mut friend {
        unsafe { trains::along(friend, host) };
    }
    let dot = friend.as_ref().filter(|_| me.is_some()).map(|f| f.place);
    steps.push(Step::Dot(dot));
    let marker = friend
        .as_ref()
        .filter(|_| me.is_some())
        .and_then(|f| f.marker);
    steps.push(Step::Marker(marker));
    bars::screen_is(unsafe { hook::hook_screens::screen() });
    let story = unsafe { hook::mission_runs() };
    let mission = host && story;
    let us = me.map(|m| unsafe {
        story::Us {
            place: place_of(m.person),
            heading: heading_of(m.person),
            character: facts.played,
            mission,
        }
    });
    if host {
        let called = CALLED.swap(false, Ordering::Relaxed);
        unsafe { lead(friend.as_mut(), us.as_ref(), me, real, called) };
    }
    // The guest can be the other one also while the story has them locked.
    let locked = !facts.available;
    let mut swapping = None;
    if !host {
        let trip = TRAVEL
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some();
        let idle = !story && !busy && !trip && !trials::flying() && !scenes::watches();
        let calm = idle
            && friend.as_ref().is_some_and(|f| f.shot.is_none())
            && me.is_some_and(|m| unsafe {
                !hook::dead(m.person) && hook::seat_of(m.person) < -1 && !hook::in_scene(m.handle)
            });
        let now = swap::Now {
            me,
            played: facts.played,
            friend: (friend.as_ref().map(|f| f.character))
                .filter(|c| hook::other_than(*c).is_some()),
            locked,
            calm,
            body: real.is_some(),
        };
        let mut guard = state();
        let swap = &mut guard.get_or_insert_default().swap;
        let became = swap.see(&now);
        facts.available |= match now.friend == Some(facts.played) {
            true => swap.is_free(),
            false => swap.is_done() && swap.has_body(),
        };
        swapping = swap.wants(&now);
        drop(guard);
        if let Some((who, back)) = became {
            if let Some(to) = back {
                say("swap: back to where we were");
                travel(to);
            }
            let other = hook::other_than(who).map_or("the other one", name_of);
            let words = match now.friend == Some(who) {
                true => format!("You are {} again", name_of(who)),
                false => format!("Your friend is {other}, so you are {} now", name_of(who)),
            };
            unsafe { hook::toast("One World", &words, 8.0) };
        }
    }
    let (body, work) = unsafe { body_of(friend.as_ref(), &facts, real) };
    steps.extend(work.into_iter().map(Step::Body));
    let cars = unsafe { share_cars(me, body, friend.as_ref()) };
    unsafe { share_boots(host, facts.played, me, friend.as_ref()) };
    // A scene of this game moves its cars.
    let free = |w: &Work| match w {
        Work::Drive(car, ..) | Work::Roll(_, car, ..) => {
            !scenes::acts(unsafe { hook::number_of(*car) })
        }
        _ => true,
    };
    steps.extend(cars.work.into_iter().filter(free).map(Step::Car));

    let mut told: Vec<_> = friend
        .iter()
        .filter_map(|f| f.car.map(|c| (c.id, c.hurt, c.lamps)))
        .collect();
    // A scene of the story: the host tells what it shows, and lets it have the
    // friend's body; the guest sees it and stands where it has them.
    let actors = [me, real].map(|a| a.map(|a| a.handle));
    let away = me
        .zip(friend.as_ref())
        .map(|(m, f)| flat(unsafe { place_of(m.person) }, f.place));
    let with_us = away.is_some_and(|a| a < SCENE_WITH);
    if friend.is_some() {
        film_log::plays(&unsafe { hook::hook_scenes::plays() });
    }
    let filmed = (host && friend.is_some())
        .then(|| unsafe { hook::filmed(actors, mission && with_us, (mission, with_us, away)) })
        .flatten();
    // The guest's game may be able to play it as well.
    let plays = LINK.get().filter(|_| host).and_then(|link| {
        let who = [me, body.or(real)].map(|w| w.map(|w| w.id));
        let theirs: Vec<_> = their_cars().iter().map(|c| (c.0, c.2)).collect();
        unsafe { scenes::host(link, filmed.is_some(), who, &theirs) }
    });
    let mut props = match filmed {
        Some((place, ..)) => unsafe { hook::scene_things(place) },
        None => Vec::new(),
    };
    // What the host's people throw is the host's too.
    props.extend(match me {
        Some(_) if host => with_rockets(|r| unsafe { r.step(None) }),
        Some(me) => with_rockets(|r| unsafe { r.step(Some(me.person)) }),
        None => Vec::new(),
    });
    let sticks = unsafe { sticks_to(&props) };
    let things = with_props(|p| unsafe {
        p.ours(
            me,
            body.map(|b| b.handle),
            props,
            friend.as_ref().map(|f| f.place),
            &sticks,
        )
    });
    let mut world = host.then(|| unsafe { hook::world(real) });
    if let (Some(world), Some(us), Some(friend)) = (&mut world, &us, &friend) {
        let goal = std::mem::take(&mut world.goal);
        let mut guard = state();
        let led = &mut guard.get_or_insert_default().led;
        world.goal = led.goal(goal, us, name_of(us.character), friend.place);
    }
    if let (Some(world), Some(us), Some(me), Some(friend)) = (&mut world, &us, me, &friend) {
        let ours = unsafe { hook::record(me.handle) }.unwrap_or_default();
        let theirs = real.and_then(|r| unsafe { hook::record(r.handle) });
        let both = law::Both {
            who: [me.id, real.map_or(0, |r| r.id)],
            ours,
            friend: theirs,
            alive: [!unsafe { hook::dead(me.person) }, friend.health != 0],
            near: flat(us.place, friend.place) < law::WITH,
            mission,
        };
        let mut guard = state();
        let law = &mut guard.get_or_insert_default().law;
        let (stars, act) = law.step(&both, Instant::now());
        world.stars = stars;
        if let Some(act) = act {
            let record = theirs.map(|t| t.stars);
            say(&format!(
                "police: {act:?}, we have {} stars, the friend {record:?}",
                ours.stars
            ));
            steps.extend(match act {
                law::Act::Ours(to) => Some(Step::Stars(me.handle, to)),
                law::Act::Friend(to) => real.map(|r| Step::Stars(r.handle, to)),
            });
        }
    }
    let mut guns = Vec::new();
    hook::hold_missions(!host && friend.is_some() && common::holds());
    if !host {
        let theirs = friend.as_ref().and_then(|f| f.world.as_ref());
        steps.extend(unsafe { follow(theirs, me) });
        let live = state().get_or_insert_default().street_live;
        let here = me.map(|m| unsafe { place_of(m.person) });
        let most = if live { STREET_ENDS } else { IN_SIGHT };
        let near = |place, most| here.is_some_and(|h| flat(place, h) <= most);
        let street = friend
            .as_ref()
            .filter(|f| near(f.place, most))
            .and_then(|_| LINK.get()?.street(|place| near(place, SMOOTH)));
        state().get_or_insert_default().street_live = street.is_some();
        if street.is_some() || with_street(|s| !s.is_empty()) {
            let live = street.is_some();
            let (shown_cars, mut people) = street.unwrap_or_default();
            if let Some(here) = here {
                aimed::turn(&mut people, here);
            }
            told.extend(
                shown_cars
                    .iter()
                    .map(|c| (c.car.id, c.car.hurt, c.car.lamps)),
            );
            // Whoever is ours has a real one.
            let ours: Vec<u32> = with_street(|s| s.ours().iter().map(|p| p.1).collect());
            let told = people.iter().filter(|p| !ours.contains(&p.id));
            guns = told.flat_map(in_hands).collect();
            let scene = Scene {
                here,
                me,
                body,
                other: facts.person as *const u8,
                cars: their_cars(),
                theirs: friend.as_ref().and_then(|f| f.car),
                live,
            };
            steps.push(Step::Hands(false, me.map(|m| m.handle)));
            steps.push(Step::Street(shown_cars, people, scene));
        }
        if let (Some(here), Some(me), Some(link)) = (here, me, LINK.get())
            && let Some(ours) = with_street(|s| unsafe { s.tell_ours(here, me.handle) })
        {
            link.send_street(Vec::new(), ours);
        }
    } else if let (Some(friend), Some(link)) = (&friend, LINK.get()) {
        unsafe { tell_street(link, me, body, [cars.ours, cars.theirs], friend) };
        let people = link.street(|place| flat(place, friend.place) <= SMOOTH);
        // Guns they have here by themselves.
        guns = (people.iter().flat_map(|p| &p.1))
            .flat_map(in_hands)
            .filter(|t| t.id & HOLDS != 0)
            .collect();
        let here = me.map(|m| unsafe { place_of(m.person) });
        let who = street::Players {
            friend: (friend.health != 0).then_some(friend.place),
            here,
            aim: friend.aim,
            not: [me, body, real].map(|p| p.map_or(0, |p| p.person as usize)),
            both: [me, body].map(|p| p.map(|p| p.handle)),
            scene: filmed.is_some(),
            live: here.is_none_or(|h| flat(h, friend.place) <= STREET_ENDS),
            car: friend.car,
        };
        steps.push(Step::Hands(true, me.map(|m| m.handle)));
        steps.push(Step::Share(people.map_or(Vec::new(), |p| p.1), who));
    } else if with_street(|s| s.lends()) {
        steps.push(Step::Share(Vec::new(), street::Players::default()));
    }

    let black = (filmed.is_some() || mission) && unsafe { hook::dark() };
    let actor = real.filter(|r| {
        filmed.is_some() && unsafe { hook::in_scene(r.handle) && hook::seat_of(r.person) < -1 }
    });
    let shot = friend
        .as_ref()
        .and_then(|f| f.shot.clone())
        // While the host has a break, we do not stand before a still picture.
        .filter(|_| !host && !bars::friend_waits_for(FILM_WAITS));
    if !host {
        film_log::came(shot.as_ref().map(|s| s.place));
        if friend.is_some() {
            steps.push(Step::Cameras);
        }
    }
    if scenes::wanted() {
        let film = shot.as_ref().and_then(|s| s.plays);
        steps.push(match !host && friend.is_some() && me.is_some() {
            true => Step::Play(film, [me, body]),
            false => Step::NoPlay,
        });
    }
    if shot.is_some() || hook::films() || hook::camera_pending() {
        // Not while our own game shows the same scene.
        let seen = shot.as_ref().filter(|_| !scenes::plays());
        let seen = seen.map(|s| (s.place, s.turn, s.wide));
        steps.push(Step::Film(seen));
    }
    let shown_film = shot.is_some() || scenes::plays();
    let acts = shot.and_then(|s| s.you);
    let acts = acts.filter(|_| me.is_none_or(|m| !scenes::acts(m.id)));
    if let (Some(you), Some(me)) = (&acts, me) {
        let from = unsafe { place_of(me.person) };
        if cars.seat.is_some() {
            steps.push(Step::Car(Work::GetOut(me.person)));
        } else {
            steps.push(Step::Move {
                person: me.person,
                to: you.place,
                heading: you.heading,
                lean: you.lean,
                far: flat(from, you.place) >= FAR || (from[2] - you.place[2]).abs() >= FAR,
                stays: false,
            });
        }
    }

    let mut guard = state();
    let st = guard.get_or_insert_default();
    let dark = !host && friend.as_ref().is_some_and(|f| f.dark);
    let film = filmed.is_some() || shown_film;
    FILMED.store(film || black || dark, Ordering::Relaxed);
    steps.extend(darken(&mut st.dark, dark));
    let actor = actor.filter(|_| !st.apart);
    if st.actor != actor.map(|a| a.id) {
        st.actor = actor.map(|a| a.id);
        st.acted = None;
    }
    st.acts = acts.map(|a| a.body);
    let you = st.acted.clone();
    let shot = filmed.map(|(place, turn, wide)| wire::Film {
        place,
        turn,
        wide,
        you,
        plays,
    });
    st.played = facts.played;
    st.clock = facts.clock;
    (st.car, st.seat) = (cars.car, cars.seat);
    if std::mem::replace(&mut st.ours, cars.ours) != cars.ours {
        st.parts = None;
    }
    let theirs = std::mem::replace(&mut st.theirs, cars.theirs);
    if theirs != cars.theirs {
        left_raised(st, theirs);
    }
    if let Some(car) = friend
        .as_ref()
        .and_then(|f| f.car)
        .filter(|_| st.theirs != 0)
        && let Some(link) = LINK.get()
    {
        let here = unsafe { place_of(st.theirs as *const u8) };
        let now = link.moment().drawn;
        st.glide.step(car.id, car.place, here, now);
    }
    st.their_parts = friend.as_ref().and_then(|f| f.parts.clone());
    st.door_bones = match st.theirs {
        0 => Vec::new(),
        car if cars.slow => unsafe { hook::door_bones(car as *const u8) },
        _ => Vec::new(),
    };
    let slips = friend.as_ref().map(|f| f.slips.clone());
    hook::show_slips(st.theirs, slips.unwrap_or_default());
    let theirs_does = friend.as_ref().and_then(|f| f.motor);
    let motor = hook::hook_engine::motors(st.ours, st.theirs, theirs_does);
    let theirs = friend
        .as_ref()
        .map(|f| f.things.clone())
        .unwrap_or_default();
    // Here and not when drawn: the car, the things and the pose are all from
    // the end of the last frame.
    if let Some((place, heading, body)) = st.drawn.take()
        && let Some(link) = LINK.get()
    {
        let ride = me.and_then(|m| unsafe {
            let turn = street::stance(place, heading, car::lean_of(&hook::matrix(m.person))).1;
            trains::ride(m.person, host, place, turn)
        });
        let (lean, health, burning) = me.map_or((None, 255, false), |m| unsafe {
            let lean = car::lean_of(&hook::matrix(m.person));
            let lean = lean.filter(|_| st.seat.is_none() || cars.climbs);
            (lean, hook::health(m.person), hook::burning(m.handle))
        });
        if let Some(m) = me.filter(|_| health != 0) {
            bars::ours(unsafe { hook::health_of(m.person) }, st.played);
        }
        if host {
            film_log::sent(shot.is_some());
        }
        link.send(Player {
            place,
            heading,
            lean,
            health,
            burning,
            car: st.car,
            trailer: cars.trailer,
            aim: cars.aim,
            seat: st.seat.filter(|_| !cars.climbs),
            character: st.played,
            guise: st.guise.as_ref().map_or(0, |g| g.0),
            clock: st.clock,
            body,
            parts: st.parts.clone().filter(|_| st.car.is_some()),
            slips: unsafe { hook::slips(st.ours as *const u8) },
            motor,
            clothes: match &st.guise {
                Some(guise) => guise.1.clone(),
                None => st.clothes.clone(),
            },
            things,
            world,
            shot,
            dark: black,
            ride,
            marker: unsafe { hook::marker() },
            fitted: cars.fitted.clone(),
        });
    }
    st.counts.steps += 1;
    let step = st.stepped.replace(Instant::now());
    let took = step.map_or(0.0, |t| t.elapsed().as_secs_f32());
    st.counts.longest = st.counts.longest.max(took);
    // Written once for each report.
    if st.brief.is_empty()
        && let Some(m) = me
    {
        let here_now = unsafe { place_of(m.person) };
        let us_now = unsafe { hook::health(m.person) };
        let [x, y, z] = here_now;
        st.brief
            .push_str(&format!("  at {x:.0} {y:.0} {z:.0}, health {}", us_now));
        match (st.seat, st.car) {
            (Some((id, seat)), car) => {
                let model = car.map_or(0, |c| c.model);
                st.brief
                    .push_str(&format!(", in car {id:x} seat {seat} model {model:016x}"));
            }
            _ => st.brief.push_str(", on foot"),
        }
        if let Some(f) = &friend {
            let far = f.place.iter().zip(here_now).map(|(a, b)| (a - b).powi(2));
            let far = far.sum::<f32>().sqrt();
            st.brief
                .push_str(&format!("; friend {far:.0} m away, health {}", f.health));
            if let Some((id, seat)) = f.seat {
                st.brief.push_str(&format!(", in car {id:x} seat {seat}"));
            }
        }
        let stars = |who: Option<hook::Handle>| {
            let record = who.and_then(|w| unsafe { hook::record(w) });
            record.map_or(0, |r| r.stars)
        };
        let body = st.target.as_ref().map(|t| t.handle);
        let (ours, theirs) = (stars(Some(m.handle)), stars(body));
        if ours + theirs > 0 {
            st.brief
                .push_str(&format!("; stars: we {ours}, the friend {theirs}"));
        }
        for (is, what) in [
            (story, "mission"),
            (scenes::watches(), "scene"),
            (st.apart, "friend has a body of their own"),
            (locked, "other character locked"),
        ] {
            if is {
                st.brief.push_str(&format!("; {what}"));
            }
        }
    }
    if let Some(m) = me {
        let them = friend.as_ref().map(|f| notice::Friend {
            body: body.map(|b| b.handle),
            place: f.place,
            aim: f.aim,
            seats: [cars.seat, f.seat],
            story,
            film: film || black || dark,
            busy,
            entry: cars.street_entry,
            own: st.apart,
            alive: f.health != 0,
        });
        unsafe { st.notices.step(host, m, them) };
    }
    if let (Some(m), Some(f)) = (me, &friend)
        && st.both.is_none_or(|b| b.0.elapsed() >= BOTH)
    {
        let now = Instant::now();
        let place = unsafe { place_of(m.person) };
        let before = st.both.replace((now, [place, f.place]));
        let before = before.map(|(then, places)| (places, (now - then).as_secs_f32()));
        let us = us.as_ref().map_or(f32::NAN, |u| u.heading);
        let cars = [cars.ours, cars.theirs];
        unsafe { say_both((m, place, us), (st.played, st.seat), f, body, cars, before) };
    }
    if let Some(m) = me
        && st.around.is_none_or(|t| t.elapsed() >= AROUND)
    {
        st.around = Some(Instant::now());
        let cars = [
            (st.ours, st.car),
            (st.theirs, friend.as_ref().and_then(|f| f.car)),
        ];
        let cars = cars.map(|(at, car)| (at as *const u8, car.map_or(0, |c| c.id)));
        unsafe { say_around(host, place_of(m.person), cars) };
        let here = st
            .target
            .as_ref()
            .and_then(|t| unsafe { hook::worn(t.handle) });
        let dress = |c: Option<&Clothes>| match c.filter(|c| !c.items.is_empty()) {
            Some(c) => format!("{} pieces {:08x}", c.items.len(), print_of(c)),
            None => "not known".into(),
        };
        say(&format!(
            "  health in numbers: {}\n  clothes: we wear {}; the friend wears {} over there and {} here",
            bars::told(),
            dress(Some(&st.clothes)),
            dress(friend.as_ref().map(|f| &f.clothes)),
            dress(here.as_ref())
        ));
    }
    let up = friend.as_ref().is_some_and(|f| f.health != 0);
    let mut fight = battle::Scene {
        things: with_props(|p| unsafe { p.all() }),
        host,
        mission,
        live: st.street_live,
        me,
        body: None,
        friend: friend.as_ref().map(|f| (f.place, f.health)),
        aim: friend.as_ref().and_then(|f| f.aim),
        burning: friend.as_ref().is_some_and(|f| f.burning),
        ours: st.car.map(|c| c.id),
        theirs: friend.as_ref().and_then(|f| f.car).map(|c| c.id),
        cars: Vec::new(),
        copies: Vec::new(),
        ours_now: Vec::new(),
        car_copies: Vec::new(),
        told,
    };

    let doubled = friend
        .as_ref()
        .map(|f| f.character == facts.played && locked);
    if let Some(friend) = &friend
        && !HOST.load(Ordering::Relaxed)
    {
        // The host has our character: ours is the other one now.
        if friend.character == facts.played
            && !facts.available
            && !std::mem::replace(&mut st.no_change, true)
        {
            say("the story does not let you change characters now, you stay who you are");
        }
        st.no_change &= friend.character == facts.played;
        if let Some(other) = swapping.filter(|_| !st.effect.busy()) {
            steps.extend(unsafe { change_locked(st, other, [me, real], &facts) });
        }
        if friend.character == facts.played
            && !locked
            && !st.effect.busy()
            && let Some(other) = hook::other_than(facts.played)
        {
            steps.extend(unsafe { change(st, other, me, real, &facts) });
        }
        if clock_apart(friend.clock, facts.clock) > CLOCK_APART && waited(&mut st.set_clock) {
            steps.push(Step::Clock(friend.clock));
        }
    }

    let here = st.player.filter(|p| p.1.elapsed() < FRESH).map(|p| p.0);
    // They keep their clothes in a scene.
    let acting = actor.zip(friend.as_ref().map(|f| f.clothes.clone()));
    let gone = friend.is_none();
    let from = friend.as_ref().map(|f| f.place);
    let shown = match (friend, here) {
        (None, _) => Err("nothing comes from the friend"),
        (_, None) => Err("you are not in the world"),
        _ if acting.is_some() => Err("a scene of the story has the friend's body"),
        _ if hook::other_than(facts.played).is_none() => {
            Err("you play neither Jason nor Lucia right now")
        }
        (Some(f), Some(here)) if flat(f.place, here) > IN_SIGHT => {
            Err("the friend is far away, F7 goes there")
        }
        (Some(f), _) => match body {
            Some(body) => Ok((f, body)),
            _ if f.character == facts.played && !st.apart => Err("you are changing characters"),
            _ => {
                let real = !st.apart && facts.available;
                if real && facts.character != 0 && waited(&mut st.asked_body) {
                    steps.push(Step::Bring(facts.character));
                }
                Err("the game has no body for the friend yet")
            }
        },
    };

    let before = st.target.take();
    let same = shown
        .as_ref()
        .is_ok_and(|s| before.as_ref().is_some_and(|t| t.id == s.1.id));
    if let Some(t) = before.as_ref().filter(|_| !same) {
        // Not left behind at the wheel of the friend's car.
        if let Some(real) = real.filter(|r| r.id == t.id && !t.still) {
            steps.push(Step::Car(Work::GetOut(real.person)));
        }
        // Who is hunted here goes on being hunted out of sight, but not when
        // the friend is gone.
        steps.extend(gone.then_some(Step::Forgive(t.handle)));
        steps.extend(unsafe { release(t) });
    }
    // Also those of a friend who is not shown: a dropped thing stays.
    // One of ours goes with them wherever they carry it.
    let near = |t: &&Thing| t.yours || here.is_some_and(|h| flat(t.place, h) <= IN_SIGHT);
    let things = with_rockets(|r| {
        let all = theirs.iter().chain(&guns).filter(near);
        all.filter(|t| t.yours || !r.hides(t.model, t.place, from))
            .copied()
            .collect()
    });
    steps.push(Step::Things(things));
    let dressed = shown
        .as_ref()
        .ok()
        .map(|(friend, body)| {
            let on = match friend.guise {
                0 => friend.clothes.clone(),
                guise if st.apart && st.stand_in.can_be(guise) => friend.clothes.clone(),
                // Those are for somebody else's body. This one is as ours is.
                _ if st.apart && friend.character == facts.played => st.clothes.clone(),
                _ => Clothes::default(),
            };
            (*body, st.apart, on)
        })
        .or(acting.map(|(body, clothes)| (body, false, clothes)));
    steps.push(Step::Dress(me, dressed));
    if let Some(me) = me.filter(|_| !host && hook::other_than(facts.played).is_some()) {
        let trip = TRAVEL
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some();
        steps.push(Step::Me(looks::Now {
            me,
            character: facts.played,
            doubled,
            busy: story || trip || trials::flying() || scenes::watches(),
        }));
    }
    if !host {
        // Only if we can't really be the other one.
        let plays = me.filter(|_| hook::other_than(facts.played).is_some() && !swap::is_coming());
        steps.push(Step::Twin(plays.map(|me| twin::Now {
            me,
            own: film || scenes::watches() || unsafe { hook::in_scene(me.handle) },
            friend: !gone,
        })));
    }
    match shown {
        Err(why) => st.hidden = why,
        Ok((friend, Someone { person, id, handle })) => {
            st.hidden = "";
            fight.body = Some((Someone { person, id, handle }, st.apart));
            if !same {
                steps.push(Step::Protect(handle, true));
            }
            // A scene of this game has them, and leaves them to us again after it.
            let held = scenes::acts(id);
            // Again after a car: getting out ended it.
            let still = !cars.seated && !held;
            if still && !before.as_ref().is_some_and(|t| same && t.still) {
                steps.push(Step::StandStill(handle));
            }
            if let Some((put, _)) = before.filter(|_| same).and_then(|t| t.put) {
                st.counts.stride.add(flat(put, friend.place));
            }
            let from = unsafe { place_of(person) };
            st.counts.moved += 1;
            // Their car takes them along.
            if cars.seated && !cars.follow_entry {
                st.counts.seated += 1;
            } else if !held {
                steps.push(Step::Move {
                    person,
                    to: friend.place,
                    heading: friend.heading,
                    lean: friend.lean,
                    far: flat(from, friend.place) >= FAR
                        || (from[2] - friend.place[2]).abs() >= FAR,
                    stays: still,
                });
            }
            st.target = Some(Target {
                id,
                handle,
                put: still.then_some((friend.place, friend.heading)),
                pose: friend.body,
                still,
                led: cars.led || held,
                own: st.apart,
                guise: st.apart && st.stand_in.can_be(friend.guise),
            });
        }
    }
    // The story and its scenes know one player, and so does the camera while we
    // change characters.
    let second = fight
        .body
        .map(|(body, _)| body)
        // Remote player control can compete with a scripted vehicle entry.
        // Step::Second runs before Work::Enter. Restore the player role via
        // the usual stable-body delay when the native task ends.
        .filter(|_| up && filmed.is_none() && !busy && !story && !cars.street_entry)
        .filter(|_| !scenes::wanted());
    // Before the body gets its own life back or is somebody else.
    steps.insert(0, Step::Second(second, host));
    steps.push(Step::Battle(fight));
    steps
}

/// What `one-world.txt` asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    On(bool),
    /// The hour of the day.
    Time(u32),
    Go([f32; 3]),
    /// To the friend.
    Friend,
    /// Into the friend's car.
    Ride,
    /// Out of it with them, it is ours.
    Take,
    /// The rest is for the test menu.
    Toggle,
    Fly,
    /// The host brings the friend over.
    Bring,
    /// To the marker on the map.
    Marker,
    GetCar,
    Repair,
    Heal,
    Star,
    NoStars,
    Later,
    Weather,
    Toast,
    /// The list of people to look like, and one of them.
    Looks,
    Look(usize),
    /// A part of `common.rs`, on or off.
    World(usize),
    /// Whether the friend is a player for the game.
    Second,
    /// Whether we see ourselves as the friend does.
    Twin,
    /// Whether the guest's log goes to the host.
    Log,
    /// To type our name.
    Name,
}

pub fn read_order(line: &str) -> Option<Order> {
    fn number<T: std::str::FromStr>(words: &mut std::str::SplitWhitespace) -> Option<T> {
        words.next()?.parse().ok()
    }
    let mut words = line.split_whitespace();
    let order = match words.next()? {
        "on" => Order::On(true),
        "off" => Order::On(false),
        "time" => Order::Time(number(&mut words).filter(|h| *h < 24)?),
        "go" => {
            let mut to = [0f32; 3];
            for v in &mut to {
                *v = number(&mut words).filter(|v: &f32| v.abs() < 30_000.0)?;
            }
            Order::Go(to)
        }
        "friend" => Order::Friend,
        "ride" => Order::Ride,
        "take" => Order::Take,
        "toggle" => Order::Toggle,
        "fly" => Order::Fly,
        "bring" => Order::Bring,
        "marker" => Order::Marker,
        "car" => Order::GetCar,
        "repair" => Order::Repair,
        "heal" => Order::Heal,
        "star" => Order::Star,
        "nostars" => Order::NoStars,
        "later" => Order::Later,
        "weather" => Order::Weather,
        "toast" => Order::Toast,
        _ => return None,
    };
    words.next().is_none().then_some(order)
}

static ORDERS: Mutex<Vec<Order>> = Mutex::new(Vec::new());

/// Takes us to a place that may have to be loaded.
fn travel(to: [f32; 3]) {
    ORDERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(Order::Go(to));
}

mod trials;

/// Since when the player is on the way to another place.
static TRAVEL: Mutex<Option<Instant>> = Mutex::new(None);

unsafe fn orders() {
    let list = std::mem::take(&mut *ORDERS.lock().unwrap_or_else(PoisonError::into_inner));
    let mut travel = TRAVEL.lock().unwrap_or_else(PoisonError::into_inner);
    for order in list {
        match order {
            Order::On(on) => ON.store(on, Ordering::Relaxed),
            Order::Time(hour) => unsafe { hook::set_clock(hour * 3600) },
            Order::Go(to) => {
                unsafe { hook::start_teleport(to) };
                *travel = Some(Instant::now());
            }
            Order::Ride => {
                GARAGE
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get_or_insert_default()
                    .ride = true;
            }
            Order::Take => {
                GARAGE
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get_or_insert_default()
                    .take = true;
            }
            Order::Friend => match LINK.get().and_then(Link::friend) {
                Some(friend) => {
                    // Behind them, not into them.
                    let [x, y, z] = friend.place;
                    let (sin, cos) = friend.heading.sin_cos();
                    unsafe { hook::start_teleport([x + 1.5 * sin, y - 1.5 * cos, z]) };
                    *travel = Some(Instant::now());
                }
                None => say("nothing comes from the friend, can't go there"),
            },
            Order::Toggle => one_world_on((!ON.load(Ordering::Relaxed)).into()),
            Order::Bring => CALLED.store(true, Ordering::Relaxed),
            Order::Marker => match unsafe { hook::marker() } {
                Some(to) => {
                    unsafe { hook::start_teleport(to) };
                    *travel = Some(Instant::now());
                }
                None => say("there is no marker on the map"),
            },
            Order::Look(which) => looks::choose(which),
            Order::Looks => unsafe { looks::list_people() },
            Order::Fly if travel.is_some() => say("noclip: wait until you have arrived"),
            _ => unsafe { trials::order(order) },
        }
    }
    let trip = travel.is_some();
    drop(travel);
    unsafe { trials::frame(trip) };
    let mut travel = TRAVEL.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(since) = *travel {
        let there = unsafe { hook::teleported() };
        if there || since.elapsed() > Duration::from_secs(60) {
            *travel = None;
            say(&format!(
                "teleport: there {there} after {:.1} s",
                since.elapsed().as_secs_f32()
            ));
        }
    }
}

/// Reads the orders when the file has changed.
fn read_file(last: &mut Option<std::time::SystemTime>) {
    let file = beside_dll("one-world.txt");
    let Ok(changed) = std::fs::metadata(&file).and_then(|m| m.modified()) else {
        return;
    };
    if last.replace(changed) == Some(changed) {
        return;
    }
    let Ok(text) = std::fs::read_to_string(&file) else {
        return;
    };
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let order = read_order(line);
        let answer = if order.is_some() {
            "taken"
        } else {
            "not understood"
        };
        say(&format!("order \"{line}\": {answer}"));
        ORDERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(order);
    }
}

fn beside_dll(name: &str) -> std::path::PathBuf {
    use std::os::windows::ffi::OsStringExt;
    let mut path = [0u16; 1024];
    // SAFETY: the buffer and its length match.
    let len =
        unsafe { GetModuleFileNameW(MODULE.load(Ordering::Relaxed) as _, path.as_mut_ptr(), 1024) };
    std::path::PathBuf::from(std::ffi::OsString::from_wide(&path[..len as usize]))
        .with_file_name(name)
}

fn say(line: &str) {
    let mut t = [0u16; 8];
    // SAFETY: SYSTEMTIME is eight 16-bit numbers.
    unsafe { GetLocalTime(t.as_mut_ptr()) };
    let line = format!("[{:02}:{:02}:{:02}.{:03}] {line}", t[4], t[5], t[6], t[7]);
    diary::line(&line);
    static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);
    let mut log = LOG.lock().unwrap_or_else(PoisonError::into_inner);
    if log.is_none() {
        // The one from before stays: after a crash it says where.
        let _ = std::fs::rename(
            beside_dll("one-world.log"),
            beside_dll("one-world-before.log"),
        );
        *log = std::fs::File::create(beside_dll("one-world.log")).ok();
    }
    if let Some(file) = log.as_mut() {
        let _ = writeln!(file, "{line}");
    }
}

/// The same clothes have the same number in both games.
fn print_of(clothes: &Clothes) -> u32 {
    let mut words: Vec<u32> = clothes.items.iter().map(|i| i[0] ^ i[1]).collect();
    words.extend(clothes.marks.iter().map(|m| m[0] ^ m[1] ^ m[2]));
    // Whatever order they are in.
    words.sort_unstable();
    words.iter().fold(0x811C_9DC5, |all, w| {
        (all ^ w).wrapping_mul(0x0100_0193).rotate_left(5)
    })
}

/// What is wrong with a car, `None` when nothing is.
///
/// # Safety
/// `car` is a car of this frame. In place of the game's scripts step.
unsafe fn damage(car: *const u8) -> Option<String> {
    let dents = unsafe { hook::dents(car) }.flatten().map(|d| d.1);
    let long = |by: &[f32; 3]| by.iter().map(|v| v * v).sum::<f32>().sqrt();
    let dents: Vec<f32> = dents.iter().flatten().map(long).collect();
    let deep = dents.iter().filter(|d| **d > 0.004).count();
    let gone = unsafe { hook::parts_gone(car) }.map_or_else(Default::default, |p| p.1);
    let hurt = unsafe { hook::car_hurt(hook::spare_handle(car).unwrap_or_default()) };
    let hurt = hurt.filter(|h| *h != fight::Hurt::default());
    if deep == 0 && gone.is_empty() && hurt.is_none() {
        return None;
    }
    let most = dents.iter().copied().fold(0.0, f32::max);
    let all: f32 = dents.iter().sum();
    Some(format!(
        "{deep} of {} points dented, {most:.2} m at most, {all:.1} m in all; parts gone {gone:?}; {hurt:?}; {:?}",
        dents.len(),
        unsafe { hook::lamps(car) }
    ))
}

/// Between two looks at who and what is around us, for the log.
const AROUND: Duration = Duration::from_secs(10);

/// The same for where both players are.
const BOTH: Duration = Duration::from_secs(5);

/// Where both players are, how far off the friend's body is here, and what
/// weather and radio stations each game has.
///
/// # Safety
/// In place of the game's scripts step.
unsafe fn say_both(
    (me, place, heading): (Someone, [f32; 3], f32),
    (played, seat): (u32, Option<Seat>),
    friend: &Player,
    body: Option<Someone>,
    cars: [usize; 2],
    before: Option<([[f32; 3]; 2], f32)>,
) {
    let ride = unsafe { hook::vehicle_of(me.id) };
    let model = match ride.is_null() {
        true => 0,
        false => unsafe { hook::entity_model(ride) },
    };
    let us = gaps::Side {
        who: name_of(played),
        place,
        heading,
        health: unsafe { hook::health(me.person) },
        seat,
        model,
        clock: unsafe { hook::facts() }.clock,
    };
    let them = gaps::Side {
        who: name_of(friend.character),
        place: friend.place,
        heading: friend.heading,
        health: friend.health,
        seat: friend.seat,
        model: friend.car.map_or(0, |c| c.model),
        clock: friend.clock,
    };
    let time = LINK.get().map_or(0, Link::time);
    say(&format!(
        "both at {time}: {}",
        gaps::both(&us, &them, before)
    ));
    let here = body.map_or("none".into(), |b| unsafe {
        let [x, y, z] = place_of(b.person);
        let off = skeleton::apart([x, y, z], friend.place);
        let health = hook::health(b.person);
        format!("at {x:.1} {y:.1} {z:.1}, {off:.2} m off, health {health}")
    });
    let weather = |w: Option<world::Weather>| match w {
        Some(w) => format!("{:08x} to {:08x} {:.2}", w.from, w.to, w.part),
        None => "not known".into(),
    };
    let ours = weather(unsafe { hook::world(None) }.weather);
    let theirs = friend.world.as_ref().map(|w| weather(w.weather));
    let theirs = theirs.map_or(String::new(), |w| format!(", the host's {w}"));
    let radio = |car: usize| match car {
        0 => "no car".into(),
        car => match unsafe { hook::tuned(car as *const u8) } {
            Some(tuned) => tuned.to_string(),
            None => "no radio".into(),
        },
    };
    let asked = friend.car.map_or(0, |c| c.lamps.radio);
    say(&format!(
        "  the friend's body here: {here}; weather {ours}{theirs}; radio of our car: {}; of the \
         friend's: {asked:08x} over there, here {}",
        radio(cars[0]),
        radio(cars[1])
    ));
}

/// The nearest people, cars and things with the numbers the host has them by,
/// so that the logs of both games can be laid side by side. `own` is what only
/// this game has.
///
/// # Safety
/// In place of the game's scripts step.
unsafe fn say_around(host: bool, here: [f32; 3], players: [(*const u8, u32); 2]) {
    const CARS: usize = 2;
    const PEOPLE: usize = 3;
    const NEAR: f32 = 80.0;
    const MOST: usize = 14;
    let time = LINK.get().map_or(0, Link::time);
    say(&format!("  around us at {time}:"));
    let shared: HashMap<*const u8, u32> = with_street(|s| {
        let copies = s.copies().into_iter();
        let players = players.into_iter().filter(|p| !p.0.is_null() && p.1 != 0);
        copies.chain(s.ours()).chain(players).collect()
    });
    let far = |at: *const u8| {
        let place = unsafe { place_of(at) };
        let off = place.iter().zip(here).map(|(a, b)| (a - b).powi(2));
        (off.sum::<f32>().sqrt(), place)
    };
    let list = |mut all: Vec<(String, *const u8)>, what: &str, alive: bool| {
        all.retain(|(_, at)| !at.is_null() && far(*at).0 < NEAR);
        all.sort_by(|a, b| far(a.1).0.total_cmp(&far(b.1).0));
        let some = all.iter().take(MOST).map(|(name, at)| {
            let [x, y, z] = far(*at).1;
            let model = unsafe { hook::entity_model(*at) } as u32;
            let health = match alive {
                true => format!(" health {}", unsafe { hook::health(*at) }),
                false => String::new(),
            };
            format!("{name} {model:08x} at {x:.1} {y:.1} {z:.1}{health}")
        });
        let some: Vec<_> = some.collect();
        say(&format!("  {} {what}: {}", all.len(), some.join("; ")));
    };
    for (kind, what) in [(PEOPLE, "people"), (CARS, "cars")] {
        let all = unsafe { hook::everyone(kind) };
        let named = all.into_iter().map(|(number, at)| {
            let name = match (host, shared.get(&at)) {
                (_, Some(id)) => format!("{id:x}"),
                (true, None) => format!("{number:x}"),
                (false, None) => format!("own {number:x}"),
            };
            (name, at)
        });
        let named: Vec<_> = named.collect();
        if kind == CARS {
            let near = named.iter().filter(|c| far(c.1).0 < NEAR);
            let hurt = near.filter_map(|(name, at)| unsafe { damage(*at) }.map(|d| (name, d)));
            for (name, damage) in hurt.take(MOST) {
                say(&format!("  car {name}: {damage}"));
            }
        }
        list(named, what, kind == PEOPLE);
    }
    let things = with_props(|p| unsafe { p.all() });
    let things = things.into_iter().map(|at| ("item".to_owned(), at));
    list(
        things.collect(),
        "items either of you holds or dropped",
        false,
    );
}

/// What this program has taken and what Windows can still give, in GB.
fn memory() -> (f32, f32) {
    #[repr(C)]
    #[derive(Default)]
    struct Whole {
        size: u32,
        load: u32,
        /// Memory, free memory, promises in all and those left, and more.
        all: [u64; 7],
    }
    #[repr(C)]
    #[derive(Default)]
    struct Ours {
        size: u32,
        faults: u32,
        /// The last one is what was promised to it.
        all: [usize; 8],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(to: *mut Whole) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
        fn K32GetProcessMemoryInfo(process: *mut c_void, to: *mut Ours, size: u32) -> i32;
    }
    let mut whole = Whole {
        size: size_of::<Whole>() as u32,
        ..Whole::default()
    };
    let mut ours = Ours::default();
    // SAFETY: both get their own size.
    unsafe {
        GlobalMemoryStatusEx(&mut whole);
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut ours, size_of::<Ours>() as u32);
    }
    let gb = |bytes: u64| bytes as f32 / (1u64 << 30) as f32;
    (gb(ours.all[7] as u64), gb(whole.all[3]))
}

fn report(link: &Link, since: Duration) {
    let mut guard = state();
    let Some(st) = guard.as_mut() else { return };
    let c = std::mem::take(&mut st.counts);
    let (hidden, played) = (st.hidden, st.played);
    let brief = std::mem::take(&mut st.brief);
    let (glide, clock) = (st.glide.told(), st.time.told());
    drop(guard);
    let connected = if link.connected() {
        "connected"
    } else {
        "NOT connected"
    };
    let friend = link.friend().map(|f| name_of(f.character));
    say(&format!(
        "{connected}, you play {}, the friend {}",
        name_of(played),
        friend.unwrap_or("is not in the game")
    ));
    if !brief.is_empty() {
        say(&brief);
    }
    let [taken, room] = hook::room().map(|v| v as f32 / (1u64 << 30) as f32);
    say(&format!(
        "  room for models and pictures: {taken:.2} of {room:.2} GB taken, full now: {}",
        hook::still_loading()
    ));
    say(&TOOK.lock().unwrap_or_else(PoisonError::into_inner).told());
    let (ours, left) = memory();
    let was_low = LOW_MEMORY.load(Ordering::Relaxed);
    // The streaming pool can fill even if Windows still has commit left.
    let low = left < if was_low { 3.0 } else { 2.0 }
        || (room > 0.0 && room - taken < if was_low { 0.25 } else { 0.125 });
    if low != was_low {
        LOW_MEMORY.store(low, Ordering::Relaxed);
        say(&format!(
            "street: limiting background requests {low}, {left:.1} GiB commit available, streaming {taken:.2}/{room:.2} GiB"
        ));
    }
    say(&format!(
        "  {:.0} frames a second, the longest took {:.0} ms; memory: the game has {ours:.1} GB, Windows can still promise {left:.1} GB",
        c.steps as f32 / since.as_secs_f32(),
        c.longest * 1000.0
    ));
    if !hidden.is_empty() {
        say(&format!("  friend not shown: {hidden}"));
    }
    say(&format!(
        "  shown in {} of {} frames, {} of them in a car, errors {}",
        c.moved, c.steps, c.seated, c.errors
    ));
    if c.moved > 0 {
        say(&format!(
            "  off when drawn, m: {}; degrees: {}",
            c.drawn, c.drawn_turned
        ));
        say(&format!("  step per frame, m: {}", c.stride));
        say(&format!(
            "  in the friend's pose {}, body does not fit {}, their car's parts {}",
            c.posed, c.other_body, c.car_posed
        ));
        say(&format!(
            "  their clothes: {} bones as over there, {} carried along, {} the game left out",
            c.worn.0, c.worn.1, c.left_out
        ));
    }
    if let Some(line) = glide {
        say(&format!(
            "{line}; from there to where it was drawn, m: {}; from it to us: {}",
            c.car_drawn, c.rides
        ));
    }
    if let Some(line) = clock {
        say(&line);
    }
    let (people, cars, removed) = with_street(|s| {
        let (people, cars) = s.count();
        (people, cars, std::mem::take(&mut s.removed))
    });
    if people + cars > 0 || removed > 0 {
        say(&format!(
            "  the host's street: {people} people, {cars} cars, {} times in their pose, {} not, {} bones of clothes the game left out; {removed} of this game's own taken away",
            c.passers, c.passers_not, c.passers_left_out
        ));
    }
    let fights = with_battle(|b| std::mem::take(&mut b.counts));
    let [unknown, hung] = [0, 1].map(|i| skeleton::RESTS[i].swap(0, Ordering::Relaxed));
    if unknown + hung > 0 {
        say(&format!(
            "  clothes with known rest places {hung} times, without {unknown}"
        ));
    }
    let [hung, not, none] = [0, 1, 2].map(|i| hook::HUNG[i].swap(0, Ordering::Relaxed));
    let flown = FLOWN.swap(0, Ordering::Relaxed);
    if hung + not + none > 0 {
        say(&format!(
            "  clothes moved with our pose {hung} times, {not} times it did not fit ({}), {none} times the game needed none, {flown} bones of it shown",
            hook::misfit()
        ));
    }
    let all = [
        fights.hits,
        fights.shots,
        fights.blasts,
        fights.losses,
        fights.bled,
    ];
    if all.iter().flatten().any(|n| *n > 0) {
        let [hits, shots, blasts, losses, bled] =
            all.map(|[out, back]| format!("{out} and {back}"));
        say(&format!(
            "  told and heard: hits {hits}, shots {shots}, explosions {blasts}, damaged cars {losses}, bleeding hits {bled}"
        ));
    }
    let unfit = with_street(|s| s.unfit());
    if unfit > 0 {
        say(&format!(
            "  clothes that would not go on people of the street: {unfit}"
        ));
    }
    let (unread, [read, not]) = with_street(|s| (s.unread(), s.read()));
    if unread > 0 || read + not > 0 {
        say(&format!(
            "  clothes of people of the street: {read} known, {not} not known, {unread} times not to be read"
        ));
    }
    if friend.is_some()
        && HOST.load(Ordering::Relaxed)
        && let Some(line) = with_street(|s| s.around())
    {
        say(&line);
    }
    if friend.is_some()
        && let Some(line) = with_street(|s| s.cars_ahead())
    {
        say(&line);
    }
    if let Some(line) = with_street(|s| s.shares()) {
        say(&line);
    }
    let [out, back, here] = fights.blows;
    if out + back + here > 0 {
        say(&format!(
            "  hits by hand: told {out}, heard {back}, on people we have ourselves {here}"
        ));
    }
    if fights.shots[1] + fights.quiet[0] > 0 {
        let ([told, heard], flashes) = (fights.quiet, fights.flashes);
        say(&format!(
            "  silent shots: told {told}, heard {heard}; of the friend's shots {flashes} had a gun here to flash at"
        ));
    }
    if fights.alarms != [0; 2] {
        let [told, heard] = fights.alarms;
        say(&format!(
            "  car alarms: told {told}, set off for the friend {heard}"
        ));
    }
    if let Some((most, frames)) = aimed::take_counts() {
        say(&format!(
            "  those who aim at us: turned to where we are, by up to {most:.0} degrees, {frames} times"
        ));
    }
    let stuck = STUCK_ON.swap(0, Ordering::Relaxed);
    if stuck > 0 {
        say(&format!(
            "  charges of the friend that stick to a car: shown on it in {stuck} frames"
        ));
    }
    if fights.jets > 0 {
        say(&format!(
            "  jets of the friend, like from an extinguisher: shown in {} frames",
            fights.jets
        ));
    }
    if fights.clicks != [0; 3] {
        let [told, played, not] = fights.clicks;
        say(&format!(
            "  sounds of guns in the hand: told {told}, the friend's played here {played}, not played {not}"
        ));
    }
    if fights.panes > 0 {
        say(&format!(
            "  windows: rolled {} times as they are in the friend's game",
            fights.panes
        ));
    }
    if fights.locks > 0 {
        say(&format!(
            "  locks: {} cars were locked in another way than in the friend's game, made the same",
            fights.locks
        ));
    }
    let engine = hook::hook_engine::motor_counts();
    if engine.steps > 0 {
        let of = |sum: f32| 100.0 * sum / engine.steps as f32;
        say(&format!(
            "  engine: the friend's car sounded as they drive it {} times, at {:.0}% of its \
             revs; by itself it would have been {:.0}%",
            engine.steps,
            of(engine.there),
            of(engine.here)
        ));
    }
    let engines = hook::hook_engine::take_street_counts();
    if engines.steps > 0 {
        let of = |sum: f32| 100.0 * sum / engines.steps as f32;
        say(&format!(
            "  engines of the street: up to {} cars sounded as in the host's game, {} times, at \
             {:.0}% of their revs; by themselves it would have been {:.0}%",
            engines.cars,
            engines.steps,
            of(engines.there),
            of(engines.here)
        ));
    } else if engines.cars > 0 {
        say(&format!(
            "  engines of the street: {} cars told, but this game asked for none of them",
            engines.cars
        ));
    }
    let gone = hook::hook_guns::gone_parts();
    if gone > 0 {
        say(&format!(
            "  parts of guns that were gone already, kept from the game: {gone}"
        ));
    }
    let unfit = hook::unfit();
    if unfit > 0 {
        say(&format!(
            "  cars in pieces kept from the physics {unfit} times"
        ));
    }
    if let Some(line) = with_battle(|b| b.common.sums()) {
        say(&line);
    }
    let refused = hook::refusals();
    if refused > 0 {
        say(&format!(
            "  this game wanted to start a mission or event {refused} times, held back"
        ));
    }
    let n = link.counts();
    let per_second = |v: f32| v / since.as_secs_f32();
    let streets = n.streets.swap(0, Ordering::Relaxed);
    if streets > 0 {
        say(&format!(
            "  street messages a second: {:.0}",
            per_second(streets as f32)
        ));
    }
    let (delay, guessed) = {
        let mut p = link.playback();
        (p.delay(), std::mem::take(&mut p.guessed))
    };
    say(&format!(
        "  network: out {:.0} moments and {:.0} KB a second, in {:.0} and {:.0} KB, lost {}, refused {}",
        per_second(n.sent_players.swap(0, Ordering::Relaxed) as f32),
        per_second(n.sent_bytes.swap(0, Ordering::Relaxed) as f32 / 1000.0),
        per_second(n.got_players.swap(0, Ordering::Relaxed) as f32),
        per_second(n.got_bytes.swap(0, Ordering::Relaxed) as f32 / 1000.0),
        n.lost.load(Ordering::Relaxed),
        n.refused.load(Ordering::Relaxed),
    ));
    say(&format!(
        "  there and back {} ms, shown {delay:.0} ms after arrival, guessed {guessed} frames",
        n.round_trip.load(Ordering::Relaxed) / 1000,
    ));
    for line in say_connection(link) {
        say(&line);
    }
    if let Some(line) = street::strays() {
        say(&line);
    }
    if let Some(line) = hook::hook_keep::kept_line() {
        say(&line);
    }
    if let Some(line) = hook::hook_makers::told_no() {
        say(&line);
    }
    if let Some(line) = hook::hook_shapes::shapes_line() {
        say(&line);
    }
    // SAFETY: only turned on once the game runs.
    let left = unsafe { hook::handles_left() };
    if left != u32::MAX {
        say(&format!("  the game has {left} handles left"));
    }
    if let Some(line) = link::told_and_heard() {
        say(&line);
    }
    if let Some((many, since)) = link.waits().filter(|w| w.1 >= Duration::from_secs(1)) {
        say(&format!(
            "  TROUBLE: {many} events wait for the friend's game, the oldest for {:.1} s",
            since.as_secs_f32()
        ));
    }
    let lost = n.lost_events.load(Ordering::Relaxed);
    if lost > 0 {
        say(&format!("  hits and damage that never went out: {lost}"));
    }
    let other = n.other_version.load(Ordering::Relaxed);
    if other != 0 {
        say(&format!(
            "  the friend has version {other} of the messages, this is {}",
            seal::VERSION
        ));
    }
    let game = n.other_game.load(Ordering::Relaxed);
    if game != 0 && game != hook::TIMESTAMP {
        say(&format!(
            "  the friend has another build of the game: {game}"
        ));
    }
    let same = n.other_host.load(Ordering::Relaxed) == HOST.load(Ordering::Relaxed);
    if game != 0 && same {
        say("  you both have the same role: one needs host, the other guest");
    }
}

/// What the connection did since the last time. Times are the mean and the
/// longest in milliseconds, and count from the moment in the game of whoever
/// sent it.
fn say_connection(link: &link::Link) -> Vec<String> {
    /// Packets of the friend at the last look, and those that came.
    static PACKETS: Mutex<(u64, u64)> = Mutex::new((0, 0));
    let mut out = Vec::new();
    let now = link.packets();
    let was = {
        let mut last = PACKETS.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut *last, now)
    };
    // Fewer than before: the friend started again.
    let was = if now.0 < was.0 || now.1 < was.1 {
        (0, 0)
    } else {
        was
    };
    let (sent, came) = (now.0 - was.0, now.1 - was.1);
    let (m, refused) = {
        let mut m = meter::meters();
        let refused = m.refusals();
        (std::mem::take(&mut *m), refused)
    };
    if sent > 0 {
        let gone = sent.saturating_sub(came);
        out.push(format!(
            "  packets of the friend: {sent}, never came {gone} ({:.1} %)",
            gone as f32 * 100.0 / sent as f32
        ));
    }
    let [player, street] = [meter::PLAYER, meter::STREET];
    out.push(format!(
        "  times ms mean/most: wait here player {} street {}, on the way player {} street {}, \
         between two player {} street {}; no room {} and {}",
        m.queue[player],
        m.queue[street],
        m.way[player],
        m.way[street],
        m.gap[player],
        m.gap[street],
        m.skipped[player],
        m.skipped[street],
    ));
    if let Some(refused) = refused {
        out.push(format!("  refused by reason: {refused}"));
    }
    out.extend(m.moments());
    out.extend(link.lead());
    let again = link.events_again();
    if again > 0 {
        out.push(format!(
            "  events told again for want of an answer: {again}"
        ));
    }
    let (told, waits) = link.shots_sent();
    if told != shots::Sent::default() || m.no_room + m.unfit > 0 || waits.is_some() {
        let waits = waits.map_or_else(
            || "none wait".to_owned(),
            |(many, since)| format!("{many} wait, the oldest {} ms", since.as_millis()),
        );
        out.push(format!(
            "  shots told: {} new, {} again, answered after {}, given up {}, no room {}, \
             impossible {}, {waits}",
            told.first, told.again, m.answered, told.given_up, m.no_room, m.unfit
        ));
    }
    if m.new + m.double + m.bad + m.late + m.full > 0 {
        out.push(format!(
            "  shots heard: {} new, {} double, {} bad, {} too late, {} no room; came after {}, \
             shown after {}",
            m.new, m.double, m.bad, m.late, m.full, m.came, m.shown
        ));
    }
    let [some, far] = hook::left_over();
    if some > 0 {
        out.push(format!(
            "  ends of shots and explosions with something left over: {some} since the start, \
             {far} of them would have been refused before"
        ));
    }
    let (s, later) = link.street_sums();
    if s.frames > 0 {
        out.push(format!(
            "  the friend's street: {} frames, {} past the newest news, put right {} times, at \
             most {:.2} m, jumped {} times, shown {later:.0} ms after the friend",
            s.frames, s.guessed, s.eased, s.most, s.jumps
        ));
    }
    out
}

/// Where larp keeps this game's saves.
fn save_folder() -> Option<std::path::PathBuf> {
    saves::folder(&beside_dll(""))
}

/// Before the game opens its saves. Without a readable link file the player's
/// own saves are the right ones.
fn arrange_saves() {
    let Some(folder) = save_folder() else {
        return;
    };
    let shared = std::fs::read_to_string(beside_dll("one-world-link.txt"))
        .ok()
        .and_then(|t| setup::read(&t).ok())
        .is_some_and(|s| !s.host && s.shared_saves);
    let clean = match saves::put_back(&folder) {
        Ok(back) => {
            if back {
                say("saves: back to before you played the other character");
            }
            true
        }
        Err(e) => {
            say(&format!(
                "saves: what was saved as the other character stays: {e}"
            ));
            false
        }
    };
    match saves::arrange(&folder, shared) {
        Ok(Some(done)) => say(&format!("saves: {done}")),
        Ok(None) => {}
        Err(e) => say(&format!("saves: left as they are: {e}")),
    }
    let kept = clean && shared && {
        saves::keep_start(&folder).unwrap_or_else(|e| {
            say(&format!("saves: no copy of this start: {e}"));
            false
        })
    };
    swap::is_safe(kept);
}

/// What the game saves from now on is not for the next start.
fn mark_saves() -> std::io::Result<()> {
    let folder = save_folder().ok_or_else(|| std::io::Error::other("no folder"))?;
    saves::mark(&folder)
}

/// Which set of the host's is here already, next to the saves.
const SAVE_ID: &str = "saves-id";

/// Without a word from the host for this long, the game starts without them.
const ALONE: Duration = Duration::from_secs(6);

struct Saves {
    watch: saves::Watch,
    looked: Option<Instant>,
    begun: Instant,
    /// A guest on the host's saves.
    shared: bool,
}

impl Saves {
    fn begin(link: &Link, shared: bool) -> Saves {
        if shared && let Some(folder) = save_folder() {
            let have = std::fs::read(folder.join(SAVE_ID))
                .ok()
                .and_then(|b| b.try_into().ok());
            link.want_saves(have);
        }
        Saves {
            watch: saves::Watch::default(),
            looked: None,
            begun: Instant::now(),
            shared: shared && save_folder().is_some(),
        }
    }

    fn step(&mut self, link: &Link) {
        if !SAVES_SETTLED.load(Ordering::Relaxed) {
            // Nobody there, or nothing new: the game need not wait.
            let alone = self.begun.elapsed() > ALONE && !link.connected();
            if !self.shared || alone || link.saves_current() {
                SAVES_SETTLED.store(true, Ordering::Release);
            }
        } else if self
            .looked
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.looked = Some(Instant::now());
        let Some(folder) = save_folder() else {
            return;
        };
        if HOST.load(Ordering::Relaxed) {
            // An error here is a save being written: the next look is soon.
            if let Ok(Some(bytes)) = self.watch.look(&folder) {
                link.offer_saves(bytes);
            }
            return;
        }
        let Some((id, bytes)) = link.new_saves() else {
            return;
        };
        let stored =
            saves::store(&folder, &bytes).and_then(|()| std::fs::write(folder.join(SAVE_ID), id));
        // Held until the end, so that the game can't open them in between.
        let open = SAVES_OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        match stored {
            Err(e) => say(&format!("saves: the host's could not be stored: {e}")),
            Ok(()) if *open => {
                say("saves: the host's newest is here, it is used from the next start of larp");
            }
            Ok(()) => arrange_saves(),
        }
        drop(open);
        SAVES_SETTLED.store(true, Ordering::Release);
    }
}

fn connect() -> Result<(Link, bool), String> {
    let file = beside_dll("one-world-link.txt");
    let text = std::fs::read_to_string(&file)
        .map_err(|e| format!("one-world-link.txt next to the mod can't be read: {e}"))?;
    let setup = setup::read(&text).map_err(|e| format!("one-world-link.txt: {e}"))?;
    HOST.store(setup.host, Ordering::Relaxed);
    let friend = match &setup.friend {
        Some(name) => Some(setup::find(name).ok_or("one-world-link.txt: no such friend address")?),
        None if setup.host => None,
        None => return Err("one-world-link.txt: a guest needs a line with friend".into()),
    };
    let own: SocketAddr = match friend {
        Some(SocketAddr::V6(_)) => (Ipv6Addr::UNSPECIFIED, setup.port).into(),
        _ => (Ipv4Addr::UNSPECIFIED, setup.port).into(),
    };
    let socket = UdpSocket::bind(own).map_err(|e| format!("port {}: {e}", setup.port))?;
    Link::start(socket, friend, setup.key, hook::TIMESTAMP, setup.host)
        .map(|link| (link, !setup.host && setup.shared_saves))
        .map_err(|e| e.to_string())
}

static CHAT: Mutex<chat::Chat> = Mutex::new(chat::Chat::new());

fn with_chat<T>(work: impl FnOnce(&mut chat::Chat) -> T) -> T {
    work(&mut CHAT.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Somebody is typing: the game gets no keys and no mouse.
pub fn talk_open() -> bool {
    with_chat(|c| c.is_open())
}

fn talk_begin() {
    with_chat(|c| c.open());
}

/// A key of the open chat.
pub fn talk_key(key: chat::Typed) {
    let (naming, text) = with_chat(|c| (c.is_naming(), c.press(key)));
    let Some(text) = text else {
        return;
    };
    if naming {
        names::pick(&text);
        return;
    }
    let link = LINK.get().filter(|l| l.friend().is_some());
    if let Some(link) = link {
        link.tell(&fight::Event::Say(text.clone()));
    }
    let now = Instant::now();
    with_chat(|c| {
        c.add(chat::Who::Us, &text, now);
        if link.is_none() {
            c.add(
                chat::Who::Note,
                "Not sent: your friend is not in the game",
                now,
            );
        }
    });
}

/// The time both games count, 0 without a connection.
fn link_time() -> u64 {
    LINK.get().map_or(0, Link::time)
}

/// The friend takes the car we drive.
pub fn boot_heard(news: boot::Boot, link: &link::Link) {
    let mut boots = BOOTS.lock().unwrap_or_else(PoisonError::into_inner);
    let host = HOST.load(Ordering::Relaxed);
    boots.get_or_insert_default().heard(news, host, link);
}

static BOOTS: Mutex<Option<boot::Boots>> = Mutex::new(None);

/// # Safety
/// In place of the game's scripts step, with people of this frame.
unsafe fn share_boots(host: bool, played: u32, me: Option<Someone>, friend: Option<&Player>) {
    let mut boots = BOOTS.lock().unwrap_or_else(PoisonError::into_inner);
    let boots = boots.get_or_insert_default();
    let (Some(friend), Some(link)) = (friend, LINK.get()) else {
        return boots.forget();
    };
    let Some(me) = me else { return };
    let place = |v: *const u8| car::place_of(&unsafe { hook::matrix(v) });
    let mut cars: Vec<boot::Near> = GARAGE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .flat_map(|g| g.boots())
        .map(|(id, handle, vehicle, copy)| boot::Near {
            id,
            handle,
            vehicle,
            place: place(vehicle),
            copy,
        })
        .collect();
    let street: Vec<(u32, hook::Handle, *const u8)> = if host {
        let all = unsafe { hook::everyone(hook::CARS) };
        let all = all.into_iter().filter(|c| crowd::is_car(c.0));
        let all = all.filter(|c| !unsafe { hook::is_train(hook::entity_model(c.1)) });
        all.map(|(id, v)| (id, unsafe { hook::handle(v) }, v))
            .collect()
    } else {
        with_street(|s| s.car_copies())
    };
    for (id, handle, vehicle) in street {
        if !cars.iter().any(|c| c.vehicle == vehicle) {
            cars.push(boot::Near {
                id,
                handle,
                vehicle,
                place: place(vehicle),
                copy: !host,
            });
        }
    }
    let here = place(me.person);
    unsafe { boots.step(host, played, cars, [here, friend.place], link) };
}

pub fn robbed(car: u32) {
    GARAGE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_default()
        .robbed = Some(car);
    unsafe { hook::toast("One World", "Your friend took your car", 6.0) };
}

/// The friend's car has this one on its hook, 0 for none.
pub fn hooks(truck: u32, car: u32) {
    let mut garage = GARAGE.lock().unwrap_or_else(PoisonError::into_inner);
    garage.get_or_insert_default().their_hook = Some((truck, car, Instant::now()));
}

/// The friend is on the way into a car of ours.
pub fn gets_in(car: u32, seat: i8) {
    let ours = {
        let mut garage = GARAGE.lock().unwrap_or_else(PoisonError::into_inner);
        let garage = garage.get_or_insert_default();
        garage.heard = Some((car, seat));
        garage.is_ours(car)
    };
    // One of the street is nobody's.
    if ours && seat == car::WHEEL {
        unsafe { hook::toast("One World", "Your friend takes your car", 6.0) };
    }
}

/// The friend wrote something.
pub fn talk_heard(text: &str) {
    let open = with_chat(|c| {
        c.add(chat::Who::Friend, text, Instant::now());
        c.is_open()
    });
    if open {
        return;
    }
    // In the game's own way too: that is seen whatever the screen is set to.
    // The game reads some signs as orders of how to write.
    let plain: String = text
        .chars()
        .map(|c| if matches!(c, '~' | '<' | '>') { ' ' } else { c })
        .collect();
    unsafe { hook::toast("Friend", &plain, 6.0) };
}

fn game_in_front() -> bool {
    is_game_window(unsafe { GetForegroundWindow() })
}

fn is_game_window(game: *mut c_void) -> bool {
    let mut process = 0u32;
    // SAFETY: plain queries.
    unsafe {
        GetWindowThreadProcessId(game, &mut process);
        process == GetCurrentProcessId()
    }
}

extern "system" fn run(_: *mut c_void) -> u32 {
    // Only errors of this DLL come here. Without it the log says nothing.
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |what| {
        say(&format!("ERROR in the mod: {what}").replace('\n', " "));
        before(what);
    }));
    say(concat!(
        "one world ",
        env!("CARGO_PKG_VERSION"),
        ", waiting for the game"
    ));
    // Orders from an earlier start don't count.
    let mut file = std::fs::metadata(beside_dll("one-world.txt"))
        .and_then(|m| m.modified())
        .ok();
    let base = loop {
        match hook::find_game() {
            Some(base) => break base,
            None => std::thread::sleep(Duration::from_millis(200)),
        }
    };
    let since = Instant::now();
    loop {
        let wrong = hook::mismatches(base);
        let Some(rva) = wrong.first() else {
            break;
        };
        if since.elapsed() > Duration::from_secs(60) {
            say(&format!(
                "the game's code at {rva:#x} is not the expected one, nothing changed \
                 ({} such places: {:x?})",
                wrong.len(),
                &wrong[..wrong.len().min(8)]
            ));
            return 0;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    // First, so that the game's start can wait for the host's save.
    if let Err(e) = hook::install(base, drawn, after_scripts) {
        SAVES_SETTLED.store(true, Ordering::Release);
        say(&format!("not started: {e}"));
        return 0;
    }
    let (link, shared) = match connect() {
        Ok((link, shared)) => (LINK.get_or_init(|| link), shared),
        Err(e) => {
            say(&format!("no connection: {e}"));
            SAVES_SETTLED.store(true, Ordering::Release);
            return 0;
        }
    };
    diary::begin(HOST.load(Ordering::Relaxed));
    names::load();
    let mut saves = Saves::begin(link, shared);
    let role = if HOST.load(Ordering::Relaxed) {
        "host: you decide who plays whom"
    } else {
        "guest"
    };
    say(&format!(
        "ready, {role}. F6 = on or off, F7 = to the friend, F8 = into their car, \
         F5 = the host brings the friend over, F4 = the test menu, T = the chat"
    ));

    const F6: i32 = 0x75;
    const F7: i32 = 0x76;
    const F8: i32 = 0x77;
    const F5: i32 = 0x74;
    const F4: i32 = 0x73;
    const ALT: i32 = 0x12;
    use menu::Key;
    // Of the number pad, and above the arrows for those who have none.
    const KEYS: [(i32, Key); 11] = [
        (F4, Key::Open),
        (0x68, Key::Up),
        (0x21, Key::Up),
        (0x62, Key::Down),
        (0x22, Key::Down),
        (0x64, Key::Less),
        (0x66, Key::More),
        (0x65, Key::Choose),
        (0x23, Key::Choose),
        (0x60, Key::Back),
        (0x24, Key::Back),
    ];
    let mut held = [false; 11];
    let mut the_menu = menu::Menu::default();
    let mut screen = overlay::Overlay::default();
    let mut talk_screen = overlay::Overlay::for_talk();
    let mut bars_screen = overlay::Overlay::for_bars();
    let mut watch = bars::Watch::default();
    let name_file = beside_dll("one-world-friend-name.txt");
    let friend_name = bars::name(&name_file, HOST.load(Ordering::Relaxed));
    const T: i32 = 0x54;
    let mut talk_held = false;
    let mut foot = (Instant::now(), Vec::new());
    let mut down = [false; 4];
    let mut connected = false;
    let mut other_version = 0;
    let mut waits: Option<Instant> = None;
    const STUCK: Duration = Duration::from_secs(5);
    let mut stuck: Option<Instant> = None;
    let mut last = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(30));
        // Not 0 also for a press since the last look that is over already.
        // SAFETY: a plain query.
        let now = [F6, F7, F8, F5].map(|key| unsafe { GetAsyncKeyState(key) } != 0);
        let pressed = [0, 1, 2, 3].map(|i| now[i] && !down[i]);
        down = now;
        if pressed[0] && game_in_front() {
            let on = !ON.load(Ordering::Relaxed);
            one_world_on(on.into());
            // SAFETY: a plain call.
            unsafe { Beep(if on { 880 } else { 330 }, 110) };
        }
        if pressed[3]
            && HOST.load(Ordering::Relaxed)
            && ON.load(Ordering::Relaxed)
            && game_in_front()
        {
            CALLED.store(true, Ordering::Relaxed);
        }
        for (key, order) in [(1, Order::Friend), (2, Order::Ride)] {
            if pressed[key] && game_in_front() {
                ORDERS
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(order);
            }
        }
        let front = game_in_front();
        let state_now = menu::Now {
            host: HOST.load(Ordering::Relaxed),
            on: ON.load(Ordering::Relaxed),
            flying: trials::flying(),
        };
        for (i, (code, key)) in KEYS.into_iter().enumerate() {
            // SAFETY: plain queries.
            let now = unsafe { GetAsyncKeyState(code) } != 0;
            let new = menu::newly(&mut held[i], now);
            let closes_game = key == Key::Open && unsafe { GetAsyncKeyState(ALT) } < 0;
            if new && front && !closes_game {
                let mut chosen = the_menu.press(key, state_now);
                if chosen.take_if(|o| *o == Order::Name).is_some() && !talk_open() {
                    the_menu.open = false;
                    with_chat(|c| c.open_name(&names::mine()));
                    if !typing::start(MODULE.load(Ordering::Relaxed)) {
                        with_chat(|c| c.close());
                        say("the name can't have the keys");
                    }
                }
                (ORDERS.lock().unwrap_or_else(PoisonError::into_inner)).extend(chosen);
            }
        }
        let showing = front && (the_menu.open || state_now.flying);
        if showing && (foot.1.is_empty() || foot.0.elapsed() > Duration::from_secs(1)) {
            foot = (Instant::now(), trials::status(link));
        }
        let view = showing.then(|| trials::view(&the_menu, state_now, &foot.1));
        // SAFETY: this DLL, always from here.
        unsafe {
            let module = MODULE.load(Ordering::Relaxed) as _;
            screen.show(module, GetForegroundWindow(), view);
            let new = menu::newly(&mut talk_held, GetAsyncKeyState(T) < 0);
            let with = [0x11, ALT, 0x5B].map(|key| GetAsyncKeyState(key) < 0);
            if new && front && state_now.on && with == [false; 3] && !talk_open() {
                talk_begin();
                if !typing::start(MODULE.load(Ordering::Relaxed)) {
                    with_chat(|c| c.close());
                    say("the chat can't have the keys");
                }
            }
            if !state_now.on && talk_open() && !with_chat(|c| c.is_naming()) {
                with_chat(|c| c.close());
            }
            let words = with_chat(|c| c.view(Instant::now())).filter(|_| front);
            talk_screen.show(module, GetForegroundWindow(), words);
            // Not over the test menu, a scene, a pause or while it loads.
            let friend = link.friend().filter(|_| link.connected() && state_now.on);
            let bars = watch.view(
                state_now.host,
                &names::theirs(&friend_name).to_uppercase(),
                friend.as_ref().map(|f| f.health),
            );
            let plain = front
                && !showing
                && !FILMED.load(Ordering::Relaxed)
                && stands_still() < Duration::from_millis(500);
            bars_screen.show(module, GetForegroundWindow(), bars.filter(|_| plain));
        }
        if hook::waits_for_loading() != waits.is_some() {
            match waits.take() {
                None => {
                    say("the game stands still to load a place");
                    waits = Some(Instant::now());
                }
                Some(since) => say(&format!(
                    "the game goes on after {:.1} s of loading",
                    since.elapsed().as_secs_f32()
                )),
            }
        }
        if link.connected() != connected {
            connected = !connected;
            say(if connected {
                "the friend is there"
            } else {
                "the friend is gone"
            });
        }
        // Also while the mod is not on yet: that is when it matters.
        let other = link.counts().other_version.load(Ordering::Relaxed);
        if other != other_version {
            other_version = other;
            say(&format!(
                "the friend can't come in: their mod has version {other} of the messages, this is {}. \
                 Both need the same version of the mod",
                seal::VERSION
            ));
        }
        let still = stands_still();
        if still >= STUCK && stuck.is_none() {
            stuck = Some(Instant::now());
            let loads = hook::waits_for_loading();
            say(&format!(
                "STUCK: the game has not gone on for {} s, loading a place: {loads}",
                STUCK.as_secs()
            ));
            // By a thread of its own: should that one hang too, all else goes on.
            std::thread::spawn(|| {
                for when in ["now", "2 s later"] {
                    let stands = hook::hook_stuck::stands();
                    let stands = stands.unwrap_or_else(|| "not known".into());
                    say(&format!("STUCK, {when} the game stands at {stands}"));
                    std::thread::sleep(Duration::from_secs(2));
                }
            });
        } else if still < STUCK
            && let Some(since) = stuck.take()
        {
            let long = since.elapsed() + STUCK;
            say(&format!(
                "the game goes on again after {:.0} s",
                long.as_secs_f32()
            ));
        }
        saves.step(link);
        read_file(&mut file);
        if last.elapsed() >= Duration::from_secs(2) {
            let since = last.elapsed();
            last = Instant::now();
            // The game may stand still with our state in its hands.
            if ON.load(Ordering::Relaxed) && stuck.is_none() && still < Duration::from_secs(1) {
                report(link, since);
            }
        }
    }
}

/// The chat for other programs of the same process, and for the tests: 1 opens
/// it, 8, 13 and 27 are the keys, the rest are letters. Says if it is open.
#[unsafe(no_mangle)]
pub extern "system" fn one_world_chat(key: u32) -> u32 {
    match key {
        0 => {}
        1 => talk_begin(),
        8 => talk_key(chat::Typed::Back),
        13 => talk_key(chat::Typed::Send),
        27 => talk_key(chat::Typed::Close),
        _ => char::from_u32(key)
            .into_iter()
            .for_each(|c| talk_key(chat::Typed::Letter(c))),
    }
    talk_open().into()
}

#[unsafe(no_mangle)]
pub extern "system" fn one_world_on(on: u32) {
    // Whoever decides themselves is not overruled.
    JOIN.store(2, Ordering::Relaxed);
    ON.store(on != 0, Ordering::Relaxed);
    say(if on != 0 { "on" } else { "off" });
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateThread(
        security: *const c_void,
        stack: usize,
        start: extern "system" fn(*mut c_void) -> u32,
        arg: *mut c_void,
        flags: u32,
        id: *mut u32,
    ) -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, len: u32) -> u32;
    fn GetLocalTime(time: *mut u16);
    fn GetCurrentProcessId() -> u32;
    fn Beep(frequency: u32, milliseconds: u32) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetForegroundWindow() -> *mut c_void;
    fn GetWindowThreadProcessId(window: *mut c_void, process: *mut u32) -> u32;
}

#[unsafe(no_mangle)]
extern "system" fn DllMain(module: *mut c_void, reason: u32, _: *mut c_void) -> i32 {
    if reason == 1 {
        MODULE.store(module as usize, Ordering::Relaxed);
        // Here and not in the thread: larp goes on only after this. Files are
        // all it touches, which is fine while a DLL loads.
        let _ = std::panic::catch_unwind(arrange_saves);
        // SAFETY: the thread starts after the loader is done with this file.
        unsafe {
            let thread = CreateThread(
                std::ptr::null(),
                0,
                run,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
            );
            if !thread.is_null() {
                CloseHandle(thread);
            }
        }
    }
    1
}
