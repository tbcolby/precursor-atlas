//! An island that isn't anywhere: coast, hills, rivers, woods, towns and all their
//! streets. The same seed always gives the same island.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use atlas_core::format::{part, Kind, Mode, Road, SCALES};

use crate::names::{Dice, Namer};
use crate::shapes::contour;
use crate::world::{Area, Ban, House, Line, Thing, Way, World};

/// A place in metres.
type Pt = (f64, f64);

/// Units to a metre.
pub const UNITS: f64 = 2.0;

pub struct Plan {
    pub title: &'static str,
    pub seed: u64,
    pub wide: f64,
    pub tall: f64,
    /// Towns, biggest first, and how many streets each gets.
    pub towns: Vec<(Kind, usize)>,
    /// A row of houses is about this long: longer rows make a smaller file.
    pub row: f64,
}

impl Plan {
    /// The one that comes with the app.
    pub fn small() -> Self {
        let mut towns = vec![(Kind::Town, 330), (Kind::Town, 120), (Kind::Village, 45), (Kind::Village, 36), (Kind::Village, 28), (Kind::Village, 22)];
        towns.extend([(Kind::Hamlet, 7); 5]);
        Self { title: "Isle of Orlock", seed: 41, wide: 13_500.0, tall: 17_500.0, towns, row: 34.0 }
    }

    /// More than ten thousand streets, for the tests.
    pub fn big() -> Self {
        let mut towns = vec![(Kind::City, 2900), (Kind::Town, 1250), (Kind::Town, 950), (Kind::Town, 800)];
        towns.extend([620, 590, 560, 530, 500, 470, 440, 400].map(|n| (Kind::Town, n)));
        towns.extend((0..18).map(|i| (Kind::Village, 130 - i * 4)));
        towns.extend([(Kind::Hamlet, 16); 34]);
        Self { title: "Great Quern", seed: 7, wide: 52_000.0, tall: 66_000.0, towns, row: 26.0 }
    }
}

fn add(a: Pt, b: Pt) -> Pt { (a.0 + b.0, a.1 + b.1) }
fn sub(a: Pt, b: Pt) -> Pt { (a.0 - b.0, a.1 - b.1) }
fn mul(a: Pt, k: f64) -> Pt { (a.0 * k, a.1 * k) }
fn dot(a: Pt, b: Pt) -> f64 { a.0 * b.0 + a.1 * b.1 }
fn cross(a: Pt, b: Pt) -> f64 { a.0 * b.1 - a.1 * b.0 }
fn len(a: Pt) -> f64 { dot(a, a).sqrt() }
fn dist(a: Pt, b: Pt) -> f64 { len(sub(a, b)) }
fn unit(a: Pt) -> Pt { mul(a, 1.0 / len(a).max(1e-9)) }
fn turn(a: Pt, by: f64) -> Pt { (a.0 * by.cos() - a.1 * by.sin(), a.0 * by.sin() + a.1 * by.cos()) }
fn left(a: Pt) -> Pt { (a.1, -a.0) }

fn off_segment(p: Pt, a: Pt, b: Pt) -> f64 {
    let d = sub(b, a);
    let t = (dot(sub(p, a), d) / dot(d, d).max(1e-9)).clamp(0.0, 1.0);
    dist(p, add(a, mul(d, t)))
}

/// How far along `a`-`b` it crosses `c`-`d`, from 0 to 1.
fn meets(a: Pt, b: Pt, c: Pt, d: Pt) -> Option<f64> {
    let (r, s) = (sub(b, a), sub(d, c));
    let k = cross(r, s);
    if k.abs() < 1e-9 {
        return None;
    }
    let (t, u) = (cross(sub(c, a), s) / k, cross(sub(c, a), r) / k);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}

/// Smooth noise around 0, seldom beyond 0.7 either way.
struct Noise(u64);

impl Noise {
    fn corner(&self, x: i64, y: i64) -> Pt {
        let mut d = Dice::new(self.0 ^ (x as u64).wrapping_mul(0x9E37_79B1) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
        d.roll();
        let a = d.part() * TAU;
        (a.cos(), a.sin())
    }

    fn at(&self, p: Pt) -> f64 {
        let (x, y) = (p.0.floor(), p.1.floor());
        let (fx, fy) = (p.0 - x, p.1 - y);
        let ease = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let g = |dx: i64, dy: i64| dot(self.corner(x as i64 + dx, y as i64 + dy), (fx - dx as f64, fy - dy as f64));
        let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
        mix(mix(g(0, 0), g(1, 0), ease(fx)), mix(g(0, 1), g(1, 1), ease(fx)), ease(fy))
    }

    fn layers(&self, p: Pt, n: u32) -> f64 { (0..n).map(|i| self.at(mul(p, f64::from(1 << i))) / f64::from(1 << i)).sum() }
}

/// Lines nothing may be built across, and the shapes they belong to.
struct Fence {
    cell: f64,
    at: HashMap<(i32, i32), Vec<(Pt, Pt, f64)>>,
}

impl Fence {
    fn new(cell: f64) -> Self { Self { cell, at: HashMap::new() } }

    fn cells(&self, a: Pt, b: Pt, grow: f64) -> impl Iterator<Item = (i32, i32)> {
        let k = |v: f64| (v / self.cell).floor() as i32;
        let (x0, x1) = (k(a.0.min(b.0) - grow), k(a.0.max(b.0) + grow));
        let (y0, y1) = (k(a.1.min(b.1) - grow), k(a.1.max(b.1) + grow));
        (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (x, y)))
    }

    /// `half` is half the width of what the line stands for.
    fn add(&mut self, a: Pt, b: Pt, half: f64) {
        for c in self.cells(a, b, half) {
            self.at.entry(c).or_default().push((a, b, half));
        }
    }

    fn path(&mut self, p: &[Pt], half: f64) { p.windows(2).for_each(|w| self.add(w[0], w[1], half)); }

    fn ring(&mut self, p: &[Pt], half: f64) { (0..p.len()).for_each(|i| self.add(p[i], p[(i + 1) % p.len()], half)); }

    /// Does `a`-`b` cross a line, or end within `gap` of one?
    fn stops(&self, a: Pt, b: Pt, gap: f64) -> bool {
        self.cells(a, b, gap).filter_map(|c| self.at.get(&c)).flatten().any(|&(c, d, half)| meets(a, b, c, d).is_some() || off_segment(b, c, d) < gap + half)
    }
}

struct Ground {
    cols: usize,
    rows: usize,
    cell: f64,
    /// Above 0 is land.
    base: Vec<f32>,
    /// Metres above the sea.
    high: Vec<f32>,
    /// Which piece of land a cell is part of, 0 is water.
    piece: Vec<u16>,
    /// Water that can be bridged.
    river: Vec<bool>,
    lake: Vec<bool>,
    /// Metres to the sea, roughly.
    inland: Vec<f32>,
}

impl Ground {
    fn cell_of(&self, p: Pt) -> Option<usize> {
        let (c, r) = ((p.0 / self.cell).round(), (p.1 / self.cell).round());
        (c >= 0.0 && r >= 0.0 && c < self.cols as f64 && r < self.rows as f64).then_some(r as usize * self.cols + c as usize)
    }

    fn place(&self, i: usize) -> Pt { ((i % self.cols) as f64 * self.cell, (i / self.cols) as f64 * self.cell) }

    fn near(&self, i: usize) -> impl Iterator<Item = (usize, f64)> {
        let (c, r, cols, rows) = ((i % self.cols) as i32, (i / self.cols) as i32, self.cols as i32, self.rows as i32);
        const AROUND: [(i32, i32); 8] = [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)];
        AROUND.into_iter().filter_map(move |(dx, dy)| {
            let (x, y) = (c + dx, r + dy);
            (x >= 0 && y >= 0 && x < cols && y < rows).then_some(((y * cols + x) as usize, if dx != 0 && dy != 0 { 1.4142 } else { 1.0 }))
        })
    }

    fn land(&self, p: Pt) -> bool { self.cell_of(p).is_some_and(|i| self.base[i] > 0.0) }

    fn height(&self, p: Pt) -> f64 { self.cell_of(p).map_or(0.0, |i| self.high[i] as f64) }

    fn slope(&self, i: usize) -> f64 { self.near(i).take(4).map(|(n, _)| (self.high[n] - self.high[i]).abs() as f64).fold(0.0, f64::max) / self.cell }
}

/// Bends the corners of a path; its ends stay.
fn relax(p: &mut [Pt], times: usize) {
    for _ in 0..times {
        let old = p.to_vec();
        for i in 1..p.len().saturating_sub(1) {
            p[i] = mul(add(add(old[i - 1], old[i + 1]), mul(old[i], 2.0)), 0.25);
        }
    }
}

/// More points on a path, on a curve through the ones it has.
fn curve(p: &[Pt], parts: usize) -> Vec<Pt> {
    let at = |i: i32| p[i.clamp(0, p.len() as i32 - 1) as usize];
    let mut out = Vec::new();
    for i in 0..p.len() as i32 - 1 {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        for k in 0..parts {
            let t = k as f64 / parts as f64;
            let f = |a: f64, b: f64, c: f64, d: f64| 0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t);
            out.push((f(a.0, b.0, c.0, d.0), f(a.1, b.1, c.1, d.1)));
        }
    }
    out.extend(p.last());
    out
}

fn blob(d: &mut Dice, at: Pt, r: f64, n: usize) -> Vec<Pt> {
    let (a, b, c) = (d.part() * TAU, d.part() * TAU, d.range(0.75, 1.25));
    (0..n)
        .map(|i| {
            let t = i as f64 / n as f64 * TAU;
            let k = r * (1.0 + 0.16 * (2.0 * t + a).sin() + 0.09 * (3.0 * t + b).sin());
            add(at, (t.cos() * k * c, t.sin() * k / c))
        })
        .collect()
}

fn inside(p: Pt, ring: &[Pt]) -> bool {
    (0..ring.len()).filter(|&i| {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1)
    }).count() % 2 == 1
}

struct Town {
    at: Pt,
    kind: Kind,
    streets: usize,
    reach: f64,
    name: String,
    /// Parts of the town, each with its own way of laying out streets.
    parts: Vec<(Pt, f64, u8)>,
}

struct Draft {
    d: Dice,
    ground: Ground,
    fence: Fence,
    nodes: Vec<Pt>,
    ways: Vec<Way>,
    /// Pieces of ways, by square: `(node, node, way)`.
    grid: HashMap<(i32, i32), Vec<(u32, u32, u32)>>,
    towns: Vec<Town>,
    namer: Namer,
}

const SQUARE: f64 = 64.0;

fn everybody() -> u8 { Mode::ALL.iter().map(|m| m.bit()).sum() }

pub fn access_of(road: Road) -> u8 {
    match road {
        Road::Motorway => Mode::Car.bit(),
        Road::Path => Mode::Foot.bit() | Mode::Bike.bit(),
        Road::Steps => Mode::Foot.bit(),
        _ => everybody(),
    }
}

