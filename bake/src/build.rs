//! Writes the map file: tiles at several sizes, then search, then routes.

use std::collections::HashMap;

use atlas_core::canvas::{distance, P};
use atlas_core::format::*;

use crate::shapes::{area2, cut_line, cut_ring, simplify, simplify_ring};
use crate::world::{Thing, World};

/// What is where, by part.
type Parts = [Vec<u8>; 13];

#[derive(Default)]
struct Tile {
    parts: Parts,
    names: HashMap<String, u32>,
    sea: bool,
}

impl Tile {
    fn name(&mut self, name: &str) -> u32 {
        if name.is_empty() {
            return 0;
        }
        if let Some(&n) = self.names.get(name) {
            return n;
        }
        let n = self.names.len() as u32 + 1;
        self.names.insert(name.into(), n);
        let short = cut(name, 60);
        self.parts[part::NAMES as usize].push(short.len() as u8);
        self.parts[part::NAMES as usize].extend(short.as_bytes());
        n
    }
}

/// More than this in one tile can't be written down, nor held on the device.
const FULL: usize = 48 * 1024;

impl Tile {
    /// Too much in one place: leave out what one misses least.
    fn thin(&mut self) {
        use part::*;
        for p in [BUILDING, HEIGHT, TOWN, PARK, SAND, PIER, POINT, WOOD, STREAM, RAIL, WATER, ROAD, NAMES] {
            if self.parts.iter().map(|p| p.len() + 5).sum::<usize>() <= FULL {
                return;
            }
            self.parts[p as usize].clear();
        }
    }
}

/// At most `n` bytes of a text.
pub fn cut(s: &str, n: usize) -> &str {
    let mut n = n.min(s.len());
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    &s[..n]
}

struct Sheet {
    level: Level,
    first: (i32, i32),
    tiles: HashMap<(i32, i32), Tile>,
}

impl Sheet {
    fn new(world: &World, lo: u8, hi: u8, q: u8) -> Self {
        let tile = hi + 8;
        let first = (world.min.0 >> tile, world.min.1 >> tile);
        let last = ((world.max.0 - 1) >> tile, (world.max.1 - 1) >> tile);
        let (cols, rows) = ((last.0 - first.0 + 1) as u16, (last.1 - first.1 + 1) as u16);
        Self { level: Level { lo, hi, tile, q, cols, rows, at: 0 }, first, tiles: HashMap::new() }
    }

    fn corners(&self, c: i32, r: i32) -> (P, P) {
        let t = self.level.tile;
        let a = ((self.first.0 + c) << t, (self.first.1 + r) << t);
        (a, (a.0 + (1 << t), a.1 + (1 << t)))
    }

    fn span(&self, points: &[P]) -> Option<(i32, i32, i32, i32)> {
        let t = self.level.tile;
        let x = points.iter().map(|p| p.0);
        let y = points.iter().map(|p| p.1);
        let (cols, rows) = (self.level.cols as i32 - 1, self.level.rows as i32 - 1);
        let (c0, c1) = ((x.clone().min()? >> t) - self.first.0, (x.max()? >> t) - self.first.0);
        let (r0, r1) = ((y.clone().min()? >> t) - self.first.1, (y.max()? >> t) - self.first.1);
        (c0 <= cols && r0 <= rows && c1 >= 0 && r1 >= 0).then_some((c0.max(0), r0.max(0), c1.min(cols), r1.min(rows)))
    }

    /// Points on this level's grid, as steps from the tile's corner.
    fn steps(&self, origin: P, points: &[P], out: &mut Vec<u8>) -> u32 {
        let q = self.level.q;
        let half = (1 << q) >> 1;
        let (mut last, mut n) = ((0, 0), 0);
        for p in points {
            let g = ((p.0 - origin.0 + half) >> q, (p.1 - origin.1 + half) >> q);
            if n > 0 && g == last {
                continue;
            }
            out.zig(g.0 - last.0);
            out.zig(g.1 - last.1);
            last = g;
            n += 1;
        }
        n
    }

