//! How much later than it happened something of the other game is shown: late
//! enough that the next news are always here in time, and no later.

use std::collections::VecDeque;

/// Arrivals looked at to learn how the connection behaves, about five seconds.
const WINDOW: usize = 128;
/// So many of them may come too late: one odd one makes nobody wait.
const ODD: usize = 1;
/// Fewer than this say little.
const FEW: usize = 8;
/// One frame in so many of the other game takes oddly long, because it loads or
/// draws something: that says nothing about the connection.
const SLOW: usize = 20;
/// All in millionths of a second.
const SPARE: f64 = 6_000.0;
const LEAST: f64 = 35_000.0;
pub const MOST: f64 = 250_000.0;

struct Arrival {
    /// By their clock, and how much later that was by ours.
    sent: f64,
    late: f64,
    /// Every one that goes out has the next number.
    number: u32,
}

#[derive(Default)]
pub struct Pace {
    arrivals: VecDeque<Arrival>,
}

impl Pace {
    pub fn add(&mut self, now: f64, sent: f64, number: u32) {
        self.arrivals.push_back(Arrival {
            sent,
            late: now - sent,
            number,
        });
        if self.arrivals.len() > WINDOW {
            self.arrivals.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.arrivals.clear();
    }

    /// Our clock minus theirs, as the fastest ones have it.
    pub fn fastest(&self) -> Option<f64> {
        self.arrivals.iter().map(|a| a.late).reduce(f64::min)
    }

    /// Our time minus the moment to show then.
    pub fn wanted(&self) -> Option<f64> {
        let fastest = self.fastest()?;
        let mut all: Vec<&Arrival> = self.arrivals.iter().collect();
        all.sort_by(|a, b| a.sent.total_cmp(&b.sent));
        // How long after the one before it each was sent, how many numbers that
        // were, and how late it came.
        let gaps = all.windows(2).map(|w| {
            let numbers = w[1].number.wrapping_sub(w[0].number).max(1);
            let gap = w[1].sent - w[0].sent;
            (gap, f64::from(numbers), w[1].late - fastest)
        });
        let gaps: Vec<(f64, f64, f64)> = gaps.collect();
        let mut each: Vec<f64> = gaps.iter().map(|g| g.0 / g.1).collect();
        each.sort_by(f64::total_cmp);
        let slow = each.get(each.len() - each.len().div_ceil(SLOW));
        let slow = slow.copied().unwrap_or(MOST);
        // While one is shown the next has to come: how long that took, from
        // when the one before it was sent. A lost one makes it twice as long. A
        // game that stood still says nothing about the connection.
        let waits = gaps.iter().map(|g| g.0.min(slow * g.1) + g.2);
        let mut waits: Vec<f64> = waits.filter(|w| *w < MOST).collect();
        waits.sort_by(|a, b| b.total_cmp(a));
        let odd = if waits.len() < FEW { 0 } else { ODD };
        let wait = waits.get(odd).copied().unwrap_or(MOST / 2.0);
        Some(fastest + (wait + SPARE).clamp(LEAST, MOST))
    }
}
