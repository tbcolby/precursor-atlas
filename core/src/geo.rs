//! Where on the globe a point of the map is, and the other way round. `core` has no
//! logarithms, so the two that Mercator needs are reckoned here.

use crate::canvas::P;

/// Units in one degree of longitude: 2 to a metre at the equator.
pub const DEGREE: f64 = 2.0 * 111_319.490_793;
const PI: f64 = core::f64::consts::PI;
/// Mercator ends here, and so do maps.
const EDGE: f64 = 85.06;

/// The top left corner of a map: longitude, and latitude as Mercator stretches it, in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    pub west: f64,
    pub top: f64,
}

/// `x` is small here: a few at most.
fn exp(x: f64) -> f64 {
    let small = x / 1024.0;
    let mut e = 1.0 + small * (1.0 + small / 2.0 * (1.0 + small / 3.0 * (1.0 + small / 4.0)));
    for _ in 0..10 {
        e *= e;
    }
    e
}

fn sqrt(x: f64) -> f64 {
    let mut r = if x > 1.0 { x } else { 1.0 };
    for _ in 0..60 {
        r = (r + x / r) / 2.0;
    }
    r
}

fn atan(x: f64) -> f64 {
    // Half the angle, three times, until the series is quick.
    let mut t = x;
    for _ in 0..3 {
        t /= 1.0 + sqrt(1.0 + t * t);
    }
    let q = t * t;
    let sum = (0..12).rev().fold(0.0, |s, k| 1.0 / (2 * k + 1) as f64 - q * s);
    8.0 * t * sum
}

/// Latitude of a stretched one, in degrees.
fn latitude(y: f64) -> f64 { (2.0 * atan(exp(y / 180.0 * PI)) - PI / 2.0) * 180.0 / PI }

fn stretched(lat: f64) -> f64 {
    let (mut lo, mut hi) = (-181.0, 181.0);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if latitude(mid) < lat { lo = mid } else { hi = mid }
    }
    (lo + hi) / 2.0
}

fn round(v: f64) -> f64 { if v < 0.0 { v - 0.5 } else { v + 0.5 } }

impl Corner {
    /// Millionths of a degree north and east.
    pub fn globe(&self, p: P) -> (i32, i32) {
        let (lat, lon) = (latitude(self.top - p.1 as f64 / DEGREE), self.west + p.0 as f64 / DEGREE);
        (round(lat * 1e6) as i32, round(lon * 1e6) as i32)
    }

    pub fn place(&self, (lat, lon): (i32, i32)) -> P {
        let lat = (lat as f64 / 1e6).clamp(-EDGE, EDGE);
        (round((lon as f64 / 1e6 - self.west) * DEGREE) as i32, round((self.top - stretched(lat)) * DEGREE) as i32)
    }

    pub fn makes_sense(&self) -> bool { self.west.is_finite() && self.top.is_finite() && self.west.abs() <= 180.0 && self.top.abs() <= 181.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_good_as_the_library() {
        for i in -400..=400 {
            let x = i as f64 / 100.0;
            assert!((exp(x) / x.exp() - 1.0).abs() < 1e-11, "{x}");
            assert!((atan(x.exp()) - x.exp().atan()).abs() < 1e-12, "{x}");
        }
        for i in -85..=85 {
            let lat = i as f64 + 0.123_456;
            let y = (std::f64::consts::FRAC_PI_4 + lat.to_radians() / 2.0).tan().ln().to_degrees();
            assert!((stretched(lat) - y).abs() < 1e-9 && (latitude(y) - lat).abs() < 1e-9, "{lat}");
        }
    }

    #[test]
    fn there_and_back() {
        let c = Corner { west: -39.7, top: 51.3 };
        for p in [(0, 0), (1, 1), (20_000, 35_000), (-500, 7), (1 << 24, 1 << 24)] {
            let q = c.place(c.globe(p));
            // A millionth of a degree is a fifth of a unit.
            assert!((p.0 - q.0).abs() <= 1 && (p.1 - q.1).abs() <= 1, "{p:?} {q:?}");
        }
        assert_eq!(c.place((i32::MIN, i32::MAX)).1, c.place((-90_000_000, 90_000_000)).1);
    }
}