    fn area(&mut self, kind: u8, rings: &[Vec<P>]) {
        // For each tile the pieces of all rings, cut into columns first.
        let mut pieces: HashMap<(i32, i32), Vec<Vec<P>>> = HashMap::new();
        for ring in rings {
            let Some((c0, r0, c1, r1)) = self.span(ring) else { continue };
            for c in c0..=c1 {
                let (min, max) = self.corners(c, 0);
                let strip = cut_ring(&cut_ring(ring, true, min.0, false), true, max.0, true);
                if strip.is_empty() {
                    continue;
                }
                let mut rest = strip;
                for r in r0..=r1 {
                    let (min, max) = self.corners(c, r);
                    let piece = cut_ring(&cut_ring(&rest, false, min.1, false), false, max.1, true);
                    if piece.len() > 2 && area2(&piece) != 0 {
                        pieces.entry((c, r)).or_default().push(piece);
                    }
                    if r < r1 {
                        rest = cut_ring(&rest, false, max.1, false);
                    }
                }
            }
        }
        let full = 2i64 << (2 * self.level.tile);
        for (key, mut rings) in pieces {
            // Two pieces that both cover the tile cancel out.
            let whole = rings.iter().filter(|r| area2(r).abs() == full && r.len() == 4).count();
            rings.retain(|r| !(area2(r).abs() == full && r.len() == 4));
            let (min, max) = self.corners(key.0, key.1);
            if whole % 2 == 1 {
                if rings.is_empty() && kind == part::WATER {
                    self.tiles.entry(key).or_default().sea = true;
                    continue;
                }
                rings.push(vec![min, (max.0, min.1), max, (min.0, max.1)]);
            }
            let mut b = Vec::new();
            let mut n = 0;
            for ring in &rings {
                let mut one = Vec::new();
                let count = self.steps(min, ring, &mut one);
                if count > 2 {
                    b.var(count);
                    b.extend(one);
                    n += 1;
                }
            }
            if n > 0 {
                let out = &mut self.tiles.entry(key).or_default().parts[kind as usize];
                out.var(n);
                out.extend(b);
            }
        }
    }

    fn line(&mut self, kind: u8, class: u8, name: &str, points: &[P]) {
        let Some((c0, r0, c1, r1)) = self.span(points) else { return };
        for (c, r) in (r0..=r1).flat_map(|r| (c0..=c1).map(move |c| (c, r))) {
            let (min, max) = self.corners(c, r);
            for piece in cut_line(points, min, max) {
                let mut b = Vec::new();
                let n = self.steps(min, &piece, &mut b);
                if n > 1 {
                    let tile = self.tiles.entry((c, r)).or_default();
                    let name = tile.name(name);
                    let out = &mut tile.parts[kind as usize];
                    out.push(class);
                    out.var(name);
                    out.var(n);
                    out.extend(b);
                }
            }
        }
    }

    fn spot(&mut self, t: &Thing) {
        let Some((c, r, ..)) = self.span(&[t.at]) else { return };
        let min = self.corners(c, r).0;
        let q = self.level.q;
        let tile = self.tiles.entry((c, r)).or_default();
        let name = tile.name(&t.name);
        let out = &mut tile.parts[part::POINT as usize];
        out.extend([t.kind as u8, t.rank]);
        out.var(name);
        let at = [(t.at.0 - min.0) >> q, (t.at.1 - min.1) >> q];
        at.iter().for_each(|v| out.zig(*v));
        if let Some(m) = t.height {
            let out = &mut tile.parts[part::HEIGHT as usize];
            at.iter().chain([&m]).for_each(|v| out.zig(*v));
        }
    }
}

