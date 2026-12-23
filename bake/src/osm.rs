//! Reads OpenStreetMap XML, the kind that ends in `.osm`, into a `World`.
//!
//! Only what a pocket map shows is kept: streets, water, woods, parks, buildings,
//! rails, places with a name, house numbers and forbidden turns.

use std::collections::{BTreeSet, HashMap};

use atlas_core::canvas::P;
use atlas_core::format::{part, Kind, Mode, Road, SCALES};

use crate::shapes::area2;
use crate::world::*;

pub const CREDIT: &str = "Map data from OpenStreetMap";
const NOTE: &str = "\u{a9} OpenStreetMap contributors. The data is available under the Open Database License: openstreetmap.org/copyright";

/// Units in one degree of longitude: 2 to a metre at the equator, more of them
/// to a metre further north.
const DEGREE: f64 = 2.0 * 111_319.490_793;

type Tags = HashMap<String, String>;

#[derive(Default)]
struct RawWay {
    id: i64,
    nodes: Vec<i64>,
    tags: Tags,
}

#[derive(Default)]
struct Relation {
    /// Kind of member, its number, its role.
    members: Vec<(String, i64, String)>,
    tags: Tags,
}

#[derive(Default)]
struct Raw {
    bounds: Option<[f64; 4]>,
    /// Longitude and latitude.
    nodes: HashMap<i64, (f64, f64)>,
    /// Nodes that are something themselves, in the order of the file.
    points: Vec<(i64, Tags)>,
    ways: Vec<RawWay>,
    relations: Vec<Relation>,
}

/// One tag of XML: its name, what is in it, and whether it closes itself.
enum Mark {
    Open(String, Vec<(String, String)>, bool),
    Close(String),
}

fn unescape(s: &str) -> Result<String, String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let end = rest.find(';').ok_or("an & without its ;")?;
        let name = &rest[..end];
        rest = &rest[end + 1..];
        let code = |t: &str, base| u32::from_str_radix(t, base).ok().and_then(char::from_u32);
        out.push(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => match name.strip_prefix("#x").map(|h| code(h, 16)).or_else(|| name.strip_prefix('#').map(|d| code(d, 10))) {
                Some(Some(c)) => c,
                _ => return Err(format!("&{name}; isn't known")),
            },
        });
    }
    out.push_str(rest);
    Ok(out)
}

fn marks(text: &str, mut f: impl FnMut(Mark) -> Result<(), String>) -> Result<(), String> {
    let mut at = 0;
    let line = |at: usize| text[..at].matches('\n').count() + 1;
    let fail = |at: usize, why: &str| Err(format!("line {}: {why}", line(at)));
    while let Some(i) = text[at..].find('<') {
        let start = at + i;
        let rest = &text[start..];
        let skip = [("<!--", "-->"), ("<?", "?>"), ("<!", ">")].iter().find(|s| rest.starts_with(s.0));
        if let Some((_, end)) = skip {
            match rest.find(end) {
                Some(n) => at = start + n + end.len(),
                None => return fail(start, "a comment has no end"),
            }
            continue;
        }
        // The end of the tag, but not a > inside quotes.
        let mut quote = None;
        let mut end = None;
        for (i, b) in rest.bytes().enumerate() {
            match (quote, b) {
                (Some(q), _) if q == b => quote = None,
                (None, b'"' | b'\'') => quote = Some(b),
                (None, b'>') => {
                    end = Some(i);
                    break;
                }
                _ => {}
            }
        }
        let Some(end) = end else { return fail(start, "the file ends in the middle") };
        at = start + end + 1;
        let body = &rest[1..end];
        let done = if let Some(name) = body.strip_prefix('/') {
            f(Mark::Close(name.trim().into()))
        } else {
            let (body, alone) = body.strip_suffix('/').map_or((body, false), |b| (b, true));
            let name = body.split_whitespace().next().unwrap_or("");
            let mut left = body.trim_start()[name.len()..].trim_start();
            let mut list = Vec::new();
            while !left.is_empty() {
                let Some((key, more)) = left.split_once('=') else { return fail(start, "an attribute has no value") };
                let more = more.trim_start();
                let q = more.chars().next().filter(|c| matches!(c, '"' | '\''));
                let Some((value, more)) = q.and_then(|q| more[1..].split_once(q)) else { return fail(start, "a value has no quotes") };
                match unescape(value) {
                    Ok(v) => list.push((key.trim().into(), v)),
                    Err(e) => return fail(start, &e),
                }
                left = more.trim_start();
            }
            f(Mark::Open(name.into(), list, alone))
        };
        if let Err(e) = done {
            return fail(start, &e);
        }
    }
    Ok(())
}

