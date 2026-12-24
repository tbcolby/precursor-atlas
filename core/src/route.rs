//! Finds the way: the nearest street, the best way between two places, and what
//! to say at each corner.
//!
//! The file holds shortcuts worked out beforehand (see `bake/src/graph.rs`), so a
//! search climbs from both ends towards the important crossings and meets near the
//! top. It reads a few hundred crossings, not all of them, and the answer is the
//! same as that of the plain search over everything.

use alloc::collections::{BTreeMap, BinaryHeap};
use alloc::vec::Vec;
use core::cmp::Reverse;

use crate::canvas::{distance, P};
use crate::format::{Mode, Road, EDGES, GRAPH, GRID, JUNCTIONS, ROUNDABOUT};
use crate::map::Map;
use crate::stream::Stream;

/// Streets are found through squares of `1 << SQUARE` units.
pub const SQUARE: u8 = 10;
/// Crossings a search may touch. A whole island takes a few hundred.
const MOST: usize = 12_000;

#[derive(Debug, Clone)]
pub struct Edge {
    pub id: u32,
    /// The crossings at its two ends.
    pub ends: [u32; 2],
    pub road: Road,
    /// `Mode::bit` of all who may use it.
    pub access: u8,
    pub bits: u8,
    /// Decimetres.
    pub length: u32,
    pub name: Option<u32>,
    pub points: Vec<P>,
}

/// A road at a crossing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arm {
    pub edge: u32,
    /// It ends here; else it begins here.
    pub end: bool,
}

/// A crossing as it is for those who come by `edge`.
#[derive(Debug, Clone)]
struct Double {
    mode: u8,
    edge: u32,
    node: u32,
    closed: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct Junction {
    pub id: u32,
    pub at: P,
    nodes: [u32; 3],
    pub arms: Vec<Arm>,
    doubles: Vec<Double>,
}

/// A place on a street.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spot {
    pub edge: u32,
    /// Decimetres from the beginning of the edge.
    pub along: u32,
    pub at: P,
    /// Units from the place that was asked for.
    pub off: u32,
}

/// How many bytes a reference has in this file.
fn wide(map: &mut Map) -> usize { map.get::<1>(JUNCTIONS, 0).map_or(3, |b| b[0].clamp(3, 4) as usize) }

pub fn edge(map: &mut Map, id: u32) -> Option<Edge> {
    let w = wide(map);
    let mut s = Stream::new(map, EDGES, id);
    let ends = [s.fixed(w)?, s.fixed(w)?];
    let (class, bits, length, name, n) = (s.u8()?, s.u8()?, s.var()?, s.var()?, s.var()?);
    if !(2..=5000).contains(&n) {
        return None;
    }
    let mut at = (s.i32()?, s.i32()?);
    let mut points = Vec::with_capacity(n as usize);
    points.push(at);
    for _ in 1..n {
        at = (at.0.wrapping_add(s.zig()?), at.1.wrapping_add(s.zig()?));
        points.push(at);
    }
    // Far beyond any map: damage, and too large to reckon with.
    if points.iter().any(|p| p.0.unsigned_abs().max(p.1.unsigned_abs()) > 1 << 29) {
        return None;
    }
    Some(Edge { id, ends, road: Road::from(class & 15), access: class >> 4, bits, length: length.max(1), name: name.checked_sub(1), points })
}

pub fn junction(map: &mut Map, id: u32) -> Option<Junction> {
    let w = wide(map);
    let end = 1u32 << (8 * w - 1);
    let mut s = Stream::new(map, JUNCTIONS, id);
    let at = (s.i32()?, s.i32()?);
    let nodes = [s.fixed(w)?, s.fixed(w)?, s.fixed(w)?];
    let n = s.u8()?;
    let mut arms = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let e = s.fixed(w)?;
        arms.push(Arm { edge: e & !end, end: e & end != 0 });
    }
    let n = s.u8()?;
    let mut doubles = Vec::new();
    for _ in 0..n {
        let (mode, edge, node, n) = (s.u8()?, s.fixed(w)?, s.fixed(w)?, s.u8()?);
        let closed = (0..n).map(|_| s.fixed(w)).collect::<Option<Vec<u32>>>()?;
        doubles.push(Double { mode, edge, node, closed });
    }
    Some(Junction { id, at, nodes, arms, doubles })
}

impl Junction {
    /// Where one is in the network after coming by `edge`.
    fn arriving(&self, mode: Mode, edge: u32) -> u32 {
        self.doubles.iter().find(|d| d.mode == mode as u8 && d.edge == edge).map_or(self.nodes[mode as usize], |d| d.node)
    }

