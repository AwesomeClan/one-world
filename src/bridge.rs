//! Looks for the drawbridge. Which object it is, and what raises it, is not
//! known: this only writes down jointed things that move, with the host's log
//! and the guest's to compare. Nothing is sent and nothing is moved.

use crate::car::place_of;
use crate::hook;
use crate::skeleton::{Bone, Skeleton};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A joint that one of the game's scripts for bridges sets, and others too: a
/// hint, no proof.
const JOINT: u32 = 0x311E_B52C;
const FAR: f32 = 600.0;
const LOOKS: Duration = Duration::from_secs(1);
/// Things gone through in one look; the next look goes on behind them.
const THINGS_AT_ONCE: usize = 400;
/// Models asked for the joint in one look. Only real questions count.
const ASKS: usize = 10;
/// Poses compared in one look.
const POSES: usize = 60;
/// One without a skeleton or a handle is asked again after this.
const AGAIN: Duration = Duration::from_secs(10);
/// More bones are people-like things, a single one can't move by itself.
const BONES: std::ops::RangeInclusive<usize> = 2..=64;
const MOST_KNOWN: usize = 1000;
const LINES: u32 = 4;

enum Model {
    Failed(Instant),
    Known { joint: bool },
}

struct Seen {
    model: u64,
    pose: Vec<Bone>,
    moves: bool,
}

#[derive(Default)]
struct Search {
    looked: Option<Instant>,
    next: usize,
    models: HashMap<u64, Model>,
    /// By the thing's number, which a new thing in its place does not get.
    seen: HashMap<u32, Seen>,
    lines: HashMap<u64, u32>,
}

/// The most that any number of a pose differs.
fn off(a: &[Bone], b: &[Bone]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }
    let each = a.iter().flatten().zip(b.iter().flatten());
    each.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

impl Search {
    unsafe fn look(&mut self, me: [f32; 3]) {
        const THINGS: usize = 4;
        /// Metres, or a turn of about as much.
        const MOVED: f32 = 0.05;
        let all = unsafe { hook::everyone(THINGS) };
        if all.is_empty() {
            return;
        }
        let start = self.next % all.len();
        let many = all.len().min(THINGS_AT_ONCE);
        let (mut asks, mut poses, mut done) = (0, 0, 0);
        let mut tried = HashSet::new();
        for (number, at) in all.iter().cycle().skip(start).take(many) {
            if poses >= POSES || asks >= ASKS {
                break;
            }
            done += 1;
            let place = place_of(&unsafe { hook::matrix(*at) });
            let away: f32 = (0..3).map(|i| (place[i] - me[i]).powi(2)).sum();
            if away > FAR * FAR {
                continue;
            }
            let model = unsafe { hook::entity_model(*at) };
            let joint = match self.models.get(&model) {
                Some(Model::Known { joint }) => *joint,
                Some(Model::Failed(since)) if since.elapsed() < AGAIN => continue,
                // Once for each model, however many of it there are.
                _ if !tried.insert(model) => continue,
                _ => {
                    let skeleton = unsafe { Skeleton::read(hook::skeleton_of(*at)) };
                    let handle = skeleton.and_then(|_| unsafe { hook::spare_handle(*at) });
                    let Some(handle) = handle else {
                        self.models.insert(model, Model::Failed(Instant::now()));
                        continue;
                    };
                    asks += 1;
                    let joint = unsafe { hook::bone_index(handle, JOINT) } >= 0;
                    self.models.insert(model, Model::Known { joint });
                    joint
                }
            };
            let Some(skeleton) = (unsafe { Skeleton::read(hook::skeleton_of(*at)) }) else {
                continue;
            };
            if !BONES.contains(&skeleton.bones) {
                continue;
            }
            poses += 1;
            let pose = unsafe { skeleton.pose() };
            let Some(seen) = self.seen.get_mut(number) else {
                if self.seen.len() >= MOST_KNOWN {
                    self.seen.clear();
                }
                let new = Seen {
                    model,
                    pose,
                    moves: false,
                };
                self.seen.insert(*number, new);
                continue;
            };
            let moved = off(&seen.pose, &pose);
            seen.pose = pose;
            let moves = moved > MOVED && seen.model == model;
            if std::mem::replace(&mut seen.moves, moves) == moves {
                continue;
            }
            let lines = self.lines.entry(model).or_default();
            if *lines >= LINES {
                continue;
            }
            *lines += 1;
            let [x, y, z] = place;
            crate::say(&format!(
                "bridge? {model:x}, thing {number:x}, at {x:.1} {y:.1} {z:.1}, {:.0} m away, \
                 {} bones, has the joint: {joint}, {}, {moved:.2} since the last look",
                away.sqrt(),
                skeleton.bones,
                if moves { "moves" } else { "stands still" },
            ));
        }
        self.next = (start + done) % all.len();
    }
}

/// # Safety
/// In place of the game's scripts step.
pub unsafe fn step(me: [f32; 3]) {
    static SEARCH: Mutex<Option<Search>> = Mutex::new(None);
    let mut search = SEARCH.lock().unwrap_or_else(PoisonError::into_inner);
    let search = search.get_or_insert_default();
    if search.looked.is_none_or(|t| t.elapsed() >= LOOKS) {
        search.looked = Some(Instant::now());
        unsafe { search.look(me) };
    }
}
