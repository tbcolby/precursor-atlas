//! An invented town in the shape of a real one, written as OpenStreetMap would have it:
//! crooked blocks, a pavement on both sides of every street, zebra crossings, back
//! lanes, houses with kerb[r][c] and bays, shops, benches and bus stops. How much of each
//! there is was set beside the middle of a real town of the same size.

use std::fmt::Write;

use atlas_bake::names::{Dice, Namer};
use atlas_core::format::{Kind, Road};

struct Paper {
    nodes: String,
    ways: String,
    n: usize,
    w: usize,
}

impl Paper {
    /// Metres east and south of the corner.
    fn node(&mut self, (x, y): (f64, f64), tags: &str) -> usize {
        self.n += 1;
        // Streets that never were quite straight.
        let (x, y) = (x + 40.0 * (y / 310.0).sin() + 25.0 * (x / 170.0 + y / 420.0).sin(), y + 45.0 * (x / 370.0).sin() + 18.0 * (y / 140.0 - x / 510.0).cos());
        writeln!(self.nodes, "<node id='{}' lat='{:.7}' lon='{:.7}'>{tags}</node>", self.n, 40.0 - y / 111_250.0, 5.0 + x / 85_300.0).unwrap();
        self.n
    }

    fn way(&mut self, nodes: &[usize], tags: &str) {
        self.w += 1;
        let refs: String = nodes.iter().map(|n| format!("<nd ref='{n}'/>")).collect();
        writeln!(self.ways, "<way id='{}'>{refs}{tags}</way>", self.w).unwrap();
    }
}

fn tag(k: &str, v: &str) -> String { format!("<tag k='{k}' v=\"{v}\"/>") }

