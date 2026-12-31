//! For the log: what the people around do about the two players. Who aims at
//! them, whom the game offers to talk to, whose game they live in, and whether
//! they are scared, run, fight or answer. A line for each change.

use crate::garage::Someone;
use crate::hook::{self, Handle};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Existing contact and handoff decisions, on the script thread only.
/// Keep repeated requests from flooding either player's log.
pub(crate) fn event(id: u32, kind: &str, reason: &str) {
    thread_local! {
        static BUDGET:std::cell::Cell<Option<(Instant,u32,u32)>>=const {std::cell::Cell::new(None)};
    }
    let now = Instant::now();
    let (mut start, mut lines, skipped) = BUDGET.get().unwrap_or((now, 0, 0));
    if now - start >= Duration::from_secs(1) {
        (start, lines) = (now, 0);
    }
    if lines >= 12 {
        BUDGET.set(Some((start, lines, skipped.saturating_add(1))));
        return;
    }
    BUDGET.set(Some((start, lines + 1, 0)));
    let time = crate::LINK.get().map_or(0, |link| link.time());
    let role = if crate::HOST.load(Ordering::Relaxed) {
        "host"
    } else {
        "guest"
    };
    crate::say(&format!(
        "sense event t={time} pc={role} npc={id:x} kind={kind} reason={reason} skipped={skipped}"
    ));
}

// Local observed, out of range, queued, received, receive overflow,
// replay attempted, missing body, too late. Only player shots.
static SHOTS: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];
static WEAPONS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
fn count(i: usize) {
    SHOTS[i].fetch_add(1, Ordering::Relaxed);
}
pub(crate) fn local_shot(weapon: u32, near: bool) {
    WEAPONS[0].store(weapon, Ordering::Relaxed);
    count(0);
    if !near {
        count(1);
    }
}
pub(crate) fn shot_queue(accepted: bool, outgoing: bool) {
    if outgoing {
        if accepted {
            count(2);
        }
    } else {
        count(if accepted { 3 } else { 4 });
    }
}
pub(crate) fn incoming_shot(weapon: u32, replay: Option<bool>) {
    WEAPONS[1].store(weapon, Ordering::Relaxed);
    count(match replay {
        Some(true) => 5,
        Some(false) => 6,
        None => 7,
    });
}

/// One shot of a player on its way: the same number in both logs. Any thread.
pub(crate) fn shot(what: &str, id: Option<u32>, at: u32, now: u32, shot: &crate::fight::Shot) {
    /// Lines a second: a machine gun must not fill the log.
    const MOST: u32 = 8;
    static BUDGET: Mutex<Option<(Instant, u32, u32)>> = Mutex::new(None);
    let begun = Instant::now();
    let left = {
        let mut budget = BUDGET.lock().unwrap_or_else(PoisonError::into_inner);
        let (since, lines, left) = budget.get_or_insert((begun, 0, 0));
        if begun - *since >= Duration::from_secs(1) {
            (*since, *lines) = (begun, 0);
        }
        *lines += 1;
        if *lines > MOST {
            *left += 1;
            return;
        }
        std::mem::take(left)
    };
    let role = if crate::HOST.load(Ordering::Relaxed) {
        "host"
    } else {
        "guest"
    };
    let id = id.map_or_else(|| "-".into(), |id| id.to_string());
    let age = crate::shots::age(at, now).map_or_else(|| "?".into(), |a| a.as_millis().to_string());
    crate::say(&format!(
        "sense shot t={now} pc={role} id={id} what={what} age_ms={age} weapon={:x} from={:.1?} to={:.1?} skipped={left}",
        shot.weapon, shot.from, shot.to
    ));
}

#[derive(Default)]
struct Sample {
    last: Option<(String, Instant)>,
}
impl Sample {
    fn changed(&mut self, value: String, now: Instant) -> bool {
        if self
            .last
            .as_ref()
            .is_some_and(|(old, t)| old == &value && now - *t < Duration::from_secs(2))
        {
            return false;
        }
        self.last = Some((value, now));
        true
    }
}