    /// All the ways of being here from which `edge` may be taken.
    fn leaving(&self, mode: Mode, edge: u32) -> impl Iterator<Item = u32> + '_ {
        let doubles = self.doubles.iter().filter(move |d| d.mode == mode as u8 && !d.closed.contains(&edge)).map(|d| d.node);
        core::iter::once(self.nodes[mode as usize]).chain(doubles).filter(|n| *n != 0)
    }
}

impl Edge {
    pub fn open_to(&self, mode: Mode, backwards: bool) -> bool {
        use crate::format::{BIKE_BOTH_WAYS, ONE_WAY};
        let against = backwards && self.bits & ONE_WAY != 0 && match mode {
            Mode::Foot => false,
            Mode::Bike => self.bits & BIKE_BOTH_WAYS == 0,
            Mode::Car => true,
        };
        self.access & mode.bit() != 0 && !against
    }

    /// What `part` decimetres of it cost.
    fn part(&self, mode: Mode, part: u32) -> u32 { (mode.cost(self.road, self.length) as u64 * part.min(self.length) as u64 / self.length as u64) as u32 }

    fn units(&self) -> i64 { self.points.windows(2).map(|w| distance(w[0], w[1])).sum::<i64>().max(1) }

    /// The place on it nearest to `p`.
    pub fn nearest(&self, p: P) -> Spot {
        let mut best = (i64::MAX, self.points[0], 0i64);
        let mut done = 0;
        for w in self.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            let (dx, dy) = (b.0 as i64 - a.0 as i64, b.1 as i64 - a.1 as i64);
            let long = dx * dx + dy * dy;
            let t = ((p.0 as i64 - a.0 as i64) * dx + (p.1 as i64 - a.1 as i64) * dy).clamp(0, long);
            let q = if long == 0 { a } else { ((a.0 as i64 + dx * t / long) as i32, (a.1 as i64 + dy * t / long) as i32) };
            let far = distance(p, q);
            if far < best.0 {
                best = (far, q, done + distance(a, q));
            }
            done += distance(a, b);
        }
        let along = (best.2 * self.length as i64 / self.units()).clamp(0, self.length as i64) as u32;
        Spot { edge: self.id, along, at: best.1, off: best.0.min(u32::MAX as i64) as u32 }
    }

    /// Its points from `from` to `to` decimetres along it, turned round if `to` is before.
    fn stretch(&self, from: u32, to: u32, out: &mut Vec<P>) {
        let (lo, hi) = (from.min(to), from.max(to));
        let units = self.units();
        let (a, b) = (units * lo as i64 / self.length as i64, units * hi as i64 / self.length as i64);
        let mut part: Vec<P> = Vec::new();
        let mut done = 0;
        for w in self.points.windows(2) {
            let long = distance(w[0], w[1]);
            let at = |far: i64| {
                let f = |p: i32, q: i32| (p as i64 + (q as i64 - p as i64) * (far - done).clamp(0, long) / long.max(1)) as i32;
                (f(w[0].0, w[1].0), f(w[0].1, w[1].1))
            };
            if done + long >= a && done <= b {
                for p in [at(a.max(done)), at(b.min(done + long))] {
                    if part.last() != Some(&p) {
                        part.push(p);
                    }
                }
            }
            done += long;
        }
        if from > to {
            part.reverse();
        }
        for p in part {
            if out.last() != Some(&p) {
                out.push(p);
            }
        }
    }
}

/// Every edge near `p`, a ring of squares at a time, until `f` has seen all within
/// the distance it returns.
fn around(map: &mut Map, p: P, reach: i32, mut f: impl FnMut(&mut Map, u32) -> i32) -> Option<()> {
    let head = map.get::<4>(GRID, 0)?;
    let (cols, rows) = (u16::from_le_bytes([head[0], head[1]]) as i32, u16::from_le_bytes([head[2], head[3]]) as i32);
    let (cx, cy) = ((p.0.wrapping_sub(map.header.min.0)) >> SQUARE, (p.1.wrapping_sub(map.header.min.1)) >> SQUARE);
    let mut enough = reach;
    for ring in 0..=(reach >> SQUARE) + 1 {
        // The nearest an edge first met in this ring can be.
        if ring > 0 && (ring - 1) << SQUARE > enough {
            break;
        }
        for y in cy - ring..=cy + ring {
            let step = if (y - cy).abs() == ring { 1 } else { (2 * ring).max(1) };
            for x in (cx - ring..=cx + ring).step_by(step as usize) {
                if x < 0 || y < 0 || x >= cols || y >= rows {
                    continue;
                }
                // How far off the square itself is: often further than what was found.
                let off = |v: i32, lo: i32| (lo - v).max(v - lo - (1 << SQUARE)).max(0) as i64;
                let (dx, dy) = (off(p.0.wrapping_sub(map.header.min.0), x << SQUARE), off(p.1.wrapping_sub(map.header.min.1), y << SQUARE));
                if dx * dx + dy * dy > (enough as i64 + 2) * (enough as i64 + 2) {
                    continue;
                }
                let i = (y * cols + x) as u32;
                let Some(b) = map.get::<8>(GRID, 4 + 4 * i) else { continue };
                let (from, to) = (u32::from_le_bytes([b[0], b[1], b[2], b[3]]), u32::from_le_bytes([b[4], b[5], b[6], b[7]]));
                if to < from || to - from > 60_000 {
                    continue;
                }
                let mut list = alloc::vec![0; (to - from) as usize];
                let n = map.read(GRID, from, &mut list);
                let mut t = crate::format::Take::new(&list[..n]);
                let mut id = 0u32;
                while let Some(d) = t.var() {
                    id = id.wrapping_add(d);
                    enough = enough.min(f(map, id));
                }
            }
        }
    }
    Some(())
}