/// Is a thing worth showing on a level that begins at `lo`?
fn shows(t: &Thing, lo: u8) -> bool {
    use Kind::*;
    match lo {
        0 => t.kind != Address,
        3 => {
            t.kind.is_settled()
                || t.kind.is_nature()
                || matches!(t.kind, Station | Hospital | Castle | Lighthouse | Windmill | Harbour | FerryPort | Campsite | Viewpoint | Monument | Spring | Drinking)
        }
        5 => match t.kind {
            City | Town | Village | Hill | Island | Bay | Castle | Lighthouse => true,
            Hamlet => t.rank > 10,
            Water | Wood | Beach => t.rank > 30,
            _ => false,
        },
        7 => match t.kind {
            City | Town => true,
            Village => t.rank > 70,
            Hill => t.rank > 1,
            Bay | Island | Water | Wood => t.rank > 60,
            _ => false,
        },
        _ => matches!(t.kind, City | Town | Island) || t.kind == Hill && t.rank > 2 || t.kind == Bay && t.rank > 60,
    }
}

fn levels(world: &World) -> Vec<(u8, u8, u8)> {
    let wide = (world.max.0 - world.min.0).max(world.max.1 - world.min.1);
    let mut out = vec![(0, 2, 0), (3, 4, 2)];
    let mut lo = 5;
    // Until the whole map fits on a screen.
    while wide >> (lo - 1) > 330 && lo < 15 {
        out.push((lo, lo + 1, lo - 1));
        lo += 2;
    }
    out
}

fn tiles(world: &World) -> (Vec<u8>, Vec<Level>) {
    let mut out: Vec<u8> = Vec::new();
    let mut heads = Vec::new();
    // Offsets 0 and 1 mean something else.
    out.extend([0; 8]);
    for (lo, hi, q) in levels(world) {
        let mut s = Sheet::new(world, lo, hi, q);
        let dot = (1i64 << lo) as f64;
        let slack = if lo == 0 { 0.8 } else { dot * 0.6 };
        for a in &world.areas {
            let small = |r: &Vec<P>| area2(r).abs() < (if lo == 0 { 0 } else { 2 * 12 }) << (2 * lo);
            let wanted = match a.part {
                part::BUILDING => lo == 0,
                part::TOWN => lo >= 3,
                part::PIER | part::PARK => lo <= 5,
                part::SAND => lo <= 3,
                _ => true,
            };
            if wanted {
                let rings: Vec<Vec<P>> = a.rings.iter().map(|r| simplify_ring(r, slack)).filter(|r| r.len() > 2 && !small(r)).collect();
                s.area(a.part, &rings);
            }
        }
        for l in &world.lines {
            let wanted = match (l.part, lo) {
                (part::STREAM, 5) => l.wide >= 8,
                (part::STREAM, 7) => l.wide >= 16,
                (part::STREAM, 9..) => l.wide >= 60,
                (part::RAIL, 9..) => false,
                _ => true,
            };
            if wanted {
                s.line(l.part, l.wide, &l.name, &simplify(&l.points, slack));
            }
        }
        for w in &world.ways {
            // Long paths are for the map for hiking, from further away.
            let trail = || w.road == Road::Path && !w.minor && w.beside.is_none() && w.nodes.windows(2).map(|n| distance(world.nodes[n[0] as usize], world.nodes[n[1] as usize])).sum::<i64>() > 400;
            let wanted = match lo {
                0 => true,
                3 => w.road != Road::Steps && !w.minor,
                5 => w.road <= Road::Second || w.road == Road::Ferry || trail(),
                7 => w.road <= Road::Main || w.road == Road::Ferry,
                _ => w.road <= Road::Main,
            };
            if wanted {
                let points: Vec<P> = w.nodes.iter().map(|&n| world.nodes[n as usize]).collect();
                let class = w.road as u8 | (w.bridge as u8) << 4 | (w.one_way as u8) << 5 | (w.minor as u8) << 6;
                let named = w.beside.is_none() && (lo == 0 || lo == 3 && w.road <= Road::Street || w.road <= Road::Main || w.road == Road::Ferry);
                s.line(part::ROAD, class, if named { &w.name } else { "" }, &simplify(&points, slack));
            }
        }
        for t in world.things.iter().filter(|t| shows(t, lo)) {
            s.spot(t);
        }
        // The tiles themselves, neighbours near each other, then where they are.
        let (cols, rows) = (s.level.cols as u32, s.level.rows as u32);
        let wide = cols.div_ceil(BLOCK);
        let blocks = wide * rows.div_ceil(BLOCK);
        let mut table = vec![0u32; blocks as usize];
        let mut keys: Vec<(u32, u32, u32)> = s.tiles.keys().map(|k| (k.0 as u32, k.1 as u32)).map(|(c, r)| (r / BLOCK * wide + c / BLOCK, r, c)).collect();
        keys.sort_unstable();
        let mut at = 0;
        while at < keys.len() {
            let block = keys[at].0;
            let mut entries = vec![0u8; ENTRY * (BLOCK * BLOCK) as usize];
            while at < keys.len() && keys[at].0 == block {
                let (_, r, c) = keys[at];
                at += 1;
                let Some(t) = s.tiles.get_mut(&(c as i32, r as i32)) else { continue };
                t.thin();
                let mut b = Vec::new();
                if t.sea {
                    // Things in the open sea need the sea drawn like any other shape.
                    let n = 1 << (s.level.tile - q);
                    let mut whole = Vec::new();
                    whole.extend([1, 4]);
                    for v in [0, 0, n, 0, 0, n, -n, 0] {
                        whole.zig(v);
                    }
                    if t.parts.iter().any(|p| !p.is_empty()) {
                        whole.extend(&t.parts[part::WATER as usize]);
                        b.push(part::WATER);
                        b.var(whole.len() as u32);
                        b.extend(whole);
                    }
                }
                for (i, p) in t.parts.iter().enumerate().filter(|(i, p)| !p.is_empty() && (!t.sea || *i != part::WATER as usize)) {
                    b.push(i as u8);
                    b.var(p.len() as u32);
                    b.extend(p);
                }
                let e = &mut entries[((r % BLOCK * BLOCK + c % BLOCK) as usize) * ENTRY..][..ENTRY];
                let offset = if t.sea && b.is_empty() { ALL_SEA } else { out.len() as u32 };
                e[..4].copy_from_slice(&offset.to_le_bytes());
                e[4..].copy_from_slice(&(b.len() as u16).to_le_bytes());
                out.extend(b);
            }
            table[block as usize] = out.len() as u32;
            out.extend(entries);
        }
        s.level.at = out.len() as u32;
        out.extend(table.iter().flat_map(|v| v.to_le_bytes()));
        heads.push(s.level);
    }
    (out, heads)
}

