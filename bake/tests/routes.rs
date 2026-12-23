//! Routes against a plain search over every street, one that knows nothing of the
//! file: it goes from street to street and looks the rules up in the description.

mod common;

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use atlas_bake::graph::{cut, may, Net};
use atlas_bake::world::World;
use atlas_core::format::Mode;
use atlas_core::route::{edge, way, Spot, Turn};

/// Cheapest cost from a spot on one edge to a spot on another, or `None`.
struct Plain<'a> {
    world: &'a World,
    net: &'a Net,
    closed: HashSet<(usize, usize, usize)>,
}

impl<'a> Plain<'a> {
    fn new(world: &'a World, net: &'a Net, mode: Mode) -> Self {
        let bans = world.bans.iter().filter(|b| b.modes & mode.bit() != 0);
        // (from way, node, to way), with "only" spelled out as all the others.
        let mut closed = HashSet::new();
        for b in bans {
            if b.only {
                for (i, w) in world.ways.iter().enumerate() {
                    if i != b.to && w.nodes.contains(&b.via) {
                        closed.insert((b.from, b.via as usize, i));
                    }
                }
            } else {
                closed.insert((b.from, b.via as usize, b.to));
            }
        }
        Self { world, net, closed }
    }

    fn cost(&self, mode: Mode, from: (usize, u32), to: (usize, u32)) -> Option<u32> {
        let e = &self.net.edges;
        let whole = |i: usize| mode.cost(self.world.ways[e[i].way].road, e[i].length);
        let part = |i: usize, dm: u32| (whole(i) as u64 * dm as u64 / e[i].length as u64) as u32;
        let open = |i: usize, back: bool| may(self.world, mode, e[i].way, back);
        let mut best = u32::MAX;
        if from.0 == to.0 && open(from.0, to.1 < from.1) {
            best = part(from.0, from.1.abs_diff(to.1));
        }
        // States: having come to the end of an edge, going one way or the other.
        let mut seen: HashMap<(usize, bool), u32> = HashMap::new();
        let mut heap = BinaryHeap::new();
        for back in [false, true] {
            if open(from.0, back) {
                heap.push(Reverse((part(from.0, if back { from.1 } else { e[from.0].length - from.1 }), from.0, back)));
            }
        }
        while let Some(Reverse((cost, i, back))) = heap.pop() {
            if cost >= best {
                break;
            }
            if seen.get(&(i, back)).is_some_and(|&s| s <= cost) {
                continue;
            }
            seen.insert((i, back), cost);
            let j = if back { e[i].from } else { e[i].to } as usize;
            for &(o, end) in &self.net.arms[j] {
                let o = o as usize;
                let node = self.net.node(j) as usize;
                if !open(o, end) || o != i && self.closed.contains(&(e[i].way, node, e[o].way)) {
                    continue;
                }
                if o == to.0 {
                    best = best.min(cost + part(o, if end { e[o].length - to.1 } else { to.1 }));
                }
                heap.push(Reverse((cost + whole(o), o, end)));
            }
        }
        (best < u32::MAX).then_some(best)
    }
}

fn compare(mode: Mode, pairs: usize, seed: u64) {
    let big = common::big();
    let net = cut(&big.world);
    let plain = Plain::new(&big.world, &net, mode);
    let mut map = common::open(big.bytes);
    // An edge's number in the file: found again by its points.
    let ids = net.ids(big.bytes);
    let mut d = common::dice(seed);
    let (mut none, mut looked, mut most, mut turned) = (0, 0u64, 0, 0);
    for round in 0..pairs {
        let mut pick = || loop {
            let i = d.upto(net.edges.len());
            if big.world.ways[net.edges[i].way].access & mode.bit() != 0 {
                break (i, d.upto(net.edges[i].length as usize + 1) as u32);
            }
        };
        let (a, b) = (pick(), pick());
        let spot = |p: (usize, u32)| Spot { edge: ids[p.0], along: p.1, at: (0, 0), off: 0 };
        let want = plain.cost(mode, a, b);
        let got = way(&mut map, &spot(a), &spot(b), mode);
        assert_eq!(got.as_ref().map(|r| r.cost), want, "{mode:?} {round}: {a:?} to {b:?}");
        let Some(r) = got else {
            none += 1;
            continue;
        };
        looked += r.looked as u64;
        most = most.max(r.looked);
        // The line hangs together, is as long as it says, and the steps add up.
        let units: f64 = r.line.windows(2).map(|w| ((w[0].0 - w[1].0) as f64).hypot((w[0].1 - w[1].1) as f64)).sum();
        assert!((units * 5.0 - r.length as f64).abs() < 60.0 + r.length as f64 * 0.02, "{} and {}", units * 5.0, r.length);
        assert_eq!(r.steps.iter().map(|s| s.length).sum::<u32>(), r.length);
        assert!(matches!(r.steps[0].turn, Turn::Start(_)) && r.steps.last().unwrap().turn == Turn::End);
        // Each edge begins where the last one ended, is open that way, and no turn is forbidden.
        let list: Vec<_> = r.edges.iter().map(|&e| edge(&mut map, e).unwrap()).collect();
        let mut can: Vec<bool> = [false, true].iter().map(|&b| list[0].open_to(mode, b)).collect();
        for w in list.windows(2) {
            let mut next = [false, false];
            for (from_back, to_back) in [(false, false), (false, true), (true, false), (true, true)] {
                if can[from_back as usize] && w[1].open_to(mode, to_back) && w[0].ends[!from_back as usize] == w[1].ends[to_back as usize] {
                    next[to_back as usize] = true;
                }
            }
            can = next.to_vec();
            assert!(can.contains(&true), "the way is broken");
        }
        turned += r.steps.len();
    }
    assert!(none * 10 < pairs, "{none} of {pairs} without a way");
    println!("{mode:?}: {pairs} pairs the same, {none} without a way, {} crossings looked at on average, {most} at most, {} steps on average, of {} crossings", looked / pairs as u64, turned / pairs, net.places.len());
}

#[test]
fn on_foot() { compare(Mode::Foot, 350, 1) }

#[test]
fn by_bike() { compare(Mode::Bike, 350, 2) }

#[test]
fn by_car() { compare(Mode::Car, 350, 3) }
