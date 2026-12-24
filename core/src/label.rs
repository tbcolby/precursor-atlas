//! Names on the map. The important ones first; a name that would touch another,
//! or run off the edge, tries its other places and then stays away.
//!
//! Letters are never slanted along a street: they stay upright and step up or
//! down with it, or are turned a quarter to be read upwards. In black and white
//! that is what can be read.

use alloc::string::String;
use alloc::vec::Vec;

use crate::canvas::{Canvas, Rect, P};
use crate::draw::Artist;
use crate::font::{Style, BOLD, HUGE, PLAIN_TEXT, SLANT, TITLE, WIDE};
use crate::format::{each_height, each_spot, names, part, tile_part, Kind, Road, Spot};
use crate::look::Look;
use crate::map::Map;
use crate::say;
use crate::signs;
use crate::view::View;

/// Where one letter goes.
#[derive(Clone, Copy)]
struct Letter {
    c: char,
    /// Top left; or, if turned, the column of the line it stands on and its lowest row.
    x: i32,
    y: i32,
    turned: bool,
}

/// A name that found its place, for the tests and for the curious.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub text: String,
    /// The boxes of its letters, or of its lines.
    pub boxes: Vec<Rect>,
}

/// Distance in dots before a street's name is written again.
const AGAIN: i64 = 260;

struct Job {
    /// Smaller goes first.
    order: u32,
    tile: u16,
    spot: Spot,
    /// Metres, of a hill.
    height: Option<i32>,
}

/// "Lantern Street" becomes "Lantern St" where there's no room.
fn shorten(name: &str) -> Option<String> {
    const SHORT: [(&str, &str); 14] = [
        (" Street", " St"),
        (" Road", " Rd"),
        (" Lane", " La"),
        (" Avenue", " Ave"),
        (" Drive", " Dr"),
        (" Terrace", " Ter"),
        (" Gardens", " Gdns"),
        (" Crescent", " Cres"),
        (" Close", " Cl"),
        (" Court", " Ct"),
        (" Grove", " Gr"),
        (" Place", " Pl"),
        (" Passage", " Pass"),
        (" Parade", " Pde"),
    ];
    let (long, short) = SHORT.iter().find(|s| name.ends_with(s.0))?;
    let mut out = String::from(&name[..name.len() - long.len()]);
    out.push_str(short);
    Some(match out.strip_prefix("Saint ") {
        Some(rest) => alloc::format!("St {rest}"),
        None => out,
    })
}

impl Artist {
    /// Is there room for all of these boxes? If so they are taken.
    fn claim(&mut self, boxes: &[Rect], area: &Rect) -> bool {
        let free = boxes.iter().all(|b| b.within(area) && !self.taken.any(*b));
        if free {
            boxes.iter().for_each(|b| self.taken.fill(b.grow(1), true));
        }
        free
    }

