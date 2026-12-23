//! Cutting, simplifying and tracing shapes.

use atlas_core::canvas::P;

fn off(p: P, a: P, b: P) -> f64 {
    let (dx, dy) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
    let (px, py) = ((p.0 - a.0) as f64, (p.1 - a.1) as f64);
    let len = dx * dx + dy * dy;
    let t = if len > 0.0 { ((px * dx + py * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
    ((px - t * dx).powi(2) + (py - t * dy).powi(2)).sqrt()
}

/// Leave out points that are less than `slack` off the line (Douglas and Peucker's way).
pub fn simplify(points: &[P], slack: f64) -> Vec<P> {
    if points.len() < 3 || slack <= 0.0 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut todo = vec![(0, points.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        let far = (a + 1..b).map(|i| (off(points[i], points[a], points[b]), i)).fold((0.0, 0), |m, v| if v.0 > m.0 { v } else { m });
        if far.0 > slack {
            keep[far.1] = true;
            todo.push((a, far.1));
            todo.push((far.1, b));
        }
    }
    points.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// The same for a closed shape. Nothing if nothing is left of it.
pub fn simplify_ring(ring: &[P], slack: f64) -> Vec<P> {
    if ring.len() < 4 || slack <= 0.0 {
        return ring.to_vec();
    }
    let far = (0..ring.len()).max_by_key(|&i| dist2(ring[0], ring[i])).unwrap_or(0);
    let mut one = simplify(&ring[..=far], slack);
    let mut rest = ring[far..].to_vec();
    rest.push(ring[0]);
    let two = simplify(&rest, slack);
    one.pop();
    one.extend(&two[..two.len() - 1]);
    if one.len() < 3 { Vec::new() } else { one }
}

fn dist2(a: P, b: P) -> i64 { (a.0 as i64 - b.0 as i64).pow(2) + (a.1 as i64 - b.1 as i64).pow(2) }

/// Twice the area; positive when the ring goes clockwise on a map with `y` southwards.
pub fn area2(ring: &[P]) -> i64 {
    (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()])).map(|(a, b)| a.0 as i64 * b.1 as i64 - b.0 as i64 * a.1 as i64).sum()
}

/// Where a segment meets the line `x = at` (or `y = at`). The ends are put in order
/// first, so that both sides of a cut get the same point.
fn meet(a: P, b: P, vertical: bool, at: i32) -> P {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    let part = |p: i32, q: i32, r: i32, s: i32| p + ((q - p) as i64 * (at - r) as i64).div_euclid((s - r) as i64) as i32;
    if vertical { (at, part(a.1, b.1, a.0, b.0)) } else { (part(a.0, b.0, a.1, b.1), at) }
}

/// The part of a ring on one side of a line.
pub fn cut_ring(ring: &[P], vertical: bool, at: i32, below: bool) -> Vec<P> {
    let v = |p: P| if vertical { p.0 } else { p.1 };
    let inside = |p: P| if below { v(p) <= at } else { v(p) >= at };
    if ring.iter().all(|&p| inside(p)) {
        return ring.to_vec();
    }
    let mut out = Vec::new();
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        if inside(a) {
            out.push(a);
        }
        if inside(a) != inside(b) && v(a) != at && v(b) != at {
            out.push(meet(a, b, vertical, at));
        }
    }
    out.dedup();
    if out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
    if out.len() < 3 { Vec::new() } else { out }
}

/// The pieces of a line inside a box.
pub fn cut_line(points: &[P], min: P, max: P) -> Vec<Vec<P>> {
    let mut out: Vec<Vec<P>> = Vec::new();
    let mut open = false;
    for w in points.windows(2) {
        let (mut a, mut b) = (w[0], w[1]);
        let mut gone = false;
        for (vertical, at, below) in [(true, min.0, false), (true, max.0, true), (false, min.1, false), (false, max.1, true)] {
            let v = |p: P| if vertical { p.0 } else { p.1 };
            let inside = |p: P| if below { v(p) <= at } else { v(p) >= at };
            match (inside(a), inside(b)) {
                (false, false) => gone = true,
                (false, true) => a = meet(a, b, vertical, at),
                (true, false) => b = meet(a, b, vertical, at),
                _ => {}
            }
        }
        if gone || a == b {
            open = open && !gone;
            continue;
        }
        if !open || out.last().and_then(|l| l.last()) != Some(&a) {
            out.push(vec![a]);
        }
        if let Some(l) = out.last_mut() {
            l.push(b);
        }
        open = b == w[1];
    }
    out
}

/// Outlines of where `field` is above `level`, as closed rings of points in cells.
/// Around the edge everything counts as below.
pub fn contour(field: &[f32], cols: usize, rows: usize, level: f32) -> Vec<Vec<(f64, f64)>> {
    use std::collections::HashMap;
    let at = |c: i32, r: i32| {
        if c < 0 || r < 0 || c >= cols as i32 || r >= rows as i32 { level - 1.0 } else { field[r as usize * cols + c as usize] }
    };
    // A crossing lies on a side between two cells: (column, row, goes down).
    type Side = (i32, i32, bool);
    let mut next: HashMap<Side, Side> = HashMap::new();
    for r in -1..rows as i32 {
        for c in -1..cols as i32 {
            let v = [at(c, r), at(c + 1, r), at(c + 1, r + 1), at(c, r + 1)];
            let on = v.map(|v| v > level);
            let sides: [Side; 4] = [(c, r, false), (c + 1, r, true), (c, r + 1, false), (c, r, true)];
            let mut link = |a: usize, b: usize| {
                next.insert(sides[a], sides[b]);
            };
            // Land on the left when going from the first to the second.
            match on.iter().enumerate().fold(0, |m, (i, &o)| m | (o as u8) << i) {
                1 => link(0, 3),
                2 => link(1, 0),
                3 => link(1, 3),
                4 => link(2, 1),
                5 => {
                    link(0, 3);
                    link(2, 1);
                }
                6 => link(2, 0),
                7 => link(2, 3),
                8 => link(3, 2),
                9 => link(0, 2),
                10 => {
                    link(1, 0);
                    link(3, 2);
                }
                11 => link(1, 2),
                12 => link(3, 1),
                13 => link(0, 1),
                14 => link(3, 0),
                _ => {}
            }
        }
    }
    let place = |s: Side| {
        let (a, b) = (at(s.0, s.1), if s.2 { at(s.0, s.1 + 1) } else { at(s.0 + 1, s.1) });
        let t = ((level - a) / (b - a)).clamp(0.02, 0.98) as f64;
        if s.2 { (s.0 as f64, s.1 as f64 + t) } else { (s.0 as f64 + t, s.1 as f64) }
    };
    let mut keys: Vec<Side> = next.keys().copied().collect();
    keys.sort_unstable();
    let mut out = Vec::new();
    for k in keys {
        let mut ring = Vec::new();
        let mut at = k;
        while let Some(n) = next.remove(&at) {
            ring.push(place(at));
            at = n;
        }
        if ring.len() > 2 {
            out.push(ring);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_on_both_sides_make_the_whole() {
        let ring = vec![(0, 0), (100, 13), (90, 80), (40, 41), (3, 77)];
        let whole = area2(&ring).abs();
        for at in 1..99 {
            for v in [true, false] {
                let (a, b) = (cut_ring(&ring, v, at, true), cut_ring(&ring, v, at, false));
                let sum = area2(&a).abs() + area2(&b).abs();
                assert!((sum - whole).abs() < 300, "{at} {sum} {whole}");
            }
        }
    }

    #[test]
    fn a_line_in_and_out_gives_pieces() {
        let l = vec![(-10, 5), (5, 5), (5, 20), (8, 20), (8, 5), (30, 5)];
        let p = cut_line(&l, (0, 0), (10, 10));
        assert_eq!(p, vec![vec![(0, 5), (5, 5), (5, 10)], vec![(8, 10), (8, 5), (10, 5)]]);
    }

    #[test]
    fn contours_are_closed_and_turn_the_same_way() {
        let f: Vec<f32> = (0..400).map(|i| 6.0 - (((i % 20) as f32 - 9.5).hypot((i / 20) as f32 - 9.5))).collect();
        let c = contour(&f, 20, 20, 0.0);
        assert_eq!(c.len(), 1);
        let r: Vec<P> = c[0].iter().map(|p| ((p.0 * 100.0) as i32, (p.1 * 100.0) as i32)).collect();
        let a = area2(&r) as f64 / 20_000.0;
        assert!((a.abs() - 113.0).abs() < 4.0, "{a}");
    }
}
