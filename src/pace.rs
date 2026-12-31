//! How much later than it happened something of the other game is shown: late
//! enough that the next news are always here in time, and no later.

use std::collections::VecDeque;

/// Arrivals looked at to learn how the connection behaves, about five seconds.
const WINDOW: usize = 128;
/// So many of them may come too late: one odd one makes nobody wait.
const ODD: usize = 1;
/// Fewer than this say little.
const FEW: usize = 8;
/// All in millionths of a second.
const SPARE: f64 = 6_000.0;
const LEAST: f64 = 35_000.0;
pub const MOST: f64 = 250_000.0;

#[derive(Default)]
pub struct Pace {
    /// Sent when by their clock, and how much later that was by ours.
    arrivals: VecDeque<(f64, f64)>,
}

impl Pace {
    pub fn add(&mut self, now: f64, sent: f64) {
        self.arrivals.push_back((sent, now - sent));
        if self.arrivals.len() > WINDOW {
            self.arrivals.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.arrivals.clear();
    }

    /// Our clock minus theirs, as the fastest ones have it.
    pub fn fastest(&self) -> Option<f64> {
        self.arrivals.iter().map(|a| a.1).reduce(f64::min)
    }

    /// Our time minus the moment to show then.
    pub fn wanted(&self) -> Option<f64> {
        let fastest = self.fastest()?;
        let mut all: Vec<(f64, f64)> = self.arrivals.iter().copied().collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        // While one is shown the next has to come: how long that took, from
        // when the one before it was sent. A lost one makes it twice as long. A
        // game that stood still says nothing about the connection.
        let waits = all.windows(2).map(|w| w[1].0 - w[0].0 + w[1].1 - fastest);
        let mut waits: Vec<f64> = waits.filter(|w| *w < MOST).collect();
        waits.sort_by(|a, b| b.total_cmp(a));
        let odd = if waits.len() < FEW { 0 } else { ODD };
        let wait = waits.get(odd).copied().unwrap_or(MOST / 2.0);
        Some(fastest + (wait + SPARE).clamp(LEAST, MOST))
    }
}
