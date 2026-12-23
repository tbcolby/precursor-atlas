//! Roads as something to find a way through.
//!
//! Streets are cut where they meet; the bends between are only a shape. For each
//! way to travel the crossings are then put in order of importance and shortcuts
//! added over the unimportant ones ("contraction hierarchies", Geisberger and
//! others, 2008). A search from both ends then only ever climbs, and looks at a
//! few hundred crossings to go across a whole island, with the same answer as
//! looking at all of them.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use atlas_core::canvas::{distance, P};
use atlas_core::format::*;

use crate::index::Index;
use crate::shapes::simplify;
use crate::world::World;

pub struct Graph {
    pub edges: Vec<u8>,
    pub junctions: Vec<u8>,
    pub grid: Vec<u8>,
    pub modes: [Vec<u8>; 3],
}

/// A stretch of road between two crossings.
pub struct Edge {
    pub from: u32,
    pub to: u32,
    pub way: usize,
    pub length: u32,
    pub points: Vec<P>,
}

pub struct Net {
    pub places: Vec<P>,
    /// Which node of the world a crossing was.
    nodes: Vec<u32>,
    pub edges: Vec<Edge>,
    /// For each crossing its edges, and whether it is their far end.
    pub arms: Vec<Vec<(u32, bool)>>,
}

impl Net {
    /// The node of the world that a crossing was.
    pub fn node(&self, crossing: usize) -> u32 { self.nodes[crossing] }

    /// What each edge is called in a file made from this: the edges are in the same order.
    pub fn ids(&self, file: &[u8]) -> Vec<u32> {
        let Ok(head) = Header::read(file) else { return Vec::new() };
        let wide = file[head.sections[JUNCTIONS].0 as usize] as usize;
        let (start, len) = head.sections[EDGES];
        let mut t = Take::new(&file[start as usize..(start + len) as usize]);
        let mut out = Vec::new();
        t.bytes(4);
        for _ in &self.edges {
            out.push(len - t.left.len() as u32);
            t.bytes(2 * wide + 2);
            t.var();
            t.var();
            let n = t.var().unwrap_or(1);
            t.bytes(8);
            for _ in 0..2 * (n - 1) {
                t.zig();
            }
        }
        out
    }
}

/// Cut the ways into edges.
pub fn cut(world: &World) -> Net {
    let mut uses = vec![0u32; world.nodes.len()];
    for w in &world.ways {
        for (i, &n) in w.nodes.iter().enumerate() {
            uses[n as usize] += if i == 0 || i + 1 == w.nodes.len() { 2 } else { 1 };
        }
    }
    // Neighbours on the map are neighbours in the file.
    // Nowhere do so many streets meet; the file has a byte for how many do.
    const MOST: usize = 60;
    let mut order: Vec<u32> = (0..world.nodes.len() as u32).filter(|&n| uses[n as usize] > 1).collect();
    order.sort_by_key(|&n| nearby(world.nodes[n as usize]));
    let number: HashMap<u32, u32> = order.iter().enumerate().map(|(i, &n)| (n, i as u32)).collect();
    let mut net = Net { places: order.iter().map(|&n| world.nodes[n as usize]).collect(), arms: vec![Vec::new(); order.len()], nodes: order, edges: Vec::new() };
    let mut meet = vec![0usize; net.places.len()];
    for (way, w) in world.ways.iter().enumerate() {
        let mut from = 0;
        for i in 1..w.nodes.len() {
            let Some(&to) = number.get(&w.nodes[i]) else { continue };
            let points: Vec<P> = w.nodes[from..=i].iter().map(|&n| world.nodes[n as usize]).collect();
            let units: f64 = points.windows(2).map(|p| distance(p[0], p[1]) as f64).sum();
            let mid = points[points.len() / 2];
            let length = (units * scale_at(world, mid.1) as f64 / 25_600.0).round().max(1.0) as u32;
            let (a, b) = (number[&w.nodes[from]] as usize, to as usize);
            if meet[a] >= MOST || meet[b] >= MOST {
                from = i;
                continue;
            }
            meet[a] += 1;
            meet[b] += 1;
            net.edges.push(Edge { from: number[&w.nodes[from]], to, way, length, points: simplify(&points, 1.0) });
            from = i;
        }
    }
    net.edges.sort_by_key(|e| nearby(e.points[0]));
    for (i, e) in net.edges.iter().enumerate() {
        net.arms[e.from as usize].push((i as u32, false));
        net.arms[e.to as usize].push((i as u32, true));
    }
    net
}

