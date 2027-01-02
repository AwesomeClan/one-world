//! Everybody in the clothes they wear in their own game: ours are read once a
//! second, and the friend's body here puts on what the friend has on.

use crate::garage::Someone;
use crate::hook::{self, Dressing, Handle, List};
use crate::wire::Clothes;
use std::time::{Duration, Instant};

/// Between two looks at what we wear.
const LOOK: Duration = Duration::from_secs(1);
/// Between two looks at whether the game changed the friend's body.
const CHECK: Duration = Duration::from_secs(5);
/// Clothes that did not come.
const LATE: Duration = Duration::from_secs(15);
/// Before clothes that did not come are tried again: the PC may have been busy.
const REST: Duration = Duration::from_secs(30);

/// What the friend wears has to stay so for this long before it is put on
/// again, and for longer when it changed often lately.
const SETTLES: Duration = Duration::from_millis(1500);
const SETTLES_SLOWLY: Duration = Duration::from_secs(6);
const LATELY: Duration = Duration::from_secs(60);
const OFTEN: usize = 3;
/// They have worn something else than what is shown for so long: whatever is
/// newest goes on, also when it still changes.
const AT_LAST: Duration = Duration::from_secs(10);

/// What the friend wears, once it stays the same: a piece that came and went
/// every second had all of it put on anew each time.
#[derive(Default)]
pub struct Steady {
    last: Option<(Clothes, Instant)>,
    changes: Vec<Instant>,
    /// Since when what is shown is not what they wear.
    wrong: Option<Instant>,
}

/// Less than half of what is on: most likely somebody who is just changing, and
/// naked when it goes on.
fn is_bare(wanted: &Clothes, worn: &Clothes) -> bool {
    wanted.items.len() * 2 < worn.items.len()
}

impl Steady {
    /// Whether these may be put on by now, over `worn`.
    pub fn settled(&mut self, wanted: &Clothes, worn: Option<&Clothes>, now: Instant) -> bool {
        self.changes.retain(|t| now - *t < LATELY);
        if self.last.as_ref().is_none_or(|l| l.0 != *wanted) {
            if let Some((before, _)) = &self.last {
                self.changes.push(now);
                if self.changes.len() <= OFTEN {
                    let not_in = |a: &Clothes, b: &Clothes| -> Vec<String> {
                        let one = a.items.iter().filter(|i| !b.items.contains(i));
                        one.take(6)
                            .map(|i| format!("{:x} {:x}", i[0], i[1]))
                            .collect()
                    };
                    crate::say(&format!(
                        "clothes: the friend took on {:?} and off {:?}",
                        not_in(wanted, before),
                        not_in(before, wanted)
                    ));
                }
            }
            self.last = Some((wanted.clone(), now));
        }
        let since = self.last.as_ref().map_or(now, |l| l.1);
        let Some(worn) = worn else {
            self.wrong = None;
            return true;
        };
        if worn == wanted {
            self.wrong = None;
            return true;
        }
        let wrong = now - *self.wrong.get_or_insert(now);
        if is_bare(wanted, worn) {
            return now - since >= SETTLES_SLOWLY;
        }
        let wait = match self.changes.len() > OFTEN {
            false => SETTLES,
            true => SETTLES_SLOWLY,
        };
        now - since >= wait || wrong >= AT_LAST
    }
}

/// Clothes on their way onto somebody.
struct Job {
    who: Handle,
    clothes: Clothes,
    list: List,
    since: Instant,
}

/// The friend's body.
struct Dressed {
    id: u32,
    handle: Handle,
    /// What they wore before, unless they were made for the friend.
    before: Option<Clothes>,
    wears: Option<Clothes>,
    /// The game's own words for `wears`, and when they were looked at.
    seen: Option<Clothes>,
    looked: Instant,
}