impl Draft {
    fn squares(a: Pt, b: Pt, grow: f64) -> impl Iterator<Item = (i32, i32)> {
        let k = |v: f64| (v / SQUARE).floor() as i32;
        let (x0, x1) = (k(a.0.min(b.0) - grow), k(a.0.max(b.0) + grow));
        let (y0, y1) = (k(a.1.min(b.1) - grow), k(a.1.max(b.1) + grow));
        (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (x, y)))
    }

    fn near(&self, a: Pt, b: Pt, grow: f64) -> Vec<(u32, u32, u32)> {
        let mut v: Vec<_> = Self::squares(a, b, grow).filter_map(|c| self.grid.get(&c)).flatten().copied().collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    fn enter(&mut self, a: u32, b: u32, way: u32) {
        for c in Self::squares(self.nodes[a as usize], self.nodes[b as usize], 1.0) {
            self.grid.entry(c).or_default().push((a, b, way));
        }
    }

    fn node(&mut self, p: Pt) -> u32 {
        self.nodes.push(p);
        self.nodes.len() as u32 - 1
    }

    fn way(&mut self, nodes: Vec<u32>, road: Road, name: String, town: Option<usize>) -> usize {
        let id = self.ways.len();
        for w in nodes.windows(2) {
            self.enter(w[0], w[1], id as u32);
        }
        self.ways.push(Way { nodes, road, name, town, one_way: false, bike_both: false, roundabout: false, bridge: false, access: access_of(road), beside: None, minor: false });
        id
    }

    /// A node on the piece `a`-`b` of a way, at `p`.
    fn split(&mut self, a: u32, b: u32, way: u32, p: Pt) -> u32 {
        for n in [a, b] {
            if dist(self.nodes[n as usize], p) < 13.0 {
                return n;
            }
        }
        let n = self.node(p);
        for c in Self::squares(self.nodes[a as usize], self.nodes[b as usize], 1.0) {
            if let Some(v) = self.grid.get_mut(&c) {
                v.retain(|s| *s != (a, b, way));
            }
        }
        let list = &mut self.ways[way as usize].nodes;
        if let Some(i) = list.windows(2).position(|w| w == [a, b]) {
            list.insert(i + 1, n);
        }
        self.enter(a, n, way);
        self.enter(n, b, way);
        n
    }

    fn wet(&self, p: Pt) -> bool { !self.ground.land(p) || self.ground.cell_of(p).is_some_and(|i| self.ground.lake[i]) }
}

/// The land and the sea.
fn ground(plan: &Plan) -> Ground {
    let cell = if plan.wide > 30_000.0 { 50.0 } else { 30.0 };
    let (cols, rows) = ((plan.wide / cell) as usize, (plan.tall / cell) as usize);
    let (shape, bend, hills) = (Noise(plan.seed), Noise(plan.seed + 1), Noise(plan.seed + 2));
    let mut base = Vec::with_capacity(cols * rows);
    let mut high = Vec::with_capacity(cols * rows);
    let size = plan.wide.min(plan.tall);
    // A second, small island off the main one.
    let islet = (plan.wide * 0.83, plan.tall * 0.2);
    for i in 0..cols * rows {
        let p = ((i % cols) as f64 * cell, (i / cols) as f64 * cell);
        let (u, v) = (p.0 / plan.wide * 2.0 - 1.0, p.1 / plan.tall * 2.0 - 1.0);
        let q = mul(p, 3.1 / size);
        let w = add(q, (bend.layers(q, 3) * 0.5, bend.layers(add(q, (9.3, 4.1)), 3) * 0.5));
        let mut h = 0.62 - 1.15 * (u * u + v * v) + 0.75 * shape.layers(w, 7);
        // Water all around, whatever the noise says.
        let edge = u.abs().max(v.abs());
        h -= ((edge - 0.86) * 12.0).max(0.0);
        let away = dist(p, islet) / (size * 0.055);
        h = h.min(((away - 1.9) * 0.35).clamp(-0.4, 9.0)).max(0.32 - away * 0.3 + 0.12 * shape.layers(mul(q, 3.0), 5));
        let ridge = (1.0 - hills.layers(mul(w, 0.9), 4).abs() * 2.6).max(0.0);
        let up = h.clamp(0.0, 0.6) / 0.6;
        base.push(h as f32);
        high.push((up * 130.0 + ridge * ridge * up * up * 720.0 + 22.0 * hills.layers(mul(p, 1.0 / 420.0), 4)).max(1.0) as f32 * (h > 0.0) as u8 as f32);
    }
    let mut g = Ground { cols, rows, cell, base, high, piece: vec![0; cols * rows], river: vec![false; cols * rows], lake: vec![false; cols * rows], inland: vec![0.0; cols * rows] };
    // Specks of land go under, and hollows that the sea doesn't reach fill up.
    let mut seen = vec![false; cols * rows];
    let mut pieces = 0;
    for i in 0..cols * rows {
        if seen[i] {
            continue;
        }
        let dry = g.base[i] > 0.0;
        let (mut all, mut at) = (vec![i], 0);
        seen[i] = true;
        while at < all.len() {
            for (n, _) in g.near(all[at]).take(4) {
                if !seen[n] && (g.base[n] > 0.0) == dry {
                    seen[n] = true;
                    all.push(n);
                }
            }
            at += 1;
        }
        let area = all.len() as f64 * cell * cell;
        if dry && area > 60_000.0 {
            pieces += 1;
            all.iter().for_each(|&c| g.piece[c] = pieces);
        } else if i != 0 && (dry || !all.contains(&0)) {
            all.iter().for_each(|&c| g.base[c] = if dry { -0.01 } else { 0.01 });
            if !dry {
                let p = g.near(i).map(|n| g.piece[n.0]).max().unwrap_or(0);
                all.iter().for_each(|&c| {
                    g.piece[c] = p;
                    g.high[c] = 2.0;
                });
            }
        }
    }
    // How far from the sea.
    let mut q: std::collections::VecDeque<usize> = (0..cols * rows).filter(|&i| g.base[i] <= 0.0).collect();
    let mut far = vec![u32::MAX; cols * rows];
    q.iter().for_each(|&i| far[i] = 0);
    while let Some(i) = q.pop_front() {
        for (n, _) in g.near(i).take(4) {
            if far[n] == u32::MAX {
                far[n] = far[i] + 1;
                q.push_back(n);
            }
        }
    }
    g.inland = far.into_iter().map(|f| f as f32 * cell as f32).collect();
    g
}

/// The cheapest way over the ground from `from` until `done`, on every `step`th cell.
fn wander(g: &Ground, from: Pt, step: usize, cost: impl Fn(usize) -> Option<f64>, done: impl Fn(usize) -> bool) -> Option<Vec<usize>> {
    let snap = |v: f64| ((v / g.cell / step as f64).round() * step as f64) as usize;
    let start = snap(from.1).min(g.rows - 1) * g.cols + snap(from.0).min(g.cols - 1);
    let mut best: HashMap<usize, (f64, usize)> = HashMap::new();
    let mut heap = BinaryHeap::new();
    best.insert(start, (0.0, start));
    heap.push(Reverse((0u64, start)));
    while let Some(Reverse((k, i))) = heap.pop() {
        let so_far = best[&i].0;
        if (so_far * 1000.0) as u64 != k {
            continue;
        }
        if done(i) {
            let mut path = vec![i];
            let mut at = i;
            while best[&at].1 != at {
                at = best[&at].1;
                path.push(at);
            }
            path.reverse();
            return Some(path);
        }
        let (c, r) = ((i % g.cols) as i32, (i / g.cols) as i32);
        for (dx, dy) in [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)] {
            let (x, y) = (c + dx * step as i32, r + dy * step as i32);
            if x < 0 || y < 0 || x >= g.cols as i32 || y >= g.rows as i32 {
                continue;
            }
            let n = y as usize * g.cols + x as usize;
            let Some(k) = cost(n) else { continue };
            let climb = (g.high[n] - g.high[i]).abs() as f64;
            let run = (f64::from(dx * dx + dy * dy)).sqrt() * step as f64 * g.cell;
            let total = so_far + run * k + climb * 7.0;
            if best.get(&n).is_none_or(|b| total < b.0) {
                best.insert(n, (total, i));
                heap.push(Reverse(((total * 1000.0) as u64, n)));
            }
        }
    }
    None
}

struct Water {
    /// Points and width in metres.
    rivers: Vec<(String, Vec<Pt>, Vec<f64>)>,
    lakes: Vec<(String, Pt, Vec<Pt>, f64)>,
}

fn rivers(g: &mut Ground, d: &mut Dice, namer: &mut Namer) -> Water {
    // Let the sea rise: each cell drains to the one that flooded it.
    let n = g.cols * g.rows;
    let mut from = vec![usize::MAX; n];
    let mut order = Vec::new();
    let mut heap = BinaryHeap::new();
    let level = |v: f32| (v * 1000.0) as i64;
    for i in 0..n {
        if g.base[i] <= 0.0 && g.near(i).any(|(k, _)| g.base[k] > 0.0) {
            heap.push(Reverse((0, i)));
            from[i] = i;
        }
    }
    while let Some(Reverse((h, i))) = heap.pop() {
        order.push(i);
        for (k, _) in g.near(i) {
            if from[k] == usize::MAX && g.base[k] > 0.0 {
                from[k] = i;
                heap.push(Reverse((h.max(level(g.high[k])), k)));
            }
        }
    }
    let mut flow = vec![1.0f32; n];
    let mut ups: HashMap<usize, Vec<usize>> = HashMap::new();
    let least = (900_000.0 / (g.cell * g.cell)) as f32;
    for &i in order.iter().rev() {
        if from[i] != i {
            flow[from[i]] += flow[i];
            if flow[i] > least {
                ups.entry(from[i]).or_default().push(i);
            }
        }
    }
    let mut starts: Vec<usize> = order.iter().copied().filter(|&i| from[i] == i && flow[i] > least * 3.0).collect();
    starts.sort_by(|a, b| flow[*b].total_cmp(&flow[*a]));
    let mut out = Water { rivers: Vec::new(), lakes: Vec::new() };
    let mut todo: Vec<(usize, bool)> = starts.iter().map(|&s| (s, true)).collect();
    todo.reverse();
    while let Some((start, main)) = todo.pop() {
        let mut path = vec![start];
        let mut at = start;
        while let Some(next) = ups.get(&at).cloned() {
            let up = next.iter().copied().filter(|k| !path.contains(k)).max_by(|a, b| flow[*a].total_cmp(&flow[*b]));
            let Some(up) = up else { break };
            for &other in next.iter().filter(|&&k| k != up) {
                // Remembered with the place where it joins.
                ups.entry(usize::MAX - other).or_default().push(at);
                todo.insert(0, (other, false));
            }
            path.push(up);
            at = up;
        }
        let mut cells = path.clone();
        if !main {
            if let Some(j) = ups.get(&(usize::MAX - start)) {
                cells.insert(0, j[0]);
            }
        }
        if cells.len() < 14 {
            continue;
        }
        let mut p: Vec<Pt> = cells.iter().map(|&i| g.place(i)).collect();
        for q in p.iter_mut().skip(1) {
            *q = add(*q, (d.range(-0.5, 0.5) * g.cell, d.range(-0.5, 0.5) * g.cell));
        }
        relax(&mut p, 5);
        let wide: Vec<f64> = cells.iter().map(|&i| ((flow[i] as f64 * g.cell * g.cell / 1e6).sqrt() * 5.2).clamp(2.5, 70.0)).collect();
        for (c, w) in cells.iter().zip(&wide) {
            if *w > 5.0 {
                g.river[*c] = true;
            }
        }
        let name = if out.rivers.len() < 14 && cells.len() > 40 { namer.thing(d, Kind::River, "") } else { String::new() };
        out.rivers.push((name, p, wide));
    }
    // A lake or two where a river is still small.
    let many = 2 + n / 700_000 * 2;
    let mut tries = 0;
    while out.lakes.len() < many && tries < 400 && !out.rivers.is_empty() {
        tries += 1;
        let (_, p, w) = &out.rivers[d.upto(out.rivers.len().min(12))];
        let i = p.len() / 3 + d.upto(p.len() / 2);
        let (at, r) = (p[i.min(p.len() - 1)], d.range(200.0, 330.0) * if n > 700_000 { 2.4 } else { 1.0 });
        let Some(c) = g.cell_of(at) else { continue };
        if w[i.min(w.len() - 1)] > 30.0 || g.inland[c] < 3.0 * r as f32 || out.lakes.iter().any(|l| dist(l.1, at) < 9.0 * r) {
            continue;
        }
        let mut ring = blob(d, at, r, 40);
        let rough = Noise(d.roll());
        ring.iter_mut().for_each(|p| *p = add(*p, mul(unit(sub(*p, at)), r * 0.3 * rough.layers(mul(*p, 1.0 / 130.0), 3))));
        let reach = (1.6 * r / g.cell) as i32;
        let (cc, cr) = ((c % g.cols) as i32, (c / g.cols) as i32);
        for (x, y) in (-reach..=reach).flat_map(|y| (-reach..=reach).map(move |x| (cc + x, cr + y))) {
            let k = y as usize * g.cols + x as usize;
            if inside(g.place(k), &ring) {
                g.lake[k] = true;
            }
        }
        out.lakes.push((namer.thing(d, Kind::Water, ""), at, ring, r));
    }
    out
}