fn scale_at(world: &World, y: i32) -> u32 {
    Header { min: world.min, max: world.max, scale: world.scale, ..Default::default() }.scale_at(y)
}

/// Bits of x and y in turn, so that near places get near numbers.
fn nearby(p: P) -> u64 {
    let spread = |v: i32| (0..32).fold(0u64, |m, i| m | ((v as i64 + (1 << 30)) as u64 >> i & 1) << (2 * i));
    spread(p.0) | spread(p.1) << 1
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Via {
    Edge(u32),
    Over(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Arc {
    pub to: u32,
    pub cost: u32,
    pub via: Via,
}

/// One way to travel: crossings, some of them twice because of a turn that isn't allowed.
pub struct Roads {
    /// The crossing each node stands for.
    pub place: Vec<u32>,
    pub out: Vec<Vec<Arc>>,
    pub back: Vec<Vec<Arc>>,
    /// `(crossing, edge one comes by)` to the node for it and the edges closed to it.
    pub copies: Vec<(u32, u32, u32, Vec<u32>)>,
}

pub fn may(world: &World, mode: Mode, way: usize, backwards: bool) -> bool {
    let w = &world.ways[way];
    let against = backwards && w.one_way && match mode {
        Mode::Foot => false,
        Mode::Bike => !w.bike_both,
        Mode::Car => true,
    };
    w.access & mode.bit() != 0 && !against
}

pub fn roads(world: &World, net: &Net, mode: Mode) -> Roads {
    let n = net.places.len();
    let mut r = Roads { place: (0..n as u32).collect(), out: vec![Vec::new(); n], back: vec![Vec::new(); n], copies: Vec::new() };
    // Turns that aren't allowed: a crossing gets a double for those who come from there.
    let at: HashMap<u32, u32> = net.nodes.iter().enumerate().map(|(i, &n)| (n, i as u32)).collect();
    let mut closed: std::collections::BTreeMap<(u32, u32), Vec<u32>> = Default::default();
    for b in world.bans.iter().filter(|b| b.modes & mode.bit() != 0) {
        let Some(&j) = at.get(&b.via) else { continue };
        let arms = &net.arms[j as usize];
        for &(e, _) in arms.iter().filter(|a| net.edges[a.0 as usize].way == b.from) {
            let list = closed.entry((j, e)).or_default();
            for &(o, _) in arms {
                let into = net.edges[o as usize].way == b.to;
                if into != b.only && o != e && !list.contains(&o) {
                    list.push(o);
                }
            }
        }
    }
    let mut double: HashMap<(u32, u32), u32> = HashMap::new();
    for ((j, e), list) in closed {
        let id = r.place.len() as u32;
        r.place.push(j);
        r.out.push(Vec::new());
        r.back.push(Vec::new());
        double.insert((j, e), id);
        r.copies.push((j, e, id, list));
    }
    let mut add = |from: u32, to: u32, cost: u32, e: u32| {
        if from != to {
            put(&mut r.out[from as usize], Arc { to, cost, via: Via::Edge(e) });
            put(&mut r.back[to as usize], Arc { to: from, cost, via: Via::Edge(e) });
        }
    };
    for (i, e) in net.edges.iter().enumerate() {
        let i = i as u32;
        let cost = mode.cost(world.ways[e.way].road, e.length);
        for backwards in [false, true] {
            if !may(world, mode, e.way, backwards) || e.from == e.to {
                continue;
            }
            let (a, b) = if backwards { (e.to, e.from) } else { (e.from, e.to) };
            let to = double.get(&(b, i)).copied().unwrap_or(b);
            add(a, to, cost, i);
            for (j, _, id, list) in &r.copies {
                if *j == a && !list.contains(&i) {
                    add(*id, to, cost, i);
                }
            }
        }
    }
    r
}

/// Keep only the cheapest between two nodes.
fn put(list: &mut Vec<Arc>, a: Arc) {
    match list.iter_mut().find(|b| b.to == a.to) {
        Some(b) if b.cost <= a.cost => {}
        Some(b) => *b = a,
        None => list.push(a),
    }
}

/// Upward arcs of each node, `(arc, leads away)`, and how high it is.
struct Ladder {
    up: Vec<Vec<(Arc, bool)>>,
    level: Vec<u32>,
}

fn contract(r: &Roads) -> Ladder {
    let n = r.place.len();
    let (mut out, mut back) = (r.out.clone(), r.back.clone());
    let mut l = Ladder { up: vec![Vec::new(); n], level: vec![0; n] };
    let mut gone = vec![0u32; n]; // neighbours already taken away
    // The best way so far to each node, and which of these to forget afterwards.
    let mut seen = vec![u32::MAX; n];
    let mut touched: Vec<u32> = Vec::new();
    let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
    // The shortcuts needed if `m` goes. Looking for ways round it ends after `most`
    // arcs: then there may be a shortcut too many, never one too few.
    let mut shortcuts = |out: &[Vec<Arc>], back: &[Vec<Arc>], m: u32, most: usize| -> Vec<(u32, u32, u32)> {
        let mut found = Vec::new();
        for a in &back[m as usize] {
            // No further than the longest of the ways over `m` that are left to beat.
            let limit = out[m as usize].iter().filter(|b| b.to != a.to).map(|b| a.cost + b.cost).max();
            let Some(limit) = limit else { continue };
            touched.drain(..).for_each(|t| seen[t as usize] = u32::MAX);
            heap.clear();
            seen[a.to as usize] = 0;
            touched.push(a.to);
            heap.push(Reverse((0, a.to)));
            let mut looked = 0;
            while let Some(Reverse((d, at))) = heap.pop() {
                if d >= limit || looked > most {
                    break;
                }
                if seen[at as usize] < d {
                    continue;
                }
                looked += out[at as usize].len();
                for b in &out[at as usize] {
                    let k = d + b.cost;
                    if b.to != m && k <= limit && k < seen[b.to as usize] {
                        if seen[b.to as usize] == u32::MAX {
                            touched.push(b.to);
                        }
                        seen[b.to as usize] = k;
                        heap.push(Reverse((k, b.to)));
                    }
                }
            }
            for b in &out[m as usize] {
                let k = a.cost + b.cost;
                if b.to != a.to && seen[b.to as usize] > k {
                    found.push((a.to, b.to, k));
                }
            }
        }
        found
    };
    let worth = |new: usize, out: &[Vec<Arc>], back: &[Vec<Arc>], gone: u32, level: u32, m: usize| {
        let old = out[m].len() + back[m].len();
        (2000 + 4 * new as i64 - 2 * old as i64 + 2 * gone as i64 + 2 * level as i64) as u32
    };
    let mut queue: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
    for m in 0..n as u32 {
        let new = shortcuts(&out, &back, m, 200).len();
        queue.push(Reverse((worth(new, &out, &back, 0, 0, m as usize), m)));
    }
    let mut done = vec![false; n];
    let mut left = n;
    while let Some(Reverse((_, m))) = queue.pop() {
        if done[m as usize] {
            continue;
        }
        // Near the top everything hangs together with everything, and lists take for ever.
        if left <= CORE && left % 64 == 0 {
            let alive: Vec<u32> = (0..n as u32).filter(|&i| !done[i as usize]).collect();
            if alive.iter().map(|&i| out[i as usize].len()).sum::<usize>() > left * 16 {
                top(&alive, &out, &mut l);
                return l;
            }
        }
        let new = shortcuts(&out, &back, m, 2000);
        let now = worth(new.len(), &out, &back, gone[m as usize], l.level[m as usize], m as usize);
        if queue.peek().is_some_and(|Reverse((k, _))| now > *k) {
            queue.push(Reverse((now, m)));
            continue;
        }
        done[m as usize] = true;
        left -= 1;
        let (away, toward) = (std::mem::take(&mut out[m as usize]), std::mem::take(&mut back[m as usize]));
        for a in &away {
            back[a.to as usize].retain(|b| b.to != m);
        }
        for a in &toward {
            out[a.to as usize].retain(|b| b.to != m);
        }
        for (a, b, cost) in new {
            put(&mut out[a as usize], Arc { to: b, cost, via: Via::Over(m) });
            put(&mut back[b as usize], Arc { to: a, cost, via: Via::Over(m) });
        }
        for a in away.iter().chain(&toward) {
            gone[a.to as usize] += 1;
            l.level[a.to as usize] = l.level[a.to as usize].max(l.level[m as usize] + 1);
        }
        l.up[m as usize] = away.into_iter().map(|a| (a, true)).chain(toward.into_iter().map(|a| (a, false))).collect();
    }
    l
}

/// At most so many crossings are finished off by `top`.
const CORE: usize = 4096;

/// The top of the ladder: the same as `contract`, but in tables, one row and one column
/// for each crossing. It first finds how far everything is from everything. Taking a
/// crossing away never changes that, so a shortcut longer than it is never needed.
fn top(alive: &[u32], out: &[Vec<Arc>], l: &mut Ladder) {
    const NONE: u32 = u32::MAX;
    let n = alive.len();
    let mut own = std::collections::HashMap::new();
    own.extend(alive.iter().enumerate().map(|(i, &a)| (a, i)));
    // How long the arc from one to another is, and by way of what: the top bit is for shortcuts.
    let (mut cost, mut via) = (vec![NONE; n * n], vec![0u32; n * n]);
    const OVER: u32 = 1 << 31;
    let (mut away, mut toward) = (vec![Vec::new(); n], vec![Vec::new(); n]);
    for (i, &a) in alive.iter().enumerate() {
        for b in &out[a as usize] {
            let j = own[&b.to];
            cost[i * n + j] = b.cost;
            via[i * n + j] = match b.via {
                Via::Edge(e) => e,
                Via::Over(m) => m | OVER,
            };
            away[i].push(j);
            toward[j].push(i);
        }
    }
    let mut far = vec![NONE; n * n];
    let mut heap = BinaryHeap::new();
    for (i, row) in far.chunks_mut(n).enumerate() {
        row[i] = 0;
        heap.push(Reverse((0u32, i)));
        while let Some(Reverse((d, at))) = heap.pop() {
            if d > row[at] {
                continue;
            }
            for &j in &away[at] {
                let k = d + cost[at * n + j];
                if k < row[j] {
                    row[j] = k;
                    heap.push(Reverse((k, j)));
                }
            }
        }
    }
    let shortcuts = |cost: &[u32], away: &[usize], toward: &[usize], m: usize| {
        let mut new = Vec::new();
        for &a in toward {
            let first = cost[a * n + m];
            for &b in away {
                let k = first + cost[m * n + b];
                if a != b && k <= far[a * n + b] && cost[a * n + b] > k {
                    new.push((a, b, k));
                }
            }
        }
        new
    };
    let worth = |new: usize, away: &[usize], toward: &[usize], level: u32| 4 * new as i64 - 2 * (away.len() + toward.len()) as i64 + 2 * level as i64;
    let mut queue: BinaryHeap<Reverse<(i64, usize)>> = (0..n).map(|m| Reverse((worth(shortcuts(&cost, &away[m], &toward[m], m).len(), &away[m], &toward[m], l.level[alive[m] as usize]), m))).collect();
    while let Some(Reverse((_, m))) = queue.pop() {
        let new = shortcuts(&cost, &away[m], &toward[m], m);
        let now = worth(new.len(), &away[m], &toward[m], l.level[alive[m] as usize]);
        if queue.peek().is_some_and(|Reverse((k, _))| now > *k) {
            queue.push(Reverse((now, m)));
            continue;
        }
        let (to, from) = (std::mem::take(&mut away[m]), std::mem::take(&mut toward[m]));
        to.iter().for_each(|&b| toward[b].retain(|&x| x != m));
        from.iter().for_each(|&a| away[a].retain(|&x| x != m));
        for (a, b, k) in new {
            if cost[a * n + b] == NONE {
                away[a].push(b);
                toward[b].push(a);
            }
            (cost[a * n + b], via[a * n + b]) = (k, alive[m] | OVER);
        }
        let level = l.level[alive[m] as usize] + 1;
        to.iter().chain(&from).for_each(|&i| l.level[alive[i] as usize] = l.level[alive[i] as usize].max(level));
        // An arc longer than the best way is no part of any.
        let arc = |from: usize, at: usize, to: usize| {
            let v = via[at];
            (cost[at] <= far[at]).then(|| Arc { to: alive[to], cost: cost[at], via: if v & OVER != 0 { Via::Over(v & !OVER) } else { Via::Edge(v) } }).filter(|_| from != to)
        };
        let up = to.iter().filter_map(|&b| arc(m, m * n + b, b)).map(|x| (x, true));
        let down = from.iter().filter_map(|&a| arc(m, a * n + m, a)).map(|x| (x, false));
        l.up[alive[m] as usize] = up.chain(down).collect();
    }
}

fn small(b: &mut Vec<u8>, v: u32, wide: usize) { b.extend(&v.to_le_bytes()[..wide]) }

pub fn build(world: &World, index: &Index) -> Graph {
    let net = cut(world);
    let ladders: Vec<(Roads, Ladder)> = Mode::ALL.iter().map(|&m| roads(world, &net, m)).map(|r| { let l = contract(&r); (r, l) }).collect();
    // References take three bytes while nothing is beyond their reach.
    for wide in [3usize, 4] {
        // Edges, with a gap for the crossings at their ends.
        let mut edges: Vec<u8> = vec![0; 4];
        let mut edge_at = Vec::new();
        for e in &net.edges {
            edge_at.push(edges.len() as u32);
            let w = &world.ways[e.way];
            small(&mut edges, 0, wide);
            small(&mut edges, 0, wide);
            let bits = [(w.one_way, ONE_WAY), (w.bike_both, BIKE_BOTH_WAYS), (w.roundabout, ROUNDABOUT), (w.bridge, BRIDGE)].iter().filter(|b| b.0).fold(0, |all, b| all | b.1);
            edges.push(w.road as u8 | w.access << 4);
            edges.push(bits);
            edges.var(e.length);
            edges.var(index.of_way[e.way]);
            edges.var(e.points.len() as u32);
            edges.extend(e.points[0].0.to_le_bytes());
            edges.extend(e.points[0].1.to_le_bytes());
            for p in e.points.windows(2) {
                edges.zig(p[1].0 - p[0].0);
                edges.zig(p[1].1 - p[0].1);
            }
        }
        // Where each crossing will be.
        let mut at = 1u32;
        let mut place = Vec::new();
        let mut copies: Vec<Vec<(usize, usize)>> = vec![Vec::new(); net.places.len()];
        for (m, (r, _)) in ladders.iter().enumerate() {
            r.copies.iter().enumerate().for_each(|(k, c)| copies[c.0 as usize].push((m, k)));
        }
        for (arms, copies) in net.arms.iter().zip(&copies) {
            place.push(at);
            let doubles: usize = copies.iter().map(|&(m, k)| 1 + 2 * wide + 1 + wide * ladders[m].0.copies[k].3.len()).sum();
            at += (8 + 3 * wide + 2 + wide * arms.len() + doubles) as u32;
        }
        for (e, &at) in net.edges.iter().zip(&edge_at) {
            for (k, j) in [e.from, e.to].into_iter().enumerate() {
                let b = place[j as usize].to_le_bytes();
                edges[at as usize + k * wide..][..wide].copy_from_slice(&b[..wide]);
            }
        }
        // The ladders: highest first, so that an arc only ever points back.
        let mut modes: [Vec<u8>; 3] = Default::default();
        let mut node_at: Vec<Vec<u32>> = Vec::new();
        for (m, (r, l)) in ladders.iter().enumerate() {
            let used = |i: usize| !r.out[i].is_empty() || !r.back[i].is_empty();
            let mut order: Vec<usize> = (0..r.place.len()).filter(|&i| used(i)).collect();
            order.sort_by_key(|&i| (Reverse(l.level[i]), r.place[i], i));
            let mut at = vec![0u32; r.place.len()];
            let mut fix: Vec<(usize, u32)> = Vec::new();
            let b = &mut modes[m];
            b.extend([0; 4]);
            for i in order {
                at[i] = b.len() as u32;
                small(b, place[r.place[i] as usize], wide);
                // An arc that is the same both ways is written once.
                let mut arcs: Vec<(Arc, u8)> = Vec::new();
                for &(a, away) in &l.up[i] {
                    let bit = if away { 1 } else { 2 };
                    match arcs.iter_mut().find(|(o, bits)| o.to == a.to && o.cost == a.cost && o.via == a.via && bits & bit == 0) {
                        Some(o) => o.1 |= bit,
                        None => arcs.push((a, bit)),
                    }
                }
                b.var(arcs.len() as u32);
                for (a, bits) in arcs {
                    b.var(at[i] - at[a.to as usize]);
                    b.var(a.cost << 3 | (matches!(a.via, Via::Over(_)) as u32) << 2 | bits as u32);
                    match a.via {
                        Via::Edge(e) => small(b, edge_at[e as usize], wide),
                        Via::Over(k) => {
                            fix.push((b.len(), k));
                            small(b, 0, wide);
                        }
                    }
                }
            }
            for (where_, k) in fix {
                let v = at[k as usize].to_le_bytes();
                b[where_..where_ + wide].copy_from_slice(&v[..wide]);
            }
            node_at.push(at);
        }
        // The crossings themselves.
        let mut junctions = vec![wide as u8];
        for (j, p) in net.places.iter().enumerate() {
            assert_eq!(junctions.len() as u32, place[j]);
            junctions.extend(p.0.to_le_bytes());
            junctions.extend(p.1.to_le_bytes());
            node_at.iter().for_each(|at| small(&mut junctions, at[j], wide));
            junctions.push(net.arms[j].len() as u8);
            for &(e, end) in &net.arms[j] {
                small(&mut junctions, edge_at[e as usize] | (end as u32) << (8 * wide - 1), wide);
            }
            junctions.push(copies[j].len() as u8);
            for &(m, k) in &copies[j] {
                let (_, e, id, closed) = &ladders[m].0.copies[k];
                junctions.push(m as u8);
                small(&mut junctions, edge_at[*e as usize], wide);
                small(&mut junctions, node_at[m][*id as usize], wide);
                junctions.push(closed.len() as u8);
                closed.iter().for_each(|&c| small(&mut junctions, edge_at[c as usize], wide));
            }
        }
        let most = [edges.len(), junctions.len(), modes[0].len(), modes[1].len(), modes[2].len()].into_iter().max().unwrap_or(0);
        if wide == 3 && most >= 1 << 23 {
            continue;
        }
        let grid = squares(world, &net, &edge_at);
        return Graph { edges, junctions, grid, modes };
    }
    unreachable!("four bytes are always enough")
}

/// Which edges pass through each square of the ground.
fn squares(world: &World, net: &Net, edge_at: &[u32]) -> Vec<u8> {
    let s = atlas_core::route::SQUARE;
    let (cols, rows) = (((world.max.0 - world.min.0) >> s) + 1, ((world.max.1 - world.min.1) >> s) + 1);
    let mut cells: Vec<Vec<u32>> = vec![Vec::new(); (cols * rows) as usize];
    for (e, &at) in net.edges.iter().zip(edge_at) {
        for w in e.points.windows(2) {
            let c = |v: i32, lo: i32, n: i32| ((v - lo) >> s).clamp(0, n - 1);
            let (x0, x1) = (c(w[0].0.min(w[1].0), world.min.0, cols), c(w[0].0.max(w[1].0), world.min.0, cols));
            let (y0, y1) = (c(w[0].1.min(w[1].1), world.min.1, rows), c(w[0].1.max(w[1].1), world.min.1, rows));
            for (x, y) in (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| (x, y))) {
                let cell = &mut cells[(y * cols + x) as usize];
                if cell.last() != Some(&at) {
                    cell.push(at);
                }
            }
        }
    }
    let mut out = Vec::new();
    out.extend((cols as u16).to_le_bytes());
    out.extend((rows as u16).to_le_bytes());
    let mut body = Vec::new();
    let head = 4 + 4 * (cells.len() + 1);
    for mut c in cells {
        out.extend(((head + body.len()) as u32).to_le_bytes());
        c.sort_unstable();
        c.dedup();
        let mut last = 0;
        for e in c {
            body.var(e - last);
            last = e;
        }
    }
    out.extend(((head + body.len()) as u32).to_le_bytes());
    out.extend(body);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::Dice;

    /// From `a` to all others. `up`: only to what is higher, along (or against) the arcs.
    fn costs(n: usize, a: usize, next: impl Fn(usize) -> Vec<(u32, u32)>) -> Vec<u32> {
        let mut far = vec![u32::MAX; n];
        let mut heap = BinaryHeap::from([Reverse((0, a as u32))]);
        far[a] = 0;
        while let Some(Reverse((d, at))) = heap.pop() {
            for (to, cost) in next(at as usize) {
                if d + cost < far[to as usize] {
                    far[to as usize] = d + cost;
                    heap.push(Reverse((d + cost, to)));
                }
            }
        }
        far
    }

    /// Dense enough for the tables: the ladder still knows every shortest way, and
    /// each shortcut is as long as the two arcs it stands for.
    #[test]
    fn the_top_of_the_ladder_is_right() {
        for seed in 0..6 {
            let mut d = Dice::new(seed);
            let n = 192;
            let mut r = Roads { place: (0..n as u32).collect(), out: vec![Vec::new(); n], back: vec![Vec::new(); n], copies: Vec::new() };
            for e in 0..n as u32 * 24 {
                let (a, b, cost) = (d.upto(n), d.upto(n), 1 + d.upto(if seed % 2 == 0 { 9 } else { 5000 }) as u32);
                if a != b {
                    put(&mut r.out[a], Arc { to: b as u32, cost, via: Via::Edge(e) });
                    put(&mut r.back[b], Arc { to: a as u32, cost, via: Via::Edge(e) });
                }
            }
            let l = contract(&r);
            let arc = |low: usize, to: u32, away: bool| l.up[low].iter().filter(|(a, w)| a.to == to && *w == away).map(|(a, _)| a.cost).min();
            for (i, up) in l.up.iter().enumerate() {
                for (a, away) in up {
                    assert!(l.level[a.to as usize] > l.level[i]);
                    if let Via::Over(m) = a.via {
                        let (from, to) = if *away { (i as u32, a.to) } else { (a.to, i as u32) };
                        assert_eq!(arc(m as usize, from, false).unwrap() + arc(m as usize, to, true).unwrap(), a.cost);
                    }
                }
            }
            for a in 0..12 {
                let real = costs(n, a, |i| r.out[i].iter().map(|a| (a.to, a.cost)).collect());
                let rise = |away: bool| { let l = &l; move |i: usize| l.up[i].iter().filter(|u| u.1 == away).map(|u| (u.0.to, u.0.cost)).collect::<Vec<_>>() };
                let up = costs(n, a, rise(true));
                for b in (0..n).filter(|&b| b != a) {
                    let down = costs(n, b, rise(false));
                    let best = (0..n).map(|m| up[m].saturating_add(down[m])).min().unwrap();
                    assert_eq!(best, real[b], "{seed}: {a} to {b}");
                }
            }
        }
    }
}
