//! The step counter against made-up walks, and against what isn't one. No recording of
//! a real device was at hand.

use atlas_core::steps::Steps;

struct Dice(u64);

impl Dice {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as f64 / (1u64 << 31) as f64
    }
    fn from(&mut self, a: f64, b: f64) -> f64 { a + (b - a) * self.unit() }
    /// About a bell.
    fn noise(&mut self) -> f64 { (0..6).map(|_| self.unit() - 0.5).sum::<f64>() * 1.4 }
}

/// Feeds `pull(seconds)`, in parts of the weight, as a sensor that is asked about 20 times a
/// second and lies askew in the hand.
fn count(d: &mut Dice, seconds: f64, noise: f64, mut pull: impl FnMut(&mut Dice, f64) -> [f64; 3]) -> u32 {
    let (mut s, mut t, mut n) = (Steps::default(), 0.0, 0);
    let (tilt, turn, scale) = (d.from(0.0, 1.5), d.from(0.0, 6.2), [16384.0, 8192.0, 4096.0][(d.unit() * 3.0) as usize]);
    while t < seconds {
        let a = pull(d, t);
        let tilt = tilt + 0.2 * (t * 0.3).sin();
        let b = [a[0], a[1] * tilt.cos() - a[2] * tilt.sin(), a[1] * tilt.sin() + a[2] * tilt.cos()];
        let c = [b[0] * turn.cos() - b[1] * turn.sin(), b[0] * turn.sin() + b[1] * turn.cos(), b[2]];
        n += s.feel((t * 1000.0) as u32 + 77, c.map(|v| ((v + d.noise() * noise) * scale).clamp(-32768.0, 32767.0) as i16));
        t += if d.unit() < 0.01 { 0.18 } else { d.from(0.035, 0.06) };
    }
    n
}

/// Someone who walks `rate` steps a second, one foot a little heavier than the other.
struct Walker {
    rate: f64,
    lift: f64,
    lame: f64,
    second: f64,
    phase: f64,
}

impl Walker {
    fn some(d: &mut Dice) -> Self { Self { rate: d.from(1.3, 2.4), lift: d.from(0.12, 0.35), lame: d.from(0.0, 0.25), second: d.from(0.0, 0.4), phase: d.from(0.0, 6.0) } }

    /// `at` in steps.
    fn pull(&self, at: f64) -> [f64; 3] {
        let w = core::f64::consts::TAU * at;
        [0.05 * (w / 2.0).sin(), self.lift * 0.4 * (w + 1.0).sin(), 1.0 + self.lift * (w.cos() + self.second * (2.0 * w + self.phase).cos() + self.lame * (w / 2.0).cos())]
    }
}

#[test]
fn walks_are_counted() {
    let mut d = Dice(5);
    let (mut off, mut worst) = (0.0, 0.0f64);
    for i in 0..400 {
        let w = Walker::some(&mut d);
        // Nobody keeps time like a clock.
        let sway = d.from(0.0, 0.06);
        let n = count(&mut d, 180.0, 0.02, |_, t| w.pull(w.rate * t + sway * w.rate * (t * 0.7).sin()));
        let far = (n as f64 / (w.rate * 180.0) - 1.0).abs();
        assert!(far < 0.05, "walk {i}: {n} of {}, {:.2} a second, {:.2} high, {:.2} lame, {:.2} {:.2}", w.rate * 180.0, w.rate, w.lift, w.lame, w.second, w.phase);
        off += far;
        worst = worst.max(far);
    }
    println!("off by {:.2}% on average, {:.1}% at worst", off / 4.0, worst * 100.0);
    assert!(off / 400.0 < 0.02);
}

#[test]
fn stops_on_the_way() {
    let mut d = Dice(9);
    for i in 0..100 {
        let w = Walker::some(&mut d);
        // 40 seconds of walking, 15 of waiting at a light, four times.
        let n = count(&mut d, 220.0, 0.02, |_, t| if t % 55.0 < 40.0 { w.pull(w.rate * t) } else { [0.0, 0.0, 1.0] });
        let is = w.rate * 160.0;
        assert!((n as f64 / is - 1.0).abs() < 0.12, "walk {i}: {n} of {is}, {:.2} a second", w.rate);
    }
}

#[test]
fn what_is_no_walk() {
    let (mut d, mut cars) = (Dice(3), 0);
    for i in 0..60 {
        let n = count(&mut d, 300.0, 0.02, |_, _| [0.0, 0.0, 1.0]);
        assert_eq!(n, 0, "lying still, {i}");
        // Typing: knocks at any time.
        let mut knock = (0.0, 0.0);
        let n = count(&mut d, 300.0, 0.02, |d, t| {
            if t > knock.0 {
                knock = (t + d.from(0.12, 1.2), d.from(-0.3, 0.3));
            }
            let since = knock.0 - t;
            [0.0, 0.0, 1.0 + if since < 0.08 { knock.1 } else { 0.0 }]
        });
        assert!(n < 25, "typing, {i}: {n}");
        // Turned over and back in the hand.
        let n = count(&mut d, 300.0, 0.02, |_, t| { let a = 1.4 * (t * 0.9).sin(); [a.sin(), 0.0, a.cos()] });
        assert_eq!(n, 0, "in the hand, {i}");
        // A car: much shaking, and nothing even about it.
        let mut hum = [0.0; 3];
        let n = count(&mut d, 300.0, 0.02, |d, _| {
            for h in &mut hum {
                *h = *h * 0.7 + d.noise() * 0.05;
            }
            [hum[0], hum[1], 1.0 + hum[2]]
        });
        assert!(n < 120, "in a car, {i}: {n}");
        cars += n;
    }
    println!("{:.1} steps in a minute of shaking", cars as f64 / 300.0);
    assert!(cars < 300);
}

#[test]
fn odd_readings() {
    let mut s = Steps::default();
    for (ms, pull) in [(0, [0; 3]), (0, [0; 3]), (50, [i16::MIN; 3]), (u32::MAX, [i16::MAX; 3]), (20, [0; 3]), (70, [1, 0, 0]), (3, [9; 3])] {
        assert_eq!(s.feel(ms, pull), 0);
    }
    // The clock goes round after 49 days, in the middle of a walk.
    let w = Walker { rate: 2.0, lift: 0.25, lame: 0.0, second: 0.0, phase: 0.0 };
    let n: u32 = (0..1200u32).map(|i| s.feel((u32::MAX - 30_000).wrapping_add(i * 50), w.pull(2.0 * i as f64 * 0.05).map(|v| (v * 16384.0) as i16))).sum();
    assert!((115..=121).contains(&n), "{n}");
}
