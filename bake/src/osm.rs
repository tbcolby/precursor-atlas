//! Turns OpenStreetMap data into a `World`: which things are kept, and what they become.
//!
//! Only what a pocket map shows is kept: streets, water, woods, parks, buildings,
//! rails, places with a name, house numbers and forbidden turns.
//!
//! The file is gone through up to four times. First: on which side of the frame is
//! each point, and what do relations hold together? Then the ways that touch the
//! frame, then those that only a relation asks for, and last where the points are
//! that all these need. So what is held grows with the map, not with the file.

use std::collections::{BTreeSet, HashMap};

use atlas_core::canvas::P;
use atlas_core::font::knows;
use atlas_core::format::{part, Kind, Mode, Road, SCALES};

use crate::feed::*;
use crate::shapes::{area2, cut_line, cut_ring};
use crate::sides::{self, Sides};
use crate::world::*;
use crate::xml::Xml;
use crate::Cut;

pub const CREDIT: &str = "Map data from OpenStreetMap";
const NOTE: &str = "\u{a9} OpenStreetMap contributors. The data is available under the Open Database License: openstreetmap.org/copyright";

/// Units in one degree of longitude: 2 to a metre at the equator, more of them
/// to a metre further north.
const DEGREE: f64 = 2.0 * 111_319.490_793;

struct RawWay {
    id: i64,
    nodes: Vec<i64>,
    tags: Tags,
}

struct Relation {
    id: i64,
    members: Vec<Member>,
    tags: Tags,
}

fn tag<'a>(t: &'a Tags, k: &'static str) -> &'a str { t.get(k) }

/// Not there any more, or not yet.
fn gone(t: &Tags) -> bool { ["abandoned", "construction", "disused", "proposed"].into_iter().any(|k| !matches!(tag(t, k), "" | "no")) }

/// What to call it on a device that has only Latin letters. The name itself if they
/// can write it; else what it is called in English or abroad, else its number, else
/// the words of it that can be written.
fn called(t: &Tags) -> String {
    let tidy = |s: &str| s.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let fine = |s: &str| s.chars().all(knows) && s.chars().any(char::is_alphanumeric);
    let name = tidy(tag(t, "name"));
    let number = tidy(&tag(t, "ref").replace(';', " / "));
    if name.is_empty() {
        return if fine(&number) { number } else { String::new() };
    }
    if fine(&name) {
        return name;
    }
    for k in ["name:en", "int_name", "loc_name"] {
        let other = tidy(tag(t, k));
        if fine(&other) {
            return other;
        }
    }
    if fine(&number) {
        return number;
    }
    let left = name.split(' ').filter(|w| fine(w)).collect::<Vec<_>>().join(" ");
    if left.chars().filter(|c| c.is_alphabetic()).count() > 2 { left } else { String::new() }
}

/// Class, and who may use it if nothing else is said.
fn road(t: &Tags) -> Option<(Road, u8)> {
    if gone(t) {
        return None;
    }
    const ALL: u8 = 7;
    let (foot, bike, car) = (Mode::Foot.bit(), Mode::Bike.bit(), Mode::Car.bit());
    if tag(t, "route") == "ferry" {
        let cars = if matches!(tag(t, "motor_vehicle"), "yes" | "designated") || tag(t, "motorcar") == "yes" { car } else { 0 };
        return Some((Road::Ferry, foot | bike | cars));
    }
    Some(match tag(t, "highway") {
        "motorway" | "motorway_link" => (Road::Motorway, car),
        "trunk" | "trunk_link" | "primary" | "primary_link" => (Road::Main, ALL),
        "secondary" | "secondary_link" | "tertiary" | "tertiary_link" => (Road::Second, ALL),
        "unclassified" | "residential" | "living_street" | "road" => (Road::Street, ALL),
        "pedestrian" => (Road::Street, foot),
        "service" => (Road::Service, ALL),
        "track" => (Road::Path, foot | bike),
        "path" => (Road::Path, foot | bike),
        "cycleway" => (Road::Path, foot | bike),
        "footway" | "bridleway" | "corridor" => (Road::Path, foot),
        "steps" => (Road::Steps, foot),
        _ => return None,
    })
}

/// The general word first, then the ones for each way to travel.
fn access(t: &Tags, usual: u8) -> u8 {
    // On a fast road for cars only, whatever its class.
    let mut may = if tag(t, "motorroad") == "yes" { usual & Mode::Car.bit() } else { usual };
    let mut say = |key: &'static str, bits: u8| match tag(t, key) {
        "" => {}
        "no" | "private" | "use_sidepath" | "agricultural" | "forestry" | "delivery" | "military" => may &= !bits,
        // "Yes" to all only confirms what is usual: a path isn't open to cars by it.
        "yes" | "designated" | "permissive" | "destination" | "customers" | "official" if key != "access" => may |= bits,
        _ => {}
    };
    let (foot, bike, car) = (Mode::Foot.bit(), Mode::Bike.bit(), Mode::Car.bit());
    say("access", 7);
    say("vehicle", bike | car);
    say("motor_vehicle", car);
    say("motorcar", car);
    say("bicycle", bike);
    say("foot", foot);
    may
}