fn settle(plan: &Plan, g: &Ground, d: &mut Dice, namer: &mut Namer) -> Vec<Town> {
    let mut out: Vec<Town> = Vec::new();
    let islet = (plan.wide * 0.83, plan.tall * 0.2);
    let mut count = 0;
    for &(kind, streets) in &plan.towns {
        let reach = (streets as f64 * 17_500.0 / PI).sqrt().max(150.0) * 1.12;
        let mut best = (f64::MIN, (0.0, 0.0));
        let last = kind == Kind::Hamlet && count == 0;
        count += (kind == Kind::Hamlet) as usize;
        for _ in 0..6000 {
            let p = if last { add(islet, (d.range(-900.0, 900.0), d.range(-900.0, 900.0))) } else { (d.part() * plan.wide, d.part() * plan.tall) };
            let Some(i) = g.cell_of(p) else { continue };
            if g.base[i] <= 0.0 || g.lake[i] || (g.piece[i] != 1) != last {
                continue;
            }
            let shore = g.inland[i] as f64;
            if shore < 90.0 || shore < reach * 0.22 {
                continue;
            }
            let room = out.iter().map(|t| dist(t.at, p) - (t.reach + reach) * 1.25).fold(f64::MAX, f64::min);
            if room < 350.0 && !last {
                continue;
            }
            let mut s = d.range(0.0, 1.2) - g.high[i] as f64 / 90.0 - g.slope(i) * 5.0;
            // The first are harbours; the others like the coast, a river, or being alone.
            let coast = 1.0 - (shore - reach * 0.4).abs() / (reach + 500.0);
            s += coast.max(-1.0) * match out.len() { 0 => 6.0, 1..=3 => 3.0, n if n % 3 == 0 => 2.0, _ => 0.0 };
            if g.near(i).any(|(n, _)| g.river[n]) {
                s += 1.0;
            }
            s += (room / 4000.0).min(1.0) * 0.8;
            if out.is_empty() {
                s -= dist(p, (plan.wide * 0.5, plan.tall * 0.55)) / plan.wide * 5.0;
            }
            if s > best.0 {
                best = (s, p);
            }
        }
        if best.0 == f64::MIN {
            continue;
        }
        let mut parts = Vec::new();
        for _ in 0..3 + streets / 45 {
            let a = d.part() * TAU;
            let at = add(best.1, mul((a.cos(), a.sin()), reach * d.part().sqrt()));
            parts.push((at, d.part() * FRAC_PI_2, d.upto(5) as u8));
        }
        out.push(Town { at: best.1, kind, streets, reach, name: namer.town(d), parts });
    }
    out
}

impl Draft {
    /// Roads from town to town, sharing the way where they can.
    fn country(&mut self) {
        let step = 3;
        let mut net: HashMap<usize, u32> = HashMap::new();
        let snap = |g: &Ground, p: Pt| {
            let k = |v: f64| ((v / g.cell / step as f64).round() * step as f64) as usize;
            k(p.1).min(g.rows - 1) * g.cols + k(p.0).min(g.cols - 1)
        };
        let mut jobs: Vec<(usize, Option<usize>, Road)> = (0..self.towns.len()).map(|i| (i, None, match self.towns[i].kind { Kind::City | Kind::Town => Road::Main, Kind::Village => Road::Second, _ => Road::Street })).collect();
        // Some ways round, so that there is more than one way to most places.
        for i in 0..self.towns.len() {
            let mut near: Vec<usize> = (0..self.towns.len()).filter(|&j| j != i).collect();
            near.sort_by(|a, b| dist(self.towns[*a].at, self.towns[i].at).total_cmp(&dist(self.towns[*b].at, self.towns[i].at)));
            for &j in near.iter().take(if self.towns[i].kind == Kind::Hamlet { 2 } else { 4 }) {
                let small = |k: usize| self.towns[k].kind == Kind::Hamlet || self.towns[k].kind == Kind::Village;
                jobs.push((i, Some(j), if small(i) && small(j) { Road::Street } else { Road::Second }));
            }
        }
        for (i, to, road) in jobs {
            let g = &self.ground;
            let (from, piece) = (self.towns[i].at, g.cell_of(self.towns[i].at).map_or(1, |c| g.piece[c]));
            let start = snap(g, from);
            let cost = |n: usize| {
                if g.base[n] <= 0.012 || g.lake[n] || g.near(n).any(|(k, _)| g.lake[k]) {
                    return None;
                }
                let water = g.river[n] || g.near(n).any(|(k, _)| g.river[k]);
                Some(if net.contains_key(&n) { 0.42 } else { 1.0 } + if water { 3.0 } else { 0.0 } + (g.inland[n] < 130.0) as u8 as f64)
            };
            let goal = to.map(|j| snap(g, self.towns[j].at));
            let path = if net.is_empty() || to.is_none() && !self.towns[..i].iter().any(|t| g.cell_of(t.at).is_some_and(|c| g.piece[c] == piece)) {
                // The first on its island: a road through the middle, along the shore.
                let far = add(from, mul(turn((1.0, 0.0), self.d.part() * TAU), self.towns[i].reach * 0.8));
                let far = snap(g, far);
                wander(g, from, step, |n| (g.base[n] > 0.012 && !g.lake[n]).then_some(1.0), |n| n == far)
            } else {
                wander(g, from, step, cost, |n| goal.map_or(net.contains_key(&n) && n != start, |t| n == t))
            };
            let Some(path) = path else { continue };
            // Only the parts that aren't a road yet.
            let mut run: Vec<usize> = Vec::new();
            let mut runs: Vec<Vec<usize>> = Vec::new();
            for w in path.windows(2) {
                let old = net.contains_key(&w[0]) && net.contains_key(&w[1]);
                if !old {
                    if run.is_empty() {
                        run.push(w[0]);
                    }
                    run.push(w[1]);
                    if net.contains_key(&w[1]) {
                        runs.push(std::mem::take(&mut run));
                    }
                }
            }
            if run.len() > 1 {
                runs.push(run);
            }
            for run in runs {
                if to.is_some() && run.len() < 7 {
                    continue; // a shortcut hardly shorter
                }
                let ends = [run[0], run[run.len() - 1]].map(|c| net.get(&c).copied());
                let mut p: Vec<Pt> = run.iter().map(|&c| add(self.ground.place(c), (self.d.range(-0.7, 0.7) * self.ground.cell, self.d.range(-0.7, 0.7) * self.ground.cell))).collect();
                let last = p.len() - 1;
                for (k, e) in [(0, ends[0]), (last, ends[1])] {
                    if let Some(n) = e {
                        p[k] = self.nodes[n as usize];
                    }
                }
                relax(&mut p, 3);
                let fine = curve(&p, 3);
                let mut ids = Vec::new();
                for (k, q) in fine.iter().enumerate() {
                    let old = if k == 0 { ends[0] } else if k + 1 == fine.len() { ends[1] } else { None };
                    let id = old.unwrap_or_else(|| self.node(*q));
                    if k % 3 == 0 {
                        net.entry(run[k / 3]).or_insert(id);
                    }
                    ids.push(id);
                }
                let toward = to.unwrap_or(i);
                let name = format!("{} Road", self.towns[toward].name);
                let name = if self.ways.iter().any(|w| w.name == name) { format!("Old {name}") } else { name };
                let name = if self.ways.iter().any(|w| w.name == name) { String::new() } else { name };
                self.way(ids, road, name, None);
            }
        }
        // Inside a town a road has a name of its own.
        for w in 0..self.ways.len() {
            let nodes = std::mem::take(&mut self.ways[w].nodes);
            let (road, name) = (self.ways[w].road, self.ways[w].name.clone());
            let home = |s: &Self, n: u32| {
                let p = s.nodes[n as usize];
                s.towns.iter().position(|t| dist(t.at, p) < t.reach * 0.95)
            };
            let mut runs: Vec<(Option<usize>, Vec<u32>)> = Vec::new();
            for &n in &nodes {
                let h = home(self, n);
                match runs.last_mut() {
                    Some((old, run)) if *old == h || run.len() < 4 => run.push(n),
                    Some((_, run)) => {
                        let join = run[run.len() - 1];
                        runs.push((h, vec![join, n]));
                    }
                    None => runs.push((h, vec![n])),
                }
            }
            // Long ones change their name on the way through.
            let mut first = true;
            for (h, run) in runs {
                for part in cut_long(&run, if h.is_some() { 24 } else { usize::MAX }) {
                    let name = match h {
                        Some(t) => self.namer.street(&mut self.d, t, road, true, false),
                        None => name.clone(),
                    };
                    if first {
                        self.ways[w].nodes = part;
                        self.ways[w].name = name;
                        self.ways[w].town = h;
                        first = false;
                    } else {
                        self.way(part, road, name, h);
                    }
                }
            }
        }
        // The squares hold pieces by way: do them again.
        self.grid.clear();
        for w in 0..self.ways.len() {
            for k in 1..self.ways[w].nodes.len() {
                self.enter(self.ways[w].nodes[k - 1], self.ways[w].nodes[k], w as u32);
            }
        }
    }