#[derive(Default)]
pub struct Wardrobe {
    /// It is for the body we see in place of our own.
    twin: bool,
    mine: Clothes,
    wearer: Option<(u32, Handle)>,
    looked: Option<Instant>,
    body: Option<Dressed>,
    job: Option<Job>,
    /// Clothes to be given back.
    back: Vec<(Handle, Clothes)>,
    /// What we are to wear ourselves, and what came of it.
    own: Option<Clothes>,
    put_on: Option<bool>,
    /// What this game would not make.
    refused: Option<(Clothes, Instant)>,
    steady: Steady,
}

impl Wardrobe {
    pub fn ours() -> Self {
        Self {
            twin: true,
            ..Self::default()
        }
    }

    /// Whether the body wears something of what it is to wear.
    pub fn is_dressed(&self) -> bool {
        self.body.as_ref().is_some_and(|b| b.wears.is_some())
    }

    /// Puts something on our own body.
    pub fn put(&mut self, clothes: Clothes) {
        (self.own, self.put_on) = (Some(clothes), None);
    }

    /// Whether what `put` asked for is on, told once.
    pub fn put_on(&mut self) -> Option<bool> {
        self.put_on.take()
    }

    /// Nothing is left to do while the mod is off.
    pub fn is_idle(&self) -> bool {
        self.body.is_none() && self.job.is_none() && self.back.is_empty()
    }

    /// One frame. `friend` is their body here, whether it was made for them,
    /// and what they wear. Returns what we wear.
    ///
    /// # Safety
    /// In place of the game's scripts step, with people of this frame.
    pub unsafe fn step(
        &mut self,
        me: Option<Someone>,
        friend: Option<(Someone, bool, &Clothes)>,
    ) -> Clothes {
        let wearer = me.map(|m| (m.id, m.handle));
        if wearer != self.wearer {
            self.mine = Clothes::default();
            self.looked = None;
            self.wearer = wearer;
            (self.own, self.put_on) = (None, None);
        }
        unsafe {
            self.whose(friend.map(|f| (f.0, f.1)));
        }
        if let Some(me) = me
            && self.looked.is_none_or(|t| t.elapsed() >= LOOK)
        {
            self.looked = Some(Instant::now());
            // Right after a change of characters these are still the friend's.
            if !self.on_the_way(me.handle)
                && let Some(clothes) = unsafe { hook::worn(me.handle) }
            {
                self.mine = clothes;
            }
        }
        unsafe {
            self.go_on();
            if self.job.is_none()
                && let Some(me) = me
                && let Some(clothes) = self.own.take()
                && !self.begin(me.handle, clothes)
            {
                self.put_on = Some(false);
            }
            if self.job.is_none() {
                self.next(friend.map(|f| f.2));
            }
        }
        self.mine.clone()
    }

    fn on_the_way(&self, who: Handle) -> bool {
        self.back.iter().any(|b| b.0 == who) || self.job.as_ref().is_some_and(|j| j.who == who)
    }

    /// Another body for the friend, or none.
    unsafe fn whose(&mut self, friend: Option<(Someone, bool)>) {
        if self.body.as_ref().map(|b| (b.id, b.handle)) == friend.map(|f| (f.0.id, f.0.handle)) {
            return;
        }
        if let Some(old) = &self.body {
            let h = old.handle;
            if old.before.is_none() {
                self.drop_job(h);
            }
        }
        self.refused = None;
        self.steady = Steady::default();
        if let Some(Dressed {
            handle,
            before: Some(before),
            wears,
            ..
        }) = self.body.take()
            && (wears.is_some() || self.on_the_way(handle))
        {
            self.drop_job(handle);
            self.back.push((handle, before));
        }
        let Some((who, own)) = friend else { return };
        // Not given back yet: those are what they wore before.
        let waiting = self.back.iter().position(|b| b.0 == who.handle);
        let before = match waiting {
            Some(at) => Some(self.back.remove(at).1),
            None if own => None,
            None => match self.job.as_ref().filter(|j| j.who == who.handle) {
                Some(job) => Some(job.clothes.clone()),
                None => unsafe { hook::worn(who.handle) },
            },
        };
        self.drop_job(who.handle);
        self.body = Some(Dressed {
            id: who.id,
            handle: who.handle,
            // Nothing to give back: better not touched at all.
            wears: None,
            before,
            seen: None,
            looked: Instant::now(),
        });
    }

