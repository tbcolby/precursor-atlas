//! Draws the map as an engraver would: water in ruled lines that crowd to the
//! shore, woods in little trees, hills from the side, towns ruled upright with
//! the streets left white, houses solid.

use alloc::vec::Vec;

use crate::canvas::{clip_line, isqrt, walk, Canvas, Rect, Shape, P};
use crate::format::{each_line, each_ring, each_spot, part, tile_part, Kind, Road};
use crate::look::Look;
use crate::map::{Map, Tile};
use crate::signs;
use crate::view::View;

/// The shapes are drawn a little beyond the edge, so that the ruling of the
/// water knows about a shore just out of sight.
const MARGIN: i32 = 16;

/// A piece of road as it lies on the screen.
#[derive(Clone, Copy)]
pub struct Piece {
    pub road: Road,
    pub name: u16,
    pub tile: u16,
    /// Which of the tile's roads it is.
    number: u16,
    from: u32,
    n: u32,
}

/// What roads and houses were gathered for.
#[derive(Clone, Copy, PartialEq)]
struct Had {
    corner: P,
    shift: u8,
    solid: bool,
    id: u32,
    w: i32,
    h: i32,
}

/// What is needed for one picture. Kept between pictures, so that memory is
/// asked for only once.
pub struct Artist {
    pub look: Look,
    /// A way lies on the streets, so their names need a rim.
    pub way: bool,
    /// A cross will be drawn in the middle.
    pub cross: bool,
    /// And there is a sign under it.
    pub signed: bool,
    /// Heights in feet.
    pub miles: bool,
    mask: Canvas,
    shape: Shape,
    points: Vec<P>,
    row: Vec<u32>,
    pub(crate) dots: Vec<(i16, i16)>,
    pub(crate) pieces: Vec<Piece>,
    pub(crate) tiles: Vec<(u8, i32, i32)>,
    had: Option<Had>,
    had_tiles: Vec<(u8, i32, i32)>,
    /// The houses, on a picture of their own.
    houses: Canvas,
    /// Where names and signs are already.
    pub(crate) taken: Canvas,
}

fn hash(x: i32, y: i32) -> u32 {
    let h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D) >> 8
}

fn short(p: P) -> (i16, i16) { (p.0.clamp(-16_000, 16_000) as i16, p.1.clamp(-16_000, 16_000) as i16) }

impl Artist {
    pub fn new(w: i32, h: i32) -> Self {
        Self {
            look: Look::default(),
            miles: false,
            way: false,
            cross: false,
            signed: false,
            mask: Canvas::new(w + 2 * MARGIN, h + 2 * MARGIN),
            shape: Shape::default(),
            points: Vec::new(),
            row: Vec::new(),
            dots: Vec::new(),
            pieces: Vec::new(),
            tiles: Vec::new(),
            had: None,
            had_tiles: Vec::new(),
            houses: Canvas::new(1, 1),
            taken: Canvas::new(w, h),
        }
    }

    pub fn piece(&self, p: &Piece) -> &[(i16, i16)] { &self.dots[p.from as usize..(p.from + p.n) as usize] }

    /// Put a kind of area into the mask.
    fn cover(&mut self, map: &mut Map, view: &View, q: u8, kind: u8) -> bool {
        self.mask.clear();
        let mut any = false;
        for i in 0..self.tiles.len() {
            let (l, c, r) = self.tiles[i];
            let Some(tile) = map.tile(l, c, r) else { continue };
            any |= self.cover_tile(view, q, kind, &tile, map.header.levels[l as usize].tile);
        }
        any
    }

    fn cover_tile(&mut self, view: &View, q: u8, kind: u8, tile: &Tile, size: u8) -> bool {
        let to = |p: P| {
            let d = view.dot(p);
            ((d.0 + MARGIN) << 4, (d.1 + MARGIN) << 4)
        };
        if tile.sea {
            if kind == part::WATER {
                let (a, b) = (to(tile.origin), to((tile.origin.0 + (1 << size), tile.origin.1 + (1 << size))));
                self.mask.fill(Rect::new(a.0 >> 4, a.1 >> 4, (b.0 >> 4) - 1, (b.1 >> 4) - 1), true);
            }
            return kind == part::WATER;
        }
        let data = tile_part(&tile.bytes, kind);
        let (shape, mask) = (&mut self.shape, &mut self.mask);
        shape.clear();
        each_ring(data, tile.origin, q, &mut self.points, |ring, last| {
            for i in 0..ring.len() {
                shape.edge(to(ring[i]), to(ring[(i + 1) % ring.len()]));
            }
            if last {
                shape.fill(mask, true);
                shape.clear();
            }
        });
        !data.is_empty()
    }

