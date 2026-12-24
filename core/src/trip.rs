//! Ways with several stops: put in the best order, walked in one go; and round walks
//! of a length one likes.

use alloc::vec::Vec;

use crate::canvas::{distance, P};
use crate::format::{Mode, Road};
use crate::map::Map;
use crate::route::{self, junction, nearest, Edge, Route, Spot, Step, Turn};

/// Stops of one trip, the start and the end included.
pub const MOST_STOPS: usize = 10;
/// How far to look for a street to set out from: 4 km on the island.
pub const REACH: i32 = 1 << 13;

pub fn may(mode: Mode) -> impl Fn(&Edge) -> bool { move |e| e.open_to(mode, false) || e.open_to(mode, true) }

/// Where a place touches the network.
pub fn spot(map: &mut Map, p: P, mode: Mode) -> Option<Spot> { nearest(map, p, REACH, may(mode)) }

/// What a trip does after its last stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Stays where it is best to end.
    Anywhere,
    /// Goes back to where it began.
    Home,
}

/// The cheapest order in which to see all, beginning with the first. Every order is
/// weighed, though not one by one. `cost[a][b]` may differ from `cost[b][a]`;
/// `u32::MAX` is no way. `None` if they can't all be reached.
pub fn best_order(cost: &[Vec<u32>], end: End) -> Option<(u32, Vec<usize>)> {
    let n = cost.len();
    if !(2..=MOST_STOPS + 1).contains(&n) {
        return (n == 1).then(|| (0, alloc::vec![0]));
    }
    let rest = n - 1;
    let full = 1usize << rest;
    // The least cost of having seen a set and standing at one of it, and where from.
    let mut best = alloc::vec![(u32::MAX, 0u8); full * rest];
    for k in 0..rest {
        best[(1 << k) * rest + k] = (cost[0][k + 1], 0);
    }
    for set in 1..full {
        for at in (0..rest).filter(|k| set & 1 << k != 0) {
            let (so_far, _) = best[set * rest + at];
            if so_far == u32::MAX {
                continue;
            }
            for next in (0..rest).filter(|k| set & 1 << k == 0) {
                let c = so_far.saturating_add(cost[at + 1][next + 1]);
                let b = &mut best[(set | 1 << next) * rest + next];
                if c < b.0 {
                    *b = (c, at as u8);
                }
            }
        }
    }
    let whole = |k: usize| {
        let c = best[(full - 1) * rest + k].0;
        if end == End::Home { c.saturating_add(cost[k + 1][0]) } else { c }
    };
    let last = (0..rest).min_by_key(|&k| whole(k))?;
    let total = whole(last);
    if total == u32::MAX {
        return None;
    }
    let (mut set, mut at) = (full - 1, last);
    let mut order = Vec::with_capacity(n);
    while set != 0 {
        order.push(at + 1);
        let from = best[set * rest + at].1 as usize;
        set &= !(1 << at);
        at = from;
    }
    order.push(0);
    order.reverse();
    Some((total, order))
}

/// The best order of these places, as their numbers. `Err`: the first that can't be
/// reached, or that can't be left again.
pub fn order(map: &mut Map, places: &[P], mode: Mode, end: End) -> Result<Vec<usize>, usize> {
    let mut spots = Vec::new();
    for (i, p) in places.iter().enumerate() {
        spots.push(spot(map, *p, mode).ok_or(i)?);
    }
    let cost = route::costs(map, &spots, mode).ok_or(0usize)?;
    best_order(&cost, end).map(|b| b.1).ok_or_else(|| (1..cost.len()).find(|&i| cost[0][i] == u32::MAX || (1..cost.len()).all(|k| k == i || cost[i][k] == u32::MAX)).unwrap_or(1))
}

/// A way through all of these, one after another, and where on it each part ends.
/// `stop` says of each whether one stops there; the others only say which way.
/// `Err`: the part that doesn't work.
pub fn through(map: &mut Map, spots: &[(Spot, bool)], mode: Mode) -> Result<(Route, Vec<u32>), usize> { through_known(map, spots, mode, Vec::new()) }