/// All streets that pass within `reach` units of `p`.
pub fn close_by(map: &mut Map, p: P, reach: i32) -> Vec<Edge> {
    let mut out: Vec<Edge> = Vec::new();
    around(map, p, reach, |map, id| {
        if out.len() < 80 && !out.iter().any(|e| e.id == id) {
            out.extend(edge(map, id).filter(|e| e.nearest(p).off <= reach as u32));
        }
        reach
    });
    out
}

/// The nearest street that `want` agrees to, within `reach` units.
pub fn nearest(map: &mut Map, p: P, reach: i32, want: impl Fn(&Edge) -> bool) -> Option<Spot> {
    let mut best: Option<Spot> = None;
    around(map, p, reach, |map, id| {
        if let Some(e) = edge(map, id).filter(&want) {
            let s = e.nearest(p);
            if s.off <= reach as u32 && best.is_none_or(|b| (s.off, s.edge) < (b.off, b.edge)) {
                best = Some(s);
            }
        }
        best.map_or(reach, |b| b.off as i32)
    });
    best
}

#[derive(Debug, Clone, Copy)]
struct Arc {
    to: u32,
    cost: u32,
    bits: u8,
    via: u32,
}

const AWAY: u8 = 1;
const TOWARDS: u8 = 2;
const OVER: u8 = 4;

/// A crossing in one mode's network: which it is, and its arcs to higher ones.
fn node(map: &mut Map, mode: Mode, wide: usize, at: u32, arcs: &mut Vec<Arc>) -> Option<u32> {
    let section = GRAPH + mode as usize;
    if let Some(b) = map.crossings.get(section, at) {
        let mut b = b.iter();
        return read_node(|| b.next().copied(), wide, at, arcs);
    }
    let mut new = Vec::with_capacity(96);
    let mut s = Stream::new(map, section, at);
    let place = read_node(|| s.u8().inspect(|b| new.push(*b)), wide, at, arcs)?;
    map.crossings.put(section, at, &new);
    Some(place)
}

fn read_node(mut next: impl FnMut() -> Option<u8>, wide: usize, at: u32, arcs: &mut Vec<Arc>) -> Option<u32> {
    arcs.clear();
    let fixed = |next: &mut dyn FnMut() -> Option<u8>| (0..wide).try_fold(0, |v, i| Some(v | (next()? as u32) << (8 * i)));
    let var = |next: &mut dyn FnMut() -> Option<u8>| {
        let mut v = 0u32;
        for i in 0..5 {
            let b = next()?;
            v |= ((b & 127) as u32) << (7 * i);
            if b < 128 {
                return Some(v);
            }
        }
        None
    };
    let place = fixed(&mut next)?;
    for _ in 0..var(&mut next)? {
        let (back, v, via) = (var(&mut next)?, var(&mut next)?, fixed(&mut next)?);
        // Always to one written earlier, so that no damage can lead in a circle.
        let to = at.checked_sub(back).filter(|_| back > 0)?;
        arcs.push(Arc { to, cost: v >> 3, bits: v as u8 & 7, via });
    }
    Some(place)
}

/// One of the two searches.
#[derive(Default)]
struct Side {
    /// Cost and where from (0: it began here).
    seen: BTreeMap<u32, (u32, u32)>,
    heap: BinaryHeap<Reverse<(u32, u32)>>,
}

impl Side {
    fn offer(&mut self, at: u32, cost: u32, from: u32) {
        if self.seen.get(&at).is_none_or(|s| cost < s.0) {
            self.seen.insert(at, (cost, from));
            self.heap.push(Reverse((cost, at)));
        }
    }

    fn next(&self) -> u32 { self.heap.peek().map_or(u32::MAX, |h| h.0 .0) }