/// One turn at a time: all of it in one frame could be seen as a jerk. In the
/// first it is found out who is near, then come two of them each.
const LOOK: Duration = Duration::from_millis(45);
const TURNS: usize = MOST / 2;
/// Somebody calm whom nobody aims at is asked what they see this often.
const CALM: Duration = Duration::from_millis(1500);
const NEAR: f32 = 20.0;
/// People looked at each time, the nearest first.
const MOST: usize = 10;
/// Lines each time: a panic in the street is no reason to fill the log.
const LINES: usize = 5;
/// Somebody not seen for this long starts anew.
const GONE: Duration = Duration::from_secs(20);

/// Who is aimed at or spoken to and does nothing about it for this long is
/// said to ignore it.
const PATIENCE: Duration = Duration::from_millis(1500);

#[derive(Default)]
struct Known {
    senses: Sample,
    /// When they were asked what they see and hear of the two.
    probed: Option<Instant>,
    said: String,
    seen: Option<Instant>,
    /// What they did at the last look.
    doing: Vec<u16>,
    /// Since when we or the friend aim at them, and whether it was judged.
    aimed: [Option<(Instant, bool)>; 2],
    /// Which keys were pressed with the prompt on them, when, and what they
    /// did before.
    asked: Option<(String, Instant, Vec<u16>)>,
}

/// Somebody whose turn comes.
#[derive(Clone, Copy)]
struct Next {
    number: u32,
    /// The number both games know them by, and whose they are.
    id: u32,
    whose: &'static str,
    asks: bool,
}

#[derive(Default)]
pub struct Notices {
    /// Those of this round, and how many turns of it are over.
    round: Vec<Next>,
    turn: usize,
    /// Whom we aimed at when it began, and on whom the prompt was.
    aimed: Option<u32>,
    focused: Option<u32>,
    actors: Sample,
    last_counts: Option<([u32; 8], Instant)>,
    cycle: usize,
    connected: bool,
    looked: Option<Instant>,
    known: HashMap<u32, Known>,
    /// What was held down at the last look.
    keys: String,
    /// So many in this round.
    lines: usize,
}

/// What does not change between two of them.
struct Around {
    now: Instant,
    clock: u64,
    role: &'static str,
    me: Someone,
    body: Option<Handle>,
    /// Whom the friend aims at.
    aim: Option<u32>,
}

/// The other side of it.
pub struct Friend {
    pub body: Option<Handle>,
    pub place: [f32; 3],
    /// Whom they aim at, by the host's number.
    pub aim: Option<u32>,
    pub seats: [Option<crate::car::Seat>; 2],
    pub story: bool,
    pub film: bool,
    pub busy: bool,
    pub entry: bool,
    pub own: bool,
    pub alive: bool,
}