/// The same, with the parts that somebody knows already.
fn through_known(map: &mut Map, spots: &[(Spot, bool)], mode: Mode, known: Vec<Option<Route>>) -> Result<(Route, Vec<u32>), usize> {
    let mut known = known.into_iter();
    let mut all: Option<Route> = None;
    let mut stretch: Option<Route> = None;
    let mut ends = Vec::new();
    let mut stops = 0;
    for (i, w) in spots.windows(2).enumerate() {
        let part = known.next().flatten().or_else(|| route::way(map, &w[0].0, &w[1].0, mode)).ok_or(i)?;
        match &mut stretch {
            None => stretch = Some(part),
            Some(r) => join(r, part, None),
        }
        let last = |r: &Option<Route>| r.as_ref().map_or(0, |r| r.line.len() as u32 - 1);
        ends.push(last(&all) + last(&stretch));
        if !w[1].1 && i + 2 < spots.len() {
            continue;
        }
        let Some(mut done) = stretch.take() else { continue };
        route::calm(&mut done);
        match &mut all {
            None => all = Some(done),
            Some(r) => {
                join(r, done, Some(stops));
                stops += 1;
            }
        }
    }
    all.map(|r| (r, ends)).ok_or(0)
}

/// Put `b` behind `a`, with a stop between them, or without one.
fn join(a: &mut Route, b: Route, stop: Option<u8>) {
    let same = a.line.last() == b.line.first();
    let shift = a.line.len() as u32 - same as u32;
    let mut end = a.steps.pop();
    let mut next = b.steps.into_iter().map(|s| Step { mark: s.mark + shift, ..s }).collect::<Vec<_>>();
    match (stop, &mut end, next.first_mut()) {
        (Some(n), Some(e), _) => {
            e.turn = Turn::Stop(n);
            a.steps.extend(end);
        }
        // One part ends where the other begins: that is a corner like any other.
        (None, Some(e), Some(first)) if matches!(first.turn, Turn::Start(_)) => {
            first.turn = route::turn(e.came, first.came);
            first.came = e.came;
            let going_on = a.steps.last_mut().filter(|s| first.turn == Turn::Straight && s.name == first.name && s.road == first.road);
            if let Some(s) = going_on {
                s.length += next.remove(0).length;
            }
        }
        // A part of no length says nothing.
        (None, Some(_), Some(_)) => {}
        _ => a.steps.extend(end),
    }
    // To the dot: doubling a long way takes room it hasn't got.
    a.line.reserve_exact(b.line.len());
    a.edges.reserve_exact(b.edges.len());
    a.steps.append(&mut next);
    a.line.extend(b.line.into_iter().skip(same as usize));
    a.edges.extend(b.edges);
    a.cost = a.cost.saturating_add(b.cost);
    a.length += b.length;
    a.looked += b.looked;
}

/// A round walk that was found.
pub struct Round {
    pub by: Vec<P>,
    pub route: Route,
    pub ends: Vec<u32>,
    /// Of a thousand parts of it, how many one walks twice.
    pub twice: u32,
}

/// Directions to try, far from each other first.
const TRIES: usize = 8;
/// So far from the length asked for is still that length: a seventh.
fn near_enough(have: u32, want: u32) -> bool { have.abs_diff(want) * 7 <= want }

/// A walk of about `want` decimetres that comes back to where it began, by streets
/// one hasn't seen as far as there are any. `turn` counts through different ones.
/// Gives which one it took. One of exactly `not` decimetres is the one there is already.
pub fn round(map: &mut Map, at: P, mode: Mode, want: u32, turn: usize, not: u32) -> Option<(usize, Round)> {
    let start = spot(map, at, mode)?;
    let mut best: Option<(u32, usize, Round)> = None;
    // Decimeters in so many tenths of a second. The last walk says it better.
    let mut pace = if mode == Mode::Foot { (13, 10) } else { (45, 10) };
    for k in turn..turn + TRIES {
        let Some(r) = one_round(map, &start, mode, want, k, &mut pace).filter(|r| r.route.length != not) else { continue };
        let off = (r.route.length.abs_diff(want) as u64 * 1000 / want as u64) as u32;
        let good = near_enough(r.route.length, want) && r.twice < 250;
        let score = off * 2 + r.twice;
        if best.as_ref().is_none_or(|b| score < b.0) {
            best = Some((score, k, r));
        }
        if good {
            break;
        }
    }
    // Too short or too long by half isn't what was asked for, nor is there and back again.
    best.filter(|b| b.2.twice < 700 && b.2.route.length.abs_diff(want) * 2 <= want).map(|b| (b.1, b.2))
}

/// The eight directions in an order that jumps about, then the same between them.
fn direction(k: usize) -> (i64, i64) {
    const RING: [(i64, i64); 16] = [(0, -100), (38, -92), (71, -71), (92, -38), (100, 0), (92, 38), (71, 71), (38, 92), (0, 100), (-38, 92), (-71, 71), (-92, 38), (-100, 0), (-92, -38), (-71, -71), (-38, -92)];
    RING[(k * 6 + k / 8) % 16]
}