    fn trail(&self, mut at: u32) -> Vec<u32> {
        let mut out = alloc::vec![at];
        while let Some(&(_, from)) = self.seen.get(&at).filter(|s| s.1 != 0) {
            at = from;
            out.push(at);
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// Setting out, towards one of eight winds, north first and clockwise.
    Start(u8),
    Straight,
    SlightLeft,
    Left,
    SharpLeft,
    SlightRight,
    Right,
    SharpRight,
    Back,
    /// Leave a roundabout by this exit.
    Ring(u8),
    /// One of the places one wanted to see on the way: its number, the first is 0.
    Stop(u8),
    End,
}

/// Something to do, and how far to go after it.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub turn: Turn,
    pub at: P,
    pub road: Road,
    pub name: Option<u32>,
    /// Decimetres until the next step.
    pub length: u32,
    /// Which point of the line it is at.
    pub mark: u32,
    /// The direction one comes by.
    pub came: P,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub mode: Mode,
    /// Tenths of a second.
    pub cost: u32,
    pub length: u32,
    pub line: Vec<P>,
    pub steps: Vec<Step>,
    /// The edges it takes, in order.
    pub edges: Vec<u32>,
    /// Crossings looked at.
    pub looked: u32,
}

/// A piece of the way: an edge from one decimetre of it to another.
#[derive(Debug, Clone, Copy)]
struct Leg {
    edge: u32,
    from: u32,
    to: u32,
}

/// What a search found: the cost, and both climbs with the crossing where they meet.
struct Climb {
    cost: u32,
    /// 0: straight along one street.
    meet: u32,
    out: Side,
    back: Side,
    looked: u32,
}

/// What the best way costs, in tenths of a second, without working out where it goes.
pub fn cost(map: &mut Map, from: &Spot, to: &Spot, mode: Mode) -> Option<u32> {
    let (a, b) = (edge(map, from.edge)?, edge(map, to.edge)?);
    climb(map, from, to, mode, &a, &b).map(|c| c.cost)
}

/// What every way from each of these places to each other one costs, `u32::MAX` if there
/// is none. Each climb is made once and to its end, and then they are compared: for ten
/// places that is 20 climbs in place of 90 pairs of them.
pub fn costs(map: &mut Map, spots: &[Spot], mode: Mode) -> Option<Vec<Vec<u32>>> {
    let (mut edges, mut ups) = (Vec::new(), Vec::new());
    for s in spots {
        let e = edge(map, s.edge)?;
        let out = setting_out(map, s, mode, &e)?;
        let out = to_the_top(map, out, mode, true)?;
        let back = coming_in(map, s, mode, &e)?;
        ups.push((out, to_the_top(map, back, mode, false)?));
        edges.push(e);
    }
    let one = |i: usize, k: usize| {
        let (from, to, e) = (&spots[i], &spots[k], &edges[i]);
        let mut best = if from.edge == to.edge && e.open_to(mode, to.along < from.along) { e.part(mode, from.along.abs_diff(to.along)) } else { u32::MAX };
        let (mut a, mut b) = (ups[i].0.iter().peekable(), ups[k].1.iter().peekable());
        while let (Some(x), Some(y)) = (a.peek(), b.peek()) {
            match x.0.cmp(&y.0) {
                core::cmp::Ordering::Less => drop(a.next()),
                core::cmp::Ordering::Greater => drop(b.next()),
                core::cmp::Ordering::Equal => {
                    best = best.min(x.1.saturating_add(y.1));
                    a.next();
                }
            }
        }
        best
    };
    Some((0..spots.len()).map(|i| (0..spots.len()).map(|k| if spots[i] == spots[k] { 0 } else { one(i, k) }).collect()).collect())
}

/// What the best way from one place to each of these costs, `u32::MAX` if there is none.
pub fn costs_from(map: &mut Map, from: &Spot, to: &[Spot], mode: Mode) -> Vec<u32> {
    let mut out = alloc::vec![u32::MAX; to.len()];
    let Some(a) = edge(map, from.edge) else { return out };
    let Some(up) = setting_out(map, from, mode, &a).and_then(|s| to_the_top(map, s, mode, true)) else { return out };
    for (s, out) in to.iter().zip(&mut out) {
        if s.edge == from.edge && a.open_to(mode, s.along < from.along) {
            *out = a.part(mode, from.along.abs_diff(s.along));
        }
        let Some(e) = edge(map, s.edge) else { continue };
        let Some(down) = coming_in(map, s, mode, &e).and_then(|b| to_the_top(map, b, mode, false)) else { continue };
        for (at, cost) in down {
            if let Ok(i) = up.binary_search_by_key(&at, |u| u.0) {
                *out = (*out).min(up[i].1.saturating_add(cost));
            }
        }
    }
    out
}

/// All that lies above a place, with what it costs to get there or from there, by number.
fn to_the_top(map: &mut Map, mut side: Side, mode: Mode, forward: bool) -> Option<Vec<(u32, u32)>> {
    let wide = wide(map);
    let (go, come) = if forward { (AWAY, TOWARDS) } else { (TOWARDS, AWAY) };
    let (mut arcs, mut done) = (Vec::new(), Vec::new());
    while let Some(Reverse((cost, at))) = side.heap.pop() {
        if side.seen.get(&at).is_none_or(|s| s.0 < cost) {
            continue;
        }
        node(map, mode, wide, at, &mut arcs)?;
        if arcs.iter().any(|a| a.bits & come != 0 && side.seen.get(&a.to).is_some_and(|s| s.0.saturating_add(a.cost) < cost)) {
            continue;
        }
        done.push((at, cost));
        for a in arcs.iter().filter(|a| a.bits & go != 0) {
            side.offer(a.to, cost.saturating_add(a.cost), at);
        }
        if side.seen.len() > MOST {
            return None;
        }
    }
    done.sort_unstable();
    done.shrink_to_fit();
    Some(done)
}

/// The first crossings one comes to from a place.
fn setting_out(map: &mut Map, from: &Spot, mode: Mode, a: &Edge) -> Option<Side> {
    let mut out = Side::default();
    for (backwards, end) in [(false, 1), (true, 0)] {
        if a.open_to(mode, backwards) {
            let cost = a.part(mode, if backwards { from.along } else { a.length - from.along.min(a.length) });
            let n = junction(map, a.ends[end])?.arriving(mode, a.id);
            if n != 0 {
                out.offer(n, cost, 0);
            }
        }
    }
    Some(out)
}

/// The last crossings before one gets there.
fn coming_in(map: &mut Map, to: &Spot, mode: Mode, b: &Edge) -> Option<Side> {
    let mut back = Side::default();
    for (backwards, end) in [(false, 0), (true, 1)] {
        if b.open_to(mode, backwards) {
            let cost = b.part(mode, if backwards { b.length - to.along.min(b.length) } else { to.along });
            for n in junction(map, b.ends[end])?.leaving(mode, b.id) {
                back.offer(n, cost, 0);
            }
        }
    }
    Some(back)
}

fn climb(map: &mut Map, from: &Spot, to: &Spot, mode: Mode, a: &Edge, b: &Edge) -> Option<Climb> {
    let wide = wide(map);
    // On one street, straight along it.
    let mut best = u32::MAX;
    let mut meet = 0;
    if from.edge == to.edge && a.open_to(mode, to.along < from.along) {
        best = a.part(mode, from.along.abs_diff(to.along));
    }
    let (mut out, mut back) = (setting_out(map, from, mode, a)?, coming_in(map, to, mode, b)?);
    let mut arcs = Vec::new();
    let mut looked = 0;
    while out.next().min(back.next()) < best {
        let forward = out.next() <= back.next();
        let (this, other) = if forward { (&mut out, &back) } else { (&mut back, &out) };
        let Some(Reverse((cost, at))) = this.heap.pop() else { break };
        if this.seen.get(&at).is_none_or(|s| s.0 < cost) {
            continue;
        }
        looked += 1;
        if let Some(&(rest, _)) = other.seen.get(&at) {
            if cost.saturating_add(rest) < best {
                best = cost + rest;
                meet = at;
            }
        }
        node(map, mode, wide, at, &mut arcs)?;
        let (go, come) = if forward { (AWAY, TOWARDS) } else { (TOWARDS, AWAY) };
        // Reached more cheaply from above: nothing good leads on from here.
        if arcs.iter().any(|a| a.bits & come != 0 && this.seen.get(&a.to).is_some_and(|s| s.0.saturating_add(a.cost) < cost)) {
            continue;
        }
        for a in arcs.iter().filter(|a| a.bits & go != 0) {
            this.offer(a.to, cost.saturating_add(a.cost), at);
        }
        if out.seen.len() + back.seen.len() > MOST {
            return None;
        }
    }
    (best < u32::MAX).then_some(Climb { cost: best, meet, out, back, looked })
}


/// The best way from one spot to another. `None` if there is none.
pub fn way(map: &mut Map, from: &Spot, to: &Spot, mode: Mode) -> Option<Route> {
    let wide = wide(map);
    let (a, b) = (edge(map, from.edge)?, edge(map, to.edge)?);
    let Climb { cost: best, meet, out, back, looked } = climb(map, from, to, mode, &a, &b)?;
    let mut arcs = Vec::new();
    let mut legs: Vec<Leg> = Vec::new();
    if meet == 0 {
        legs.push(Leg { edge: from.edge, from: from.along, to: to.along });
    } else {
        let mut trail = out.trail(meet);
        trail.reverse();
        let down = back.trail(meet);
        drop((out, back));
        // Arcs still to be taken apart, the next one last: (from, to, arc).
        let mut todo: Vec<(u32, u32, Arc)> = Vec::new();
        for w in down.windows(2).rev() {
            node(map, mode, wide, w[1], &mut arcs)?;
            todo.push((w[0], w[1], cheapest(&arcs, w[0], TOWARDS)?));
        }
        for w in trail.windows(2).rev() {
            node(map, mode, wide, w[0], &mut arcs)?;
            todo.push((w[0], w[1], cheapest(&arcs, w[1], AWAY)?));
        }
        let first = node(map, mode, wide, trail[0], &mut arcs)?;
        let last = node(map, mode, wide, down[down.len() - 1], &mut arcs)?;
        let mut middle: Vec<Leg> = Vec::new();
        while let Some((p, q, arc)) = todo.pop() {
            if arc.bits & OVER != 0 {
                // The one skipped is lower than both, and knows the way to each.
                if arc.via <= p.max(q) || middle.len() + todo.len() > 100_000 {
                    return None;
                }
                node(map, mode, wide, arc.via, &mut arcs)?;
                let (one, two) = (cheapest(&arcs, p, TOWARDS)?, cheapest(&arcs, q, AWAY)?);
                todo.push((arc.via, q, two));
                todo.push((p, arc.via, one));
            } else {
                let place = node(map, mode, wide, p, &mut arcs)?;
                let e = edge(map, arc.via)?;
                let turned = e.ends[0] != place;
                middle.push(if turned { Leg { edge: e.id, from: e.length, to: 0 } } else { Leg { edge: e.id, from: 0, to: e.length } });
            }
        }
        // Which end of the first and last street is on the way. Of a loop that begins
        // and ends in one place, the shorter side that is open.
        let side = |e: &Edge, place: u32, along: u32, leaving: bool| {
            let ends = [0, 1].into_iter().filter(|&k| e.ends[k] == place && e.open_to(mode, (k == 0) == leaving));
            ends.map(|k| if k == 0 { 0 } else { e.length }).min_by_key(|&d| d.abs_diff(along))
        };
        legs.push(Leg { edge: from.edge, from: from.along, to: side(&a, first, from.along, true)? });
        legs.append(&mut middle);
        legs.push(Leg { edge: to.edge, from: side(&b, last, to.along, false)?, to: to.along });
    }
    describe(map, mode, best, looked, legs)
}

fn cheapest(arcs: &[Arc], to: u32, bit: u8) -> Option<Arc> { arcs.iter().filter(|a| a.to == to && a.bits & bit != 0).min_by_key(|a| a.cost).copied() }

/// The direction from the beginning of a line, taken over some metres so that a
/// little bend at the corner doesn't count.
fn heading(points: impl Iterator<Item = P>) -> P {
    let mut first = None;
    let mut last = (0, 0);
    for p in points {
        let a = *first.get_or_insert(p);
        last = (p.0 - a.0, p.1 - a.1);
        if distance((0, 0), last) > 36 {
            break;
        }
    }
    last
}

/// What it is to go along `a` and then along `b`.
pub fn turn(a: P, b: P) -> Turn {
    let cross = a.0 as i64 * b.1 as i64 - a.1 as i64 * b.0 as i64;
    let dot = a.0 as i64 * b.0 as i64 + a.1 as i64 * b.1 as i64;
    let (side, right) = (cross.abs() * 1000, cross > 0);
    // Tangents of 25, 55, 125 and 165 degrees.
    if dot > 0 && side < 466 * dot {
        Turn::Straight
    } else if dot > 0 && side < 1428 * dot {
        if right { Turn::SlightRight } else { Turn::SlightLeft }
    } else if dot >= 0 || side > 1428 * -dot {
        if right { Turn::Right } else { Turn::Left }
    } else if side > 268 * -dot {
        if right { Turn::SharpRight } else { Turn::SharpLeft }
    } else {
        Turn::Back
    }
}

/// One of eight winds, north first and clockwise.
pub fn wind(d: P) -> u8 {
    let (x, y) = (d.0 as i64, -(d.1 as i64));
    let (ax, ay) = (x.abs(), y.abs());
    // The border between two winds is at 22.5 degrees.
    let straight = if ay * 1000 < ax * 414 { Some(if x > 0 { 2 } else { 6 }) } else if ax * 1000 <= ay * 414 { Some(if y >= 0 { 0 } else { 4 }) } else { None };
    straight.unwrap_or(match (x > 0, y > 0) {
        (true, true) => 1,
        (true, false) => 3,
        (false, false) => 5,
        (false, true) => 7,
    })
}

pub const WINDS: [&str; 8] = ["north", "northeast", "east", "southeast", "south", "southwest", "west", "northwest"];

fn describe(map: &mut Map, mode: Mode, cost: u32, looked: u32, legs: Vec<Leg>) -> Option<Route> {
    let mut r = Route { mode, cost, length: 0, line: Vec::new(), steps: Vec::new(), edges: legs.iter().map(|l| l.edge).collect(), looked };
    let mut before: Option<(Edge, P)> = None;
    // Exits passed, while on a roundabout, and the direction one came by.
    let mut ring: Option<(u8, usize)> = None;
    for leg in legs.iter().filter(|l| l.from != l.to || legs.len() == 1) {
        let e = edge(map, leg.edge)?;
        let mut part = Vec::new();
        e.stretch(leg.from, leg.to, &mut part);
        r.length += leg.from.abs_diff(leg.to);
        // Too short to have a direction.
        if part.len() < 2 && legs.len() > 1 {
            continue;
        }
        let ahead = heading(part.iter().copied());
        let mark = r.line.len().saturating_sub(1) as u32;
        let at = part.first().copied().unwrap_or(e.points[0]);
        let on_ring = e.bits & ROUNDABOUT != 0;
        let came = before.as_ref().map_or(ahead, |b| b.1);
        let mut step = |turn: Turn| r.steps.push(Step { turn, at, road: e.road, name: e.name, length: 0, mark, came });
        match &before {
            None => step(Turn::Start(wind(ahead))),
            Some((old, came)) => {
                let j = junction(map, if leg.from == 0 { e.ends[0] } else { e.ends[1] })?;
                let t = turn(*came, ahead);
                let was_ring = old.bits & ROUNDABOUT != 0;
                if on_ring {
                    if was_ring {
                        // Passed a way out?
                        let mut out = false;
                        for a in j.arms.iter().filter(|a| a.edge != e.id && a.edge != old.id) {
                            out |= edge(map, a.edge).is_some_and(|x| x.bits & ROUNDABOUT == 0 && x.open_to(mode, a.end));
                        }
                        if let Some(g) = ring.as_mut() {
                            g.0 = g.0.saturating_add(out as u8);
                        }
                    } else {
                        step(Turn::Ring(1));
                        ring = Some((1, r.steps.len() - 1));
                    }
                } else if was_ring {
                    match ring.take() {
                        // Said once, on the way in, with the road it leads to.
                        Some((n, i)) => {
                            let s = &mut r.steps[i];
                            (s.turn, s.name, s.road) = (Turn::Ring(n), e.name, e.road);
                        }
                        None => step(t),
                    }
                } else {
                    let same = old.name == e.name && old.road == e.road;
                    let others = j.arms.len() > 2;
                    let bend = !matches!(t, Turn::Straight);
                    let gentle = matches!(t, Turn::SlightLeft | Turn::SlightRight);
                    if !same && (old.name != e.name || bend) || same && others && bend && !(gentle && e.name.is_some()) || t == Turn::Back {
                        step(t);
                    }
                }
            }
        }
        // What has been gone since the last step, short pieces too.
        let told: u32 = r.steps.iter().map(|s| s.length).sum();
        if let Some(s) = r.steps.last_mut() {
            s.length += r.length - told;
        }
        let came = heading(part.iter().rev().copied());
        // Bends of less than a metre are left out.
        for p in part {
            if r.line.last() != Some(&p) {
                r.line.push(p);
            }
        }
        before = Some((e, (-came.0, -came.1)));
    }
    let end = *r.line.last()?;
    let told: u32 = r.steps.iter().map(|s| s.length).sum();
    if let Some(s) = r.steps.last_mut() {
        s.length += r.length - told;
    }
    let (road, name, came) = before.map_or((Road::Street, None, (0, -1)), |b| (b.0.road, b.0.name, b.1));
    r.steps.push(Step { turn: Turn::End, at: end, road, name, length: 0, mark: r.line.len() as u32 - 1, came });
    calm(&mut r);
    Some(r)
}

/// Decimetres of a path, or of a lane, without a name that aren't worth a word.
const STUB: u32 = 400;
const SHORT_LANE: u32 = 200;
/// So far a path without a name may lead beside a street before it goes on.
const ASIDE: u32 = 1500;

/// Fewer words: a few metres over a crossing or from one path to the next belong to
/// what comes after them, and going on along the same street is no step.
pub(crate) fn calm(r: &mut Route) {
    let line = &r.line;
    let mut out: Vec<Step> = Vec::with_capacity(r.steps.len());
    let mut all = core::mem::take(&mut r.steps).into_iter().peekable();
    while let Some(s) = all.next() {
        if s.turn != Turn::End && s.name.is_none() && (s.road == Road::Path && s.length < STUB || s.road == Road::Service && s.length < SHORT_LANE) {
            match (all.peek_mut(), out.last_mut()) {
                (Some(next), _) if next.turn != Turn::End => {
                    let ahead = heading(line.get(next.mark as usize..).unwrap_or(&[]).iter().copied());
                    next.turn = match (s.turn, next.turn) {
                        (Turn::Start(_), _) => Turn::Start(wind(ahead)),
                        (_, ring @ Turn::Ring(_)) => ring,
                        _ => turn(s.came, ahead),
                    };
                    (next.at, next.mark, next.came) = (s.at, s.mark, s.came);
                    next.length += s.length;
                    continue;
                }
                (_, Some(before)) => {
                    before.length += s.length;
                    continue;
                }
                _ => {}
            }
        }
        match out.last_mut() {
            Some(before) if s.name.is_some() && before.name == s.name && matches!(s.turn, Turn::Straight | Turn::SlightLeft | Turn::SlightRight) => before.length += s.length,
            Some(before) if s.name.is_none() && before.name.is_none() && before.road == s.road && s.turn == Turn::Straight => before.length += s.length,
            _ => out.push(s),
        }
    }
    // Off a street and soon on it again: over a square, or round a corner of its pavement.
    let mut i = 0;
    while i + 2 < out.len() {
        let (a, b, c) = (&out[i], &out[i + 1], &out[i + 2]);
        let plain = |s: &Step| !matches!(s.turn, Turn::Ring(_) | Turn::End | Turn::Stop(_) | Turn::Back) && !matches!(s.road, Road::Ferry | Road::Steps);
        let brief = b.length < STUB || b.name.is_none() && b.road == Road::Path && b.length < ASIDE;
        if a.name.is_some() && a.name == c.name && a.road != Road::Ferry && brief && plain(b) && plain(c) {
            out[i].length += out[i + 1].length + out[i + 2].length;
            out.drain(i + 1..i + 3);
        } else {
            i += 1;
        }
    }
    r.steps = out;
}

/// A street that meets another, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct Crossing {
    pub at: P,
    pub name: u32,
}