/// Metres above the sea. People write "412", "412.5 m", "1,352 ft" and "1352'".
fn height(t: &Tags) -> Option<i32> {
    let s = tag(t, "ele").trim();
    // In feet a comma stands before thousands, in metres before tenths. "1,352" could be either.
    let feet = s.ends_with("ft") || s.ends_with('\'');
    if !feet && s.split_once(',').is_some_and(|(_, r)| r.len() > 2) {
        return None;
    }
    let s = s.replace(',', if feet { "" } else { "." });
    let end = s.find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-').unwrap_or(s.len());
    let n: f64 = s[..end].parse().ok()?;
    let m = match s[end..].trim() {
        "" | "m" => n,
        "ft" | "'" => n * 0.3048,
        _ => return None,
    };
    (-500.0..9000.0).contains(&m).then_some(m.round() as i32)
}

fn thing(t: &Tags) -> Option<(Kind, u8)> {
    use Kind::*;
    if gone(t) {
        return None;
    }
    // Not somebody's own.
    let open = !matches!(tag(t, "access"), "private" | "no" | "customers");
    let people = tag(t, "population").parse::<u32>().unwrap_or(0);
    let more = |base: u8| base + (32 - people.leading_zeros()).min(24) as u8;
    let found = match tag(t, "place") {
        "city" => Some((City, more(200))),
        "town" => Some((Town, more(150))),
        "village" => Some((Village, more(100))),
        "hamlet" | "isolated_dwelling" => Some((Hamlet, 60)),
        "suburb" | "quarter" | "neighbourhood" => Some((District, 80)),
        "island" | "islet" => Some((Island, 60)),
        _ => None,
    };
    let found = found.or_else(|| Some(match tag(t, "amenity") {
        "library" => (Library, 60),
        "place_of_worship" => (Church, 40),
        "school" | "university" | "college" | "kindergarten" => (School, 45),
        "pub" | "bar" | "biergarten" => (Pub, 25),
        "cafe" => (Cafe, 25),
        "restaurant" | "fast_food" => (Restaurant, 20),
        "marketplace" => (Market, 45),
        "pharmacy" => (Pharmacy, 35),
        "hospital" => (Hospital, 80),
        "doctors" | "clinic" | "dentist" => (Doctor, 30),
        "police" => (Police, 50),
        "post_office" => (PostOffice, 40),
        "townhall" => (TownHall, 60),
        "theatre" | "cinema" => (Theatre, 45),
        "ferry_terminal" => (FerryPort, 60),
        // Water from a fountain is for looking at unless someone says otherwise.
        "fountain" if tag(t, "drinking_water") == "yes" => (Drinking, 20),
        "fountain" => (Fountain, 10),
        "drinking_water" | "water_point" if tag(t, "drinking_water") != "no" && open => (Drinking, 20),
        "toilets" if open => (Toilets, 15),
        "bank" => (Bank, 25),
        "atm" => (Cash, 5),
        "bench" => (Bench, 1),
        _ => return None,
    }));
    let found = found.or_else(|| Some(match tag(t, "shop") {
        "" | "no" | "vacant" => return None,
        "bakery" => (Bakery, 25),
        "bicycle" => (BicycleShop, 25),
        "supermarket" => (Grocer, 35),
        "convenience" | "greengrocer" | "grocery" => (Grocer, 20),
        "chemist" => (Pharmacy, 30),
        _ => (Shop, 15),
    }));
    let found = found.or_else(|| Some(match tag(t, "tourism") {
        "museum" | "gallery" => (Museum, 55),
        "hotel" | "hostel" | "guest_house" => (Hotel, 30),
        "camp_site" => (Campsite, 45),
        "viewpoint" => (Viewpoint, 30),
        _ => return None,
    }));
    found.or_else(|| Some(match (tag(t, "railway"), tag(t, "highway"), tag(t, "man_made"), tag(t, "natural"), tag(t, "historic"), tag(t, "leisure")) {
        ("station" | "halt", ..) => (Station, 75),
        (_, "bus_stop", ..) => (BusStop, 10),
        (_, _, "lighthouse", ..) => (Lighthouse, 60),
        (_, _, "windmill", ..) => (Windmill, 50),
        (_, _, "water_tap", ..) if tag(t, "drinking_water") == "yes" && open => (Drinking, 20),
        (_, _, _, "spring", ..) if tag(t, "drinking_water") == "yes" => (Drinking, 20),
        (_, _, _, "spring", ..) => (Spring, 15),
        (_, _, _, "peak" | "hill" | "volcano", ..) => (Hill, 3),
        (_, _, _, "bay", ..) => (Bay, 60),
        (.., "castle", _) => (Castle, 60),
        (.., "monument" | "memorial", _) => (Monument, 20),
        (.., "marina") => (Harbour, 50),
        (.., "playground") => (Playground, 10),
        _ => return None,
    }))
}

/// What an area is drawn as, and what it is called.
fn cover(t: &Tags) -> Option<(u8, Kind)> {
    let (natural, use_, leisure) = (tag(t, "natural"), tag(t, "landuse"), tag(t, "leisure"));
    if !matches!(tag(t, "building"), "" | "no") {
        return Some((part::BUILDING, Kind::Other));
    }
    Some(match (natural, use_, leisure) {
        ("water", ..) | (_, "reservoir" | "basin", _) => (part::WATER, Kind::Water),
        ("wood", ..) | (_, "forest", _) => (part::WOOD, Kind::Wood),
        ("beach" | "sand", ..) => (part::SAND, Kind::Beach),
        (_, _, "park" | "garden" | "nature_reserve" | "golf_course") | (_, "recreation_ground" | "village_green" | "cemetery", _) => (part::PARK, Kind::Park),
        (_, "residential" | "commercial" | "retail" | "industrial", _) => (part::TOWN, Kind::Other),
        _ if tag(t, "waterway") == "riverbank" => (part::WATER, Kind::Water),
        _ => return None,
    })
}

