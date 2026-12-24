//! A picture in black and white, one bit a dot, and what can be drawn in it.
//! Whole numbers only: the device has no floating point unit.

use alloc::vec::Vec;

/// A point in dots, in a map's own units, or in sixteenths of a dot.
pub type P = (i32, i32);

/// A box, both corners included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Rect {
    pub const fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> Self { Self { x0, y0, x1, y1 } }

    pub fn shift(self, x: i32, y: i32) -> Self { Self::new(self.x0 + x, self.y0 + y, self.x1 + x, self.y1 + y) }

    pub fn grow(&self, n: i32) -> Self { Self::new(self.x0 - n, self.y0 - n, self.x1 + n, self.y1 + n) }

    pub fn within(&self, o: &Rect) -> bool { self.x0 >= o.x0 && self.y0 >= o.y0 && self.x1 <= o.x1 && self.y1 <= o.y1 }

    pub fn meets(&self, o: &Rect) -> bool { self.x0 <= o.x1 && o.x0 <= self.x1 && self.y0 <= o.y1 && o.y0 <= self.y1 }

    pub fn has(&self, p: P) -> bool { p.0 >= self.x0 && p.0 <= self.x1 && p.1 >= self.y0 && p.1 <= self.y1 }

    /// What both have. May be empty.
    pub fn cut(&self, o: &Rect) -> Self { Self::new(self.x0.max(o.x0), self.y0.max(o.y0), self.x1.min(o.x1), self.y1.min(o.y1)) }

    pub fn is_empty(&self) -> bool { self.x1 < self.x0 || self.y1 < self.y0 }
}