/// The named streets that meet the street with this record, in order along it.
pub fn crossings(map: &mut Map, street: u32, near: P) -> Vec<Crossing> {
    let mut out: Vec<Crossing> = Vec::new();
    // The street itself rather than its pavement.
    let mine = |e: &Edge| e.name == Some(street);
    let Some(start) = nearest(map, near, 1 << 13, |e| mine(e) && e.road < Road::Path).or_else(|| nearest(map, near, 1 << 13, mine)) else { return out };
    let Some(first) = edge(map, start.edge) else { return out };
    // Walk to one end, then back to the other, and everything that hangs on.
    let mut seen: Vec<u32> = Vec::new();
    let mut todo = alloc::vec![first.ends[1], first.ends[0]];
    let mut sides: [Vec<Crossing>; 2] = Default::default();
    let mut side = 0;
    while let Some(id) = todo.pop() {
        if id == first.ends[1] && !seen.is_empty() && !seen.contains(&id) {
            side = 1;
        }
        if seen.contains(&id) || seen.len() > 400 {
            continue;
        }
        seen.push(id);
        let Some(j) = junction(map, id) else { continue };
        for a in &j.arms {
            let Some(e) = edge(map, a.edge) else { continue };
            if e.name == Some(street) {
                todo.push(e.ends[!a.end as usize]);
            } else if let Some(name) = e.name.filter(|_| e.road != Road::Ferry) {
                // Its pavement crosses a few metres beside it: that is the same corner.
                let c = Crossing { at: j.at, name };
                let same = |o: &Crossing| o.name == name && (o.at == j.at || distance(o.at, j.at) < 80);
                match sides.iter_mut().flatten().find(|o| same(o)) {
                    Some(o) if e.road < Road::Path => o.at = j.at,
                    Some(_) => {}
                    None => sides[side].push(c),
                }
            }
        }
    }
    let [mut one, two] = sides;
    one.reverse();
    out.append(&mut one);
    for c in two {
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_and_winds() {
        let north = (0, -100);
        assert_eq!(turn(north, (5, -100)), Turn::Straight);
        assert_eq!(turn(north, (100, 0)), Turn::Right);
        assert_eq!(turn(north, (-100, 5)), Turn::Left);
        assert_eq!(turn(north, (70, -70)), Turn::SlightRight);
        assert_eq!(turn(north, (-60, 80)), Turn::SharpLeft);
        assert_eq!(turn(north, (3, 100)), Turn::Back);
        for (i, d) in [(0, -9), (9, -9), (9, 0), (9, 9), (0, 9), (-9, 9), (-9, 0), (-9, -9)].into_iter().enumerate() {
            assert_eq!(wind(d) as usize, i);
        }
    }
}
