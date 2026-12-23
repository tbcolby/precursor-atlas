//! Real data has loose ends. Here streets that only seem to meet are made to, a
//! pavement learns which street it belongs to, and what leads nowhere is left to
//! look at but not to walk on.

use std::collections::HashMap;

use atlas_core::canvas::{distance, P};
use atlas_core::format::{Mode, Road};

use crate::world::{Way, World};

/// A squared mesh over the map, to find what is near.
const CELL: i32 = 7;

fn cell(p: P) -> P { (p.0 >> CELL, p.1 >> CELL) }

/// All cells a line from `a` to `b` can touch, when it is made fatter by `more`.
fn cells(a: P, b: P, more: i32) -> impl Iterator<Item = P> {
    let (lo, hi) = (cell((a.0.min(b.0) - more, a.1.min(b.1) - more)), cell((a.0.max(b.0) + more, a.1.max(b.1) + more)));
    (lo.1..=hi.1).flat_map(move |y| (lo.0..=hi.0).map(move |x| (x, y)))
}

/// So many metres in the map's units, around `y`.
fn metres(world: &World, y: i32, m: f64) -> i64 {
    let n = world.scale.len() - 1;
    let i = ((y - world.min.1) as i64 * n as i64 / (world.max.1 - world.min.1).max(1) as i64).clamp(0, n as i64);
    (m * 256_000.0 / world.scale[i as usize].max(1) as f64).round() as i64
}

/// The place on a stretch from `a` to `b` that is nearest to `p`.
fn foot(p: P, a: P, b: P) -> P {
    let (dx, dy) = ((b.0 - a.0) as i64, (b.1 - a.1) as i64);
    let long = dx * dx + dy * dy;
    let t = ((p.0 - a.0) as i64 * dx + (p.1 - a.1) as i64 * dy).clamp(0, long);
    if long == 0 { a } else { ((a.0 as i64 + dx * t / long) as i32, (a.1 as i64 + dy * t / long) as i32) }
}

pub fn tidy(world: &mut World) {
    weld(world);
    beside(world);
    join(world);
    lost(world);
}

/// Points written twice: a street that ends exactly where another passes meets it.
/// And no street stands still.
fn weld(world: &mut World) {
    let mut ends: HashMap<P, u32> = HashMap::new();
    for w in &world.ways {
        for &n in [w.nodes.first(), w.nodes.last()].into_iter().flatten() {
            ends.entry(world.nodes[n as usize]).or_insert(n);
        }
    }
    let mut now: Vec<u32> = (0..world.nodes.len() as u32).collect();
    for (i, p) in world.nodes.iter().enumerate() {
        if let Some(&n) = ends.get(p) {
            now[i] = n;
        }
    }
    for w in &mut world.ways {
        w.nodes.iter_mut().for_each(|n| *n = now[*n as usize]);
        w.nodes.dedup();
        if w.nodes.len() < 2 {
            // Nothing is left of it, but others count on its place in the list.
            let n = w.nodes[0];
            w.nodes.push(n);
            w.access = 0;
        }
    }
    world.bans.iter_mut().for_each(|b| b.via = now[b.via as usize]);
}

/// A path without a name along a street with one is that street's pavement.
fn beside(world: &mut World) {
    let mut mesh: HashMap<P, Vec<(u32, u32)>> = HashMap::new();
    for (i, w) in world.ways.iter().enumerate().filter(|(_, w)| !w.name.is_empty() && w.road < Road::Path && w.road != Road::Motorway) {
        for (k, n) in w.nodes.windows(2).enumerate() {
            for c in cells(world.nodes[n[0] as usize], world.nodes[n[1] as usize], 0) {
                mesh.entry(c).or_default().push((i as u32, k as u32));
            }
        }
    }
    let mut found: Vec<(usize, usize)> = Vec::new();
    for (i, w) in world.ways.iter().enumerate().filter(|(_, w)| w.name.is_empty() && w.road == Road::Path) {
        let line: Vec<P> = w.nodes.iter().map(|&n| world.nodes[n as usize]).collect();
        let reach = metres(world, line[0].1, 22.0);
        let step = metres(world, line[0].1, 10.0).max(1);
        // How often each street was the nearest.
        let mut votes: Vec<(usize, u32)> = Vec::new();
        let mut asked = 0u32;
        for s in line.windows(2) {
            let long = distance(s[0], s[1]);
            let (dx, dy) = ((s[1].0 - s[0].0) as f64, (s[1].1 - s[0].1) as f64);
            for k in 0..(long / step).clamp(1, 2000) {
                let n = (long / step).max(1) as f64;
                let t = (k as f64 + 0.5) / n;
                let p = (s[0].0 + (dx * t) as i32, s[0].1 + (dy * t) as i32);
                asked += 1;
                let mut best: Option<(i64, usize)> = None;
                for c in cells(p, p, reach as i32) {
                    for &(j, k) in mesh.get(&c).map_or(&[][..], |v| v) {
                        let o = &world.ways[j as usize];
                        let (a, b) = (world.nodes[o.nodes[k as usize] as usize], world.nodes[o.nodes[k as usize + 1] as usize]);
                        let (ex, ey) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
                        // Along it, not across: within 25 degrees.
                        let along = (dx * ex + dy * ey).abs() >= 0.9 * (dx * dx + dy * dy).sqrt() * (ex * ex + ey * ey).sqrt();
                        let far = distance(p, foot(p, a, b));
                        if along && far <= reach && best.is_none_or(|b| (far, j as usize) < b) {
                            best = Some((far, j as usize));
                        }
                    }
                }
                if let Some((_, j)) = best {
                    match votes.iter_mut().find(|v| world.ways[v.0].name == world.ways[j].name) {
                        Some(v) => v.1 += 1,
                        None => votes.push((j, 1)),
                    }
                }
            }
        }
        if let Some(&(j, n)) = votes.iter().max_by_key(|v| (v.1, std::cmp::Reverse(v.0))) {
            if n * 10 >= asked * 7 {
                found.push((i, j));
            }
        }
    }
    for (i, j) in found {
        world.ways[i].name = world.ways[j].name.clone();
        world.ways[i].beside = Some(j);
    }
}