    /// Write names and signs. `keep_clear` are boxes something else will cover.
    pub fn labels(&mut self, map: &mut Map, view: &View, c: &mut Canvas, keep_clear: &[Rect], mut tell: Option<&mut Vec<Placed>>) {
        self.taken.clear();
        keep_clear.iter().for_each(|r| self.taken.fill(*r, true));
        // Inside the edge of the sheet, if that is in view.
        let (a, b, v) = (view.dot(map.header.min), view.dot(map.header.max), view.area().grow(-2));
        let area = Rect::new(v.x0.max(a.0 + 2), v.y0.max(a.1 + 2), v.x1.min(b.0 - 3), v.y1.min(b.1 - 3));
        let q = map.level_for(view.shift).1.q;
        let mut jobs: Vec<Job> = Vec::new();
        let hiking = self.look == Look::Hiking;
        let mut heights: Vec<(P, i32)> = Vec::new();
        for i in 0..self.tiles.len() {
            let (l, col, r) = self.tiles[i];
            let Some(tile) = map.tile(l, col, r) else { continue };
            let seen = view.area().grow(120);
            heights.clear();
            if hiking {
                each_height(tile_part(&tile.bytes, part::HEIGHT), tile.origin, q, |at, m| heights.push((at, m)));
            }
            each_spot(tile_part(&tile.bytes, part::POINT), tile.origin, q, |spot| {
                if seen.has(view.dot(spot.at)) {
                    let height = heights.iter().find(|h| spot.kind == Kind::Hill && h.0 == spot.at).map(|h| h.1);
                    let order = if hiking { order_outdoors(&spot, view.shift, height) } else { order(&spot, view.shift) };
                    if let Some(order) = order {
                        jobs.push(Job { order, tile: i as u16, spot, height });
                    }
                }
            });
        }
        // Equal ones by place, so that the choice is the same wherever one looks from.
        jobs.sort_unstable_by_key(|j| (j.order, j.spot.at));
        self.signed = false;
        if self.cross {
            let (x, y) = (view.w / 2, view.h / 2);
            // A sign right under the cross stays, for it is what someone looks at.
            let near = |j: &Job| {
                let p = view.dot(j.spot.at);
                (p.0 - x).abs().max((p.1 - y).abs()) <= 3 && !j.spot.kind.is_settled() && (!j.spot.kind.is_nature() || hiking && j.spot.kind == Kind::Hill)
            };
            if let Some(i) = jobs.iter().position(near) {
                let j = jobs.remove(i);
                self.spots(map, view, c, &[j], &area, &mut tell);
                self.signed = true;
            }
            // The cross would strike out letters: names keep off its arms.
            self.taken.fill(Rect::new(x - 14, y - 2, x + 14, y + 2), true);
            self.taken.fill(Rect::new(x - 2, y - 14, x + 2, y + 14), true);
        }
        let streets = jobs.partition_point(|j| j.order < 1000);
        let (first, rest) = jobs.split_at(streets);
        self.spots(map, view, c, first, &area, &mut tell);
        self.streets(map, view, c, &area, &mut tell);
        self.spots(map, view, c, rest, &area, &mut tell);
    }

    fn spots(&mut self, map: &mut Map, view: &View, c: &mut Canvas, jobs: &[Job], area: &Rect, tell: &mut Option<&mut Vec<Placed>>) {
        for j in jobs {
            let (l, col, r) = self.tiles[j.tile as usize];
            let Some(tile) = map.tile(l, col, r) else { continue };
            let all = names(tile_part(&tile.bytes, part::NAMES));
            let name = if j.spot.name > 0 { all.get(j.spot.name as usize - 1).copied().unwrap_or("") } else { "" };
            let name = match j.height {
                Some(m) if name.is_empty() => say::height(m, self.miles),
                Some(m) => alloc::format!("{name} {}", say::height(m, self.miles).replace(' ', "\u{a0}")),
                None => name.into(),
            };
            self.spot(view, c, &j.spot, &name, area, tell);
        }
    }