/// Join pieces end to end. Closed ones first, then those that stay open.
fn join(pieces: Vec<Vec<i64>>, turn: bool) -> (Vec<Vec<i64>>, Vec<Vec<i64>>) {
    let (mut closed, mut open) = (Vec::new(), Vec::new());
    let mut left: Vec<Vec<i64>> = pieces.into_iter().filter(|p| p.len() > 1).collect();
    while let Some(mut line) = left.pop() {
        loop {
            if line[0] == line[line.len() - 1] {
                break;
            }
            let (first, last) = (line[0], line[line.len() - 1]);
            if let Some(i) = left.iter().position(|p| p[0] == last || turn && p[p.len() - 1] == last) {
                let mut p = left.swap_remove(i);
                if p[0] != last {
                    p.reverse();
                }
                line.extend(&p[1..]);
            } else if let Some(i) = left.iter().position(|p| p[p.len() - 1] == first || turn && p[0] == first) {
                let mut p = left.swap_remove(i);
                if p[p.len() - 1] != first {
                    p.reverse();
                }
                p.extend(&line[1..]);
                line = p;
            } else {
                break;
            }
        }
        if line.len() > 3 && line[0] == line[line.len() - 1] { closed.push(line) } else { open.push(line) }
    }
    (closed, open)
}

/// A shape whose line has a gap. Where it runs off the map it is led back round the
/// edge, the shorter way: what is missing lies out there. A small gap on the map is
/// closed; with a large one nobody knows where the shape is, and it is left out.
fn mend(line: &[P], min: P, max: P) -> Vec<Vec<P>> {
    let last = (max.0 - 1, max.1 - 1);
    let on_edge = |p: P| p.0 <= min.0 || p.1 <= min.1 || p.0 >= last.0 || p.1 >= last.1;
    let (w, h) = ((last.0 - min.0) as i64, (last.1 - min.1) as i64);
    let all = 2 * (w + h);
    let round = |p: P| match p {
        (x, y) if y <= min.1 => (x - min.0) as i64,
        (x, y) if x >= last.0 => w + (y - min.1) as i64,
        (x, y) if y >= last.1 => w + h + (last.0 - x) as i64,
        (_, y) => 2 * w + h + (last.1 - y) as i64,
    };
    let corners = [(0, min), (w, (last.0, min.1)), (w + h, last), (2 * w + h, (min.0, last.1))];
    let mut out = Vec::new();
    for mut piece in cut_line(line, min, last) {
        let (a, b) = (piece[0], piece[piece.len() - 1]);
        if on_edge(a) && on_edge(b) {
            // From the end back to the beginning.
            let (from, to) = (round(b), round(a));
            let right = (to - from).rem_euclid(all);
            let clockwise = right * 2 <= all;
            let far = if clockwise { right } else { all - right };
            let mut turns: Vec<(i64, P)> = corners.iter().map(|&(r, p)| (if clockwise { r - from } else { from - r }.rem_euclid(all), p)).filter(|c| c.0 > 0 && c.0 < far).collect();
            turns.sort_unstable();
            piece.extend(turns.into_iter().map(|t| t.1));
        } else {
            let long: f64 = piece.windows(2).map(|p| atlas_core::canvas::distance(p[0], p[1]) as f64).sum();
            if on_edge(a) != on_edge(b) || atlas_core::canvas::distance(a, b) as f64 * 5.0 > long {
                continue;
            }
        }
        if piece.len() > 2 {
            out.push(piece);
        }
    }
    out
}

/// The sea lies to the right of a coastline. Closed ones are islands (or a sea in
/// the land); open ones are led round the edge of the map, clockwise, to the
/// beginning of the next.
fn sea(closed: Vec<Vec<P>>, open: Vec<Vec<P>>, min: P, max: P) -> Vec<Vec<P>> {
    let (w, h) = ((max.0 - min.0) as i64, (max.1 - min.1) as i64);
    let edge = vec![min, (max.0, min.1), max, (min.0, max.1)];
    // How far round the edge a point is, clockwise from the top left.
    let round = |p: P| -> i64 {
        let (x, y) = ((p.0 - min.0) as i64, (p.1 - min.1) as i64);
        let near = [y, w - x, h - y, x];
        match (0..4).min_by_key(|&i| near[i].abs()).unwrap_or(0) {
            0 => x,
            1 => w + y,
            2 => w + h + (w - x),
            _ => 2 * w + h + (h - y),
        }
    };
    let all = 2 * (w + h);
    let mut rings: Vec<Vec<P>> = Vec::new();
    let mut lines: Vec<Vec<P>> = Vec::new();
    for l in open {
        lines.extend(cut_line(&l, min, max));
    }
    let within = |p: &P| p.0 > min.0 && p.1 > min.1 && p.0 < max.0 && p.1 < max.1;
    let mut whole = Vec::new();
    for mut r in closed {
        match r.iter().position(|p| !within(p)) {
            None => whole.push(r),
            // It crosses the edge: go round it from a point outside, as if it were open.
            Some(i) => {
                r.rotate_left(i);
                r.push(r[0]);
                let pieces = cut_line(&r, min, max);
                if pieces.is_empty() && !land(&r) && inside(((min.0 + max.0) / 2, (min.1 + max.1) / 2), &r) {
                    rings.push(edge.clone());
                }
                lines.extend(pieces);
            }
        }
    }
    let closed = whole;
    let mut used = vec![false; lines.len()];
    for i in 0..lines.len() {
        if used[i] {
            continue;
        }
        let mut ring = Vec::new();
        let mut now = i;
        while !used[now] {
            used[now] = true;
            ring.extend(&lines[now]);
            let from = round(lines[now][lines[now].len() - 1]);
            // On to the next beginning, clockwise: the sea is on the right.
            let after = |k: usize| (round(lines[k][0]) - from).rem_euclid(all);
            let next = (0..lines.len()).min_by_key(|&k| after(k)).unwrap_or(i);
            let far = after(next);
            let mut corners: Vec<(i64, P)> = [0, w, w + h, 2 * w + h].iter().zip(&edge).map(|(&r, &p)| ((r - from).rem_euclid(all), p)).filter(|c| c.0 < far).collect();
            corners.sort_unstable();
            ring.extend(corners.into_iter().map(|c| c.1));
            now = next;
        }
        rings.push(ring);
    }
    // Nothing but islands: the sea is all round them.
    if rings.is_empty() && closed.iter().any(|r| land(r)) {
        rings.push(edge);
    }
    if !rings.is_empty() || !closed.is_empty() {
        rings.extend(closed);
    }
    rings
}