fn root(g: &mut [u32], mut i: u32) -> u32 {
    while g[i as usize] != i {
        g[i as usize] = g[g[i as usize] as usize];
        i = g[i as usize];
    }
    i
}

/// Which crossings hang together for someone who may use `bits`, and how long the
/// streets of each such net are.
fn nets(world: &World, bits: u8) -> (Vec<u32>, HashMap<u32, i64>) {
    let mut g: Vec<u32> = (0..world.nodes.len() as u32).collect();
    for w in world.ways.iter().filter(|w| w.access & bits != 0) {
        for n in w.nodes.windows(2) {
            let (a, b) = (root(&mut g, n[0]), root(&mut g, n[1]));
            g[a.max(b) as usize] = a.min(b);
        }
    }
    let of: Vec<u32> = (0..g.len() as u32).map(|i| root(&mut g, i)).collect();
    let mut long: HashMap<u32, i64> = HashMap::new();
    for w in world.ways.iter().filter(|w| w.access & bits != 0) {
        *long.entry(of[w.nodes[0] as usize]).or_default() += w.nodes.windows(2).map(|n| distance(world.nodes[n[0] as usize], world.nodes[n[1] as usize])).sum::<i64>();
    }
    (of, long)
}

/// Is this net a scrap beside the largest?
fn scrap(world: &World, long: i64, most: i64) -> bool { long * 20 < most && long < metres(world, world.min.1 / 2 + world.max.1 / 2, 1500.0) }

/// Footpaths drawn right up to a street, but not joined to it, get the missing step.
fn join(world: &mut World) {
    let bits = Mode::Foot.bit();
    let (of, long) = nets(world, bits);
    // All but the largest net: a path may be long and still end short of the street.
    let main = long.iter().max_by_key(|l| (l.1, std::cmp::Reverse(l.0))).map(|l| *l.0);
    let mut uses = vec![0u8; world.nodes.len()];
    world.ways.iter().flat_map(|w| &w.nodes).for_each(|&n| uses[n as usize] = uses[n as usize].saturating_add(1));
    let mut loose: Vec<u32> = Vec::new();
    for w in world.ways.iter().filter(|w| w.access & bits != 0 && Some(of[w.nodes[0] as usize]) != main && w.road >= Road::Path) {
        loose.extend([w.nodes[0], w.nodes[w.nodes.len() - 1]].into_iter().filter(|&n| uses[n as usize] == 1));
    }
    if loose.is_empty() {
        return;
    }
    let mut mesh: HashMap<P, Vec<(u32, u32)>> = HashMap::new();
    for (i, w) in world.ways.iter().enumerate().filter(|(_, w)| w.access & bits != 0 && !w.bridge && w.road != Road::Ferry) {
        for n in w.nodes.windows(2) {
            for c in cells(world.nodes[n[0] as usize], world.nodes[n[1] as usize], 0) {
                mesh.entry(c).or_default().push((i as u32, n[0]));
            }
        }
    }
    for n in loose {
        let p = world.nodes[n as usize];
        let reach = metres(world, p.1, 12.0);
        // The way, the place in it, and how far.
        let mut best: Option<(i64, usize, usize, P)> = None;
        for c in cells(p, p, reach as i32) {
            for &(j, first) in mesh.get(&c).map_or(&[][..], |v| v) {
                let w = &world.ways[j as usize];
                for (k, s) in w.nodes.windows(2).enumerate() {
                    // The stretch that began there; since then others may have been put into it.
                    if (s[0] == first || s[0] as usize >= of.len()) && of.get(s[0] as usize).or(of.get(s[1] as usize)).is_none_or(|&o| o != of[n as usize]) {
                        let q = foot(p, world.nodes[s[0] as usize], world.nodes[s[1] as usize]);
                        let far = distance(p, q);
                        if far <= reach && best.is_none_or(|b| (far, j as usize, k) < (b.0, b.1, b.2)) {
                            best = Some((far, j as usize, k, q));
                        }
                    }
                }
            }
        }
        let Some((_, j, k, q)) = best else { continue };
        let ends = [world.ways[j].nodes[k], world.ways[j].nodes[k + 1]];
        let to = match ends.into_iter().find(|&e| world.nodes[e as usize] == q) {
            Some(e) => e,
            None => {
                world.nodes.push(q);
                let new = world.nodes.len() as u32 - 1;
                world.ways[j].nodes.insert(k + 1, new);
                new
            }
        };
        world.ways.push(Way { nodes: vec![n, to], road: Road::Path, name: String::new(), town: None, one_way: false, bike_both: false, roundabout: false, bridge: false, access: bits, beside: None, minor: true });
    }
}

/// What still hangs on nothing is drawn, but no way begins or ends there: it could
/// only say that there is none.
fn lost(world: &mut World) {
    for m in Mode::ALL {
        let (of, long) = nets(world, m.bit());
        let most = long.values().copied().max().unwrap_or(0);
        let gone: Vec<usize> = (0..world.ways.len()).filter(|&i| world.ways[i].access & m.bit() != 0 && scrap(world, long[&of[world.ways[i].nodes[0] as usize]], most)).collect();
        gone.into_iter().for_each(|i| world.ways[i].access &= !m.bit());
    }
}