fn one_round(map: &mut Map, start: &Spot, mode: Mode, want: u32, k: usize, pace: &mut (u64, u64)) -> Option<Round> {
    // Two places out there make a triangle with the start, each side two thirds of
    // what the streets make of it.
    let scale = map.header.units(1000, start.at.1) as i64;
    let mut far = want as i64 * scale / 10_000 * 10 / 36;
    let (dx, dy) = direction(k);
    let bigger = |far: i64, length: u32| (far * (want as i64 * 100 / length.max(1) as i64).clamp(50, 180) / 100).max(20);
    let mut found: Option<Round> = None;
    for _ in 0..3 {
        let mut spots: Vec<(Spot, bool)> = Vec::new();
        // How far that is, going by the time it takes: that is quickly asked. All the
        // streets of a way are not.
        for turn in 0..4 {
            // Thirty degrees to one side and to the other.
            let to = |s: i64| (start.at.0 + ((dx * 87 - s * dy * 50) * far / 10_000) as i32, start.at.1 + ((dy * 87 + s * dx * 50) * far / 10_000) as i32);
            spots = alloc::vec![(*start, false)];
            for s in [-1, 1] {
                spots.extend(corner(map, to(s), mode).map(|c| (c, false)));
            }
            spots.push((*start, false));
            if spots.len() < 3 {
                return found;
            }
            let time: Option<u64> = spots.windows(2).map(|w| route::cost(map, &w[0].0, &w[1].0, mode).map(|c| c as u64)).sum();
            let about = (time? * pace.0 / pace.1).min(u32::MAX as u64) as u32;
            if near_enough(about, want) || about == 0 || turn == 3 {
                break;
            }
            far = bigger(far, about);
        }
        let known = untwine(map, &mut spots, mode);
        let Ok((route, ends)) = through_known(map, &spots, mode, known) else { break };
        // Nobody who wants a walk wants a boat.
        if route.steps.iter().any(|s| s.road == Road::Ferry) {
            break;
        }
        let length = route.length;
        let by = spots[1..spots.len() - 1].iter().map(|s| s.0.at).collect();
        let r = Round { by, twice: twice(map, &route), route, ends };
        let off = |r: &Round| r.route.length.abs_diff(want);
        if length > 0 && r.route.cost > 0 {
            *pace = (length as u64, r.route.cost as u64);
        }
        if length > 0 && found.as_ref().is_none_or(|f| off(&r) < off(f)) {
            found = Some(r);
        }
        if near_enough(length, want) || length == 0 {
            break;
        }
        far = bigger(far, length);
    }
    found
}

/// The crossing nearest to `p` that isn't the end of a dead end.
fn corner(map: &mut Map, p: P, mode: Mode) -> Option<Spot> {
    let s = nearest(map, p, REACH, |e| e.road != Road::Ferry && may(mode)(e))?;
    let e = route::edge(map, s.edge)?;
    let mut ends = [(s.along, 0usize, 0u32), (e.length.saturating_sub(s.along), 1, e.length)];
    ends.sort_unstable();
    for (_, end, along) in ends {
        let j = junction(map, e.ends[end])?;
        if j.arms.len() > 2 {
            return Some(Spot { edge: s.edge, along, at: j.at, off: s.off });
        }
    }
    Some(s)
}

/// Out to a place and back the same way is no use on a round: go only as far as where
/// the two ways part.
fn untwine(map: &mut Map, spots: &mut [(Spot, bool)], mode: Mode) -> Vec<Option<Route>> {
    let mut ways: Vec<Option<Route>> = alloc::vec![None; spots.len() - 1];
    for i in 1..spots.len() - 1 {
        for k in [i - 1, i] {
            if ways[k].is_none() {
                ways[k] = route::way(map, &spots[k].0, &spots[k + 1].0, mode);
            }
        }
        let (Some(a), Some(b)) = (&ways[i - 1], &ways[i]) else { continue };
        // The first and the last edge may be there with no length.
        let mut to: Vec<u32> = a.edges.clone();
        let mut from: Vec<u32> = b.edges.iter().rev().copied().collect();
        to.dedup();
        from.dedup();
        let mut last = None;
        while to.last().is_some() && to.last() == from.last() {
            last = to.pop();
            from.pop();
        }
        let (Some(spur), Some(before)) = (last, to.last()) else { continue };
        let (Some(s), Some(e)) = (route::edge(map, spur), route::edge(map, *before)) else { continue };
        if let Some(end) = [0, 1].into_iter().find(|&k| e.ends.contains(&s.ends[k])) {
            let at = s.points[if end == 0 { 0 } else { s.points.len() - 1 }];
            spots[i].0 = Spot { edge: s.id, along: if end == 0 { 0 } else { s.length }, at, off: 0 };
            (ways[i - 1], ways[i]) = (None, None);
        }
    }
    ways
}