/// Is the land inside? It is on the left of its line; `y` grows downwards.
fn land(ring: &[P]) -> bool { area2(ring) < 0 }

fn inside(p: P, ring: &[P]) -> bool {
    let mut odd = false;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        if (a.1 > p.1) != (b.1 > p.1) {
            let x = a.0 as f64 + (p.1 - a.1) as f64 * (b.0 - a.0) as f64 / (b.1 - a.1) as f64;
            odd ^= (p.0 as f64) < x;
        }
    }
    odd
}

fn middle(points: &[P]) -> P {
    let (mut lo, mut hi) = (points[0], points[0]);
    for p in points {
        lo = (lo.0.min(p.0), lo.1.min(p.1));
        hi = (hi.0.max(p.0), hi.1.max(p.1));
    }
    (lo.0 / 2 + hi.0 / 2, lo.1 / 2 + hi.1 / 2)
}

/// The part of the world that is drawn, and where a longitude and latitude is on it.
struct Frame {
    /// West and top, in degrees; the top already stretched.
    west: f64,
    top: f64,
    max: P,
}

fn north(lat: f64) -> f64 { (std::f64::consts::FRAC_PI_4 + lat.clamp(-89.0, 89.0).to_radians() / 2.0).tan().ln().to_degrees() }

impl Frame {
    fn new(b: Bounds) -> Self {
        let mut me = Self { west: b[0], top: north(b[3]), max: (0, 0) };
        let max = me.place(b[2], b[1]);
        me.max = (max.0.max(256), max.1.max(256));
        me
    }

    fn place(&self, lon: f64, lat: f64) -> P { (((lon - self.west) * DEGREE).round() as i32, ((self.top - north(lat)) * DEGREE).round() as i32) }

    fn holds(&self, p: P) -> bool { p.0 >= 0 && p.1 >= 0 && p.0 < self.max.0 && p.1 < self.max.1 }
}

/// Is there anything to draw, walk on or find?
fn matters(t: &Tags) -> bool {
    !t.is_empty()
        && (road(t).is_some()
            || cover(t).is_some()
            || thing(t).is_some()
            || !tag(t, "addr:housenumber").is_empty()
            || tag(t, "natural") == "coastline"
            || !tag(t, "railway").is_empty()
            || !tag(t, "waterway").is_empty()
            || !tag(t, "man_made").is_empty())
}

struct Raw {
    frame: Frame,
    /// What the points that matter are, in the order of the file.
    points: Vec<(P, Tags)>,
    ways: Vec<RawWay>,
    relations: Vec<Relation>,
    /// The points of all ways, in order of their number.
    ids: Vec<i64>,
    places: Vec<Option<P>>,
}

impl Raw {
    fn at(&self, id: i64) -> Option<P> { self.ids.binary_search(&id).ok().and_then(|i| self.places[i]) }
}

/// Five times what fits on the device, and as much as a small computer can hold.
const MOST_WAYS: usize = 600_000;
/// Some 500 km each way, half a kilometre to a tile.
const MOST_TILES: i64 = 1 << 20;
const TOO_LARGE: &str = "this is too large for one map. Choose a place in it and how many kilometers to keep around it";

const ALL: Want = Want { nodes: true, ways: false, relations: true };
const WAYS: Want = Want { nodes: false, ways: true, relations: false };
const NODES: Want = Want { nodes: true, ways: false, relations: false };