impl Notices {
    /// # Safety
    /// In place of the game's scripts step, with people of this frame.
    pub unsafe fn step(&mut self, host: bool, me: Someone, friend: Option<Friend>) {
        if self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        let now = Instant::now();
        self.looked = Some(now);
        let place = |at: *const u8| crate::car::place_of(&unsafe { hook::matrix(at) });
        let here = place(me.person);
        let body = friend.as_ref().and_then(|f| f.body);
        let body_at = body.map_or(std::ptr::null(), |b| unsafe { hook::person(b) });
        let body = body.filter(|_| !body_at.is_null() && body_at != me.person);
        let role = if host { "host" } else { "guest" };
        let clock = crate::LINK.get().map_or(0, |link| link.time());
        let connected = friend.is_some();
        if self.connected != connected {
            self.connected = connected;
            self.actors = Sample::default();
            self.last_counts = None;
            self.known.clear();
            crate::say(&format!(
                "sense session t={clock} pc={role} connected={connected}"
            ));
        }
        let far = |at: *const u8| {
            let to_us = crate::skeleton::apart(place(at), here);
            let to_them = friend.as_ref().map(|f| f.place);
            let to_them = to_them.map_or(f32::MAX, |p| crate::skeleton::apart(place(at), p));
            (to_us, to_them)
        };
        if self.turn > 0 {
            let around = Around {
                now,
                clock,
                role,
                me,
                body,
                aim: friend.as_ref().and_then(|f| f.aim),
            };
            // Two of them, as far from each other in the row as it goes: the
            // first ones are those that are asked.
            let turn = std::mem::take(&mut self.turn) - 1;
            self.turn = (turn + 2) % (TURNS + 1);
            let mut asked = false;
            for at in [turn, turn + TURNS] {
                if let Some(next) = self.round.get(at).copied() {
                    let who = unsafe { hook::by_number(next.number) };
                    if !who.is_null() {
                        unsafe { self.look(&around, next, who, far(who), &mut asked) };
                    }
                }
            }
            return;
        }
        self.turn = 1;
        self.lines = 0;
        self.known
            .retain(|_, k| k.seen.is_some_and(|t| now - t < GONE));
        let keys = unsafe { hook::keys() };
        let pressed = keys != self.keys && keys != "none";
        let sample = connected && !hook::waits_for_loading();
        let (aimed, focused) = unsafe { (hook::aimed_person(), hook::focused_person()) };
        // Whose they are and the number both games know them by.
        let mut whose: HashMap<*const u8, (u32, &'static str)> = HashMap::new();
        crate::with_street(|s| {
            let copies = s.copies().into_iter().map(|(at, id)| (at, (id, "a copy")));
            let ours = s
                .ours()
                .into_iter()
                .map(|(at, id)| (at, (id, "given to us")));
            whose.extend(copies.chain(ours));
        });
        const PEOPLE: usize = 3;
        let mut near: Vec<_> = unsafe { hook::everyone(PEOPLE) }
            .into_iter()
            .filter(|(id, at)| {
                *at != me.person && *at != body_at && !unsafe { hook::is_player(*id) }
            })
            .map(|(id, at)| (id, at, far(at)))
            .filter(|p| p.2.0.min(p.2.1) < NEAR)
            .collect();
        near.sort_by(|a, b| a.2.0.min(a.2.1).total_cmp(&b.2.0.min(b.2.1)));
        let mut priority = Vec::with_capacity(4);
        if let Some(f) = friend.as_ref().filter(|_| sample) {
            let local_aim = near
                .iter()
                .find(|p| p.1 == aimed)
                .map(|p| whose.get(&p.1).map_or(p.0, |v| v.0));
            let focus = near
                .iter()
                .find(|p| p.1 == focused)
                .map(|p| whose.get(&p.1).map_or(p.0, |v| v.0));
            let peer = body.map_or(0, |_| unsafe { hook::number(body_at) }.unwrap_or(0));
            let second = peer != 0 && hook::hook_player::second() == body_at as usize;
            let state = format!(
                "local={:x} peer={peer:x} second={second} separate={} mission={} film={} switch={} entry={} alive={} seats={:x?} aim={:x?}/{:x?} focus={focus:x?}",
                me.id, f.own, f.story, f.film, f.busy, f.entry, f.alive, f.seats, local_aim, f.aim
            );
            let local = unsafe { hook::sense_actor(me.handle) };
            let remote = body.map_or_else(|| "missing".into(), |w| unsafe { hook::sense_actor(w) });
            if self
                .actors
                .changed(format!("{state} {local} {remote}"), now)
            {
                let offset = body.map(|_| crate::skeleton::apart(place(body_at), f.place));
                crate::say(&format!(
                    "sense actors t={clock} pc={role} {state} peer_error_m={offset:.1?} local({local}) peer({remote})"
                ));
            }
            let shots = std::array::from_fn(|i| SHOTS[i].load(Ordering::Relaxed));
            if self
                .last_counts
                .is_none_or(|(old, at)| old != shots || now - at >= Duration::from_secs(2))
            {
                self.last_counts = Some((shots, now));
                let [
                    seen,
                    far,
                    queued,
                    received,
                    overflow,
                    replayed,
                    missing,
                    late,
                ] = shots;
                let [tried, allowed, requested] = hook::hook_player::watch_counts();
                let [ours, theirs]: [u32; 2] =
                    std::array::from_fn(|i| WEAPONS[i].load(Ordering::Relaxed));
                crate::say(&format!(
                    "sense totals t={clock} pc={role} nearby={} watch={tried}/{allowed}/{requested} local_shots={seen} far={far} queued={queued} peer_received={received} overflow={overflow} replay_calls={replayed} missing={missing} late={late} last_weapon={ours:x}/{theirs:x}",
                    near.len()
                ));
            }
            // Keep aimed-at witnesses in the sample even on a crowded street.
            near.sort_by_key(|(id, p, _)| {
                let shared = whose.get(p).map_or(*id, |v| v.0);
                if *p == aimed || f.aim == Some(shared) {
                    0
                } else if *p == focused {
                    1
                } else {
                    2
                }
            });
            let n = near.len().min(MOST);
            for p in near.iter().take(2) {
                priority.push(p.0);
            }
            if let Some(p) = near.iter().take(n).min_by(|a, b| a.2.1.total_cmp(&b.2.1)) {
                priority.push(p.0);
            }
            if n > 2 {
                priority.push(near[2 + self.cycle % (n - 2)].0);
            }
            self.cycle = self.cycle.wrapping_add(1);
        }
        let whose_is = |number: u32, at: *const u8| match (whose.get(&at), host) {
            (Some(known), _) => *known,
            (None, true) if crate::with_street(|s| s.is_lent(number)) => {
                (number, "given to the friend")
            }
            (None, true) => (number, "ours"),
            (None, false) => (number, "only here"),
        };
        let row = near.iter().take(MOST).map(|(number, at, _)| {
            let (id, whose) = whose_is(*number, *at);
            Next {
                number: *number,
                id,
                whose,
                asks: priority.contains(number),
            }
        });
        self.round = row.collect();
        // One of those that are asked in each turn.
        self.round.sort_by_key(|n| !n.asks);
        let number = |who: *const u8| near.iter().find(|p| p.1 == who).map(|p| p.0);
        (self.aimed, self.focused) = (number(aimed), number(focused));
        if pressed {
            // Spoken to, or whatever the key is for right now.
            if let Some(known) = self.focused.and_then(|n| self.known.get_mut(&n)) {
                known.asked = Some((keys.clone(), now, known.doing.clone()));
            } else if focused.is_null() && !self.known.is_empty() {
                // While the game offers nobody: a prompt that is missing.
                crate::say(&format!("npc: keys {keys} with the prompt on nobody"));
            }
        }
        self.keys = keys;
    }

    /// What one of them does.
    ///
    /// # Safety
    /// `at` is a living person of this frame. See `step`.
    unsafe fn look(
        &mut self,
        around: &Around,
        next: Next,
        at: *const u8,
        (to_us, to_them): (f32, f32),
        asked: &mut bool,
    ) {
        let Next {
            number, id, whose, ..
        } = next;
        let Around {
            now,
            clock,
            role,
            me,
            body,
            aim,
        } = *around;
        let lives_here = !matches!(whose, "a copy" | "given to the friend");
        let mut what: Vec<String> = Vec::new();
        if self.aimed == Some(number) {
            what.push("we aim at them".into());
        }
        if self.focused == Some(number) {
            what.push("our prompt is on them".into());
        }
        let theirs_aim = aim == Some(id);
        if theirs_aim {
            what.push("the friend aims at them".into());
        }
        let ours_aim = self.aimed == Some(number);
        let watched = ours_aim || theirs_aim || self.focused == Some(number);
        let observer = unsafe { hook::spare_handle(at) };
        let mood = match observer {
            Some(who) => unsafe { hook::mood(who, me.handle, body) },
            None => vec!["no handle".into()],
        };
        // Hands up because we told them to is no mood of the game.
        let up = unsafe { hook::hook_world::hands_up(at) };
        let calm = mood.is_empty() && !up;
        what.extend(mood);
        if up {
            what.push("hands up for us or the friend".into());
        }
        if !unsafe { hook::visible(at) } {
            what.push("NOT SHOWN".into());
        }
        let doing = unsafe { hook::doing(at) };
        let list = |all: &[u16]| {
            let all: Vec<_> = all.iter().map(|k| format!("{k:x}")).collect();
            all.join(" ")
        };
        let known = self.known.entry(number).or_default();
        known.seen = Some(now);
        let model = unsafe { hook::entity_model(at) } as u32;
        let to_them = match to_them < f32::MAX {
            true => format!(", {to_them:.0} m from the friend"),
            false => String::new(),
        };
        let name = format!("npc {id:x} ({model:08x}, {whose}, {to_us:.0} m from us{to_them})");
        // Aimed at and nothing came of it.
        let aims = [(ours_aim, "us"), (theirs_aim, "the friend")];
        for (i, (aims, who)) in aims.into_iter().enumerate() {
            if !aims {
                known.aimed[i] = None;
                continue;
            }
            let (since, judged) = known.aimed[i].get_or_insert((now, false));
            if !*judged && now - *since >= PATIENCE {
                *judged = true;
                // A copy shows nothing of what they think: the game they
                // live in judges it.
                if calm && lives_here {
                    let doing = list(&doing);
                    crate::say(&format!("{name}: IGNORES the aim of {who}, does {doing}"));
                }
            }
        }
        if let Some((what, _, before)) = known.asked.take_if(|a| now - a.1 >= PATIENCE) {
            let answer = match calm && before == doing {
                true if !lives_here => "nothing to see on a copy".to_owned(),
                true => "IGNORES it".to_owned(),
                false => format!("did {}, now does {}", list(&before), list(&doing)),
            };
            crate::say(&format!("{name}: we pressed {what}, {answer}"));
        }
        let what = if what.is_empty() {
            "calm".to_owned()
        } else {
            what.join(", ")
        };
        let waits = |t: Instant| !watched && calm && now - t < CALM;
        if next.asks && !*asked && !known.probed.is_some_and(waits) {
            *asked = true;
            known.probed = Some(now);
            let flags = format!(
                "npc={id:x} instance={number:x} model={model:x} owner={whose:?} ai_here={lives_here}"
            );
            let (base, local, remote) = match observer {
                Some(who) if lives_here => match unsafe { hook::sense_observer(who) } {
                    Some(obs) => (
                        obs,
                        unsafe { hook::sense_pair(who, me.handle) },
                        body.map_or_else(
                            || "missing".into(),
                            |b| unsafe { hook::sense_pair(who, b) },
                        ),
                    ),
                    None => ("dead-or-no-mind".into(), String::new(), String::new()),
                },
                _ => (
                    (if lives_here { "no-handle" } else { "mirrored" }).into(),
                    String::new(),
                    String::new(),
                ),
            };
            // Changing distances alone must not produce four log lines a second.
            let signal = |v: &str| v.split(" dist=").next().unwrap_or_default().to_owned();
            if known.senses.changed(
                format!(
                    "{flags} {base} {} {} {what}",
                    signal(&local),
                    signal(&remote)
                ),
                now,
            ) {
                crate::say(&format!(
                    "sense witness t={clock} pc={role} {flags} {base} local({local}) peer({remote}) reaction=[{what}]"
                ));
            }
        }
        let before = match known.said.as_str() {
            "" => "calm",
            said => said,
        };
        // Those who are calm from the start are not worth a line. What
        // exactly they do is, as soon as somebody has to do with them.
        let other = known.doing != doing && (watched || !calm);
        if before != what || other {
            if self.lines >= LINES {
                return;
            }
            self.lines += 1;
            crate::say(&format!("{name}: {what}; does {}", list(&doing)));
        }
        (known.said, known.doing) = (what, doing);
    }
}