/// How big each part came out, for the curious.
pub struct Sizes(pub Vec<(&'static str, usize)>);

pub fn build(world: &World) -> (Vec<u8>, Sizes) {
    let (tiles, levels) = tiles(world);
    let index = crate::index::build(world);
    let graph = crate::graph::build(world, &index);
    let mut sections: Vec<Vec<u8>> = vec![tiles, index.root, index.pages, index.records, graph.edges, graph.junctions, graph.grid];
    sections.extend(graph.modes);
    let (places, hours) = crate::places::build(world, &index.of_thing);
    sections.extend([places, hours]);
    let mut head = Header {
        min: world.min,
        max: world.max,
        start: world.start,
        shift: world.shift,
        scale: world.scale,
        levels,
        title: world.title.clone(),
        credit: world.credit.clone(),
        note: world.note.clone(),
        corner: world.corner,
        ..Default::default()
    };
    let mut body = Vec::new();
    for (i, s) in sections.iter().enumerate() {
        head.sections[i] = ((HEADER + body.len()) as u32, s.len() as u32);
        body.extend(s);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    head.length = (HEADER + body.len()) as u32;
    head.id = crc32(&body);
    let mut file = head.write();
    file.extend(body);
    let names = ["tiles", "word root", "words", "records", "edges", "junctions", "grid", "foot", "bike", "car", "places", "hours"];
    (file, Sizes(names.into_iter().zip(sections.iter().map(|s| s.len())).collect()))
}