fn gather(feed: &mut dyn Feed, cut: Option<Cut>) -> Result<Raw, String> {
    let square = cut.map(square).transpose()?;
    let mut bounds: Option<Bounds> = None;
    let mut seen = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut sides = Sides::default();
    let mut relations = Vec::new();
    // For ways that belong to a shape: the sides on which all of their points lie.
    let mut asked: HashMap<i64, u8> = HashMap::new();
    feed.pass(ALL, &mut |i| {
        match i {
            // Some files have several: together they are the frame.
            Item::Bounds(b) => {
                if b.iter().any(|v| v.abs() > 180.0) || b[0] > b[2] || b[1] > b[3] || b[1].abs() > 90.0 || b[3].abs() > 90.0 {
                    return Err("the bounds of this file make no sense".into());
                }
                let old = bounds.unwrap_or(b);
                bounds = Some([old[0].min(b[0]), old[1].min(b[1]), old[2].max(b[2]), old[3].max(b[3])]);
            }
            Item::Node { id, lon, lat, .. } => {
                match square {
                    None if lat.abs() > 85.0 || lon.abs() > 180.0 => return Err("a point beyond the edge of the map".into()),
                    None => {}
                    Some([w, s, e, n]) => {
                        let mut side = 0;
                        for (out, bit) in [(lon < w, sides::WEST), (lon > e, sides::EAST), (lat > n, sides::NORTH), (lat < s, sides::SOUTH)] {
                            side |= if out { bit } else { 0 };
                        }
                        sides.put(id, side);
                    }
                }
                seen = [seen[0].min(lon), seen[1].min(lat), seen[2].max(lon), seen[3].max(lat)];
            }
            Item::Relation { id, members, tags } => {
                let shape = tag(&tags, "type") == "multipolygon" && matters(&tags);
                if shape {
                    asked.extend(members.iter().filter(|m| m.sort == Sort::Way).map(|m| (m.id, 0xFF)));
                }
                if shape || tag(&tags, "type") == "restriction" {
                    relations.push(Relation { id, members, tags });
                }
            }
            Item::Way { .. } => {}
        }
        Ok(())
    })?;
    sides.close();
    if seen[0] > seen[2] {
        return Err("there is nothing in this file".into());
    }
    let have = bounds.unwrap_or(seen);
    let b = match square {
        None => [have[0], have[1].max(-85.0), have[2], have[3].min(85.0)],
        Some(s) => {
            let b = [s[0].max(have[0]), s[1].max(have[1]), s[2].min(have[2]), s[3].min(have[3])];
            if b[0] >= b[2] || b[1] >= b[3] {
                return Err(format!("this file has nothing around there. It goes from {:.3},{:.3} to {:.3},{:.3}", have[1], have[0], have[3], have[2]));
            }
            b
        }
    };
    let frame = Frame::new(b);
    if frame.max.0 > 1 << 25 || frame.max.1 > 1 << 25 || (frame.max.0 >> 10) as i64 * (frame.max.1 >> 10) as i64 > MOST_TILES {
        return Err(TOO_LARGE.into());
    }
    // A way whose points all lie on one side can't touch the frame.
    let mut common = |nodes: &[i64]| if square.is_none() { 0 } else { nodes.iter().filter_map(|&n| sides.get(n)).fold(0xFF, |a, s| a & s) };
    let mut ways: Vec<RawWay> = Vec::new();
    feed.pass(WAYS, &mut |i| {
        if let Item::Way { id, nodes, tags } = i {
            let member = asked.get_mut(&id);
            let mine = matters(&tags);
            if mine || member.is_some() {
                let c = common(&nodes);
                if let Some(m) = member {
                    *m = c;
                }
                if mine && c == 0 && nodes.len() > 1 {
                    ways.push(RawWay { id, nodes, tags });
                    if ways.len() > MOST_WAYS {
                        return Err(TOO_LARGE.into());
                    }
                }
            }
        }
        Ok(())
    })?;
    // A shape round the whole frame may be made of ways that each lie beside it.
    let touches = |r: &Relation| r.members.iter().filter_map(|m| asked.get(&m.id)).fold(0xFF, |a, s| a & s) == 0;
    relations.retain(|r| tag(&r.tags, "type") == "restriction" || touches(r));
    // Files put together from several say some things twice, and some of them cut short.
    once(&mut relations, |r| (r.id, r.members.len()));
    once(&mut ways, |w| (w.id, w.nodes.len()));
    let kept: std::collections::HashSet<i64> = ways.iter().map(|w| w.id).collect();
    let mut more: std::collections::HashSet<i64> = std::collections::HashSet::new();
    for r in relations.iter().filter(|r| tag(&r.tags, "type") == "multipolygon") {
        more.extend(r.members.iter().filter(|m| m.sort == Sort::Way && !kept.contains(&m.id)).map(|m| m.id));
    }
    if !more.is_empty() {
        feed.pass(WAYS, &mut |i| {
            if let Item::Way { id, nodes, .. } = i {
                if more.remove(&id) {
                    ways.push(RawWay { id, nodes, tags: Tags::default() });
                }
            }
            Ok(())
        })?;
    }
    let mut ids: Vec<i64> = ways.iter().flat_map(|w| w.nodes.iter().copied()).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut places = vec![None; ids.len()];
    let mut points = Vec::new();
    let mut told = std::collections::HashSet::new();
    feed.pass(NODES, &mut |i| {
        if let Item::Node { id, lon, lat, tags } = i {
            let at = frame.place(lon, lat);
            if let Ok(i) = ids.binary_search(&id) {
                places[i] = Some(at);
            }
            if frame.holds(at) && matters(&tags) && told.insert(id) {
                points.push((at, tags));
            }
        }
        Ok(())
    })?;
    Ok(Raw { frame, points, ways, relations, ids, places })
}

/// Of things with the same number keep one, the longest, where the first of them stood.
fn once<T>(all: &mut Vec<T>, of: impl Fn(&T) -> (i64, usize)) {
    let mut first: HashMap<i64, usize> = HashMap::new();
    let mut n = 0;
    for i in 0..all.len() {
        let (id, long) = of(&all[i]);
        match first.get(&id) {
            Some(&k) if long > of(&all[k]).1 => all.swap(k, i),
            Some(_) => {}
            None => {
                first.insert(id, n);
                all.swap(n, i);
                n += 1;
            }
        }
    }
    all.truncate(n);
}