/// Whole square root, rounded down.
pub fn isqrt(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = 1u64 << (64 - n.leading_zeros()).div_ceil(2);
    loop {
        let y = (x + n / x) / 2;
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// How far apart two points are, rounded down.
pub fn distance(a: P, b: P) -> i64 {
    let (dx, dy) = ((a.0 as i64 - b.0 as i64).unsigned_abs(), (a.1 as i64 - b.1 as i64).unsigned_abs());
    isqrt(dx * dx + dy * dy) as i64
}

/// Where the segment `a`-`b` enters and leaves a box, or `None` if it misses it.
/// `i64` inside, so that far ends are no trouble.
pub fn clip_line(a: P, b: P, r: &Rect) -> Option<(P, P)> {
    let code = |p: P| (p.0 < r.x0) as u8 | ((p.0 > r.x1) as u8) << 1 | ((p.1 < r.y0) as u8) << 2 | ((p.1 > r.y1) as u8) << 3;
    let (mut a, mut b) = (a, b);
    for _ in 0..8 {
        let (ca, cb) = (code(a), code(b));
        if ca | cb == 0 {
            return Some((a, b));
        }
        if ca & cb != 0 {
            return None;
        }
        let c = if ca != 0 { ca } else { cb };
        let (x0, y0, dx, dy) = (a.0 as i64, a.1 as i64, b.0 as i64 - a.0 as i64, b.1 as i64 - a.1 as i64);
        let p = if c & 12 != 0 {
            let y = if c & 4 != 0 { r.y0 } else { r.y1 };
            ((x0 + dx * (y as i64 - y0) / dy) as i32, y)
        } else {
            let x = if c & 1 != 0 { r.x0 } else { r.x1 };
            (x, (y0 + dy * (x as i64 - x0) / dx) as i32)
        };
        if ca != 0 {
            a = p
        } else {
            b = p
        }
    }
    None
}

/// The steps of a line from one dot to another.
pub fn walk(a: P, b: P, mut f: impl FnMut(i32, i32)) {
    let (mut x, mut y) = a;
    let (dx, dy) = ((b.0 - a.0).abs(), -(b.1 - a.1).abs());
    let (sx, sy) = (if a.0 < b.0 { 1 } else { -1 }, if a.1 < b.1 { 1 } else { -1 });
    let mut err = dx + dy;
    loop {
        f(x, y);
        if (x, y) == b {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

/// One edge of a shape, going down.
#[derive(Clone, Copy)]
struct Edge {
    y0: i32,
    y1: i32,
    x0: i32,
    dx: i32,
    dy: i32,
}

/// Collects the edges of a shape, in sixteenths of a dot, and fills it. Kept
/// between shapes so that memory is asked for once.
#[derive(Default)]
pub struct Shape {
    edges: Vec<Edge>,
    cross: Vec<i32>,
}

impl Shape {
    pub fn clear(&mut self) { self.edges.clear(); }

    pub fn edge(&mut self, a: P, b: P) {
        let (a, b) = if a.1 <= b.1 { (a, b) } else { (b, a) };
        if a.1 != b.1 {
            self.edges.push(Edge { y0: a.1, y1: b.1, x0: a.0, dx: b.0 - a.0, dy: b.1 - a.1 });
        }
    }

    pub fn ring(&mut self, points: &[P]) {
        for i in 0..points.len() {
            self.edge(points[i], points[(i + 1) % points.len()]);
        }
    }

    /// Fill where an odd number of edges has been crossed, so that rings inside
    /// rings are holes. Shapes that share an edge neither overlap nor leave a gap.
    pub fn fill(&mut self, c: &mut Canvas, on: bool) {
        self.edges.sort_unstable_by_key(|e| e.y0);
        let Some(top) = self.edges.first() else { return };
        let bottom = self.edges.iter().map(|e| e.y1).max().unwrap_or(0);
        let from = (top.y0 >> 4).max(0);
        let to = (bottom >> 4).min(c.h - 1);
        let mut live: Vec<u32> = Vec::new();
        let mut next = 0;
        for y in from..=to {
            let mid = (y << 4) + 8;
            while next < self.edges.len() && self.edges[next].y0 <= mid {
                live.push(next as u32);
                next += 1;
            }
            let (edges, cross) = (&self.edges, &mut self.cross);
            cross.clear();
            live.retain(|&i| {
                let e = &edges[i as usize];
                if e.y1 <= mid {
                    return false;
                }
                let x = e.x0 as i64 + (e.dx as i64 * (mid - e.y0) as i64).div_euclid(e.dy as i64);
                cross.push(x.clamp(-1 << 24, 1 << 24) as i32);
                true
            });
            cross.sort_unstable();
            for pair in cross.chunks_exact(2) {
                // A dot belongs to the shape if its middle does.
                c.span(y, (pair[0] + 7) >> 4, ((pair[1] + 7) >> 4) - 1, on);
            }
        }
    }
}

/// One bit a dot, 1 is black. The lowest bit of a word is its leftmost dot.
#[derive(Clone, PartialEq)]
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    stride: usize,
    pub bits: Vec<u32>,
    /// For tests: where each text is that can be seen.
    pub texts: Option<Vec<(Rect, alloc::string::String)>>,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Self {
        let (w, h) = (w.max(1), h.max(1));
        let stride = (w as usize).div_ceil(32);
        Self { w, h, stride, bits: alloc::vec![0; stride * h as usize], texts: None }
    }

    pub fn stride(&self) -> usize { self.stride }

    pub fn area(&self) -> Rect { Rect::new(0, 0, self.w - 1, self.h - 1) }

    pub fn clear(&mut self) {
        self.bits.fill(0);
        if let Some(t) = &mut self.texts {
            t.clear();
        }
    }

    /// Move everything, so that what was at `(dx, dy)` comes to the corner. What comes in is light.
    pub fn scroll(&mut self, dx: i32, dy: i32) {
        let n = self.stride;
        if dx.abs() >= self.w || dy.abs() >= self.h {
            return self.clear();
        }
        if dy > 0 {
            self.bits.copy_within(dy as usize * n.., 0);
        } else if dy < 0 {
            let keep = (self.h + dy) as usize * n;
            self.bits.copy_within(..keep, (-dy) as usize * n);
        }
        let new = if dy > 0 { self.h - dy..self.h } else { 0..-dy };
        new.for_each(|y| self.row_mut(y).fill(0));
        let (words, bits) = (dx.unsigned_abs() as usize / 32, dx.unsigned_abs() % 32);
        let last = if self.w % 32 == 0 { !0 } else { (1u32 << (self.w % 32)) - 1 };
        for y in 0..if dx == 0 { 0 } else { self.h } {
            let row = self.row_mut(y);
            let take = |row: &[u32], i: Option<usize>| i.and_then(|i| row.get(i)).copied().unwrap_or(0);
            if dx > 0 {
                for i in 0..n {
                    let (a, b) = (take(row, Some(i + words)), take(row, Some(i + words + 1)));
                    row[i] = a >> bits | if bits > 0 { b << (32 - bits) } else { 0 };
                }
            } else {
                for i in (0..n).rev() {
                    let (a, b) = (take(row, i.checked_sub(words)), take(row, i.checked_sub(words + 1)));
                    row[i] = a << bits | if bits > 0 { b >> (32 - bits) } else { 0 };
                }
                row[n - 1] &= last;
            }
        }
    }

    /// What is dark there gets dark here.
    pub fn add(&mut self, other: &Self) { self.bits.iter_mut().zip(&other.bits).for_each(|(a, b)| *a |= b); }

    /// Dark for light and light for dark.
    pub fn flip(&mut self) {
        self.bits.iter_mut().for_each(|b| *b = !*b);
        // Nothing beyond the right edge.
        if self.w % 32 != 0 {
            let (last, m) = (self.stride - 1, (1u32 << (self.w % 32)) - 1);
            (0..self.h).for_each(|y| self.row_mut(y)[last] &= m);
        }
    }

    pub fn row(&self, y: i32) -> &[u32] { &self.bits[y as usize * self.stride..][..self.stride] }

    /// Nothing is right of the edge.
    pub fn trim_row(&mut self, y: i32) {
        if self.w % 32 != 0 {
            let m = (1u32 << (self.w % 32)) - 1;
            if let Some(last) = self.row_mut(y).last_mut() {
                *last &= m;
            }
        }
    }

    pub fn row_mut(&mut self, y: i32) -> &mut [u32] { &mut self.bits[y as usize * self.stride..][..self.stride] }

    pub fn get(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h && self.bits[y as usize * self.stride + x as usize / 32] >> (x % 32) & 1 == 1
    }

    pub fn dot(&mut self, x: i32, y: i32, on: bool) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let (i, m) = (y as usize * self.stride + x as usize / 32, 1u32 << (x % 32));
            if on {
                self.bits[i] |= m
            } else {
                self.bits[i] &= !m
            }
        }
    }

    /// Dots `x0` to `x1` of a row, both included.
    pub fn span(&mut self, y: i32, x0: i32, x1: i32, on: bool) {
        let (x0, x1) = (x0.max(0), x1.min(self.w - 1));
        if y < 0 || y >= self.h || x0 > x1 {
            return;
        }
        let row = y as usize * self.stride;
        let (a, b) = (x0 as usize / 32, x1 as usize / 32);
        let (first, last) = (!0u32 << (x0 % 32), !0u32 >> (31 - x1 % 32));
        for i in a..=b {
            let m = if i == a { first } else { !0 } & if i == b { last } else { !0 };
            if on {
                self.bits[row + i] |= m
            } else {
                self.bits[row + i] &= !m
            }
        }
    }

    pub fn fill(&mut self, r: Rect, on: bool) {
        if let (Some(t), false) = (&mut self.texts, on) {
            t.retain(|t| !t.0.meets(&r));
        }
        for y in r.y0.max(0)..=r.y1.min(self.h - 1) {
            self.span(y, r.x0, r.x1, on);
        }
    }

    pub fn frame(&mut self, r: Rect, on: bool) {
        self.span(r.y0, r.x0, r.x1, on);
        self.span(r.y1, r.x0, r.x1, on);
        for y in r.y0..=r.y1 {
            self.dot(r.x0, y, on);
            self.dot(r.x1, y, on);
        }
    }

    /// Is any dot of the box black? Outside the picture counts as not.
    pub fn any(&self, r: Rect) -> bool {
        let (x0, x1) = (r.x0.max(0), r.x1.min(self.w - 1));
        if x0 > x1 {
            return false;
        }
        let (a, b) = (x0 as usize / 32, x1 as usize / 32);
        let (first, last) = (!0u32 << (x0 % 32), !0u32 >> (31 - x1 % 32));
        (r.y0.max(0)..=r.y1.min(self.h - 1)).any(|y| {
            let row = self.row(y);
            (a..=b).any(|i| row[i] & if i == a { first } else { !0 } & if i == b { last } else { !0 } != 0)
        })
    }

    /// Up to 32 dots of a row at once.
    pub fn put_bits(&mut self, x: i32, y: i32, bits: u32, on: bool) {
        if y < 0 || y >= self.h || x <= -32 || x >= self.w || bits == 0 {
            return;
        }
        let wide = if x < 0 { (bits >> -x) as u64 } else { (bits as u64) << (x % 32) };
        let i = x.max(0) as usize / 32;
        let last = self.stride - 1;
        let edge = if self.w % 32 == 0 { !0 } else { (1u32 << (self.w % 32)) - 1 };
        let row = self.row_mut(y);
        for (k, part) in [(i, wide as u32), (i + 1, (wide >> 32) as u32)] {
            if k <= last {
                let part = if k == last { part & edge } else { part };
                if on {
                    row[k] |= part
                } else {
                    row[k] &= !part
                }
            }
        }
    }

    /// A line one dot wide. With a `dash` of `(on, off)` it starts afresh at `a`
    /// plus `phase`; returns the phase for the next piece.
    pub fn line(&mut self, a: P, b: P, on: bool, dash: Option<(i32, i32)>, phase: i32) -> i32 {
        let Some((from, to)) = clip_line(a, b, &self.area().grow(2)) else {
            return phase + (a.0 - b.0).abs().max((a.1 - b.1).abs());
        };
        let mut n = phase + (a.0 - from.0).abs().max((a.1 - from.1).abs());
        if dash.is_none() && from.1 == to.1 {
            self.span(from.1, from.0.min(to.0), from.0.max(to.0), on);
            return n;
        }
        walk(from, to, |x, y| {
            if dash.is_none_or(|(d, gap)| n % (d + gap) < d) {
                self.dot(x, y, on);
            }
            n += 1;
        });
        n - 1 + (b.0 - to.0).abs().max((b.1 - to.1).abs())
    }

    /// A line `width` dots wide with round ends, so that the pieces of a road join.
    pub fn stroke(&mut self, a: P, b: P, width: i32, on: bool) {
        if width <= 1 {
            self.line(a, b, on, None, 0);
            return;
        }
        let Some((a, b)) = clip_line(a, b, &self.area().grow(width + 2)) else { return };
        self.disc(a, width, on);
        if a == b {
            return;
        }
        self.disc(b, width, on);
        let half = width * 8;
        let (dx, dy) = ((b.0 - a.0) as i64, (b.1 - a.1) as i64);
        if dx == 0 || dy == 0 {
            let (lo, hi) = ((width - 1) / 2, width / 2);
            let r = if dy == 0 {
                Rect::new(a.0.min(b.0), a.1 - lo, a.0.max(b.0), a.1 + hi)
            } else {
                Rect::new(a.0 - lo, a.1.min(b.1), a.0 + hi, a.1.max(b.1))
            };
            return self.fill(r, on);
        }
        // Square to the line, half the width long, in sixteenths of a dot.
        let len = isqrt(((dx * dx + dy * dy) as u64) << 16).max(1) as i64;
        let round = |n: i64| ((n * half as i64 * 512 / len + 1) >> 1) as i32;
        let (nx, ny) = (round(-dy), round(dx));
        let even = if width % 2 == 0 { 8 } else { 0 };
        let at = |p: P| ((p.0 << 4) + 8 + even, (p.1 << 4) + 8 + even);
        let (p, q) = (at(a), at(b));
        let quad = [(p.0 + nx, p.1 + ny), (q.0 + nx, q.1 + ny), (q.0 - nx, q.1 - ny), (p.0 - nx, p.1 - ny)];
        let top = quad.iter().map(|p| p.1).min().unwrap_or(0) >> 4;
        let bottom = quad.iter().map(|p| p.1).max().unwrap_or(0) >> 4;
        for y in top.max(0)..=bottom.min(self.h - 1) {
            let mid = (y << 4) + 8;
            let (mut lo, mut hi) = (i32::MAX, i32::MIN);
            for i in 0..4 {
                let (a, b) = (quad[i], quad[(i + 1) % 4]);
                let (a, b) = if a.1 <= b.1 { (a, b) } else { (b, a) };
                if a.1 <= mid && mid < b.1 {
                    let x = a.0 + ((b.0 - a.0) as i64 * (mid - a.1) as i64 / (b.1 - a.1) as i64) as i32;
                    lo = lo.min(x);
                    hi = hi.max(x);
                }
            }
            if lo <= hi {
                self.span(y, (lo + 7) >> 4, ((hi + 7) >> 4) - 1, on);
            }
        }
    }

    /// A filled circle, `width` dots across.
    pub fn disc(&mut self, c: P, width: i32, on: bool) {
        let lo = (width - 1) / 2;
        // Everything doubled, so that an even width has its middle between dots.
        let mid = if width % 2 == 0 { 1 } else { 0 };
        let r2 = width * width - if width > 3 { 1 } else { 0 };
        for dy in -lo..=width / 2 {
            let v = 2 * dy - mid;
            let reach = r2 - v * v;
            if reach < 0 {
                continue;
            }
            let x = isqrt(reach as u64) as i32;
            let (l, r) = (-((x - mid) / 2), (x + mid) / 2);
            self.span(c.1 + dy, c.0 + l.max(-lo), c.0 + r.min(width / 2), on);
        }
    }

    /// Grow the black by one dot in the four directions.
    pub fn spread(&mut self, scratch: &mut Vec<u32>) {
        let n = self.stride;
        scratch.clear();
        scratch.resize(n, 0); // the row above, as it was
        let mut old: Vec<u32> = alloc::vec![0; n];
        let edge = if self.w % 32 == 0 { !0 } else { (1u32 << (self.w % 32)) - 1 };
        for y in 0..self.h as usize {
            old.copy_from_slice(&self.bits[y * n..][..n]);
            for i in 0..n {
                let left = if i > 0 { old[i - 1] >> 31 } else { 0 };
                let right = if i + 1 < n { old[i + 1] << 31 } else { 0 };
                let below = if y + 1 < self.h as usize { self.bits[(y + 1) * n + i] } else { 0 };
                let v = old[i] | old[i] << 1 | left | old[i] >> 1 | right | scratch[i] | below;
                self.bits[y * n + i] = if i + 1 == n { v & edge } else { v };
            }
            scratch.copy_from_slice(&old);
        }
    }
}

/// What painting costs on the device, from the toolkit's table: about a
/// microsecond a dot and 34 for the rectangle itself.
const RECT_US: u32 = 34;
/// Blocks that are wiped whole when that is less work than mending them.
const BLOCK_W: usize = 1; // words of 32 dots
const BLOCK_H: usize = 16;

/// The first bit at or after `x` that is 1, or `w`.
fn seek(w: i32, x: i32, word: impl Fn(usize) -> u32) -> i32 {
    if x >= w {
        return w;
    }
    let mut i = x as usize / 32;
    let mut v = word(i) & (!0 << (x % 32));
    while v == 0 {
        i += 1;
        if i as i32 * 32 >= w {
            return w;
        }
        v = word(i);
    }
    (i as i32 * 32 + v.trailing_zeros() as i32).min(w)
}

/// Hand out rectangles that turn `shown` into `now`, and make `shown` equal to
/// it. In order: later ones are painted over earlier ones. With `fresh`, nothing
/// is known about what the screen shows.
pub fn changes(now: &Canvas, shown: &mut Canvas, fresh: bool, mut out: impl FnMut(Rect, bool)) {
    let n = now.stride;
    if fresh {
        out(now.area(), false);
        shown.clear();
    }
    // Wipe a block when most of what it shows has to go.
    let starts = |w: u32| (w & !(w << 1)).count_ones();
    let mut wiped: Vec<Rect> = Vec::new();
    for top in (0..now.h as usize).step_by(BLOCK_H) {
        let rows = top..(top + BLOCK_H).min(now.h as usize);
        if now.bits[rows.start * n..rows.end * n] == shown.bits[rows.start * n..rows.end * n] {
            continue;
        }
        for i in (0..n).step_by(BLOCK_W) {
            let (mut mend, mut anew) = (0, RECT_US + 32 * rows.len() as u32);
            for y in rows.clone() {
                let (a, b) = (now.bits[y * n + i], shown.bits[y * n + i]);
                mend += (starts(b & !a) + starts(a & !b)) * RECT_US;
                anew += starts(a) * RECT_US;
            }
            if anew < mend {
                rows.clone().for_each(|y| shown.bits[y * n + i] = 0);
                let r = Rect::new(i as i32 * 32, top as i32, (i as i32 * 32 + 31).min(now.w - 1), rows.end as i32 - 1);
                match wiped.last_mut() {
                    Some(l) if l.y0 == r.y0 && l.x1 + 1 == r.x0 => l.x1 = r.x1,
                    _ => wiped.push(r),
                }
            }
        }
    }
    wiped.into_iter().for_each(|r| out(r, false));
    for dark in [false, true] {
        let flip = if dark { 0 } else { !0 };
        let mut open: Vec<Rect> = Vec::new();
        let mut next: Vec<Rect> = Vec::new();
        for y in 0..now.h {
            let (a, b) = (now.row(y), shown.row(y));
            if a != b {
                let want = |i: usize| (a[i] ^ b[i]) & (a[i] ^ flip);
                let mut o = 0;
                let mut x = seek(now.w, 0, want);
                while x < now.w {
                    // As far as the colour goes, though part of it is there already.
                    let limit = seek(now.w, x, |i| !(a[i] ^ flip));
                    let mut end = seek(now.w, x, |i| !want(i));
                    let mut more = seek(now.w, end, want);
                    while more < limit && more - end <= RECT_US as i32 {
                        end = seek(now.w, more, |i| !want(i));
                        more = seek(now.w, end, want);
                    }
                    while o < open.len() && open[o].x0 < x {
                        o += 1;
                    }
                    if o < open.len() && open[o].x0 == x && open[o].x1 == end - 1 {
                        next.push(Rect { y1: y, ..open[o] });
                        open[o].y1 = -1; // carried on
                    } else {
                        next.push(Rect::new(x, y, end - 1, y));
                    }
                    x = more;
                }
            }
            open.drain(..).filter(|r| r.y1 >= 0).for_each(|r| out(r, dark));
            core::mem::swap(&mut open, &mut next);
        }
        open.drain(..).for_each(|r| out(r, dark));
    }
    shown.bits.copy_from_slice(&now.bits);
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dice(u64);
    impl Dice {
        fn upto(&mut self, n: i32) -> i32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 33) % n.max(1) as u64) as i32
        }
    }

    #[test]
    fn roots_are_whole_and_right() {
        for n in (0..70_000).chain([u32::MAX as u64, 1 << 40, (1 << 62) - 1]) {
            let r = isqrt(n);
            assert!(r * r <= n && (r + 1) * (r + 1) > n, "{n}");
        }
    }

    #[test]
    fn changes_turn_one_picture_into_another() {
        let mut d = Dice(7);
        for round in 0..300 {
            let (w, h) = ([64, 97, 336][round % 3], 60);
            let mut glass = Canvas::new(w, h);
            let mut shown = glass.clone();
            for step in 0..5 {
                let mut now = if step % 2 == 0 { Canvas::new(w, h) } else { shown.clone() };
                for _ in 0..d.upto(60) {
                    let (x, y) = (d.upto(w), d.upto(h));
                    now.fill(Rect::new(x, y, x + d.upto(30), y + d.upto(9)), d.upto(3) > 0);
                }
                let fresh = d.upto(5) == 0;
                if fresh {
                    glass.bits.iter_mut().for_each(|b| *b ^= 0x5a5a_1234);
                }
                changes(&now, &mut shown, fresh, |r, on| glass.fill(r, on));
                for y in 0..h {
                    for x in 0..w {
                        assert_eq!(glass.get(x, y), now.get(x, y), "round {round} at {x},{y}");
                    }
                }
                assert!(shown == now);
            }
        }
    }

    #[test]
    fn the_same_picture_again_costs_nothing() {
        let mut c = Canvas::new(336, 100);
        c.fill(Rect::new(10, 10, 60, 60), true);
        let mut shown = c.clone();
        changes(&c, &mut shown, false, |r, _| panic!("{r:?}"));
    }

    #[test]
    fn shapes_side_by_side_meet_without_gap_or_overlap() {
        let mut d = Dice(3);
        for _ in 0..200 {
            let p: Vec<P> = (0..5).map(|_| (d.upto(1600) - 100, d.upto(1600) - 100)).collect();
            // Two triangles on either side of p0-p1 and one shape made of both.
            let (a, b) = (p[0], p[1]);
            let paint = |rings: &[&[P]]| {
                let mut c = Canvas::new(90, 90);
                let mut s = Shape::default();
                rings.iter().for_each(|r| s.ring(r));
                s.fill(&mut c, true);
                c
            };
            let (one, two) = (paint(&[&[a, b, p[2]]]), paint(&[&[a, b, p[3]]]));
            let both = paint(&[&[a, p[2], b, p[3]]]);
            for i in 0..one.bits.len() {
                assert_eq!(one.bits[i] ^ two.bits[i], both.bits[i]);
            }
        }
    }

    #[test]
    fn strokes_are_as_wide_as_asked_and_join() {
        for width in 1..=15 {
            let mut c = Canvas::new(80, 80);
            c.stroke((20, 40), (60, 40), width, true);
            assert_eq!((0..80).filter(|&y| c.get(40, y)).count() as i32, width);
            let mut c = Canvas::new(80, 80);
            c.stroke((40, 20), (40, 60), width, true);
            assert_eq!((0..80).filter(|&x| c.get(x, 40)).count() as i32, width);
            // At 45 degrees a row is cut the root of two wider.
            let mut c = Canvas::new(120, 120);
            c.stroke((20, 20), (100, 100), width, true);
            let across = (0..120).filter(|&x| c.get(x, 60)).count() as i32;
            assert!(width == 1 || (across * 10 - width * 14).abs() <= 14, "{width}: {across}");
        }
    }

    #[test]
    fn far_ends_are_no_trouble() {
        let mut c = Canvas::new(50, 50);
        c.stroke((-2_000_000, -2_000_000), (2_000_000, 2_000_000), 5, true);
        assert!(c.get(25, 25));
        c.line((i32::MIN / 4, 3), (i32::MAX / 4, 3), true, Some((2, 2)), 0);
        c.stroke((9, 9), (9, 9), 4, true);
    }

    #[test]
    fn spreading_grows_by_one() {
        let mut c = Canvas::new(70, 20);
        c.dot(31, 10, true);
        c.dot(69, 0, true);
        c.spread(&mut Vec::new());
        assert!(c.get(30, 10) && c.get(32, 10) && c.get(31, 9) && c.get(31, 11) && !c.get(30, 9));
        assert_eq!(c.bits.iter().map(|b| b.count_ones()).sum::<u32>(), 5 + 3);
    }
}