    /// Streets grow from the roads, and from each other, outwards from the middle.
    fn streets(&mut self, t: usize) {
        #[derive(PartialEq)]
        struct Sprout {
            key: f64,
            from: u32,
            dir: Pt,
            long: bool,
        }
        impl Eq for Sprout {}
        impl PartialOrd for Sprout {
            fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> { Some(self.cmp(o)) }
        }
        impl Ord for Sprout {
            fn cmp(&self, o: &Self) -> std::cmp::Ordering { o.key.total_cmp(&self.key).then(o.from.cmp(&self.from)) }
        }
        let (centre, reach, want) = (self.towns[t].at, self.towns[t].reach, self.towns[t].streets);
        let mut heap: BinaryHeap<Sprout> = BinaryHeap::new();
        let bend = Noise(self.d.roll());
        let key = |d: &mut Dice, p: Pt| dist(p, centre) / reach + d.range(0.0, 0.3);
        for w in 0..self.ways.len() {
            let nodes = self.ways[w].nodes.clone();
            for k in (1..nodes.len().saturating_sub(1)).step_by(2) {
                let p = self.nodes[nodes[k] as usize];
                if dist(p, centre) < reach * 1.05 {
                    let along = unit(sub(self.nodes[nodes[k + 1] as usize], self.nodes[nodes[k - 1] as usize]));
                    for side in [1.0, -1.0] {
                        let long = self.d.chance(0.25);
                        heap.push(Sprout { key: key(&mut self.d, p), from: nodes[k], dir: mul(left(along), side), long });
                    }
                }
            }
        }
        let mut made = 0;
        while let Some(s) = heap.pop() {
            if made >= want {
                break;
            }
            let start = self.nodes[s.from as usize];
            let core = dist(start, centre) < (reach * 0.3).min(520.0);
            // Not at a sharp angle to what is there.
            let sharp = self.near(start, start, 2.0).iter().any(|&(a, b, _)| {
                let other = if a == s.from { b } else if b == s.from { a } else { return false };
                dot(unit(sub(self.nodes[other as usize], start)), s.dir) > 0.62
            });
            if sharp {
                continue;
            }
            let most = if s.long { 14 + self.d.upto(16) } else { 3 + self.d.upto(8) };
            let gap = if core { 34.0 } else { 46.0 };
            let (mut pos, mut dir, mut ids) = (start, s.dir, vec![s.from]);
            let mut joined = false;
            for k in 0..most {
                let part = self.towns[t].parts.iter().min_by(|a, b| dist(a.0, pos).total_cmp(&dist(b.0, pos))).copied().unwrap_or((centre, 0.0, 0));
                let angle = dir.1.atan2(dir.0);
                let pull = |to: f64| {
                    let off = (to - angle).rem_euclid(FRAC_PI_2);
                    if off > FRAC_PI_2 / 2.0 { off - FRAC_PI_2 } else { off }
                };
                let by = match part.2 {
                    _ if core => pull((pos.1 - centre.1).atan2(pos.0 - centre.0)) * 0.3 + self.d.range(-0.12, 0.12),
                    0..=2 => pull(part.1) * 0.7,
                    3 => bend.at(mul(pos, 1.0 / 260.0)) * 0.55,
                    _ => pull((pos.1 - part.0 .1).atan2(pos.0 - part.0 .0)) * 0.4,
                };
                dir = turn(dir, by);
                let next = add(pos, mul(dir, self.d.range(27.0, 37.0)));
                if self.wet(next) || dist(next, centre) > reach * 1.7 || self.fence.stops(pos, next, 14.0) {
                    break;
                }
                // Into the first street in the way, a little ahead too.
                let ahead = add(pos, mul(sub(next, pos), 1.55));
                let near = self.near(pos, ahead, 60.0);
                let mut hit: Option<(f64, u32, u32, u32)> = None;
                for &(a, b, w) in &near {
                    if ids.contains(&a) || ids.contains(&b) {
                        continue;
                    }
                    if let Some(t) = meets(pos, ahead, self.nodes[a as usize], self.nodes[b as usize]) {
                        if hit.is_none_or(|h| t < h.0) {
                            hit = Some((t, a, b, w));
                        }
                    }
                }
                if let Some((t, a, b, w)) = hit {
                    let at = add(pos, mul(sub(ahead, pos), t));
                    // Too slanting makes a sliver: better to stop short.
                    let slant = dot(dir, unit(sub(self.nodes[b as usize], self.nodes[a as usize]))).abs();
                    if slant < 0.8 {
                        let n = self.split(a, b, w, at);
                        if !ids.contains(&n) && dist(self.nodes[n as usize], pos) > 6.0 {
                            ids.push(n);
                            joined = true;
                        }
                    }
                    break;
                }
                let crowded = near.iter().any(|&(a, b, _)| a != s.from && b != s.from && !ids.contains(&a) && !ids.contains(&b) && off_segment(next, self.nodes[a as usize], self.nodes[b as usize]) < gap);
                let beside = k == 0 && near.iter().any(|&(a, b, _)| (a == s.from || b == s.from) && off_segment(next, self.nodes[a as usize], self.nodes[b as usize]) < 17.0);
                if beside {
                    break;
                }
                if crowded {
                    // Bend into the street that is in the way.
                    let mut to: Option<(f64, u32)> = None;
                    for &(a, b, _) in &near {
                        for n in [a, b] {
                            let q = self.nodes[n as usize];
                            let far = dist(q, pos);
                            if n != s.from && !ids.contains(&n) && far > 14.0 && far < 85.0 && dot(unit(sub(q, pos)), dir) > 0.6 && to.is_none_or(|t| far < t.0) {
                                to = Some((far, n));
                            }
                        }
                    }
                    if let Some((_, n)) = to {
                        let q = self.nodes[n as usize];
                        let last = ids[ids.len() - 1];
                        let clear = !near.iter().any(|&(a, b, _)| ![a, b].contains(&n) && ![a, b].contains(&last) && meets(pos, q, self.nodes[a as usize], self.nodes[b as usize]).is_some());
                        // Not along a street that leaves there already.
                        let apart = !near.iter().any(|&(a, b, _)| (a == n || b == n) && dot(unit(sub(self.nodes[if a == n { b } else { a } as usize], q)), unit(sub(pos, q))) > 0.8);
                        if clear && apart && !self.fence.stops(pos, add(pos, mul(sub(q, pos), 0.9)), 0.0) {
                            ids.push(n);
                            joined = true;
                        }
                    }
                    break;
                }
                ids.push(self.node(next));
                pos = next;
            }
            if ids.len() < if joined { 2 } else { 3 } {
                continue;
            }
            if ids.len() == 2 && dist(start, self.nodes[ids[1] as usize]) < 25.0 {
                continue;
            }
            let road = if s.long && ids.len() > 11 && self.d.chance(0.35) { Road::Second } else { Road::Street };
            let name = self.namer.street(&mut self.d, t, road, core, !joined);
            let every = if core { 2 } else { 3 };
            let mut k = 1 + self.d.upto(2);
            while k < ids.len() - joined as usize {
                let p = self.nodes[ids[k] as usize];
                let along = unit(sub(self.nodes[ids[(k + 1).min(ids.len() - 1)] as usize], self.nodes[ids[k - 1] as usize]));
                for side in [1.0, -1.0] {
                    if self.d.chance(0.86) {
                        let long = self.d.chance(0.2);
                        heap.push(Sprout { key: key(&mut self.d, p), from: ids[k], dir: mul(left(along), side), long });
                    }
                }
                k += every + self.d.upto(2) - (every == 3 && self.d.chance(0.35)) as usize;
            }
            self.way(ids, road, name, Some(t));
            made += 1;
        }
    }

    fn degree(&self) -> Vec<u32> {
        let mut n = vec![0; self.nodes.len()];
        for w in &self.ways {
            for (i, &k) in w.nodes.iter().enumerate() {
                n[k as usize] += if i == 0 || i + 1 == w.nodes.len() { 1 } else { 2 };
            }
        }
        n
    }

    /// Footpaths from dead ends to the next street.
    fn cuts(&mut self) {
        let degree = self.degree();
        for w in 0..self.ways.len() {
            let (Some(town), Some(&end)) = (self.ways[w].town, self.ways[w].nodes.last()) else { continue };
            if degree[end as usize] != 1 || !self.d.chance(0.55) {
                continue;
            }
            let p = self.nodes[end as usize];
            let mut best: Option<(f64, u32)> = None;
            for (a, b, v) in self.near(p, p, 95.0) {
                if v as usize == w || self.ways[v as usize].road > Road::Service {
                    continue;
                }
                for n in [a, b] {
                    let far = dist(self.nodes[n as usize], p);
                    if far > 18.0 && far < 95.0 && best.is_none_or(|b| far < b.0) {
                        best = Some((far, n));
                    }
                }
            }
            let Some((far, n)) = best else { continue };
            let q = self.nodes[n as usize];
            let blocked = self.fence.stops(p, add(p, mul(sub(q, p), 0.9)), 0.0)
                || self.near(p, q, 1.0).iter().any(|&(a, b, _)| a != end && b != end && a != n && b != n && meets(p, q, self.nodes[a as usize], self.nodes[b as usize]).is_some());
            if blocked {
                continue;
            }
            let steep = (self.ground.height(p) - self.ground.height(q)).abs() / far > 0.09;
            let road = if steep { Road::Steps } else { Road::Path };
            let name = if self.d.chance(0.6) { self.namer.street(&mut self.d, town, road, true, false) } else { String::new() };
            self.way(vec![end, n], road, name, Some(town));
        }
    }

    /// Turn a crossing of big roads into a ring.
    fn ring(&mut self, n: u32, r: f64) {
        let at = self.nodes[n as usize];
        // Going round to the left as seen from above: people here drive on the right.
        let ids: Vec<u32> = (0..10).map(|i| -(i as f64) / 10.0 * TAU).map(|a| self.node(add(at, (a.cos() * r, a.sin() * r)))).collect();
        let nearest = |s: &Self, p: Pt| ids.iter().copied().min_by(|a, b| dist(s.nodes[*a as usize], p).total_cmp(&dist(s.nodes[*b as usize], p))).unwrap_or(n);
        for w in 0..self.ways.len() {
            let Some(k) = self.ways[w].nodes.iter().position(|&m| m == n) else { continue };
            // Nothing of the way may stay inside the ring.
            let nodes = self.ways[w].nodes.clone();
            let outside = |m: &&u32| dist(self.nodes[**m as usize], at) > r + 4.0;
            let mut before: Vec<u32> = nodes[..k].iter().copied().take_while(|m| outside(&m)).collect();
            let mut after: Vec<u32> = nodes[k + 1..].iter().copied().skip_while(|m| !outside(&m)).collect();
            if let Some(&l) = before.last() {
                before.push(nearest(self, self.nodes[l as usize]));
            }
            if let Some(&f) = after.first() {
                after.insert(0, nearest(self, self.nodes[f as usize]));
            }
            if before.is_empty() {
                std::mem::swap(&mut before, &mut after);
            }
            let (road, name, town) = (self.ways[w].road, self.ways[w].name.clone(), self.ways[w].town);
            self.ways[w].nodes = before;
            if !after.is_empty() {
                self.way(after, road, name, town);
            }
        }
        let mut round = ids.clone();
        round.push(ids[0]);
        let w = self.way(round, Road::Second, String::new(), None);
        self.ways[w].one_way = true;
        self.ways[w].roundabout = true;
    }

    fn regrid(&mut self) {
        self.ways.retain(|w| w.nodes.len() > 1);
        self.grid.clear();
        for w in 0..self.ways.len() {
            for k in 1..self.ways[w].nodes.len() {
                self.enter(self.ways[w].nodes[k - 1], self.ways[w].nodes[k], w as u32);
            }
        }
    }
}

fn cut_long(run: &[u32], most: usize) -> Vec<Vec<u32>> {
    let parts = run.len().div_ceil(most).max(1);
    let size = run.len().div_ceil(parts);
    let mut out = Vec::new();
    let mut at = 0;
    while at + 1 < run.len() {
        let end = if run.len() - at - 1 < size + size / 2 { run.len() - 1 } else { at + size };
        out.push(run[at..=end].to_vec());
        at = end;
    }
    out
}

/// Buildings, as boxes turned any way.
struct Built {
    grid: HashMap<(i32, i32), Vec<u32>>,
    boxes: Vec<[Pt; 4]>,
}

impl Built {
    fn cells(b: &[Pt; 4]) -> impl Iterator<Item = (i32, i32)> {
        let k = |v: f64| (v / 50.0).floor() as i32;
        let lo = |f: fn(&Pt) -> f64| k(b.iter().map(f).fold(f64::MAX, f64::min));
        let hi = |f: fn(&Pt) -> f64| k(b.iter().map(f).fold(f64::MIN, f64::max));
        let (x0, x1, y0, y1) = (lo(|p| p.0), hi(|p| p.0), lo(|p| p.1), hi(|p| p.1));
        (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (x, y)))
    }

    fn free(&self, b: &[Pt; 4]) -> bool {
        let apart = |a: &[Pt; 4], b: &[Pt; 4]| {
            [(0, 1), (1, 2)].into_iter().any(|(i, j)| {
                let axis = left(sub(a[j], a[i]));
                let on = |s: &[Pt; 4]| s.iter().map(|p| dot(*p, axis)).fold((f64::MAX, f64::MIN), |m, v| (m.0.min(v), m.1.max(v)));
                let (p, q) = (on(a), on(b));
                p.1 <= q.0 + 0.01 || q.1 <= p.0 + 0.01
            })
        };
        Self::cells(b).filter_map(|c| self.grid.get(&c)).flatten().all(|&i| apart(b, &self.boxes[i as usize]) || apart(&self.boxes[i as usize], b))
    }

    fn put(&mut self, b: [Pt; 4]) {
        let id = self.boxes.len() as u32;
        self.boxes.push(b);
        for c in Self::cells(&b) {
            self.grid.entry(c).or_default().push(id);
        }
    }
}

fn boxed(at: Pt, along: Pt, wide: f64, deep: f64) -> [Pt; 4] {
    let (a, b) = (mul(along, wide / 2.0), mul(left(along), deep / 2.0));
    [sub(sub(at, a), b), sub(add(at, a), b), add(add(at, a), b), add(sub(at, a), b)]
}