/// A square around a place, in degrees.
pub fn square(c: Cut) -> Result<Bounds, String> {
    if !c.lat.is_finite() || !c.lon.is_finite() || c.lat.abs() > 85.0 || c.lon.abs() > 180.0 {
        return Err("a place is a latitude from -85 to 85 and a longitude from -180 to 180, like 51.5,-0.12".into());
    }
    if !(0.1..=2000.0).contains(&c.km) {
        return Err("the distance must be between 0.1 and 2000 km".into());
    }
    let (up, side) = (c.km / 111.2, c.km / (111.32 * c.lat.to_radians().cos()));
    Ok([(c.lon - side).max(-180.0), (c.lat - up).max(-85.0), (c.lon + side).min(180.0), (c.lat + up).min(85.0)])
}

/// Part of a way: points of the file, or new ones where it was cut at the edge.
#[derive(Clone, Copy)]
enum Dot {
    Node(i64),
    Edge(P),
}

/// The pieces of a street that are on the map. It breaks at a point that is missing too.
fn on_map(raw: &Raw, nodes: &[i64]) -> Vec<Vec<Dot>> {
    let last = (raw.frame.max.0 - 1, raw.frame.max.1 - 1);
    let mut out: Vec<Vec<Dot>> = Vec::new();
    let mut open = false;
    for n in nodes.windows(2) {
        let (Some(a), Some(b)) = (raw.at(n[0]), raw.at(n[1])) else {
            open = false;
            continue;
        };
        let (from, to) = match (raw.frame.holds(a), raw.frame.holds(b)) {
            (true, true) => (Dot::Node(n[0]), Dot::Node(n[1])),
            (ia, ib) => {
                let Some(piece) = cut_line(&[a, b], (0, 0), last).pop() else {
                    open = false;
                    continue;
                };
                (if ia { Dot::Node(n[0]) } else { Dot::Edge(piece[0]) }, if ib { Dot::Node(n[1]) } else { Dot::Edge(piece[1]) })
            }
        };
        if !open || matches!(from, Dot::Edge(_)) {
            out.push(vec![from]);
        }
        if let Some(l) = out.last_mut() {
            l.push(to);
        }
        open = matches!(to, Dot::Node(_));
    }
    out
}

/// Make a map of an `.osm` file. `title` is what the map is called.
pub fn read(text: &str, title: &str) -> Result<World, String> { read_from(&mut Xml::from(text), title, None) }