    /// Each row of the picture with the same row of the mask, in step.
    fn through(&mut self, c: &mut Canvas, mut f: impl FnMut(i32, &mut u32, u32, u32)) {
        // The mask is 16 dots wider on the left: half a word.
        let n = c.stride();
        let edge = if c.w % 32 == 0 { !0 } else { (1u32 << (c.w % 32)) - 1 };
        for y in 0..c.h {
            let m = self.mask.row(y + MARGIN);
            let row = c.row_mut(y);
            for i in 0..n {
                let mut w = m[i] >> MARGIN | m.get(i + 1).copied().unwrap_or(0) << (32 - MARGIN);
                if i + 1 == n {
                    w &= edge;
                }
                f(y, &mut row[i], w, i as u32);
            }
        }
    }

    /// Rows of dots with `every` between them, staggered, tied to the map.
    fn stipple(&mut self, c: &mut Canvas, view: &View, every: i32) {
        let corner = view.corner();
        for y in 0..c.h {
            let my = y + corner.1;
            if my.rem_euclid(every) != 0 {
                continue;
            }
            let stagger = my.div_euclid(every).rem_euclid(2) * every;
            let first = (-(corner.0 + stagger)).rem_euclid(2 * every);
            let step = 2 * every;
            let dots = (0..32).step_by(step as usize).fold(0u32, |m, x| m | 1 << x);
            for i in 0..c.stride() as i32 {
                let m = self.masked(i, y, 0);
                if m != 0 {
                    // Where in this word the first dot is.
                    let at = (first - i * 32).rem_euclid(step);
                    c.row_mut(y)[i as usize] |= dots << at & m;
                }
            }
            c.trim_row(y);
        }
    }

    /// 32 dots of the mask, as many from the left of the picture as `i` words and `by` dots.
    fn masked(&self, i: i32, y: i32, by: i32) -> u32 {
        let m = self.mask.row(y + MARGIN);
        let x = i * 32 + MARGIN + by;
        let word = |i: i32| m.get(i as usize).copied().unwrap_or(0) as u64;
        ((word(x / 32) | word(x / 32 + 1) << 32) >> (x % 32)) as u32
    }

    /// Dots of the mask beside one that isn't.
    fn rim(&mut self, c: &mut Canvas, dots: bool) {
        for y in 0..c.h {
            for i in 0..c.stride() as i32 {
                let m = self.masked(i, y, 0);
                if m != 0 {
                    let inner = self.masked(i, y, -1) & self.masked(i, y, 1) & self.masked(i, y - 1, 0) & self.masked(i, y + 1, 0);
                    let every = if !dots { !0 } else if y & 1 == 0 { 0x5555_5555 } else { 0xAAAA_AAAA };
                    c.row_mut(y)[i as usize] |= m & !inner & every;
                }
            }
            c.trim_row(y);
        }
    }