    fn spot(&mut self, view: &View, c: &mut Canvas, s: &Spot, name: &str, area: &Rect, tell: &mut Option<&mut Vec<Placed>>) {
        let (x, y) = view.dot(s.at);
        let shift = view.shift;
        let peak = s.kind == Kind::Hill && self.look == Look::Hiking;
        let signed = !s.kind.is_settled() && !s.kind.is_nature() || peak;
        let style = style(s, shift);
        let mut boxes: Vec<Rect> = Vec::new();
        if signed {
            let sign = Rect::new(x - 5, y - 5, x + 5, y + 5);
            if !self.claim(&[sign], area) {
                return;
            }
            // Room for the sign, its corners taken off.
            c.fill(Rect::new(sign.x0 + 1, sign.y0, sign.x1 - 1, sign.y1), false);
            c.fill(Rect::new(sign.x0, sign.y0 + 1, sign.x1, sign.y1 - 1), false);
            for (i, &row) in if peak { &signs::PEAK } else { signs::for_kind(s.kind) }.iter().enumerate() {
                c.put_bits(x - 4, y - 4 + i as i32, row as u32, true);
            }
            if let Some(t) = tell {
                t.push(Placed { text: String::new(), boxes: alloc::vec![sign] });
            }
            if shift > 1 && !(shift == 2 && s.rank >= 40) && !peak {
                return;
            }
        }
        if name.is_empty() {
            return;
        }
        let dotted = s.kind.is_settled() && shift >= 6;
        let lines = if s.kind.is_settled() && !dotted { style.lines(name, i32::MAX, 1) } else { style.lines(name, name.split(' ').map(|w| style.width(w)).max().unwrap_or(0).max(96), 2) };
        let (rise, tall) = (style.rise() - style.capital(), style.height() + 1);
        let high = style.capital() + (lines.len() as i32 - 1) * tall;
        // From the point, and how the lines are set: -1 to the left of it, 0 in the middle, 1 to the right.
        // Beside the cross too, if that is on it.
        let crossed = self.cross && (x - view.w / 2).abs().max((y - view.h / 2).abs()) <= 3;
        let gap = if signed && crossed { 20 } else if signed { 9 } else { 6 };
        let beside = [(gap, -high / 2, 1), (-gap, -high / 2, -1), (0, gap, 0), (0, -gap - high, 0)];
        let around = [(0, -high / 2, 0), (0, -high - 9, 0), (0, 9, 0), (0, -high - 22, 0), (0, 22, 0), (30, -high / 2, 0), (-30, -high / 2, 0)];
        let hill = [(0, 5, 0), (0, 9, 0), (18, -high / 2, 1), (-18, -high / 2, -1)];
        let places: &[(i32, i32, i32)] = if s.kind == Kind::Hill && !peak {
            &hill
        } else if signed || dotted {
            &beside
        } else {
            &around
        };
        if dotted && self.taken.any(Rect::new(x - 3, y - 3, x + 3, y + 3)) {
            return;
        }
        for &(dx, dy, set) in places {
            let left = |w: i32| match set {
                1 => x + dx,
                -1 => x + dx - w,
                _ => x + dx - w / 2,
            };
            boxes.clear();
            for (i, line) in lines.iter().enumerate() {
                boxes.push(style.ink(left(style.width(line)), y + dy + i as i32 * tall - rise, line));
            }
            if dotted {
                boxes.push(Rect::new(x - 3, y - 3, x + 3, y + 3));
            }
            if !self.claim(&boxes, area) {
                continue;
            }
            if dotted {
                c.disc((x, y), 7, false);
                c.disc((x, y), 5, true);
                if s.kind != Kind::City {
                    c.disc((x, y), 3, false);
                }
            }
            // Ruling between the letters would strike them out.
            if s.kind.is_settled() || matches!(s.kind, Kind::Bay | Kind::Water | Kind::Island | Kind::Beach) {
                boxes.iter().take(lines.len()).for_each(|b| c.fill(b.grow(1), false));
            }
            for (i, line) in lines.iter().enumerate() {
                over(style, c, left(style.width(line)), y + dy + i as i32 * tall - rise, line);
            }
            if let Some(t) = tell {
                t.push(Placed { text: name.into(), boxes: boxes.clone() });
            }
            return;
        }
    }