/// Make a map of a file of any kind, or of a part of it.
pub fn read_from(feed: &mut dyn Feed, title: &str, cut: Option<Cut>) -> Result<World, String> {
    let raw = gather(feed, cut)?;
    let (min, max) = ((0, 0), raw.frame.max);
    // How long 256 units are, in tenths of a millimetre... of the ground at nine heights.
    let mut scale = [0u32; SCALES];
    for (i, s) in scale.iter_mut().enumerate() {
        let y = raw.frame.top - (max.1 as f64 * i as f64 / (SCALES - 1) as f64) / DEGREE;
        let lat = 2.0 * y.to_radians().exp().atan() - std::f64::consts::FRAC_PI_2;
        *s = (128_000.0 * lat.cos()).round() as u32;
    }
    let mut world = World {
        title: title.into(),
        credit: CREDIT.into(),
        note: NOTE.into(),
        // To a tenth of a millimetre: beyond that the two kinds of files disagree.
        corner: Some([raw.frame.west, raw.frame.top].map(|v| (v * 1e9).round() / 1e9)).map(|[west, top]| atlas_core::geo::Corner { west, top }),
        min,
        max,
        start: (max.0 / 2, max.1 / 2),
        shift: 3,
        scale,
        nodes: Vec::new(),
        ways: Vec::new(),
        areas: Vec::new(),
        lines: Vec::new(),
        things: Vec::new(),
        houses: Vec::new(),
        bans: Vec::new(),
    };
    let points = |nodes: &[i64]| -> Vec<P> { nodes.iter().filter_map(|&n| raw.at(n)).collect() };
    let by_id: HashMap<i64, usize> = raw.ways.iter().enumerate().map(|(i, w)| (w.id, i)).collect();
    let mut number: HashMap<i64, u32> = HashMap::new();
    // OSM ways that became streets, one or more if the edge cut them.
    let mut street: HashMap<i64, std::ops::Range<usize>> = HashMap::new();
    let mut coast: Vec<Vec<i64>> = Vec::new();
    let mut houses: Vec<(String, u32, P)> = Vec::new();
    // What the file calls each street, for the house numbers.
    let mut own: Vec<String> = Vec::new();
    let mut put_house = |t: &Tags, at: P| {
        let digits: String = tag(t, "addr:housenumber").chars().take_while(|c| c.is_ascii_digit()).collect();
        if let (false, Ok(n)) = (tag(t, "addr:street").is_empty(), digits.parse::<u32>()) {
            if n > 0 && n < 100_000 && raw.frame.holds(at) {
                houses.push((tag(t, "addr:street").trim().to_lowercase(), n, at));
            }
        }
    };
    let put_thing = |t: &Tags, at: P, world: &mut World| {
        if let Some((kind, rank)) = thing(t).filter(|_| raw.frame.holds(at)) {
            let name = called(t);
            if !name.is_empty() || kind == Kind::Hill || !kind.is_settled() && !kind.is_nature() {
                world.things.push(Thing { kind, rank, name, at, town: None, hours: tag(t, "opening_hours").trim().to_string(), height: height(t).filter(|_| kind == Kind::Hill) });
            }
        }
    };
    let ground = |rings: &[Vec<P>], t: &Tags, world: &mut World| {
        let Some((part, kind)) = cover(t) else { return };
        let rings: Vec<Vec<P>> = rings.iter().map(|r| on_frame(r, max)).filter(|r| r.len() > 2).collect();
        if rings.is_empty() {
            return;
        }
        let size = rings.iter().map(|r| area2(r).unsigned_abs() / 2).max().unwrap_or(0);
        let name = if kind == Kind::Other { String::new() } else { called(t) };
        if !name.is_empty() && size > 4000 {
            let rank = ((size as f64).sqrt() / 40.0).clamp(1.0, 255.0) as u8;
            let at = middle(&rings[0]);
            world.things.push(Thing { kind, rank, name, at: (at.0.min(max.0 - 1), at.1.min(max.1 - 1)), town: None, hours: String::new(), height: None });
        }
        world.areas.push(Area { part, rings });
    };
    for (at, t) in &raw.points {
        put_thing(t, *at, &mut world);
        put_house(t, *at);
    }
    for w in &raw.ways {
        let t = &w.tags;
        let known: Vec<i64> = w.nodes.iter().copied().filter(|&n| raw.at(n).is_some()).collect();
        if known.len() < 2 {
            continue;
        }
        let line = points(&known);
        let ring = known.len() > 3 && known[0] == known[known.len() - 1];
        if tag(t, "natural") == "coastline" {
            coast.push(known);
            continue;
        }
        if let Some((road, usual)) = road(t) {
            // A square to walk on: at least round its edge.
            let square = tag(t, "area") == "yes";
            if square && (!ring || usual & Mode::Foot.bit() == 0) {
                continue;
            }
            let (road, usual) = if square { (Road::Path, Mode::Foot.bit()) } else { (road, usual) };
            let minor = matches!(tag(t, "footway"), "sidewalk" | "crossing" | "access_aisle" | "traffic_island") || matches!(tag(t, "service"), "driveway" | "parking_aisle" | "drive-through");
            let allowed = access(t, usual);
            let round = matches!(tag(t, "junction"), "roundabout" | "circular");
            let one = match tag(t, "oneway") {
                "yes" | "true" | "1" => true,
                "-1" | "reverse" => true,
                "no" => false,
                _ => round || road == Road::Motorway,
            };
            let both = tag(t, "oneway:bicycle") == "no" || tag(t, "cycleway").starts_with("opposite");
            let name = called(t);
            let bridge = !matches!(tag(t, "bridge"), "" | "no");
            let first = world.ways.len();
            for piece in on_map(&raw, &w.nodes) {
                let mut nodes: Vec<u32> = Vec::with_capacity(piece.len());
                for d in piece {
                    nodes.push(match d {
                        Dot::Node(id) => *number.entry(id).or_insert_with(|| {
                            world.nodes.push(raw.at(id).unwrap_or(min));
                            world.nodes.len() as u32 - 1
                        }),
                        Dot::Edge(p) => {
                            world.nodes.push(p);
                            world.nodes.len() as u32 - 1
                        }
                    });
                }
                if matches!(tag(t, "oneway"), "-1" | "reverse") {
                    nodes.reverse();
                }
                world.ways.push(Way { nodes, road, name: name.clone(), town: None, one_way: one, bike_both: both, roundabout: round, bridge, access: allowed, beside: None, minor });
                own.push(tag(t, "name").trim().to_lowercase());
            }
            street.insert(w.id, first..world.ways.len());
            continue;
        }
        match (tag(t, "railway"), tag(t, "waterway"), tag(t, "man_made")) {
            ("rail" | "light_rail" | "tram" | "narrow_gauge", ..) if tag(t, "tunnel") != "yes" => world.lines.push(Line { part: part::RAIL, wide: 0, name: String::new(), points: line.clone() }),
            (_, kind @ ("river" | "canal" | "stream"), _) => {
                let wide = tag(t, "width").parse::<f64>().unwrap_or(if kind == "stream" { 2.0 } else { 12.0 });
                world.lines.push(Line { part: part::STREAM, wide: wide.clamp(1.0, 255.0) as u8, name: called(t), points: line.clone() });
            }
            (_, _, "pier" | "breakwater") => world.lines.push(Line { part: part::PIER, wide: 0, name: String::new(), points: line.clone() }),
            _ => {}
        }
        if ring {
            ground(&[line[..line.len() - 1].to_vec()], t, &mut world);
            put_thing(t, middle(&line), &mut world);
            put_house(t, middle(&line));
        }
    }
    for r in &raw.relations {
        let t = &r.tags;
        match tag(t, "type") {
            "multipolygon" => {
                let pieces: Vec<Vec<i64>> = r.members.iter().filter(|m| m.sort == Sort::Way).filter_map(|m| by_id.get(&m.id)).map(|&w| raw.ways[w].nodes.clone()).collect();
                let (closed, open) = join(pieces, true);
                let mut rings: Vec<Vec<P>> = closed.iter().map(|n| points(&n[1..])).filter(|r| r.len() > 2).collect();
                rings.extend(open.iter().flat_map(|n| mend(&points(n), min, max)));
                if !rings.is_empty() {
                    ground(&rings, t, &mut world);
                    put_thing(t, middle(&rings[0]), &mut world);
                }
            }
            "restriction" => {
                let rule = if tag(t, "restriction").is_empty() { tag(t, "restriction:motorcar") } else { tag(t, "restriction") };
                let only = rule.starts_with("only_");
                let find = |role: &str, sort: Sort| r.members.iter().find(|m| m.role == role && m.sort == sort).map(|m| m.id);
                let via = find("via", Sort::Node).and_then(|n| number.get(&n));
                // The piece of it that is at the corner.
                let piece = |role: &str| street.get(&find(role, Sort::Way)?)?.clone().find(|&w| via.is_some_and(|v| world.ways[w].nodes.contains(v)));
                let (from, to) = (piece("from"), piece("to"));
                if let (Some(from), Some(to), Some(&via), true) = (from, to, via, only || rule.starts_with("no_")) {
                    let bikes = !tag(t, "except").split(';').any(|e| e.trim() == "bicycle");
                    world.bans.push(Ban { from, via, to, only, modes: Mode::Car.bit() | if bikes { Mode::Bike.bit() } else { 0 } });
                }
            }
            _ => {}
        }
    }
    let (closed, open) = join(coast, false);
    let sea = sea(closed.iter().map(|n| points(&n[1..])).collect(), open.iter().map(|n| points(n)).collect(), min, max);
    if !sea.is_empty() {
        world.areas.push(Area { part: part::WATER, rings: sea });
    }
    crate::tidy::tidy(&mut world);
    towns(&mut world);
    for i in 0..world.ways.len() {
        if let Some(j) = world.ways[i].beside {
            world.ways[i].town = world.ways[j].town;
        }
    }
    // A number goes to the street of that name that is nearest.
    let mut named: HashMap<&str, Vec<usize>> = HashMap::new();
    own.iter().enumerate().for_each(|(i, name)| named.entry(name.as_str()).or_default().push(i));
    let far = |i: usize, at: P| world.ways[i].nodes.iter().map(|&n| world.nodes[n as usize]).map(|p| (p.0 as i64 - at.0 as i64).pow(2) + (p.1 as i64 - at.1 as i64).pow(2)).min();
    let list: Vec<House> = houses.into_iter().filter_map(|(name, number, at)| {
        let way = named.get(name.as_str())?.iter().copied().min_by_key(|&i| far(i, at))?;
        Some(House { way, number, at })
    }).collect();
    world.houses = list;
    // Look at the largest town first.
    if let Some(t) = world.things.iter().filter(|t| t.kind.is_settled()).max_by_key(|t| t.rank) {
        world.start = t.at;
    }
    if let Some(c) = cut {
        let at = raw.frame.place(c.lon, c.lat);
        if raw.frame.holds(at) {
            world.start = at;
        }
    }
    if world.ways.is_empty() && world.things.is_empty() && world.areas.is_empty() && world.lines.is_empty() {
        return Err("there is nothing in this file to make a map of".into());
    }
    Ok(world)
}