    fn trees(&mut self, c: &mut Canvas, view: &View) {
        let small = view.shift >= 5;
        let (sx, sy, set) = if small { (8, 7, &signs::SMALL_TREES) } else { (15, 12, &signs::TREES) };
        let (tw, th) = if small { (4, 5) } else { (7, 9) };
        let corner = view.corner();
        for gy in corner.1.div_euclid(sy) - 1..=(corner.1 + c.h).div_euclid(sy) + 1 {
            for gx in corner.0.div_euclid(sx) - 1..=(corner.0 + c.w).div_euclid(sx) + 1 {
                let h = hash(gx, gy);
                if h % 11 == 0 {
                    continue;
                }
                let x = gx * sx + (gy & 1) * sx / 2 + (h >> 4) as i32 % 4 - corner.0;
                let y = gy * sy + (h >> 8) as i32 % 3 - corner.1;
                let (mx, my) = (x + MARGIN, y + MARGIN);
                let room = [(0, 0), (tw - 1, 0), (0, th - 1), (tw - 1, th - 1), (tw / 2, th / 2)].iter().all(|d| self.mask.get(mx + d.0, my + d.1));
                if !room {
                    continue;
                }
                // Firs keep to themselves.
                let fir = hash(gx.div_euclid(5), gy.div_euclid(4)) % 3 == 0;
                let sign = &set[if fir { 2 } else { (h >> 12) as usize % 2 }];
                for (i, &row) in sign.iter().enumerate() {
                    if row != 0 {
                        let (first, last) = (row.trailing_zeros(), 31 - (row as u32).leading_zeros());
                        c.span(y + i as i32, x + first as i32, x + last as i32, false);
                        c.put_bits(x, y + i as i32, row as u32, true);
                    }
                }
            }
        }
    }

    /// The whole picture but for names, signs and what is on top.
    pub fn land(&mut self, map: &mut Map, view: &View, c: &mut Canvas) {
        c.clear();
        let shift = view.shift;
        let (l, level) = map.level_for(shift);
        let q = level.q;
        let seen = view.units(MARGIN + 6);
        self.tiles.clear();
        let (c0, r0) = (map.header.min.0 >> level.tile, map.header.min.1 >> level.tile);
        for r in seen.y0 >> level.tile..=seen.y1 >> level.tile {
            for col in seen.x0 >> level.tile..=seen.x1 >> level.tile {
                if col >= c0 && r >= r0 && col - c0 < level.cols as i32 && r - r0 < level.rows as i32 {
                    self.tiles.push((l, col - c0, r - r0));
                }
            }
        }
        map.new_picture();
        self.gather(map, view, q);
        let corner = view.corner();
        let look = self.look;
        if !look.solid() && self.cover(map, view, q, part::SAND) {
            self.stipple(c, view, 2);
        }
        if self.cover(map, view, q, part::PARK) {
            if !look.solid() {
                self.stipple(c, view, 4);
            }
            self.rim(c, true);
        }
        if self.cover(map, view, q, part::WOOD) {
            if look.solid() { self.stipple(c, view, 3) } else { self.trees(c, view) }
        }
        if shift >= 3 && look == Look::Engraved && self.cover(map, view, q, part::TOWN) {
            // Upright ruling; the streets are cut out of it below.
            // From near by the streets have rims, and a light tone is enough.
            let every = match shift {
                3 => 8,
                4 => 3,
                _ => 2,
            };
            let ruled: Vec<u32> = (0..c.stride() as i32).map(|i| (0..32).filter(|b| (corner.0 + i * 32 + b).rem_euclid(every) == 0).fold(0, |m, b| m | 1 << b)).collect();
            self.through(c, |_, out, m, i| *out = *out & !m | ruled[i as usize] & m);
        }
        self.water(map, view, q, c);
        self.lines(map, view, q, c);
        if look != Look::Hiking {
            self.hills(map, view, q, c);
        }
        if self.houses.w == c.w {
            c.add(&self.houses);
        }
        self.roads(map, view, c);
        self.neatline(map, view, c);
    }