fn parse(text: &str) -> Result<Raw, String> {
    enum In {
        Nothing,
        Node(i64, Tags),
        Way(RawWay),
        Relation(Relation),
    }
    let mut raw = Raw::default();
    let mut now = In::Nothing;
    let (mut root, mut ended) = (false, false);
    marks(text, |m| {
        let close = |now: &mut In, raw: &mut Raw| match std::mem::replace(now, In::Nothing) {
            In::Node(id, tags) if !tags.is_empty() => raw.points.push((id, tags)),
            In::Way(w) => raw.ways.push(w),
            In::Relation(r) => raw.relations.push(r),
            _ => {}
        };
        match m {
            Mark::Close(name) => {
                ended |= name == "osm";
                if matches!(name.as_str(), "node" | "way" | "relation") {
                    close(&mut now, &mut raw);
                }
            }
            Mark::Open(name, list, alone) => {
                let get = |k: &str| list.iter().find(|a| a.0 == k).map(|a| a.1.as_str());
                let need = |k: &str| get(k).ok_or(format!("<{name}> has no {k}"));
                let id = |k: &str| need(k)?.parse::<i64>().map_err(|_| format!("{k} of <{name}> isn't a number"));
                let degrees = |k: &str| need(k)?.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or(format!("{k} of <{name}> isn't a number"));
                if !root && name != "osm" {
                    return Err("this isn't an OpenStreetMap file".into());
                }
                match name.as_str() {
                    "osm" => (root, ended) = (true, alone),
                    "bounds" => raw.bounds = Some([degrees("minlon")?, degrees("minlat")?, degrees("maxlon")?, degrees("maxlat")?]),
                    // What was taken away since.
                    "node" | "way" | "relation" if get("action") == Some("delete") || get("visible") == Some("false") => now = In::Nothing,
                    "node" => {
                        let (n, lon, lat) = (id("id")?, degrees("lon")?, degrees("lat")?);
                        if lat.abs() > 85.0 || lon.abs() > 180.0 {
                            return Err("a point beyond the edge of the map".into());
                        }
                        raw.nodes.insert(n, (lon, lat));
                        now = In::Node(n, Tags::new());
                    }
                    "way" => now = In::Way(RawWay { id: id("id")?, ..Default::default() }),
                    "relation" => now = In::Relation(Relation::default()),
                    "nd" => {
                        let n = id("ref")?;
                        if let In::Way(w) = &mut now {
                            if w.nodes.last() != Some(&n) {
                                w.nodes.push(n);
                            }
                        }
                    }
                    "member" => {
                        let m = (need("type")?.to_string(), id("ref")?, get("role").unwrap_or("").to_string());
                        if let In::Relation(r) = &mut now {
                            r.members.push(m);
                        }
                    }
                    "tag" => {
                        let (k, v) = (need("k")?.to_string(), need("v")?.to_string());
                        match &mut now {
                            In::Node(_, t) => drop(t.insert(k, v)),
                            In::Way(w) => drop(w.tags.insert(k, v)),
                            In::Relation(r) => drop(r.tags.insert(k, v)),
                            In::Nothing => {}
                        }
                    }
                    _ => {}
                }
                if alone && matches!(name.as_str(), "node" | "way" | "relation") {
                    close(&mut now, &mut raw);
                }
            }
        }
        Ok(())
    })?;
    if !root {
        return Err("this isn't an OpenStreetMap file".into());
    }
    if !ended {
        return Err("the file ends too early".into());
    }
    Ok(raw)
}

fn tag<'a>(t: &'a Tags, k: &str) -> &'a str { t.get(k).map_or("", |s| s.as_str()) }