/// Half the width a road takes, in metres.
fn half(road: Road) -> f64 {
    match road {
        Road::Motorway => 11.0,
        Road::Main => 9.0,
        Road::Second => 8.0,
        Road::Street => 6.5,
        Road::Service => 4.0,
        _ => 2.0,
    }
}

impl Draft {
    fn clear_of_roads(&self, b: &[Pt; 4], room: f64) -> bool {
        let (lo, hi) = (b.iter().fold((f64::MAX, f64::MAX), |m, p| (m.0.min(p.0), m.1.min(p.1))), b.iter().fold((f64::MIN, f64::MIN), |m, p| (m.0.max(p.0), m.1.max(p.1))));
        let probes: Vec<Pt> = (0..4).flat_map(|i| [b[i], mul(add(b[i], b[(i + 1) % 4]), 0.5)]).collect();
        self.near(lo, hi, 14.0).iter().all(|&(a, c, w)| {
            let (a, c, h) = (self.nodes[a as usize], self.nodes[c as usize], half(self.ways[w as usize].road) + room);
            probes.iter().all(|&p| off_segment(p, a, c) >= h) && (0..4).all(|i| meets(b[i], b[(i + 1) % 4], a, c).is_none())
        }) && (0..4).all(|i| !self.fence.stops(b[i], b[(i + 1) % 4], 3.0) && !self.wet(b[i]))
    }

    /// A free spot beside a street for something `wide` by `deep`, not far from `near`.
    fn plot(&mut self, built: &Built, t: usize, wide: f64, deep: f64, reach: f64) -> Option<(Pt, Pt)> {
        let ways: Vec<usize> = (0..self.ways.len()).filter(|&w| self.ways[w].town == Some(t) && self.ways[w].road <= Road::Street && dist(self.nodes[self.ways[w].nodes[0] as usize], self.towns[t].at) < reach).collect();
        for _ in 0..240 {
            let w = *ways.get(self.d.upto(ways.len()))?;
            let nodes = &self.ways[w].nodes;
            let k = self.d.upto(nodes.len() - 1);
            let (a, b) = (self.nodes[nodes[k] as usize], self.nodes[nodes[k + 1] as usize]);
            let along = unit(sub(b, a));
            let side = if self.d.chance(0.5) { 1.0 } else { -1.0 };
            let at = add(mul(add(a, b), 0.5), mul(left(along), side * (half(self.ways[w].road) + 4.0 + deep / 2.0)));
            let face = mul(along, side);
            if built.free(&boxed(at, face, wide + 6.0, deep + 6.0)) && self.clear_of_roads(&boxed(at, face, wide, deep), 2.0) {
                return Some((at, face));
            }
        }
        None
    }
}

/// How many of each a town has, by its number of streets.
fn wants(kind: Kind, streets: usize) -> usize {
    use Kind::*;
    let per = |n: usize| streets / n;
    match kind {
        Library => per(500) + (streets > 40) as usize,
        Church => per(110) + 1,
        School => per(160) + (streets > 25) as usize,
        Pub => per(45) + 1,
        Cafe => per(60) + (streets > 20) as usize,
        Restaurant => per(120),
        Bakery => per(90) + (streets > 20) as usize,
        Shop => per(50) + (streets > 10) as usize,
        Pharmacy => per(170) + (streets > 30) as usize,
        Hospital => (streets > 250) as usize,
        Doctor => per(260) + (streets > 35) as usize,
        Police => (streets > 100) as usize,
        PostOffice => per(900) + (streets > 20) as usize,
        TownHall => (streets > 100) as usize,
        Museum => per(280) + (streets > 100) as usize,
        Theatre => (streets > 300) as usize + per(1200),
        Hotel => per(300) + (streets > 100) as usize,
        Market => (streets > 110) as usize,
        Fountain => per(400),
        Monument => (streets > 300) as usize,
        Playground => per(180),
        Toilets => per(200) + (streets > 100) as usize,
        BicycleShop => per(500) + (streets > 100) as usize,
        Bank => per(400) + (streets > 100) as usize,
        BusStop => per(60),
        _ => 0,
    }
}

/// Benches, taps, food shops and cash machines, and when everything is open. With dice
/// of its own, so that the rest of the island stays where it was.
fn comforts(plan: &Plan, s: &Draft, things: &mut Vec<Thing>, units: &dyn Fn(Pt) -> atlas_core::canvas::P) {
    let mut d = Dice::new(plan.seed + 50);
    let mut paths: Vec<Vec<usize>> = vec![Vec::new(); s.towns.len()];
    let mut streets = paths.clone();
    for (i, w) in s.ways.iter().enumerate().filter(|w| w.1.nodes.len() > 1) {
        if let Some(t) = w.town {
            match w.road {
                Road::Path => paths[t].push(i),
                Road::Street | Road::Second => streets[t].push(i),
                _ => {}
            }
        }
    }
    let spot = |d: &mut Dice, w: usize| {
        let n = &s.ways[w].nodes;
        let i = d.upto(n.len() - 1);
        let (a, b) = (s.nodes[n[i] as usize], s.nodes[n[i + 1] as usize]);
        let side = if d.chance(0.5) { 1.0 } else { -1.0 };
        let far = d.range(0.25, 0.75);
        add(add(a, mul(sub(b, a), far)), mul(left(unit(sub(b, a))), side * (half(s.ways[w].road) + 2.5)))
    };
    for (t, town) in s.towns.iter().enumerate() {
        let n = town.streets;
        let wants = [(Kind::Grocer, n / 60 + (n > 12) as usize), (Kind::Cash, n / 150 + (n > 25) as usize), (Kind::Drinking, n / 70 + (n > 20) as usize), (Kind::Toilets, n / 160 + (n > 20) as usize), (Kind::Bench, n / 5)];
        for (kind, many) in wants {
            for _ in 0..many {
                let outside = matches!(kind, Kind::Bench | Kind::Drinking);
                let from = if outside && !paths[t].is_empty() && d.chance(0.6) { &paths[t] } else { &streets[t] };
                if from.is_empty() {
                    continue;
                }
                let w = *d.pick(from);
                let at = spot(&mut d, w);
                let name = match kind {
                    Kind::Grocer => format!("{} {}", d.pick(&["Larder", "Green Basket", "Pantry", "Barrow", "Good Turnip"]), d.pick(&["Stores", "Food Hall", "Grocery", "Market", "and Sons"])),
                    _ => String::new(),
                };
                things.push(Thing { kind, rank: match kind { Kind::Grocer => 30, Kind::Drinking => 20, Kind::Bench => 1, _ => 12 }, name, at: units(at), town: Some(t), hours: String::new(), height: None });
            }
        }
    }
    for t in things.iter_mut() {
        let usual: &[&str] = match t.kind {
            Kind::Cafe => &["Mo-Sa 08:00-17:00; Su 09:00-16:00", "Mo-Fr 07:00-16:00; Sa,Su 09:00-15:00", "Tu-Su 09:00-18:00"],
            Kind::Pub => &["Mo-Th 16:00-23:00; Fr,Sa 12:00-01:00; Su 12:00-22:30", "Mo-Su 11:00-23:00"],
            Kind::Restaurant => &["Tu-Su 12:00-14:30,18:00-22:00", "Mo-Su 17:00-23:00", "We-Su 18:00-24:00"],
            Kind::Bakery => &["Mo-Sa 06:30-14:00", "Tu-Sa 07:00-13:00; Su 08:00-11:00"],
            Kind::Shop | Kind::BicycleShop => &["Mo-Sa 09:00-17:30; PH off", "Tu-Sa 10:00-18:00"],
            Kind::Grocer => &["Mo-Sa 07:00-21:00; Su 09:00-18:00", "Mo-Su 06:00-24:00", "24/7"],
            Kind::Market => &["We,Sa 07:00-13:00"],
            Kind::Pharmacy => &["Mo-Fr 08:30-18:30; Sa 09:00-13:00; PH off", "Mo-Sa 09:00-19:00; Su 11:00-15:00"],
            Kind::Doctor => &["Mo-Fr 08:00-12:00, Mo,Tu,Th 14:00-17:00; PH off", "by appointment"],
            Kind::Library => &["Tu-Fr 10:00-19:00; Sa 10:00-14:00; PH off"],
            Kind::PostOffice | Kind::Bank => &["Mo-Fr 09:00-12:30,14:00-17:00", "Mo-Fr 09:00-16:30; Sa 09:00-12:00"],
            Kind::Museum => &["Tu-Su 10:00-17:00", "Apr-Oct: Tu-Su 10:00-17:00"],
            Kind::Toilets => &["24/7", "Mo-Su 07:00-21:00", "Mo-Su 08:00-18:00"],
            Kind::Hospital | Kind::Police => &["24/7"],
            _ => continue,
        };
        // Of some places nobody has written it down, as anywhere.
        let known = d.chance(0.85);
        let hours = *d.pick(usual);
        if known {
            t.hours = hours.into();
        }
    }
}