    fn streets(&mut self, map: &mut Map, view: &View, c: &mut Canvas, area: &Rect, tell: &mut Option<&mut Vec<Placed>>) {
        let least = match view.shift {
            0 | 1 => Road::Ferry,
            2 | 3 => Road::Street,
            4 => Road::Second,
            5 => Road::Main,
            _ => return,
        };
        // The busiest first, and of equals the longest piece.
        let mut order: Vec<(u8, i32, u16)> = Vec::new();
        for (i, p) in self.pieces.iter().enumerate() {
            if p.name > 0 && (p.road <= least || p.road == Road::Ferry && view.shift < 6) {
                let d = self.piece(p);
                let long: i32 = d.windows(2).map(|w| (w[1].0 as i32 - w[0].0 as i32).abs().max((w[1].1 as i32 - w[0].1 as i32).abs())).sum();
                order.push((p.road as u8, -long, i as u16));
            }
        }
        order.sort_unstable();
        let mut done: Vec<(u32, P)> = Vec::new();
        let mut letters: Vec<Letter> = Vec::new();
        let mut boxes: Vec<Rect> = Vec::new();
        for (_, long, i) in order {
            let p = self.pieces[i as usize];
            let (l, col, r) = self.tiles[p.tile as usize];
            let Some(tile) = map.tile(l, col, r) else { continue };
            let all = names(tile_part(&tile.bytes, part::NAMES));
            let Some(name) = all.get(p.name as usize - 1).copied() else { continue };
            let key = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
            let style = if p.road <= Road::Main && view.shift <= 2 { BOLD } else if p.road == Road::Ferry { SLANT } else { PLAIN_TEXT };
            let short = shorten(name);
            'tries: for text in [Some(name), short.as_deref()].into_iter().flatten() {
                let w = style.width(text);
                if w > -long {
                    continue;
                }
                // Places along it, from the middle outwards.
                let line: Vec<P> = self.piece(&p).iter().map(|d| (d.0 as i32, d.1 as i32)).collect();
                let width = self.look.road(p.road, view.shift);
                let mut spots: Vec<i32> = (0..=(-long - w) / 12).map(|k| k * 12).collect();
                let mid = (-long - w) / 2;
                spots.sort_by_key(|s| (s - mid).abs());
                for from in spots {
                    letters.clear();
                    boxes.clear();
                    if !along(&line, from, text, style, width, &mut letters) {
                        continue;
                    }
                    let up = style.rise() - style.capital();
                    for l in &letters {
                        let b = style.ink(0, 0, l.c.encode_utf8(&mut [0; 4]));
                        // Turned, a row becomes a column and the letter climbs.
                        boxes.push(if l.turned {
                            Rect::new(l.x + b.y0 + 1 - style.rise(), l.y - b.x1, l.x + b.y1 + 1 - style.rise(), l.y - b.x0)
                        } else {
                            b.shift(l.x, l.y - up)
                        });
                    }
                    // Nothing may stand between two letters of a word either.
                    for i in 1..letters.len() {
                        let (a, b) = (boxes[i - 1], boxes[i]);
                        boxes.push(Rect::new(a.x0.min(b.x0), a.y0.min(b.y0), a.x1.max(b.x1), a.y1.max(b.y1)));
                    }
                    let at = letters[letters.len() / 2];
                    let far = |d: &(u32, P)| d.0 != key || ((d.1 .0 - at.x) as i64).pow(2) + ((d.1 .1 - at.y) as i64).pow(2) > AGAIN * AGAIN;
                    if !done.iter().all(far) || !self.claim(&boxes, area) {
                        continue;
                    }
                    // On the hatching of a town a rim isn't enough.
                    if self.look == Look::Engraved && (3..=5).contains(&view.shift) {
                        boxes.iter().take(letters.len()).for_each(|b| c.fill(b.grow(1), false));
                    }
                    // First the rim of all, so that it doesn't cut into a neighbour.
                    // Inside a solid street they are light, and need no rim.
                    let dark = !self.look.solid() || self.way || width < style.capital() + 3;
                    for l in letters.iter().filter(|_| dark) {
                        if l.turned { style.halo_up(c, l.x, l.y, l.c) } else { style.halo(c, l.x, l.y - up, l.c) }
                    }
                    for l in &letters {
                        if l.turned { style.letter_up(c, l.x, l.y, l.c, dark) } else { style.letter(c, l.x, l.y - up, l.c, dark) }
                    }
                    done.push((key, (at.x, at.y)));
                    if let Some(t) = tell {
                        t.push(Placed { text: text.into(), boxes: boxes.clone() });
                    }
                    break 'tries;
                }
            }
        }
    }
}