    fn water(&mut self, map: &mut Map, view: &View, q: u8, c: &mut Canvas) {
        let mut any = self.cover(map, view, q, part::WATER);
        // Rivers wide enough to have two banks.
        for i in 0..self.tiles.len() {
            let (l, col, r) = self.tiles[i];
            let Some(tile) = map.tile(l, col, r) else { continue };
            let mask = &mut self.mask;
            each_line(tile_part(&tile.bytes, part::STREAM), tile.origin, q, &mut self.points, |wide, _, p| {
                let dots = map.header.units(wide as u32, tile.origin.1) >> view.shift;
                if dots >= 3 {
                    any = true;
                    for w in p.windows(2) {
                        let (a, b) = (view.dot(w[0]), view.dot(w[1]));
                        mask.stroke((a.0 + MARGIN, a.1 + MARGIN), (b.0 + MARGIN, b.1 + MARGIN), dots, true);
                    }
                }
            });
        }
        if !any {
            return;
        }
        let corner = view.corner();
        if self.look.solid() {
            return self.flat_water(c, corner);
        }
        // How near the shore: the land grown a few dots into the water.
        let water = self.mask.bits.clone();
        self.mask.bits.iter_mut().for_each(|b| *b = !*b);
        let n = self.mask.stride();
        for step in 0..=13 {
            if step > 0 {
                self.mask.spread(&mut self.row);
            }
            // Every other line stops short of open water, and the space between stays clear.
            let lines: u8 = match step {
                0 => 0b0000_0001,
                1 => 0b1111_1111,
                5 => 0b0100_0100,
                13 => 0b0001_0000,
                _ => continue,
            };
            for y in 0..c.h {
                let ruled = lines >> (y + corner.1).rem_euclid(8) & 1 == 1;
                if !ruled && step > 0 {
                    continue;
                }
                let at = (y + MARGIN) as usize * n;
                let row = c.row_mut(y);
                for i in 0..row.len() {
                    let pick = |b: &[u32]| b[at + i] >> MARGIN | b.get(at + i + 1).filter(|_| i + 1 < n).copied().unwrap_or(0) << (32 - MARGIN);
                    let w = pick(&water);
                    if step == 0 {
                        row[i] = if ruled { row[i] | w } else { row[i] & !w };
                    } else if w != 0 {
                        row[i] |= w & pick(&self.mask.bits);
                    }
                }
            }
        }
        // Nothing beyond the right edge.
        if c.w % 32 != 0 {
            let (last, m) = (c.stride() - 1, (1u32 << (c.w % 32)) - 1);
            (0..c.h).for_each(|y| c.row_mut(y)[last] &= m);
        }
    }

    /// Water with few lines: a thick shore, and strokes far apart. The mask says where it is.
    fn flat_water(&mut self, c: &mut Canvas, corner: P) {
        let (every, thick, shore) = if self.look == Look::Bold { (12, 2, 3) } else { (10, 1, 2) };
        self.through(c, |y, out, m, _| *out = *out & !m | if (y + corner.1).rem_euclid(every) < thick { m } else { 0 });
        let water = core::mem::take(&mut self.mask.bits);
        self.mask.bits = water.iter().map(|b| !b).collect();
        (0..shore).for_each(|_| self.mask.spread(&mut self.row));
        self.mask.bits.iter_mut().zip(&water).for_each(|(near, w)| *near &= w);
        self.through(c, |_, out, m, _| *out |= m);
    }

