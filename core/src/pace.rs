//! How long a copy still takes, from how it has gone so far. Before there is enough to
//! go by it says nothing.

use crate::shelf::PIECE;

/// A pause longer than this is somebody thinking about a question, not storage at work.
const LONGEST: u64 = 20_000;
/// So much must have gone through before it says anything.
const ENOUGH: u64 = 256 << 10;
/// No single step is larger. A larger one was there already.
const STEP: u32 = 64 << 10;

#[derive(Debug, Clone, Default)]
pub struct Pace {
    /// Bytes done and the clock in milliseconds, at the last step.
    last: Option<(u32, u64)>,
    /// Bytes that went through, and the time they took.
    bytes: u64,
    time: u64,
    /// Time in which none did, for making room and putting away, and how many pieces that was for.
    pauses: u64,
    pieces: u64,
}

impl Pace {
    /// At `ms` on a clock, `done` bytes of `of` are over. Seconds that are left, if they can be told.
    pub fn step(&mut self, done: u32, of: u32, ms: u64) -> Option<u32> {
        if let Some((d, t)) = self.last.filter(|l| l.0 <= done && l.1 <= ms) {
            let (more, took) = (done - d, (ms - t).min(LONGEST));
            match more {
                0 => self.pauses += took,
                1..=STEP => {
                    // The first bytes of a piece.
                    self.pieces += (d % PIECE == 0) as u64;
                    self.bytes += more as u64;
                    self.time += took;
                }
                _ => {}
            }
        }
        self.last = Some((done, ms));
        if self.bytes < ENOUGH {
            return None;
        }
        let left = of.saturating_sub(done) as u64;
        // Pieces that are still to begin.
        let begin = (of.div_ceil(PIECE) as u64).saturating_sub(done.div_ceil(PIECE) as u64);
        let ms = left * self.time / self.bytes + begin * self.pauses / self.pieces.max(1);
        Some((ms / 1000).min(u32::MAX as u64) as u32)
    }
}

/// "About 3 min left".
pub fn words(left: Option<u32>) -> alloc::string::String {
    match left {
        None => "Working out how long it takes".into(),
        Some(0..=9) => "A few seconds left".into(),
        Some(s @ 10..=54) => alloc::format!("About {} seconds left", (s + 5) / 10 * 10),
        Some(s @ 55..=89) => alloc::format!("About {} minute left", (s + 30) / 60),
        Some(s) => alloc::format!("About {} minutes left", (s + 30) / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Storage as it was seen in the emulator: 8 seconds to make room for a piece, 20 to
    /// write it, 1 to put it away.
    fn copy(of: u32, had: u32, ask: bool) -> alloc::vec::Vec<(u64, Option<u32>)> {
        let (mut p, mut ms, mut out) = (Pace::default(), 5_000, alloc::vec::Vec::new());
        let mut at = 0;
        while at < of {
            let end = (at + PIECE).min(of);
            p.step(at, of, ms);
            if at >= had {
                ms += 8_000 + if ask && at == 2 * PIECE { 90_000 } else { 0 };
                p.step(at, of, ms);
                while at < end {
                    let n = (32 << 10).min(end - at);
                    ms += 20_000 * n as u64 / PIECE as u64;
                    at += n;
                    out.push((ms, p.step(at, of, ms)));
                }
                ms += 1_000;
            }
            at = end;
        }
        out
    }

    #[test]
    fn it_says_what_comes_true() {
        for (of, had, ask) in [(5 << 20, 0, false), (20 << 20, 0, false), (20 << 20, 9 << 20, false), (5_200_000, 0, true), (700_000, 0, false)] {
            let all = copy(of, had, ask);
            let end = all[all.len() - 1].0;
            assert!(all[0].1.is_none(), "nothing to go by yet");
            for (ms, said) in all.iter().filter(|a| !ask || a.0 > 200_000) {
                let Some(said) = said else { continue };
                let real = (end - ms) / 1000;
                assert!((*said as u64).abs_diff(real) <= 6 + real / 5, "said {said}, was {real}, of {of}");
            }
        }
    }

    #[test]
    fn nonsense_is_survived() {
        let mut p = Pace::default();
        for (d, of, ms) in [(0, 0, 0), (u32::MAX, 5, 9), (3, u32::MAX, 2), (60_000, 1 << 20, u64::MAX), (0, 0, 0)] {
            (0..9).for_each(|_| _ = p.step(d, of, ms));
        }
        assert_eq!([words(Some(3)), words(Some(38)), words(Some(60)), words(Some(100)), words(Some(170))], ["A few seconds left", "About 40 seconds left", "About 1 minute left", "About 2 minutes left", "About 3 minutes left"]);
    }
}