/// The part of a closed shape that is on the map.
fn on_frame(ring: &[P], max: P) -> Vec<P> {
    [(true, 0, false), (true, max.0, true), (false, 0, false), (false, max.1, true)].iter().fold(ring.to_vec(), |r, &(v, at, below)| cut_ring(&r, v, at, below))
}

/// Which town each street and thing is in: the nearest that is large enough to reach.
fn towns(world: &mut World) {
    let reach = |k: Kind| match k {
        Kind::City => 16_000,
        Kind::Town => 6_000,
        Kind::Village => 2_400,
        Kind::Hamlet => 1_000,
        _ => 0i64,
    };
    let list: Vec<(usize, P, i64)> = world.things.iter().enumerate().map(|(i, t)| (i, t.at, reach(t.kind))).filter(|t| t.2 > 0).collect();
    let find = |p: P| {
        let near = list.iter().map(|&(i, at, r)| (atlas_core::canvas::distance(at, p), r, i)).filter(|t| t.0 < t.1);
        near.min_by_key(|t| (t.0 * 1000 / t.1, t.2)).map(|t| t.2)
    };
    // All pieces of one street that hang together are in one town.
    let mut group: Vec<usize> = (0..world.ways.len()).collect();
    fn root(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    let mut at: HashMap<(u32, &str), usize> = HashMap::new();
    for (i, w) in world.ways.iter().enumerate().filter(|(_, w)| !w.name.is_empty()) {
        for &n in &w.nodes {
            let other = *at.entry((n, &w.name)).or_insert(i);
            let (a, b) = (root(&mut group, other), root(&mut group, i));
            group[a.max(b)] = a.min(b);
        }
    }
    let roots: BTreeSet<usize> = (0..group.len()).map(|i| root(&mut group, i)).collect();
    let town: HashMap<usize, Option<usize>> = roots.into_iter().map(|r| {
        let n = &world.ways[r].nodes;
        (r, find(world.nodes[n[n.len() / 2] as usize]))
    }).collect();
    for i in 0..world.ways.len() {
        let r = root(&mut group, i);
        world.ways[i].town = town[&r];
    }
    for i in 0..world.things.len() {
        if !world.things[i].kind.is_settled() {
            world.things[i].town = find(world.things[i].at);
        }
    }
}

/// Is `p` in the sea or a lake? For checks.
pub fn is_water(world: &World, p: P) -> bool {
    world.areas.iter().filter(|a| a.part == part::WATER).any(|a| a.rings.iter().filter(|r| inside(p, r)).count() % 2 == 1)
}