    /// Streams, piers and the railway.
    fn lines(&mut self, map: &mut Map, view: &View, q: u8, c: &mut Canvas) {
        for i in 0..self.tiles.len() {
            let (l, col, r) = self.tiles[i];
            let Some(tile) = map.tile(l, col, r) else { continue };
            each_line(tile_part(&tile.bytes, part::STREAM), tile.origin, q, &mut self.points, |wide, _, p| {
                if map.header.units(wide as u32, tile.origin.1) >> view.shift < 3 {
                    p.windows(2).for_each(|w| {
                        c.line(view.dot(w[0]), view.dot(w[1]), true, None, 0);
                    });
                }
            });
            let shape = &mut self.shape;
            shape.clear();
            each_ring(tile_part(&tile.bytes, part::PIER), tile.origin, q, &mut self.points, |ring, last| {
                let to = |p: P| {
                    let d = view.dot(p);
                    (d.0 << 4, d.1 << 4)
                };
                for i in 0..ring.len() {
                    shape.edge(to(ring[i]), to(ring[(i + 1) % ring.len()]));
                }
                if last {
                    shape.fill(c, false);
                    shape.clear();
                }
                for i in 0..ring.len() {
                    c.line(view.dot(ring[i]), view.dot(ring[(i + 1) % ring.len()]), true, None, 0);
                }
            });
        }
        let (gauge, every) = match view.shift {
            0 => (5, 14),
            1 | 2 => (3, 10),
            _ => (1, 7),
        };
        for i in 0..self.tiles.len() {
            let (l, col, r) = self.tiles[i];
            let Some(tile) = map.tile(l, col, r) else { continue };
            each_line(tile_part(&tile.bytes, part::RAIL), tile.origin, q, &mut self.points, |_, _, p| {
                let mut far = 0;
                for w in p.windows(2) {
                    let (a, b) = (view.dot(w[0]), view.dot(w[1]));
                    c.stroke(a, b, gauge + 2, false);
                    c.stroke(a, b, if gauge > 1 { gauge } else { 1 }, true);
                    let (dx, dy) = ((b.0 - a.0) as i64, (b.1 - a.1) as i64);
                    let long = isqrt((dx * dx + dy * dy) as u64) as i64;
                    if long == 0 || !view.area().grow(40).meets(&Rect::new(a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))) {
                        continue;
                    }
                    // Sleepers across it, or white gaps between two rails.
                    while far <= long {
                        let (x, y) = (a.0 + (dx * far / long) as i32, a.1 + (dy * far / long) as i32);
                        let (nx, ny) = ((-dy * 5 / long / 2) as i32, (dx * 5 / long / 2) as i32);
                        if gauge > 1 {
                            let half = every as i64 / 2;
                            let (ex, ey) = (a.0 + (dx * (far + half).min(long) / long) as i32, a.1 + (dy * (far + half).min(long) / long) as i32);
                            c.stroke((x, y), (ex, ey), gauge - 2, false);
                        } else {
                            c.line((x - nx, y - ny), (x + nx, y + ny), true, None, 0);
                        }
                        far += every as i64;
                    }
                    far -= long;
                }
            });
        }
    }

    fn hills(&mut self, map: &mut Map, view: &View, q: u8, c: &mut Canvas) {
        let mut all: Vec<(i32, i32, u8)> = Vec::new();
        for i in 0..self.tiles.len() {
            let (l, col, r) = self.tiles[i];
            let Some(tile) = map.tile(l, col, r) else { continue };
            each_spot(tile_part(&tile.bytes, part::POINT), tile.origin, q, |s| {
                if s.kind == Kind::Hill {
                    let d = view.dot(s.at);
                    all.push((d.1, d.0, s.rank));
                }
            });
        }
        // The nearer ones stand in front.
        all.sort_unstable();
        let size = match view.shift {
            0..=3 => 13,
            4 => 10,
            5 => 7,
            6 => 6,
            7 => 5,
            _ => 4,
        };
        for (y, x, rank) in all {
            hill(c, x, y, size * (2 + rank.min(3) as i32), hash(x, y));
        }
    }

    /// Roads and houses from the tiles. What was in the last picture too is moved, not
    /// read again: in a town they are most of a tile, and storage is slow.
    fn gather(&mut self, map: &mut Map, view: &View, q: u8) {
        let look = self.look;
        // Where streets are solid, houses would drown them: only their outline, from close by.
        let houses = view.shift <= if look.solid() { 0 } else { 2 };
        let now = Had { corner: view.corner(), shift: view.shift, solid: look.solid(), id: map.header.id, w: view.w, h: view.h };
        let failed = map.reads.failed;
        let seen = view.area().grow(16);
        // How far everything moves, if enough of it stays.
        let by = self.had.take().filter(|h| Had { corner: now.corner, ..*h } == now && !(houses && now.solid)).map(|h| (now.corner.0.saturating_sub(h.corner.0), now.corner.1.saturating_sub(h.corner.1)));
        let by = by.filter(|b| b.0.unsigned_abs() < seen.x1 as u32 && b.1.unsigned_abs() < seen.y1 as u32);
        match by {
            Some(by) => self.shift_roads(by, &seen),
            None => {
                self.dots.clear();
                self.pieces.clear();
            }
        }
        if !houses {
            self.houses = Canvas::new(1, 1);
        } else if by.is_none() || self.houses.w != view.w {
            self.houses = Canvas::new(view.w, view.h);
        } else if let Some(by) = by {
            self.houses.scroll(by.0, by.1);
        }
        let old = by.map(|b| seen.shift(-b.0, -b.1));
        for i in 0..self.tiles.len() {
            let (l, col, r) = self.tiles[i];
            let size = map.header.levels[l as usize].tile;
            let origin = (((map.header.min.0 >> size) + col) << size, ((map.header.min.1 >> size) + r) << size);
            let (a, b) = (view.dot(origin), view.dot((origin.0 + (1 << size), origin.1 + (1 << size))));
            // A dot more, for things are rounded to the tile's grid.
            let there = Rect::new(a.0 - 2, a.1 - 2, b.0 + 2, b.1 + 2);
            let new = |now: &Rect, old: Option<Rect>| old.is_none_or(|o| !there.cut(now).is_empty() && !there.cut(now).within(&o));
            let new_houses = houses && new(&view.area(), by.map(|b| view.area().shift(-b.0, -b.1)));
            if !new_houses && !new(&seen, old) {
                continue;
            }
            let Some(tile) = map.bulk(l, col, r) else { continue };
            self.tile_roads(&tile, view, q, i as u16, &seen, old.as_ref());
            if new_houses {
                self.tile_houses(&tile, view, q);
            }
        }
        // As if all had been read just now, so that a picture never depends on the last one.
        self.pieces.sort_unstable_by_key(|p| (p.tile, p.number));
        if map.reads.failed == failed {
            self.had = Some(now);
        }
        self.had_tiles.clone_from(&self.tiles);
    }

    /// Move the roads of the last picture, and let go of what left it.
    fn shift_roads(&mut self, by: P, seen: &Rect) {
        let same: Vec<Option<u16>> = self.had_tiles.iter().map(|t| self.tiles.iter().position(|n| n == t).map(|i| i as u16)).collect();
        // The dots stand in any order; packed in the order they stand in, none is lost.
        self.pieces.sort_unstable_by_key(|p| p.from);
        let mut to = 0;
        let dots = &mut self.dots;
        self.pieces.retain_mut(|p| {
            let (from, n) = (p.from as usize, p.n as usize);
            let mut r = Rect::new(i32::MAX, i32::MAX, i32::MIN, i32::MIN);
            for i in 0..n {
                let d = dots[from + i];
                let d = short((d.0 as i32 - by.0, d.1 as i32 - by.1));
                dots[to + i] = d;
                r = Rect::new(r.x0.min(d.0 as i32), r.y0.min(d.1 as i32), r.x1.max(d.0 as i32), r.y1.max(d.1 as i32));
            }
            let Some(tile) = same.get(p.tile as usize).copied().flatten().filter(|_| r.meets(seen)) else { return false };
            (p.tile, p.from) = (tile, to as u32);
            to += n;
            true
        });
        dots.truncate(to);
    }

    /// The roads of a tile that can be seen, but for those that were seen before.
    fn tile_roads(&mut self, tile: &Tile, view: &View, q: u8, i: u16, seen: &Rect, old: Option<&Rect>) {
        let (dots, pieces) = (&mut self.dots, &mut self.pieces);
        let mut number = 0;
        each_line(tile_part(&tile.bytes, part::ROAD), tile.origin, q, &mut self.points, |class, name, p| {
            number += 1;
            // Pavements and drives only from close by.
            if class & 64 != 0 && view.shift > 1 {
                return;
            }
            let from = dots.len();
            let (mut lo, mut hi) = ((i16::MAX, i16::MAX), (i16::MIN, i16::MIN));
            for &p in p {
                let d = short(view.dot(p));
                if dots.len() == from || dots[dots.len() - 1] != d {
                    dots.push(d);
                }
                lo = (lo.0.min(d.0), lo.1.min(d.1));
                hi = (hi.0.max(d.0), hi.1.max(d.1));
            }
            let there = Rect::new(lo.0 as i32, lo.1 as i32, hi.0 as i32, hi.1 as i32);
            if !there.meets(seen) || old.is_some_and(|o| there.meets(o)) || dots.len() < from + 2 {
                dots.truncate(from);
            } else {
                pieces.push(Piece { road: Road::from(class & 15), name: name as u16, tile: i, number, from: from as u32, n: (dots.len() - from) as u32 });
            }
        });
    }

    fn tile_houses(&mut self, tile: &Tile, view: &View, q: u8) {
        let (look, shape, houses) = (self.look, &mut self.shape, &mut self.houses);
        shape.clear();
        each_ring(tile_part(&tile.bytes, part::BUILDING), tile.origin, q, &mut self.points, |ring, last| {
            let to = |p: P| {
                let d = view.dot(p);
                (d.0 << 4, d.1 << 4)
            };
            for i in 0..ring.len() {
                shape.edge(to(ring[i]), to(ring[(i + 1) % ring.len()]));
            }
            if look.solid() {
                for i in 0..ring.len() {
                    houses.line(view.dot(ring[i]), view.dot(ring[(i + 1) % ring.len()]), true, None, 0);
                }
                shape.clear();
            } else if last {
                shape.fill(houses, true);
                shape.clear();
            }
        });
    }

    /// Before memory is needed for something else.
    pub fn forget(&mut self) {
        self.had = None;
        self.houses = Canvas::new(1, 1);
        (self.dots, self.pieces) = (Vec::new(), Vec::new());
    }

    fn roads(&mut self, map: &mut Map, view: &View, c: &mut Canvas) {
        let q = map.level_for(view.shift).1.q;
        let each = |a: &Self, p: &Piece, f: &mut dyn FnMut(P, P)| {
            for w in a.piece(p).windows(2) {
                f((w[0].0 as i32, w[0].1 as i32), (w[1].0 as i32, w[1].1 as i32));
            }
        };
        let (shift, look) = (view.shift, self.look);
        let hiking = look == Look::Hiking;
        // Footpaths first: they end where a street begins.
        // From afar they are for walkers only.
        for p in self.pieces.iter().filter(|p| p.road >= Road::Path && (shift < 5 || hiking || p.road == Road::Ferry)) {
            let mut phase = 0;
            let dash = match p.road {
                Road::Ferry => (6, 6),
                Road::Steps => (1, 1),
                _ if hiking && shift < 5 => (6, 3),
                _ => (3, 2),
            };
            each(self, p, &mut |a, b| {
                let bold = (shift == 0 || shift < 5 && (hiking || look == Look::Bold)) && p.road == Road::Path || p.road == Road::Steps && shift < 1 || p.road == Road::Steps && shift < 2;
                c.stroke(a, b, if bold { 5 } else { 3 }, false);
                if p.road == Road::Steps && shift < 2 {
                    rungs(c, a, b, 3 + 2 * (shift == 0) as i32);
                } else {
                    let next = c.line(a, b, true, Some(dash), phase);
                    if bold {
                        c.line((a.0, a.1 + 1), (b.0, b.1 + 1), true, Some(dash), phase);
                    }
                    phase = next;
                }
            });
        }
        if look.solid() {
            // A light edge keeps two streets side by side apart.
            for road in [Road::Service, Road::Street, Road::Second, Road::Main, Road::Motorway] {
                let w = look.road(road, shift);
                for (wide, on) in [(w + 2, false), (w, true)] {
                    if w > 0 && (on || w > 2) {
                        self.pieces.iter().filter(|p| p.road == road).for_each(|p| each(self, p, &mut |a, b| c.stroke(a, b, wide, on)));
                    }
                }
            }
            return;
        }
        // From afar a street is a white cut through a ruled town, and a thin line
        // outside it.
        let cut = |w: i32| w > 0 && w <= 3 && shift >= 3 && !hiking;
        if self.pieces.iter().any(|p| p.road < Road::Path && cut(look.road(p.road, shift))) {
            self.cover(map, view, q, part::TOWN);
        }
        let town = &self.mask;
        let each = |a: &Self, p: &Piece, f: &mut dyn FnMut(P, P)| {
            for w in a.piece(p).windows(2) {
                f((w[0].0 as i32, w[0].1 as i32), (w[1].0 as i32, w[1].1 as i32));
            }
        };
        for p in self.pieces.iter().filter(|p| p.road < Road::Path) {
            let w = look.road(p.road, shift);
            if cut(w) {
                let bold = p.road <= Road::Main || p.road == Road::Second && shift < 6;
                each(self, p, &mut |a, b| c.stroke(a, b, if bold { w + 2 } else { w.max(2) }, false));
            } else if w > 0 {
                each(self, p, &mut |a, b| c.stroke(a, b, w, true));
            }
        }
        for p in self.pieces.iter().filter(|p| p.road < Road::Path) {
            let w = look.road(p.road, shift);
            if cut(w) {
                let bold = p.road <= Road::Main;
                each(self, p, &mut |a, b| {
                    if bold {
                        c.stroke(a, b, w, true);
                    } else if let Some((a, b)) = clip_line(a, b, &c.area()) {
                        walk(a, b, |x, y| {
                            if !town.get(x + MARGIN, y + MARGIN) {
                                c.dot(x, y, true);
                            }
                        });
                    }
                });
            }
        }
        for road in [Road::Service, Road::Street, Road::Second, Road::Main, Road::Motorway] {
            let w = look.road(road, shift);
            if w < 4 {
                continue;
            }
            // Big roads have a thicker rim.
            let rim = if road <= Road::Main && w >= 7 { 4 } else { 2 };
            for p in self.pieces.iter().filter(|p| p.road == road) {
                each(self, p, &mut |a, b| c.stroke(a, b, w - rim, false));
            }
            if road == Road::Motorway && w >= 5 {
                for p in self.pieces.iter().filter(|p| p.road == road) {
                    each(self, p, &mut |a, b| {
                        c.stroke(a, b, 1 + (w > 13) as i32, true);
                    });
                }
            }
        }
    }

    /// The edge of the map: a thin line and a thick one, as on a printed sheet.
    fn neatline(&mut self, map: &Map, view: &View, c: &mut Canvas) {
        let (a, b) = (view.dot(map.header.min), view.dot(map.header.max));
        let inside = Rect::new(a.0, a.1, b.0 - 1, b.1 - 1);
        if view.area().within(&inside) {
            return;
        }
        for r in [Rect::new(0, 0, c.w, inside.y0 - 1), Rect::new(0, inside.y1 + 1, c.w, c.h), Rect::new(0, 0, inside.x0 - 1, c.h), Rect::new(inside.x1 + 1, 0, c.w, c.h)] {
            c.fill(r, false);
        }
        c.frame(inside, true);
        for n in 3..6 {
            c.frame(inside.grow(n), true);
        }
    }
}