pub fn make(plan: &Plan) -> World {
    let mut d = Dice::new(plan.seed);
    let mut namer = Namer::new(&mut d);
    let mut g = ground(plan);
    let water = rivers(&mut g, &mut d, &mut namer);
    let coast: Vec<Vec<Pt>> = contour(&g.base, g.cols, g.rows, 0.0).into_iter().map(|r| r.into_iter().map(|p| mul(p, g.cell)).collect()).collect();
    let mut fence = Fence::new(80.0);
    coast.iter().for_each(|r| fence.ring(r, 8.0));
    for (_, p, w) in &water.rivers {
        p.windows(2).zip(w).for_each(|(s, w)| fence.add(s[0], s[1], w / 2.0));
    }
    water.lakes.iter().for_each(|l| fence.ring(&l.2, 4.0));
    let towns = settle(plan, &g, &mut d, &mut namer);
    let mut s = Draft { d, ground: g, fence, nodes: Vec::new(), ways: Vec::new(), grid: HashMap::new(), towns, namer };
    let mut areas: Vec<Area> = Vec::new();
    let mut lines: Vec<Line> = Vec::new();
    let mut things: Vec<Thing> = Vec::new();
    let units = |p: Pt| ((p.0 * UNITS).round() as i32, (p.1 * UNITS).round() as i32);
    let ring = |r: &[Pt]| r.iter().map(|&p| units(p)).collect::<Vec<_>>();
    for (i, t) in s.towns.iter().enumerate() {
        // Towns come first, so that a town's number is its thing's number.
        assert_eq!(things.len(), i);
        let rank = ((t.streets as f64).ln() * 32.0) as u8;
        things.push(Thing { kind: t.kind, rank, name: t.name.clone(), at: units(t.at), town: None, hours: String::new(), height: None });
    }
    s.country();

    // Railway: through the bigger towns, a little away from their middles.
    let mut stops: Vec<Pt> = Vec::new();
    {
        let mut order: Vec<usize> = (0..s.towns.len()).filter(|&i| s.towns[i].streets >= 100).take(9).collect();
        order.sort_by(|a, b| s.towns[*a].at.1.total_cmp(&s.towns[*b].at.1));
        let mut last: Option<Pt> = None;
        for i in order {
            let t = &s.towns[i];
            let g = &s.ground;
            let spot = (0..24).map(|k| add(t.at, mul(turn((1.0, 0.0), k as f64 / 24.0 * TAU), t.reach * 0.42))).filter(|&p| g.cell_of(p).is_some_and(|c| g.inland[c] > 250.0 && !g.lake[c]));
            let Some(spot) = spot.max_by(|a, b| g.cell_of(*a).map(|c| g.inland[c]).partial_cmp(&g.cell_of(*b).map(|c| g.inland[c])).unwrap_or(std::cmp::Ordering::Equal)) else { continue };
            if let Some(from) = last {
                let step = 4;
                let snap = |p: Pt| {
                    let k = |v: f64| ((v / g.cell / step as f64).round() * step as f64) as usize;
                    k(p.1) * g.cols + k(p.0)
                };
                let goal = snap(spot);
                let towns = &s.towns;
                let path = wander(g, from, step, |n| {
                    let p = g.place(n);
                    let busy = towns.iter().any(|t| dist(t.at, p) < t.reach * 0.33);
                    (g.inland[n] > 120.0 && !g.lake[n]).then_some(1.0 + busy as u8 as f64 * 4.0 + g.river[n] as u8 as f64)
                }, |n| n == goal);
                if let Some(path) = path {
                    let mut p: Vec<Pt> = path.iter().map(|&c| g.place(c)).collect();
                    let end = p.len() - 1;
                    (p[0], p[end]) = (from, spot);
                    relax(&mut p, 14);
                    let p = curve(&p, 3);
                    s.fence.path(&p, 7.0);
                    lines.push(Line { part: part::RAIL, wide: 0, name: String::new(), points: ring(&p) });
                }
            }
            stops.push(spot);
            things.push(Thing { kind: Kind::Station, rank: 60, name: format!("{} Station", t.name), at: units(spot), town: Some(i), hours: String::new(), height: None });
            last = Some(spot);
        }
    }

    // Parks, before the streets that go around them.
    let mut parks: Vec<(usize, Pt, f64, Vec<Pt>)> = Vec::new();
    for t in 0..s.towns.len() {
        let (at, reach, streets) = (s.towns[t].at, s.towns[t].reach, s.towns[t].streets);
        let many = (streets as f64 / 22.0).sqrt() as usize + streets / 220;
        for k in 0..many {
            for _ in 0..40 {
                let r = if k == 0 { s.d.range(120.0, 170.0) } else { s.d.range(48.0, 130.0) } * if streets > 900 { 1.5 } else { 1.0 };
                let a = s.d.part() * TAU;
                let p = add(at, mul((a.cos(), a.sin()), reach * s.d.range(0.22, 0.9)));
                let shape = blob(&mut s.d, p, r, 22);
                let road = s.near(p, p, 1.45 * r).iter().any(|&(a, b, _)| off_segment(p, s.nodes[a as usize], s.nodes[b as usize]) < 1.35 * r + 16.0);
                let close = parks.iter().any(|q| dist(q.1, p) < 1.5 * (q.2 + r) + 60.0);
                if road || close || shape.iter().any(|&q| s.wet(q) || s.fence.stops(p, q, 12.0)) {
                    continue;
                }
                s.fence.ring(&shape, 0.0);
                parks.push((t, p, r, shape));
                break;
            }
        }
    }

    for t in 0..s.towns.len() {
        s.streets(t);
    }
    s.cuts();

    // Rings where big roads meet in a town.
    let degree = s.degree();
    let mut big = vec![0; s.nodes.len()];
    for w in s.ways.iter().filter(|w| w.road <= Road::Second) {
        for (i, &n) in w.nodes.iter().enumerate() {
            big[n as usize] += if i == 0 || i + 1 == w.nodes.len() { 1 } else { 2 };
        }
    }
    let mut rings: Vec<Pt> = Vec::new();
    for n in 0..degree.len() {
        let p = s.nodes[n];
        let quiet = s.towns.iter().all(|t| dist(t.at, p) > t.reach * 0.3);
        if big[n] >= 3 && degree[n] <= 5 && quiet && rings.iter().all(|r| dist(*r, p) > 500.0) && !s.fence.stops(p, add(p, (1.0, 0.0)), 28.0) {
            s.ring(n as u32, 17.0);
            rings.push(p);
        }
    }
    s.regrid();

    // Paths in the parks, joined to the streets around them.
    for (t, at, r, shape) in &parks {
        let loops: Vec<u32> = (0..14).map(|i| i as f64 / 14.0 * TAU).map(|a| add(*at, (a.cos() * r * 0.62, a.sin() * r * 0.62))).filter(|&p| inside(p, shape)).map(|p| s.node(p)).collect();
        if loops.len() < 6 {
            continue;
        }
        let mut round = loops.clone();
        round.push(loops[0]);
        s.way(round, Road::Path, String::new(), Some(*t));
        s.way(vec![loops[0], loops[loops.len() / 2]], Road::Path, String::new(), Some(*t));
        let mut gates: Vec<(f64, u32, u32)> = Vec::new();
        for (a, b, w) in s.near(*at, *at, r * 1.6 + 70.0) {
            if s.ways[w as usize].road > Road::Service {
                continue;
            }
            for n in [a, b] {
                let p = s.nodes[n as usize];
                let from = loops.iter().copied().min_by(|x, y| dist(s.nodes[*x as usize], p).total_cmp(&dist(s.nodes[*y as usize], p))).unwrap_or(loops[0]);
                gates.push((dist(s.nodes[from as usize], p), from, n));
            }
        }
        gates.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut used: Vec<u32> = Vec::new();
        for (_, from, n) in gates {
            let (p, q) = (s.nodes[from as usize], s.nodes[n as usize]);
            let blocked = s.near(p, q, 1.0).iter().any(|&(a, b, _)| a != n && b != n && a != from && b != from && meets(p, q, s.nodes[a as usize], s.nodes[b as usize]).is_some());
            if !blocked && used.iter().all(|&u| dist(s.nodes[u as usize], p) > r * 0.7) {
                s.way(vec![from, n], Road::Path, String::new(), Some(*t));
                used.push(from);
            }
        }
        areas.push(Area { part: part::PARK, rings: vec![ring(shape)] });
        let town = s.towns[*t].name.clone();
        let name = s.namer.thing(&mut s.d, Kind::Park, &town);
        things.push(Thing { kind: Kind::Park, rank: (r / 10.0) as u8, name, at: units(*at), town: Some(*t), hours: String::new(), height: None });
        if *r > 140.0 {
            let pond = blob(&mut s.d, add(*at, (r * 0.26, r * 0.2)), r * 0.19, 14);
            areas.push(Area { part: part::WATER, rings: vec![ring(&pond)] });
        }
    }

    // The harbour of the first town: piers, a breakwater with a light, and boats.
    let mut heads: Vec<(u32, usize)> = Vec::new();
    let main_coast = coast.iter().max_by_key(|r| r.len()).cloned().unwrap_or_default();
    let islet_town = s.towns.iter().position(|t| s.ground.cell_of(t.at).is_some_and(|c| s.ground.piece[c] != 1));
    let mut ports: Vec<(usize, Vec<Pt>, bool)> = vec![(0, main_coast.clone(), true)];
    if let Some(t) = islet_town {
        let c = coast.iter().filter(|r| r.len() > 8).min_by(|a, b| dist(a[0], s.towns[t].at).total_cmp(&dist(b[0], s.towns[t].at))).cloned().unwrap_or_default();
        ports.push((t, c, false));
    }
    // Another port at the far end, for a longer crossing.
    if let Some(t) = (1..s.towns.len()).filter(|&t| s.towns[t].streets > 25 && s.ground.cell_of(s.towns[t].at).is_some_and(|c| (s.ground.inland[c] as f64) < s.towns[t].reach * 1.1)).max_by(|a, b| dist(s.towns[*a].at, s.towns[0].at).total_cmp(&dist(s.towns[*b].at, s.towns[0].at))) {
        ports.push((t, main_coast.clone(), false));
    }
    for (t, shore, grand) in &ports {
        let at = s.towns[*t].at;
        let mut order: Vec<usize> = (0..shore.len()).collect();
        order.sort_by(|a, b| dist(shore[*a], at).total_cmp(&dist(shore[*b], at)));
        let mut done: Vec<Pt> = Vec::new();
        for i in order {
            if done.len() >= if *grand { 4 } else { 1 } {
                break;
            }
            let p = shore[i];
            if done.iter().any(|q| dist(*q, p) < 95.0) || done.first().is_some_and(|q| dist(*q, p) > 900.0) {
                continue;
            }
            let (a, b) = (shore[(i + shore.len() - 2) % shore.len()], shore[(i + 2) % shore.len()]);
            let out = left(unit(sub(b, a)));
            let out = if s.ground.land(add(p, mul(out, 60.0))) { mul(out, -1.0) } else { out };
            let long = if *grand { s.d.range(110.0, 210.0) } else { 90.0 };
            if (1..8).any(|k| s.ground.land(add(p, mul(out, long * k as f64 / 6.0 + 25.0)))) {
                continue;
            }
            // Joined to the nearest street.
            let base = add(p, mul(out, -14.0));
            let mut best: Option<(f64, u32)> = None;
            for (a, b, w) in s.near(base, base, 260.0) {
                if s.ways[w as usize].road <= Road::Service {
                    for n in [a, b] {
                        let far = dist(s.nodes[n as usize], base);
                        if best.is_none_or(|b| far < b.0) {
                            best = Some((far, n));
                        }
                    }
                }
            }
            let Some((_, street)) = best else { continue };
            let (q, tip) = (s.nodes[street as usize], add(p, mul(out, long - 6.0)));
            if s.near(q, base, 1.0).iter().any(|&(a, b, _)| a != street && b != street && meets(q, base, s.nodes[a as usize], s.nodes[b as usize]).is_some()) {
                continue;
            }
            let (m, head) = (s.node(base), s.node(tip));
            let name = if done.is_empty() { format!("{} Quay", s.towns[*t].name) } else { s.namer.street(&mut s.d, *t, Road::Path, true, false).replace("Path", "Pier").replace("Walk", "Pier").replace("Passage", "Quay").replace("Cut", "Jetty") };
            s.way(vec![street, m, head], Road::Service, name, Some(*t));
            let wide = if done.is_empty() { 16.0 } else { 9.0 };
            areas.push(Area { part: part::PIER, rings: vec![ring(&boxed(add(p, mul(out, long / 2.0 - 8.0)), out, long + 16.0, wide))] });
            if done.is_empty() {
                heads.push((head, *t));
                things.push(Thing { kind: Kind::FerryPort, rank: 40, name: format!("{} Ferry", s.towns[*t].name), at: units(tip), town: Some(*t), hours: String::new(), height: None });
            }
            done.push(p);
        }
        if *grand && !done.is_empty() {
            let p = done[0];
            things.push(Thing { kind: Kind::Harbour, rank: 60, name: format!("{} Harbor", s.towns[*t].name), at: units(add(p, mul(unit(sub(p, at)), 260.0))), town: Some(*t), hours: String::new(), height: None });
        }
    }
    // Ferries keep to the water.
    for k in 1..heads.len() {
        let (a, b) = (s.nodes[heads[0].0 as usize], s.nodes[heads[k].0 as usize]);
        let g = &s.ground;
        let step = 2;
        let snap = |p: Pt| {
            let k = |v: f64| ((v / g.cell / step as f64).round() * step as f64) as usize;
            k(p.1) * g.cols + k(p.0)
        };
        let goal = snap(b);
        let start = snap(a);
        let path = wander(g, a, step, |n| (g.base[n] <= 0.0 || n == goal || n == start || g.near(n).any(|m| m.0 == goal || m.0 == start)).then(|| if g.base[n] > -0.05 { 3.0 } else { 1.0 }), |n| n == goal);
        if let Some(path) = path {
            let mut p: Vec<Pt> = path.iter().map(|&c| g.place(c)).collect();
            let end = p.len() - 1;
            (p[0], p[end]) = (a, b);
            relax(&mut p, 10);
            let mut ids = vec![heads[0].0];
            for q in &p[1..end] {
                ids.push(s.node(*q));
            }
            ids.push(heads[k].0);
            let names = [0, k].map(|i| s.towns[heads[i].1].name.clone());
            s.way(ids, Road::Ferry, format!("{} to {} Ferry", names[0], names[1]), None);
        }
    }

    // Hills, drawn as the old maps did, and paths to the tops.
    let g = &s.ground;
    let gap = if plan.wide > 30_000.0 { 900.0 } else { 520.0 };
    let mut order: Vec<usize> = (0..g.high.len()).filter(|&i| g.high[i] > 150.0 && !g.lake[i] && g.near(i).all(|(n, _)| g.high[n] <= g.high[i] + 6.0)).collect();
    order.sort_by(|a, b| g.high[*b].total_cmp(&g.high[*a]).then(a.cmp(b)));
    let mut hills: Vec<(Pt, f64)> = Vec::new();
    for i in order {
        let p = g.place(i);
        if hills.iter().all(|h| dist(h.0, p) > gap) && s.towns.iter().all(|t| dist(t.at, p) > t.reach + 250.0) {
            hills.push((p, g.high[i] as f64));
        }
    }
    let top = hills.first().map_or(1.0, |h| h.1);
    let named = 5 + hills.len() / 12;
    let mut tops: Vec<Pt> = Vec::new();
    for &(p, h) in &hills {
        let special = tops.len() < named && tops.iter().all(|t| dist(*t, p) > gap * 3.2);
        let name = if special { s.namer.thing(&mut s.d, Kind::Hill, "") } else { String::new() };
        if special {
            tops.push(p);
        }
        let rank = 1 + (h > top * 0.45) as u8 + (h > top * 0.7) as u8;
        things.push(Thing { kind: Kind::Hill, rank, name, at: units(p), town: None, hours: String::new(), height: Some((h * 0.3) as i32 + (p.0 + p.1).abs() as i32 % 41) });
    }
    // Water comes out below some of them.
    for (p, _) in hills.iter().skip(1).step_by(3) {
        let at = add(*p, (230.0, 170.0));
        if g.land(at) && !g.cell_of(at).is_some_and(|i| g.lake[i]) {
            things.push(Thing { kind: Kind::Spring, rank: 15, name: String::new(), at: units(at), town: None, hours: String::new(), height: None });
        }
    }
    for p in tops {
        // From the top down to the nearest road.
        let mut cells: HashMap<usize, u32> = HashMap::new();
        for w in s.ways.iter().filter(|w| w.road <= Road::Path && w.road != Road::Motorway) {
            for &n in &w.nodes {
                if let Some(c) = s.ground.cell_of(s.nodes[n as usize]) {
                    cells.entry(c).or_insert(n);
                }
            }
        }
        let g = &s.ground;
        let path = wander(g, p, 1, |n| (g.base[n] > 0.0 && !g.lake[n]).then_some(if g.river[n] { 6.0 } else { 1.0 }), |n| cells.contains_key(&n));
        let Some(path) = path.filter(|p| p.len() > 4) else { continue };
        let mut q: Vec<Pt> = path.iter().map(|&c| add(g.place(c), (s.d.range(-0.4, 0.4) * g.cell, s.d.range(-0.4, 0.4) * g.cell))).collect();
        let end = q.len() - 1;
        let last = cells[&path[end]];
        q[end] = s.nodes[last as usize];
        relax(&mut q, 4);
        let mut ids: Vec<u32> = q[..end].iter().map(|&p| s.node(p)).collect();
        ids.push(last);
        let name = format!("{} Path", s.d.pick(&["Kestrel", "Shepherd's", "Beacon", "Raven", "Cairn", "Heather", "Drover's", "Lantern", "Pilgrim's", "Windy Gap"]));
        s.way(ids, Road::Path, name, None);
    }

    // Traffic rules in the old middles.
    let mut bans = Vec::new();
    let degree = s.degree();
    for w in 0..s.ways.len() {
        let way = &s.ways[w];
        let (Some(t), Road::Street) = (way.town, way.road) else { continue };
        let (a, b) = (way.nodes[0], way.nodes[way.nodes.len() - 1]);
        if degree[a as usize] > 1 && degree[b as usize] > 1 && dist(s.nodes[a as usize], s.towns[t].at) < s.towns[t].reach * 0.4 && s.d.chance(0.22) {
            s.ways[w].one_way = true;
            s.ways[w].bike_both = s.d.chance(0.4);
            if s.d.chance(0.5) {
                s.ways[w].nodes.reverse();
            }
        }
    }
    // Never so many that a place can't be left.
    let mut ends: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, w) in s.ways.iter().enumerate().filter(|(_, w)| w.road <= Road::Street && !w.roundabout && !w.one_way) {
        for n in [w.nodes[0], w.nodes[w.nodes.len() - 1]] {
            ends.entry(n).or_default().push(i);
        }
    }
    let mut corners: Vec<(u32, Vec<usize>)> = ends.into_iter().filter(|e| e.1.len() > 1 && degree[e.0 as usize] >= 4).collect();
    corners.sort_unstable();
    for (n, w) in corners {
        if w[0] != w[1] && s.d.chance(0.3) {
            bans.push(Ban { from: w[0], via: n, to: w[1], only: false, modes: Mode::Car.bit() });
        }
    }

    // Buildings: the special ones first, then rows of houses along the streets.
    let mut built = Built { grid: HashMap::new(), boxes: Vec::new() };
    for (t, k) in stops.iter().zip(things.iter().filter(|t| t.kind == Kind::Station).map(|t| t.town)).collect::<Vec<_>>() {
        let _ = k;
        built.put(boxed(add(*t, (0.0, -16.0)), (1.0, 0.0), 60.0, 14.0));
    }
    let mut spots: Vec<(Kind, Pt, usize)> = Vec::new();
    for t in 0..s.towns.len() {
        let (n, reach) = (s.towns[t].streets, s.towns[t].reach);
        for (kind, wide, deep, near) in [
            (Kind::TownHall, 38.0, 24.0, 0.2), (Kind::Hospital, 80.0, 46.0, 0.7), (Kind::Museum, 40.0, 24.0, 0.3), (Kind::Library, 32.0, 22.0, 0.35),
            (Kind::Theatre, 34.0, 28.0, 0.3), (Kind::Church, 40.0, 22.0, 1.0), (Kind::School, 60.0, 34.0, 1.0), (Kind::Market, 46.0, 26.0, 0.25),
        ] {
            for _ in 0..wants(kind, n) {
                let Some((at, face)) = s.plot(&built, t, wide, deep, reach * near + 60.0) else { continue };
                let side = left(face);
                let shape = |list: &[(f64, f64)]| list.iter().map(|&(x, y)| add(at, add(mul(face, x * wide / 2.0), mul(side, y * deep / 2.0)))).collect::<Vec<Pt>>();
                let shape = match kind {
                    // A cross, a U, an E: they can be told apart from above.
                    Kind::Church => shape(&[(-1.0, -0.4), (0.1, -0.4), (0.1, -1.0), (0.5, -1.0), (0.5, -0.4), (1.0, -0.4), (1.0, 0.4), (0.5, 0.4), (0.5, 1.0), (0.1, 1.0), (0.1, 0.4), (-1.0, 0.4)]),
                    Kind::School => shape(&[(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (0.6, 1.0), (0.6, -0.2), (-0.6, -0.2), (-0.6, 1.0), (-1.0, 1.0)]),
                    Kind::Hospital => shape(&[(-1.0, -1.0), (1.0, -1.0), (1.0, -0.4), (0.2, -0.4), (0.2, 0.3), (1.0, 0.3), (1.0, 1.0), (-1.0, 1.0), (-1.0, 0.3), (-0.2, 0.3), (-0.2, -0.4), (-1.0, -0.4)]),
                    _ => boxed(at, face, wide, deep).to_vec(),
                };
                areas.push(Area { part: part::BUILDING, rings: vec![ring(&shape)] });
                built.put(boxed(at, face, wide + 4.0, deep + 4.0));
                spots.push((kind, at, t));
            }
        }
    }
    let mut houses = Vec::new();
    let mut rows: Vec<Vec<(Pt, usize)>> = vec![Vec::new(); s.towns.len()];
    let mut order: Vec<usize> = (0..s.ways.len()).filter(|&w| s.ways[w].road <= Road::Street && !s.ways[w].roundabout).collect();
    order.sort_by_key(|&w| s.ways[w].road);
    for w in order {
        let path: Vec<Pt> = s.ways[w].nodes.iter().map(|&n| s.nodes[n as usize]).collect();
        let road = s.ways[w].road;
        let long: f64 = path.windows(2).map(|p| dist(p[0], p[1])).sum();
        let at = |mut far: f64| {
            for p in path.windows(2) {
                let l = dist(p[0], p[1]);
                if far <= l {
                    return (add(p[0], mul(sub(p[1], p[0]), far / l.max(0.1))), unit(sub(p[1], p[0])));
                }
                far -= l;
            }
            (path[path.len() - 1], unit(sub(path[path.len() - 1], path[path.len() - 2])))
        };
        let town = s.ways[w].town;
        let middle = town.map_or(9.9, |t| dist(path[path.len() / 2], s.towns[t].at) / s.towns[t].reach);
        for side in [1.0, -1.0] {
            let mut far = s.d.range(3.0, 10.0);
            while far < long - 8.0 {
                let wide = if middle < 0.3 { plan.row * s.d.range(0.7, 1.5) } else { plan.row * s.d.range(0.45, 1.05) };
                let deep = if middle < 0.3 { s.d.range(11.0, 16.0) } else { s.d.range(8.5, 12.0) };
                let back = if middle < 0.3 { 0.5 } else { 4.5 };
                let (p, along) = at(far + wide / 2.0);
                let c = add(p, mul(left(along), side * (half(road) + back + deep / 2.0)));
                let near = s.towns.iter().any(|t| dist(t.at, c) < t.reach * 1.35);
                let likely = if town.is_some() { 0.97 - (middle - 0.5).max(0.0) * 0.35 } else if near { 0.2 } else { 0.02 };
                let mut fit = None;
                if s.d.chance(likely) {
                    // Try again a little smaller before giving up.
                    for (k, back) in [(1.0, 0.0), (0.7, 1.0), (0.5, 1.0), (0.5, 4.0)] {
                        let b = boxed(add(c, mul(left(along), side * back)), along, wide * k, deep * if k < 0.6 { 0.8 } else { 1.0 });
                        if fit.is_none() && s.clear_of_roads(&b, 0.4) && built.free(&b) {
                            fit = Some(b);
                        }
                    }
                }
                if let Some(b) = fit {
                    built.put(b);
                    areas.push(Area { part: part::BUILDING, rings: vec![ring(&b)] });
                    if !s.ways[w].name.is_empty() {
                        let number = 1 + (far / 9.0) as u32 * 2 + (side < 0.0) as u32;
                        houses.push(House { way: w, number, at: units(add(p, mul(left(along), side * (half(road) + 2.0)))) });
                    }
                    if let Some(t) = town {
                        rows[t].push((c, w));
                    }
                }
                far += wide + if middle < 0.3 { s.d.range(0.0, 2.5) } else { s.d.range(3.0, 9.0) };
            }
        }
    }
    for t in 0..s.towns.len() {
        let mut near = rows[t].clone();
        near.sort_by(|a, b| dist(a.0, s.towns[t].at).total_cmp(&dist(b.0, s.towns[t].at)));
        let mut used = HashSet::new();
        for kind in Kind::all().filter(|k| !matches!(k, Kind::TownHall | Kind::Hospital | Kind::Museum | Kind::Library | Kind::Theatre | Kind::Church | Kind::School | Kind::Market)) {
            for _ in 0..wants(kind, s.towns[t].streets) {
                if near.is_empty() {
                    break;
                }
                // Shops crowd in the middle.
                let i = (s.d.part().powf(1.7) * near.len() as f64) as usize;
                if used.insert(i) {
                    spots.push((kind, near[i].0, t));
                }
            }
        }
    }
    for (kind, at, t) in spots {
        let town = s.towns[t].name.clone();
        let name = s.namer.thing(&mut s.d, kind, &town);
        let rank = match kind { Kind::Hospital | Kind::TownHall => 60, Kind::Library | Kind::Museum | Kind::Theatre | Kind::Church | Kind::Market => 40, _ => 20 };
        things.push(Thing { kind, rank, name, at: units(at), town: Some(t), hours: String::new(), height: None });
    }

    // Where a town is, seen from afar: near enough to its streets.
    let cell = 24.0;
    let (cols, rows_n) = ((plan.wide / cell) as usize, (plan.tall / cell) as usize);
    let mut field = vec![0f32; cols * rows_n];
    for w in s.ways.iter().filter(|w| w.town.is_some() && w.road <= Road::Street) {
        for p in w.nodes.windows(2).flat_map(|n| [s.nodes[n[0] as usize], mul(add(s.nodes[n[0] as usize], s.nodes[n[1] as usize]), 0.5)]) {
            let (c, r) = ((p.0 / cell) as i32, (p.1 / cell) as i32);
            for (x, y) in (-3..=3).flat_map(|y| (-3..=3).map(move |x| (c + x, r + y))) {
                if x >= 0 && y >= 0 && x < cols as i32 && y < rows_n as i32 {
                    let far = dist(p, (x as f64 * cell, y as f64 * cell));
                    let k = y as usize * cols + x as usize;
                    field[k] = field[k].max((1.0 - far / 70.0) as f32);
                }
            }
        }
    }
    let metres = |r: Vec<Pt>, cell: f64| r.into_iter().map(|p| mul(p, cell)).collect::<Vec<Pt>>();
    let built_up: Vec<Vec<_>> = contour(&field, cols, rows_n, 0.42).into_iter().map(|r| ring(&metres(r, cell))).collect();
    areas.extend(group(built_up, part::TOWN));

    // Woods where the noise says so, but not in towns, and hardly by the sea.
    let trees = Noise(plan.seed + 9);
    let g = &s.ground;
    let cell = 60.0;
    let (cols, rows_n) = ((plan.wide / cell) as usize, (plan.tall / cell) as usize);
    let mut field = vec![-1f32; cols * rows_n];
    for (i, f) in field.iter_mut().enumerate() {
        let p = ((i % cols) as f64 * cell, (i / cols) as f64 * cell);
        let Some(c) = g.cell_of(p).filter(|&c| g.base[c] > 0.0) else { continue };
        let built = s.towns.iter().map(|t| 1.0 - (dist(t.at, p) - t.reach * 1.12) / 260.0).fold(0.0, f64::max).clamp(0.0, 1.0);
        let shore = 1.0 - (g.inland[c] as f64 / 260.0).min(1.0);
        let bare = ((g.high[c] as f64 - 330.0) / 120.0).clamp(0.0, 1.0);
        *f = (trees.layers(mul(p, 1.0 / 1500.0), 5) - 0.12 - built * 1.4 - shore * 0.8 - bare * 0.7) as f32;
    }
    let woods: Vec<Vec<Pt>> = contour(&field, cols, rows_n, 0.0).into_iter().map(|r| metres(r, cell)).filter(|r| r.len() > 9).collect();
    for r in &woods {
        let area = (0..r.len()).map(|i| cross(r[i], r[(i + 1) % r.len()])).sum::<f64>().abs() / 2.0;
        let mid = middle(r);
        if area > 350_000.0 && inside(mid, r) {
            let name = s.namer.thing(&mut s.d, Kind::Wood, "");
            things.push(Thing { kind: Kind::Wood, rank: (area.sqrt() / 20.0).min(255.0) as u8, name, at: units(mid), town: None, hours: String::new(), height: None });
        }
    }
    areas.extend(group(woods.iter().map(|r| ring(r)).collect(), part::WOOD));

    // Beaches, away from the harbour.
    let mut beaches: Vec<Pt> = Vec::new();
    for _ in 0..200 {
        if beaches.len() >= 3 + (plan.wide / 9000.0) as usize || main_coast.len() < 200 {
            break;
        }
        let n = main_coast.len();
        let (i, long) = (s.d.upto(n), (s.d.range(420.0, 1100.0) / s.ground.cell) as usize);
        let mut shore: Vec<Pt> = (0..long).map(|k| main_coast[(i + k) % n]).collect();
        relax(&mut shore, 2);
        let mid = shore[long / 2];
        if beaches.iter().any(|b| dist(*b, mid) < 2500.0) || ports.iter().any(|p| dist(s.towns[p.0].at, mid) < s.towns[p.0].reach + 200.0) {
            continue;
        }
        let mut shape = shore.clone();
        for k in (1..long - 1).rev() {
            let along = unit(sub(shore[k + 1], shore[k - 1]));
            let deep = 70.0 * (k as f64 / long as f64 * PI).sin().powf(0.5);
            let inland = [left(along), mul(left(along), -1.0)].into_iter().find(|v| s.ground.land(add(shore[k], mul(*v, 45.0)))).unwrap_or((0.0, 0.0));
            shape.push(add(shore[k], mul(inland, deep)));
        }
        areas.push(Area { part: part::SAND, rings: vec![ring(&shape)] });
        let name = s.namer.thing(&mut s.d, Kind::Beach, "");
        things.push(Thing { kind: Kind::Beach, rank: 34, name, at: units(mid), town: None, hours: String::new(), height: None });
        beaches.push(mid);
    }

    // Names on the water: bays are where the land is on most sides.
    let mut bays: Vec<(f64, Pt)> = Vec::new();
    for _ in 0..5000 {
        let p = (s.d.part() * plan.wide, s.d.part() * plan.tall);
        if s.ground.land(p) || !s.ground.cell_of(p).is_some_and(|c| s.ground.near(c).all(|n| s.ground.base[n.0] <= 0.0)) {
            continue;
        }
        let far = plan.wide / 9.0;
        let hits = (0..16).map(|k| turn((1.0, 0.0), k as f64 / 16.0 * TAU)).map(|v| (1..=20).find(|&k| s.ground.land(add(p, mul(v, far * k as f64 / 20.0)))).unwrap_or(30)).collect::<Vec<i32>>();
        let around = hits.iter().filter(|h| **h < 30).count();
        let least = hits.iter().min().copied().unwrap_or(0);
        if (9..15).contains(&around) && least >= 4 {
            bays.push((around as f64 + least as f64 * 0.7, p));
        }
    }
    bays.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut kept: Vec<Pt> = Vec::new();
    for (_, p) in bays {
        if kept.len() < 7 && kept.iter().all(|k| dist(*k, p) > plan.wide / 6.0) {
            let name = s.namer.thing(&mut s.d, Kind::Bay, "");
            things.push(Thing { kind: Kind::Bay, rank: 70, name, at: units(p), town: None, hours: String::new(), height: None });
            kept.push(p);
        }
    }
    for (name, at, shape, r) in &water.lakes {
        areas.push(Area { part: part::WATER, rings: vec![ring(shape)] });
        things.push(Thing { kind: Kind::Water, rank: (r / 7.0).min(255.0) as u8, name: name.clone(), at: units(*at), town: None, hours: String::new(), height: None });
    }
    for (name, p, wide) in &water.rivers {
        for k in (0..p.len() - 1).step_by(12) {
            let end = (k + 12).min(p.len() - 1);
            let w = wide[k..=end].iter().sum::<f64>() / (end - k + 1) as f64;
            lines.push(Line { part: part::STREAM, wide: w as u8, name: name.clone(), points: ring(&p[k..=end]) });
        }
        if !name.is_empty() {
            things.push(Thing { kind: Kind::River, rank: 0, name: name.clone(), at: units(p[p.len() / 3]), town: None, hours: String::new(), height: None });
        }
    }
    // Odds and ends of the country.
    let g = &s.ground;
    let mut lone: Vec<(Kind, Pt)> = Vec::new();
    for k in 0..(4 + (plan.wide / 5000.0) as usize) {
        let kind = [Kind::Lighthouse, Kind::Windmill, Kind::Castle, Kind::Campsite, Kind::Lighthouse, Kind::Windmill, Kind::Viewpoint][k % 7];
        for _ in 0..3000 {
            let p = (s.d.part() * plan.wide, s.d.part() * plan.tall);
            let Some(c) = g.cell_of(p).filter(|&c| g.base[c] > 0.0 && !g.lake[c] && !g.river[c]) else { continue };
            let sea = g.inland[c];
            let good = match kind {
                Kind::Lighthouse => sea < 70.0 && (0..16).filter(|k| g.land(add(p, mul(turn((1.0, 0.0), *k as f64 / 16.0 * TAU), 700.0)))).count() < 7,
                Kind::Castle | Kind::Viewpoint => (120.0..400.0).contains(&g.high[c]),
                _ => sea > 200.0 && g.high[c] < 130.0,
            };
            let apart = lone.iter().all(|l| dist(l.1, p) > plan.wide / 7.0) && s.towns.iter().all(|t| dist(t.at, p) > t.reach * 1.2);
            if good && apart && s.near(p, p, 30.0).is_empty() {
                lone.push((kind, p));
                break;
            }
        }
    }
    for (kind, p) in lone {
        let name = s.namer.thing(&mut s.d, kind, "");
        things.push(Thing { kind, rank: 50, name, at: units(p), town: None, hours: String::new(), height: None });
    }

    comforts(plan, &s, &mut things, &units);

    // The sea is everything in the frame but the land.
    let max = units((plan.wide, plan.tall));
    let mut rings = vec![vec![(0, 0), (max.0, 0), max, (0, max.1)]];
    rings.extend(coast.iter().map(|r| ring(r)));
    areas.push(Area { part: part::WATER, rings });

    // Beside the largest town, so that the cross doesn't stand on its name.
    let start = units(s.towns[0].at);
    let start = (start.0 + 640, start.1 + 720);
    World {
        title: plan.title.into(),
        credit: "An invented island. No real place, no real people.".into(),
        note: format!("{} streets", s.ways.iter().filter(|w| !w.name.is_empty()).map(|w| (&w.name, w.town)).collect::<HashSet<_>>().len()),
        // In the middle of the Atlantic, on the equator, where a unit is half a metre and no land is.
        corner: Some(atlas_core::geo::Corner { west: -25.0, top: 0.0 }),
        min: (0, 0),
        max,
        start,
        shift: 3,
        scale: [(256_000.0 / UNITS) as u32; SCALES],
        nodes: s.nodes.iter().map(|&p| units(p)).collect(),
        ways: s.ways,
        areas,
        lines,
        things,
        houses,
        bans,
    }
}

