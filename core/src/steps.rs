//! Counting steps, from a sensor that feels how the device is pulled about.
//!
//! Walking lifts the body and lets it drop, once with each step and always at about
//! the same pace. So what counts is a rhythm: a pull that swings above and below its
//! mean, again and again at even times. A knock or a turn of the hand has none.

/// So many even ones make it a walk. Then they are counted too.
const SURE: usize = 10;
/// Milliseconds from one step to the next: running, and strolling.
const QUICKEST: u32 = 270;
const SLOWEST: u32 = 1_250;
/// How fast the two means follow, in milliseconds: one for the swing, one for the weight.
const SWING: i64 = 45;
const WEIGHT: i64 = 900;

#[derive(Debug, Clone, Default)]
pub struct Steps {
    /// Time of the last reading. None at the start.
    last: Option<u32>,
    /// Means of the pull, times 256.
    swing: i64,
    weight: i64,
    /// How far the swing goes up and down of late, times 256.
    reach: i64,
    low: bool,
    /// The off before this one, to tell when the line was passed.
    off: i64,
    /// When the last ones were, the newest at the end. As many as aren't counted yet.
    beats: [u32; SURE],
    felt: usize,
    /// The usual time between two.
    pace: u32,
    walking: bool,
}

impl Steps {
    /// A reading: the time in milliseconds, and the pull along each side of the device
    /// in any unit, for it is measured by its own weight. Says how many steps to add.
    pub fn feel(&mut self, ms: u32, pull: [i16; 3]) -> u32 {
        let sum: u64 = pull.iter().map(|&n| (n as i64 * n as i64) as u64).sum();
        let now = (sum.isqrt() as i64) << 8;
        let Some(last) = self.last.replace(ms) else {
            (self.swing, self.weight) = (now, now);
            return 0;
        };
        let dt = ms.wrapping_sub(last) as i64;
        // The device slept, or was busy for long: begin again.
        if !(1..=400).contains(&dt) {
            *self = Self { last: Some(ms), swing: now, weight: now, ..Self::default() };
            return 0;
        }
        self.swing += (now - self.swing) * dt / (dt + SWING);
        self.weight += (now - self.weight) * dt / (dt + WEIGHT);
        let off = self.swing - self.weight;
        self.reach = off.abs().max(self.reach - self.reach * dt / 1_500);
        // Up through a line that lies higher the wilder it goes, but never in the noise.
        let line = (self.weight / 32).max(self.reach * 22 / 100);
        if off < -line / 2 {
            self.low = true;
        }
        // The readings are far apart, so say when between the two it was.
        let when = ms.wrapping_sub(((off - line).max(0) * dt / (off - self.off).max(1)).min(dt) as u32);
        self.off = off;
        if self.felt > 0 && ms.wrapping_sub(self.beats[SURE - 1]) > SLOWEST * 2 {
            (self.walking, self.felt) = (false, 0);
        }
        if !self.low || off < line {
            return 0;
        }
        self.low = false;
        self.beat(when)
    }

    fn beat(&mut self, ms: u32) -> u32 {
        let gap = ms.wrapping_sub(self.beats[SURE - 1]);
        // The second swing of one step.
        if self.felt > 0 && (gap < QUICKEST || self.walking && gap * 100 < self.pace * 60) {
            return 0;
        }
        self.beats.rotate_left(1);
        self.beats[SURE - 1] = ms;
        self.felt = (self.felt + 1).min(SURE);
        if self.walking {
            // One that wasn't felt is no reason to stop.
            let near = |n: u32| gap * 100 > self.pace * n * 60 && gap * 100 < self.pace * n * 145;
            if near(1) {
                self.pace = (self.pace * 7 + gap) / 8;
                return 1;
            }
            if near(2) {
                return 2;
            }
            // Out of step, as at a curb. It must find its rhythm again.
            (self.walking, self.felt) = (false, 1);
            return 0;
        }
        if self.felt < SURE || !self.even() {
            return 0;
        }
        self.walking = true;
        self.felt = 1;
        SURE as u32
    }

    /// Whether the last ones came at even times. Two at a time, for nobody's feet are quite
    /// the same.
    fn even(&mut self) -> bool {
        let b = &self.beats;
        let all = b[SURE - 1].wrapping_sub(b[0]);
        self.pace = all / (SURE as u32 - 1);
        let two = self.pace * 2;
        b.windows(3).all(|w| {
            let (l, r) = (w[1].wrapping_sub(w[0]), w[2].wrapping_sub(w[1]));
            (l + r).abs_diff(two) * 100 < two * 16 && l.max(r) * 10 < l.min(r) * 18 && l.max(r) <= SLOWEST
        })
    }

    /// They are walking just now.
    pub fn walking(&self) -> bool { self.walking }
}