/// Little bars across, for steps.
fn rungs(c: &mut Canvas, a: P, b: P, half: i32) {
    let (dx, dy) = ((b.0 - a.0) as i64, (b.1 - a.1) as i64);
    let long = isqrt((dx * dx + dy * dy) as u64) as i64;
    let mut far = 1;
    while far < long {
        let (x, y) = (a.0 + (dx * far / long) as i32, a.1 + (dy * far / long) as i32);
        let (nx, ny) = ((-dy * half as i64 / long) as i32, (dx * half as i64 / long) as i32);
        c.line((x - nx, y - ny), (x + nx, y + ny), true, None, 0);
        far += 3;
    }
}

/// A hill seen from the side, `w` dots wide, its foot at `x, y`, dark on the east.
fn hill(c: &mut Canvas, x: i32, y: i32, w: i32, dice: u32) {
    let half = w / 2;
    let tall = w * 9 / 20;
    if x + w < 0 || x - w > c.w || y < 0 || y - tall > c.h {
        return;
    }
    let lean = (dice % 5) as i32 - 2;
    let top = |dx: i32| {
        let t = ((dx - lean).abs() * 256 / half.max(1)).min(256);
        let k = 256 - t;
        tall * (k * k / 256 * 5 + k * 3) / 8 / 256
    };
    for dx in -half..=half {
        c.fill(Rect::new(x + dx, y - top(dx), x + dx, y), false);
    }
    for dx in -half..half {
        c.line((x + dx, y - top(dx)), (x + dx + 1, y - top(dx + 1)), true, None, 0);
    }
    // Strokes run down the shaded side, longest at the top.
    let every = if w > 24 { 3 } else { 2 };
    for (i, dx) in (lean..half).step_by(every).enumerate() {
        let h = top(dx);
        let long = h * if i % 2 == 0 { 3 } else { 2 } / 4;
        c.line((x + dx, y - h), (x + dx + long / 3, y - h + long), true, None, 0);
    }
    // One or two on the light side give it a spine.
    if w > 24 {
        let dx = lean - half / 4;
        let h = top(dx);
        c.line((x + dx, y - h + 2), (x + dx - h / 6, y - h * 2 / 3), true, None, 0);
    }
}