/// A point well inside: the middle of the longest stretch across the middle rows.
fn middle(r: &[Pt]) -> Pt {
    let (lo, hi) = r.iter().fold((f64::MAX, f64::MIN), |m, p| (m.0.min(p.1), m.1.max(p.1)));
    let mut best = (0.0, r[0]);
    for k in 6..=14 {
        let y = lo + (hi - lo) * k as f64 / 20.0 + 0.37;
        let mut xs: Vec<f64> = (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])).filter(|(a, b)| (a.1 > y) != (b.1 > y)).map(|(a, b)| a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1)).collect();
        xs.sort_by(f64::total_cmp);
        for p in xs.chunks_exact(2) {
            if p[1] - p[0] > best.0 {
                best = (p[1] - p[0], ((p[0] + p[1]) / 2.0, y));
            }
        }
    }
    best.1
}

/// Rings that lie inside another belong to it, as holes.
fn group(rings: Vec<Vec<atlas_core::canvas::P>>, part: u8) -> Vec<Area> {
    use crate::shapes::area2;
    let as_pt = |r: &Vec<atlas_core::canvas::P>| r.iter().map(|p| (p.0 as f64, p.1 as f64)).collect::<Vec<Pt>>();
    let mut rings: Vec<_> = rings.into_iter().filter(|r| r.len() > 2).collect();
    rings.sort_by_key(|r| -area2(r).abs());
    let mut out: Vec<(Vec<Pt>, Area)> = Vec::new();
    for r in rings {
        let p = (r[0].0 as f64 + 0.5, r[0].1 as f64 + 0.5);
        match out.iter_mut().find(|o| inside(p, &o.0)) {
            Some(o) => o.1.rings.push(r),
            None => out.push((as_pt(&r), Area { part, rings: vec![r] })),
        }
    }
    out.into_iter().map(|o| o.1).collect()
}