/// How much of it is walked a second time, in thousandths.
pub fn twice(map: &mut Map, r: &Route) -> u32 {
    let mut all = r.edges.clone();
    // Where two parts meet, an edge is there twice without being walked twice.
    all.dedup();
    all.sort_unstable();
    let again: u64 = all.windows(2).filter(|w| w[0] == w[1]).filter_map(|w| route::edge(map, w[0])).map(|e| e.length as u64).sum();
    (again * 1000 / r.length.max(1) as u64) as u32
}

/// Places along a line that make the streets follow it, or `None` if they don't:
/// some of it leads where this map has no street.
pub fn follow(map: &mut Map, line: &[P], mode: Mode) -> Option<(Vec<P>, Route, Vec<u32>)> {
    let long: i64 = line.windows(2).map(|w| distance(w[0], w[1])).sum();
    let wide = map.header.units(25, line.first()?.1) as i64;
    for parts in [6i64, 14, 30] {
        let step = (long / parts).max(4 * wide);
        let mut spots = Vec::new();
        let (mut done, mut next) = (0, 0);
        for (i, p) in line.iter().enumerate() {
            if i > 0 {
                done += distance(line[i - 1], *p);
            }
            if done >= next || i + 1 == line.len() {
                let s = nearest(map, *p, wide as i32 * 2, may(mode))?;
                spots.push((s, false));
                next = done + step;
            }
        }
        if spots.len() < 2 {
            return None;
        }
        let Ok((route, ends)) = through(map, &spots, mode) else { continue };
        let units: i64 = route.line.windows(2).map(|w| distance(w[0], w[1])).sum();
        let close = |p: P, to: &[P]| to.windows(2).map(|w| off(p, w[0], w[1])).min().unwrap_or(i64::MAX) <= wide * 2;
        if (units - long).abs() * 12 <= long && route.line.iter().all(|p| close(*p, line)) && line.iter().all(|p| close(*p, &route.line)) {
            let by = spots[1..spots.len() - 1].iter().map(|s| s.0.at).collect();
            return Some((by, route, ends));
        }
    }
    None
}

/// Units from a point to a piece of a line.
fn off(p: P, a: P, b: P) -> i64 {
    let (dx, dy) = (b.0 as i64 - a.0 as i64, b.1 as i64 - a.1 as i64);
    let long = dx * dx + dy * dy;
    let t = ((p.0 as i64 - a.0 as i64) * dx + (p.1 as i64 - a.1 as i64) * dy).clamp(0, long);
    distance(p, if long == 0 { a } else { ((a.0 as i64 + dx * t / long) as i32, (a.1 as i64 + dy * t / long) as i32) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against every order there is.
    #[test]
    fn no_order_is_better() {
        let mut seed = 3u64;
        let mut roll = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) % n) as u32
        };
        fn all(left: &mut Vec<usize>, at: usize, sum: u32, cost: &[Vec<u32>], end: End, best: &mut u32) {
            if left.is_empty() {
                *best = (*best).min(if end == End::Home { sum.saturating_add(cost[at][0]) } else { sum });
            }
            for i in 0..left.len() {
                let n = left.swap_remove(i);
                all(left, n, sum.saturating_add(cost[at][n]), cost, end, best);
                left.push(n);
                let k = left.len() - 1;
                left.swap(i, k);
            }
        }
        for round in 0..300 {
            let n = 2 + round % 6;
            let cost: Vec<Vec<u32>> = (0..n).map(|a| (0..n).map(|b| if a == b { 0 } else if roll(8) == 0 { u32::MAX } else { roll(1000) }).collect()).collect();
            for end in [End::Anywhere, End::Home] {
                let mut best = u32::MAX;
                all(&mut (1..n).collect(), 0, 0, &cost, end, &mut best);
                match best_order(&cost, end) {
                    None => assert_eq!(best, u32::MAX),
                    Some((c, order)) => {
                        assert_eq!(c, best);
                        let mut sorted = order.clone();
                        sorted.sort_unstable();
                        assert!(order[0] == 0 && sorted == (0..n).collect::<Vec<_>>());
                        let mut sum: u32 = order.windows(2).map(|w| cost[w[0]][w[1]]).sum();
                        sum += if end == End::Home { cost[order[n - 1]][0] } else { 0 };
                        assert_eq!(sum, best);
                    }
                }
            }
        }
        let big: Vec<Vec<u32>> = (0..11).map(|a: i32| (0..11).map(|b: i32| (a - b).unsigned_abs()).collect()).collect();
        assert_eq!(best_order(&big, End::Anywhere).unwrap().0, 10);
    }

    #[test]
    fn directions_differ() {
        let mut all: Vec<_> = (0..16).map(direction).collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 16);
    }
}