    fn drop_job(&mut self, who: Handle) {
        if let Some(job) = self.job.take_if(|j| j.who == who) {
            // SAFETY: a list of ours, in place of the game's scripts step.
            unsafe { hook::end_list(job.list) };
        }
    }

    /// Goes on with the clothes that are on their way.
    unsafe fn go_on(&mut self) {
        let job = self.job.as_ref().map(|j| j.list);
        for (list, what) in hook::dressing(|l| job == Some(l)) {
            let Some(job) = self.job.take_if(|j| j.list == list) else {
                continue;
            };
            let person = unsafe { hook::person(job.who) };
            match what {
                Dressing::Ready if !person.is_null() && unsafe { hook::wear(person, job.list) } => {
                    self.job = Some(job);
                }
                Dressing::Worn => self.done(job, true),
                _ => self.done(job, false),
            }
        }
        if let Some(job) = self.job.take_if(|j| j.since.elapsed() >= LATE) {
            self.done(job, false);
        }
    }

    fn done(&mut self, job: Job, worn: bool) {
        // SAFETY: a list of ours, in place of the game's scripts step.
        unsafe { hook::end_list(job.list) };
        if self.wearer.is_some_and(|w| w.1 == job.who) {
            self.put_on = Some(worn);
            self.looked = None;
            return;
        }
        let body = self.body.as_mut().filter(|b| b.handle == job.who);
        match (worn, body) {
            (true, Some(body)) => {
                crate::say(&format!(
                    "clothes: {} wears {} pieces now",
                    if self.twin { "our twin" } else { "the friend" },
                    job.clothes.items.len()
                ));
                body.wears = Some(job.clothes);
                body.seen = None;
                body.looked = Instant::now();
            }
            (true, None) => {}
            (false, _) => self.refuse(job.clothes),
        }
    }

    fn refuse(&mut self, clothes: Clothes) {
        crate::say("clothes: the game could not put these on");
        self.refused = Some((clothes, Instant::now()));
    }

    /// What is to be put on next.
    unsafe fn next(&mut self, wanted: Option<&Clothes>) {
        while let Some((who, clothes)) = self.back.pop() {
            if !unsafe { hook::person(who) }.is_null() && unsafe { self.begin(who, clothes) } {
                return;
            }
        }
        let (Some(body), Some(wanted)) = (self.body.as_mut(), wanted) else {
            return;
        };
        if body.wears.is_some() && body.looked.elapsed() >= CHECK {
            body.looked = Instant::now();
            let now = unsafe { hook::worn(body.handle) };
            if body.seen.is_none() {
                body.seen = now;
            } else if now.is_some() && now != body.seen {
                // The story dressed them.
                body.wears = None;
            }
        }
        let who = body.handle;
        let steady = &mut self.steady;
        if !wanted.items.is_empty()
            && steady.settled(wanted, body.wears.as_ref(), Instant::now())
            && body.wears.as_ref() != Some(wanted)
            && !(self.refused.as_ref()).is_some_and(|r| r.0 == *wanted && r.1.elapsed() < REST)
        {
            unsafe { self.begin(who, wanted.clone()) };
        }
    }

    unsafe fn begin(&mut self, who: Handle, clothes: Clothes) -> bool {
        match unsafe { hook::build(&clothes) } {
            Some(list) => {
                self.job = Some(Job {
                    who,
                    clothes,
                    list,
                    since: Instant::now(),
                });
                true
            }
            None => {
                self.refuse(clothes);
                false
            }
        }
    }
}