/// Class, and who may use it if nothing else is said.
fn road(t: &Tags) -> Option<(Road, u8)> {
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
    let mut may = usual;
    let mut say = |key: &str, bits: u8| match tag(t, key) {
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

fn thing(t: &Tags) -> Option<(Kind, u8)> {
    use Kind::*;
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
        "fountain" => (Fountain, 10),
        "toilets" => (Toilets, 15),
        "bank" => (Bank, 25),
        _ => return None,
    }));
    let found = found.or_else(|| Some(match tag(t, "shop") {
        "" | "no" | "vacant" => return None,
        "bakery" => (Bakery, 25),
        "bicycle" => (BicycleShop, 25),
        "supermarket" => (Shop, 35),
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
        (_, _, _, "peak" | "hill", ..) => (Hill, 3),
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
        lines.extend(crate::shapes::cut_line(&l, min, max));
    }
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

/// Make a map of an `.osm` file. `title` is what the map is called.
pub fn read(text: &str, title: &str) -> Result<World, String> {
    let raw = parse(text)?;
    let b = match raw.bounds {
        Some(b) => b,
        None if raw.nodes.is_empty() => return Err("there is nothing in this file".into()),
        None => raw.nodes.values().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, n| [b[0].min(n.0), b[1].min(n.1), b[2].max(n.0), b[3].max(n.1)]),
    };
    let north = |lat: f64| (std::f64::consts::FRAC_PI_4 + lat.to_radians() / 2.0).tan().ln().to_degrees();
    let top = north(b[3]);
    let place = |(lon, lat): (f64, f64)| -> P { (((lon - b[0]) * DEGREE).round() as i32, ((top - north(lat)) * DEGREE).round() as i32) };
    let (min, max) = ((0, 0), place((b[2], b[1])));
    let max = (max.0.max(256), max.1.max(256));
    if max.0 > 1 << 25 || max.1 > 1 << 25 {
        return Err("this is too large for one map: take a country or less".into());
    }
    // How long 256 units are, in tenths of a millimetre... of the ground at nine heights.
    let mut scale = [0u32; SCALES];
    for (i, s) in scale.iter_mut().enumerate() {
        let y = top - (max.1 as f64 * i as f64 / (SCALES - 1) as f64) / DEGREE;
        let lat = 2.0 * y.to_radians().exp().atan() - std::f64::consts::FRAC_PI_2;
        *s = (128_000.0 * lat.cos()).round() as u32;
    }
    let mut world = World {
        title: title.into(),
        credit: CREDIT.into(),
        note: NOTE.into(),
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
    let points = |nodes: &[i64]| -> Vec<P> { nodes.iter().filter_map(|n| raw.nodes.get(n)).map(|&n| place(n)).collect() };
    let by_id: HashMap<i64, usize> = raw.ways.iter().enumerate().map(|(i, w)| (w.id, i)).collect();
    let within = |p: P| p.0 >= min.0 && p.1 >= min.1 && p.0 <= max.0 && p.1 <= max.1;
    let mut number: HashMap<i64, u32> = HashMap::new();
    // OSM ways that became streets.
    let mut street: HashMap<i64, usize> = HashMap::new();
    let mut coast: Vec<Vec<i64>> = Vec::new();
    let mut houses: Vec<(String, u32, P)> = Vec::new();
    let mut put_house = |t: &Tags, at: P| {
        let digits: String = tag(t, "addr:housenumber").chars().take_while(|c| c.is_ascii_digit()).collect();
        if let (false, Ok(n)) = (tag(t, "addr:street").is_empty(), digits.parse::<u32>()) {
            if n > 0 && n < 100_000 {
                houses.push((tag(t, "addr:street").into(), n, at));
            }
        }
    };
    let put_thing = |t: &Tags, at: P, world: &mut World| {
        if let Some((kind, rank)) = thing(t).filter(|_| within(at)) {
            let name = tag(t, "name");
            if !name.is_empty() || kind == Kind::Hill || !kind.is_settled() && !kind.is_nature() {
                world.things.push(Thing { kind, rank, name: name.into(), at, town: None });
            }
        }
    };
    let ground = |rings: &[Vec<P>], t: &Tags, world: &mut World| {
        let Some((part, kind)) = cover(t) else { return };
        world.areas.push(Area { part, rings: rings.to_vec() });
        let size = rings.iter().map(|r| area2(r).unsigned_abs() / 2).max().unwrap_or(0);
        if kind != Kind::Other && !tag(t, "name").is_empty() && size > 4000 {
            let rank = ((size as f64).sqrt() / 40.0).clamp(1.0, 255.0) as u8;
            world.things.push(Thing { kind, rank, name: tag(t, "name").into(), at: middle(&rings[0]), town: None });
        }
    };
    for (id, t) in &raw.points {
        let at = place(raw.nodes[id]);
        put_thing(t, at, &mut world);
        put_house(t, at);
    }
    for w in &raw.ways {
        let t = &w.tags;
        let known: Vec<i64> = w.nodes.iter().copied().filter(|n| raw.nodes.contains_key(n)).collect();
        if known.len() < 2 {
            continue;
        }
        let line = points(&known);
        let ring = known.len() > 3 && known[0] == known[known.len() - 1];
        if tag(t, "natural") == "coastline" {
            coast.push(known);
            continue;
        }
        if let Some((road, usual)) = road(t).filter(|_| tag(t, "area") != "yes") {
            let allowed = access(t, usual);
            let mut nodes: Vec<u32> = known.iter().map(|n| *number.entry(*n).or_insert_with(|| {
                world.nodes.push(place(raw.nodes[n]));
                world.nodes.len() as u32 - 1
            })).collect();
            let round = matches!(tag(t, "junction"), "roundabout" | "circular");
            let one = match tag(t, "oneway") {
                "yes" | "true" | "1" => true,
                "-1" | "reverse" => {
                    nodes.reverse();
                    true
                }
                "no" => false,
                _ => round || road == Road::Motorway,
            };
            let both = tag(t, "oneway:bicycle") == "no" || tag(t, "cycleway").starts_with("opposite");
            let name = if tag(t, "name").is_empty() { tag(t, "ref") } else { tag(t, "name") };
            street.insert(w.id, world.ways.len());
            let bridge = !matches!(tag(t, "bridge"), "" | "no");
            world.ways.push(Way { nodes, road, name: name.into(), town: None, one_way: one, bike_both: both, roundabout: round, bridge, access: allowed });
            continue;
        }
        match (tag(t, "railway"), tag(t, "waterway"), tag(t, "man_made")) {
            ("rail" | "light_rail" | "tram" | "narrow_gauge", ..) if tag(t, "tunnel") != "yes" => world.lines.push(Line { part: part::RAIL, wide: 0, name: String::new(), points: line.clone() }),
            (_, kind @ ("river" | "canal" | "stream"), _) => {
                let wide = tag(t, "width").parse::<f64>().unwrap_or(if kind == "stream" { 2.0 } else { 12.0 });
                world.lines.push(Line { part: part::STREAM, wide: wide.clamp(1.0, 255.0) as u8, name: tag(t, "name").into(), points: line.clone() });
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
                let pieces: Vec<Vec<i64>> = r.members.iter().filter(|m| m.0 == "way").filter_map(|m| by_id.get(&m.1)).map(|&w| raw.ways[w].nodes.clone()).collect();
                let rings: Vec<Vec<P>> = join(pieces, true).0.iter().map(|n| points(&n[1..])).filter(|r| r.len() > 2).collect();
                if !rings.is_empty() {
                    ground(&rings, t, &mut world);
                    put_thing(t, middle(&rings[0]), &mut world);
                }
            }
            "restriction" => {
                let rule = if tag(t, "restriction").is_empty() { tag(t, "restriction:motorcar") } else { tag(t, "restriction") };
                let only = rule.starts_with("only_");
                let find = |role: &str, kind: &str| r.members.iter().find(|m| m.2 == role && m.0 == kind).map(|m| m.1);
                let (from, to) = (find("from", "way").and_then(|w| street.get(&w)), find("to", "way").and_then(|w| street.get(&w)));
                let via = find("via", "node").and_then(|n| number.get(&n));
                if let (Some(&from), Some(&to), Some(&via), true) = (from, to, via, only || rule.starts_with("no_")) {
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
    towns(&mut world);
    // A number goes to the street of that name that is nearest.
    let mut named: HashMap<&str, Vec<usize>> = HashMap::new();
    world.ways.iter().enumerate().for_each(|(i, w)| named.entry(w.name.as_str()).or_default().push(i));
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
    Ok(world)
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