fn over(style: Style, c: &mut Canvas, x: i32, y: i32, text: &str) {
    if style.double {
        // Two passes of a rim, as the letters are twice as big.
        c.fill(style.ink(x, y, text).grow(1), false);
        style.text(c, x, y, text);
    } else {
        style.text_over(c, x, y, text);
    }
}

/// When a thing is named, or `None` if not at this zoom. Below 1000 is before the streets.
fn order(s: &Spot, shift: u8) -> Option<u32> {
    use Kind::*;
    let big = 255 - s.rank as u32;
    let dots = (s.rank as u32 * 40) >> shift; // about how wide it is, for a wood or a lake
    Some(match s.kind {
        City | Town | Village | Hamlet if shift >= 3 => 10 + big,
        Hamlet | Village if shift >= 1 => 300 + big,
        City | Town | District | Village | Hamlet => return None,
        Island => 280,
        Bay if shift >= 3 => 500 + big,
        Bay => return None,
        Hill if shift >= 7 && s.rank < 3 || shift >= 9 => return None,
        Hill if s.name > 0 => 700 - s.rank as u32,
        Hill => return None,
        River => return None,
        Water | Wood if shift >= 3 && dots < 50 => return None,
        Water => 600 + big,
        Wood | Park | Beach if shift >= 5 && dots < 60 => return None,
        Park if shift >= 3 => return None,
        Wood | Park | Beach => 720 + big,
        Station | Hospital => 560,
        Bench if shift > 0 => return None,
        Drinking | Spring if shift <= 2 => 990,
        Lighthouse | Castle | FerryPort | Harbour | Windmill => 570,
        _ if shift <= 1 => 1000 + big,
        _ if shift == 2 && s.rank >= 40 => 1000 + big,
        _ if shift <= 3 && s.rank >= 50 => 1000 + big,
        _ => return None,
    })
}

/// The same for someone on foot far from town: tops, water and shelter first, shops last.
fn order_outdoors(s: &Spot, shift: u8, height: Option<i32>) -> Option<u32> {
    use Kind::*;
    Some(match s.kind {
        Hill if shift >= 9 || shift >= 7 && s.rank < 3 || shift >= 5 && s.rank < 2 => return None,
        Hill => 400 - height.unwrap_or(0).clamp(0, 9000) as u32 / 100 - s.rank as u32,
        Drinking | Spring if shift <= 4 => 410,
        Campsite if shift <= 4 => 420,
        Viewpoint | Castle | Monument if shift <= 3 => 430,
        Toilets if shift <= 2 => 440,
        Wood | Park if shift <= 5 && (s.rank as u32 * 40) >> shift >= 50 => 450,
        Station | BusStop | Hospital if shift <= 2 => 560,
        k if shift > 0 && !k.is_settled() && !k.is_nature() && s.rank < 40 => return None,
        _ => return order(s, shift),
    })
}

fn style(s: &Spot, shift: u8) -> Style {
    use Kind::*;
    match s.kind {
        City if shift <= 4 => HUGE,
        City => WIDE,
        Town if shift <= 5 => WIDE,
        Town => TITLE,
        Village if shift <= 5 => TITLE,
        Village | Hamlet | Island => BOLD,
        k if k.is_nature() => SLANT,
        _ => PLAIN_TEXT,
    }
}