/// `n` by `n` blocks.
pub fn osm(n: usize) -> String {
    let mut d = Dice::new(77);
    let mut names = Namer::new(&mut d);
    let mut p = Paper { nodes: String::new(), ways: String::new(), n: 0, w: 0 };
    let (wide, high) = (128.0, 92.0);
    let at = |c: usize, r: usize| (c as f64 * wide, r as f64 * high);
    // Middle of each street at each crossing, and the four kerb[r][c] of the pavement there.
    let mut cross = vec![vec![0; n + 1]; n + 1];
    let mut kerb = vec![vec![[0; 4]; n + 1]; n + 1];
    for r in 0..=n {
        for c in 0..=n {
            let (x, y) = at(c, r);
            cross[r][c] = p.node((x, y), "");
            for (i, (dx, dy)) in [(-8.0, -7.0), (8.0, -7.0), (-8.0, 7.0), (8.0, 7.0)].into_iter().enumerate() {
                kerb[r][c][i] = p.node((x + dx, y + dy), "");
            }
        }
    }
    let class = |i: usize| if i % 9 == 4 { "secondary" } else if i % 4 == 2 { "tertiary" } else { "residential" };
    let pavement = tag("highway", "footway") + &tag("footway", "sidewalk");
    let zebra = tag("highway", "footway") + &tag("footway", "crossing");
    for r in 0..=n {
        for c in 0..=n {
            let k = kerb[r][c];
            for (a, b) in [(0, 1), (2, 3), (0, 2), (1, 3)] {
                let ((ax, ay), (bx, by)) = (([-8.0, 8.0][a % 2], [-7.0, 7.0][a / 2]), ([-8.0, 8.0][b % 2], [-7.0, 7.0][b / 2]));
                let (x, y) = at(c, r);
                let mid = p.node((x + (ax + bx) / 2.0, y + (ay + by) / 2.0), "");
                p.way(&[k[a], mid, k[b]], &zebra);
            }
            if c < n {
                p.way(&[k[1], kerb[r][c + 1][0]], &pavement);
                p.way(&[k[3], kerb[r][c + 1][2]], &pavement);
            }
            if r < n {
                p.way(&[k[2], kerb[r + 1][c][0]], &pavement);
                p.way(&[k[3], kerb[r + 1][c][1]], &pavement);
            }
        }
    }
    for i in 0..=n {
        for (kind, line) in [(class(i), (0..=n).map(|c| cross[i][c]).collect::<Vec<_>>()), (class(i + 1), (0..=n).map(|r| cross[r][i]).collect())] {
            // A street changes its name now and then, and every block is a way of its own.
            let mut name = String::new();
            for (j, w) in line.windows(2).enumerate() {
                if j % 9 == 0 {
                    name = names.street(&mut d, 0, Road::Street, false, false);
                }
                let one = if i % 2 == 1 { tag("oneway", "yes") } else { String::new() };
                p.way(w, &(tag("highway", kind) + &tag("name", &name) + &one));
            }
        }
    }
    for (r, row) in kerb.iter().enumerate().take(n) {
        for (c, corners) in row.iter().enumerate().take(n) {
            let (x, y) = at(c, r);
            let (x0, y0, w, h) = (x + 13.0, y + 12.0, wide - 26.0, high - 24.0);
            if d.chance(0.06) {
                let ring: Vec<usize> = [(0.0, 0.0), (0.5, 0.02), (1.0, 0.0), (0.98, 0.5), (1.0, 1.0), (0.0, 1.0)].iter().map(|q| p.node((x0 + w * q.0, y0 + h * q.1), "")).collect();
                let name = names.thing(&mut d, Kind::Park, "Town");
                p.way(&[&ring[..], &ring[..1]].concat(), &(tag("leisure", "park") + &tag("name", &name)));
                p.way(&[ring[0], ring[4]], &tag("highway", "footway"));
                p.way(&[ring[2], ring[5]], &tag("highway", "footway"));
                p.way(&[corners[3], ring[0]], &tag("highway", "footway"));
                for _ in 0..5 {
                    let q = (x0 + d.part() * w, y0 + d.part() * h);
                    p.node(q, &tag("amenity", "bench"));
                }
                continue;
            }
            // The back lane, and houses on both sides of it.
            let (a, b) = (p.node((x, y0 + h / 2.0), ""), p.node((x + wide, y0 + h / 2.0), ""));
            p.way(&[a, b], &tag("highway", "service"));
            let k = 3 + d.upto(3);
            for row in 0..2 {
                for i in 0..k {
                    let (bw, bh) = (w / k as f64 - 3.0, h / 2.0 - 7.0);
                    let (bx, by) = (x0 + i as f64 * w / k as f64, if row == 0 { y0 } else { y0 + h / 2.0 + 6.0 });
                    let (u, v) = (0.25 + 0.2 * d.part(), 0.15 + 0.15 * d.part());
                    // A bay in front, a yard behind.
                    let shape = [(0.0, 0.0), (u, 0.0), (u, -0.05), (u + 0.2, -0.05), (u + 0.2, 0.0), (1.0, 0.0), (1.0, 1.0 - v), (0.7, 1.0 - v), (0.7, 1.0), (0.1, 1.0), (0.1, 1.0 - v), (0.0, 1.0 - v)];
                    let ring: Vec<usize> = shape.iter().map(|q| p.node((bx + bw * q.0, by + bh * if row == 0 { q.1 } else { 1.0 - q.1 }), "")).collect();
                    p.way(&[&ring[..], &ring[..1]].concat(), &tag("building", "yes"));
                    let spot = (bx + bw / 2.0, by + bh / 2.0);
                    let (kind, tags) = match d.upto(16) {
                        0 => (Kind::Restaurant, tag("amenity", "restaurant")),
                        1 => (Kind::Cafe, tag("amenity", "cafe") + &tag("opening_hours", "Mo-Sa 08:00-18:00")),
                        2 | 3 => (Kind::Shop, tag("shop", "clothes")),
                        4 => (Kind::Doctor, tag("amenity", "doctors")),
                        _ => continue,
                    };
                    let name = names.thing(&mut d, kind, "Town");
                    p.node(spot, &(tags + &tag("name", &name)));
                }
            }
            if d.chance(0.4) {
                p.node((x + 30.0, y + 7.0), &(tag("highway", "bus_stop") + &tag("name", &format!("Stop {}", p.n % 997))));
            }
            if d.chance(0.3) {
                p.node((x + 7.0, y + 40.0), &tag("amenity", "bench"));
            }
        }
    }
    let (x, y) = at(n / 2, n / 2);
    p.node((x, y), &(tag("place", "town") + &tag("name", "Great Dunmarrow")));
    format!("<?xml version='1.0'?>\n<osm version='0.6'>\n{}{}</osm>\n", p.nodes, p.ways)
}