/// Lay letters along a line, starting `from` dots from its beginning. False if it
/// bends too much there for upright or for turned letters.
fn along(line: &[P], from: i32, text: &str, style: Style, road: i32, out: &mut Vec<Letter>) -> bool {
    let want = style.width(text);
    // The stretch it would cover, measured in the direction it mostly goes.
    let mut far = 0;
    let mut path: Vec<P> = Vec::new();
    for w in line.windows(2) {
        let step = (w[1].0 - w[0].0).abs().max((w[1].1 - w[0].1).abs());
        if far + step > from && path.is_empty() {
            let k = from - far;
            path.push((w[0].0 + (w[1].0 - w[0].0) * k / step.max(1), w[0].1 + (w[1].1 - w[0].1) * k / step.max(1)));
        }
        if !path.is_empty() {
            path.push(w[1]);
        }
        far += step;
        if far >= from + want {
            break;
        }
    }
    let (Some(&a), Some(&b)) = (path.first(), path.last()) else { return false };
    let flat = (b.0 - a.0).abs() >= (b.1 - a.1).abs();
    // Read left to right, or upwards.
    if flat && b.0 < a.0 || !flat && b.1 > a.1 {
        path.reverse();
    }
    // `u` runs with the text, `v` across it.
    let uv = |p: P| if flat { (p.0, p.1) } else { (-p.1, p.0) };
    let path: Vec<P> = path.into_iter().map(uv).collect();
    if path.windows(2).any(|w| w[1].0 <= w[0].0 && w[1] != w[0]) {
        return false;
    }
    // Not a corner in it: each part must keep near the whole's direction.
    let (a, b) = (path[0], path[path.len() - 1]);
    if b.0 - a.0 < want {
        return false;
    }
    let across = |u: i32| {
        let i = path.partition_point(|p| p.0 <= u).clamp(1, path.len() - 1);
        let (p, q) = (path[i - 1], path[i]);
        p.1 + (q.1 - p.1) * (u - p.0) / (q.0 - p.0).max(1)
    };
    let bow = (0..=8).map(|k| a.0 + want * k / 8).map(|u| (across(u) - (a.1 + (across(a.0 + want) - a.1) * (u - a.0) / want.max(1))).abs()).max().unwrap_or(0);
    if bow > 5 + want / 16 {
        return false;
    }
    let cap = style.capital();
    // In a wide road the name goes inside, else just above it.
    let inside = road >= cap + 3;
    let base = if inside { cap / 2 } else { -(road / 2 + 3) };
    let mut u = a.0 + (b.0 - a.0 - want) / 2;
    let mut last: Option<i32> = None;
    for c in text.chars() {
        let w = style.advance(c);
        let mut v = across(u + w / 2);
        // A letter doesn't hop up and down by a single dot.
        if let Some(l) = last {
            if (v - l).abs() == 1 && !text.is_empty() && (across(u + w) - l).abs() <= 1 {
                v = l;
            }
            if (v - l).abs() > w + 1 {
                return false;
            }
        }
        last = Some(v);
        if c != ' ' {
            out.push(if flat { Letter { c, x: u, y: v + base - cap, turned: false } } else { Letter { c, x: v + base - 1, y: -u, turned: true } });
        }
        u += w;
    }
    !out.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names() {
        assert_eq!(shorten("Lantern Street").as_deref(), Some("Lantern St"));
        assert_eq!(shorten("Saint Orlo's Road").as_deref(), Some("St Orlo's Rd"));
        assert_eq!(shorten("Butter Hill"), None);
    }

    #[test]
    fn letters_follow_a_line_and_refuse_a_corner() {
        let mut out = Vec::new();
        assert!(along(&[(0, 50), (200, 60)], 10, "Mill Lane", PLAIN_TEXT, 13, &mut out));
        assert!(out.windows(2).all(|w| w[0].x < w[1].x && (w[0].y - w[1].y).abs() <= 1));
        out.clear();
        assert!(along(&[(50, 0), (55, 200)], 10, "Mill Lane", PLAIN_TEXT, 13, &mut out));
        assert!(out.iter().all(|l| l.turned) && out.windows(2).all(|w| w[0].y > w[1].y));
        out.clear();
        assert!(!along(&[(0, 0), (30, 0), (30, 90)], 0, "Mill Lane", PLAIN_TEXT, 13, &mut out));
    }
}
