//! OpenStreetMap files, written by hand, and what they must become.

mod common;

use atlas_bake::{build, osm};
use atlas_core::canvas::{distance, P};
use atlas_core::format::{Kind, Mode};
use atlas_core::map::Map;
use atlas_core::route::{crossings, edge, nearest, way, Route, Turn};
use atlas_core::search::{find, name_of};

const FENNEL: &str = include_str!("../fixtures/fennel.osm");

fn map() -> (atlas_bake::world::World, Map) {
    let world = osm::read(FENNEL, "Little Fennel").unwrap();
    let bytes = Box::leak(build::build(&world).0.into_boxed_slice());
    (world, common::open(bytes))
}

/// Where a longitude and latitude is on this map. Written on its own, from the
/// formula of the projection.
fn at(lon: f64, lat: f64) -> P {
    let r = 2.0 * 6_378_137.0;
    let y = |lat: f64| (std::f64::consts::FRAC_PI_4 + lat.to_radians() / 2.0).tan().ln();
    ((r * (lon + 30.0).to_radians()).round() as i32, (r * (y(50.01) - y(lat))).round() as i32)
}

fn go(m: &mut Map, a: P, b: P, mode: Mode) -> Option<Route> {
    let a = nearest(m, a, 400, |e| e.open_to(mode, false))?;
    let b = nearest(m, b, 400, |e| e.open_to(mode, false))?;
    way(m, &a, &b, mode)
}

fn along(m: &mut Map, r: &Route) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for &e in &r.edges {
        let name = edge(m, e).unwrap().name.map(|n| name_of(m, n)).unwrap_or_default();
        if out.last() != Some(&name) {
            out.push(name);
        }
    }
    out
}

#[test]
fn places_and_lengths() {
    let (w, m) = map();
    assert!(distance(w.things[0].at, at(-29.995, 50.0052)) <= 2);
    // 0.002 degrees of longitude at 50 north are 143.1 m, of latitude 222.6 m on a globe.
    let across = m.header.decimetres(at(-29.996, 50.005), at(-29.994, 50.005));
    let down = m.header.decimetres(at(-29.996, 50.007), at(-29.996, 50.005));
    assert!((1429..=1433).contains(&across), "{across}");
    assert!((2222..=2230).contains(&down), "{down}");
    assert_eq!(m.header.credit, "Map data from OpenStreetMap");
    assert!(m.header.note.contains("Open Database License"));
}

#[test]
fn sea_islands_and_ponds() {
    let (w, _) = map();
    for (lon, lat, wet) in [(-29.995, 50.0005, true), (-29.995, 50.005, false), (-29.985, 50.0005, false), (-29.9835, 50.0002, true), (-29.9978, 50.0082, true), (-29.997, 50.0088, false), (-29.981, 50.009, false)] {
        assert_eq!(osm::is_water(&w, at(lon, lat)), wet, "{lon} {lat}");
    }
}

#[test]
fn an_island_alone_has_sea_all_round() {
    let text = FENNEL.replace("<nd ref=\"20\"/>", "").replace("<nd ref=\"21\"/>\n    <nd ref=\"22\"/>", "");
    let w = osm::read(&text, "x").unwrap();
    assert!(!osm::is_water(&w, at(-29.985, 50.0005)));
    assert!(osm::is_water(&w, at(-29.995, 50.005)));
}

#[test]
fn turns_that_are_forbidden() {
    let (_, mut m) = map();
    let (mill, upper_bridge) = (at(-29.9975, 50.005), at(-29.994, 50.006));
    let r = go(&mut m, mill, upper_bridge, Mode::Foot).unwrap();
    assert_eq!(along(&mut m, &r), ["Mill Road", "Bridge Street"]);
    assert_eq!(r.steps[1].turn, Turn::Left);
    // No left turn by car, and Bridge Street is one way: round by the south.
    let r = go(&mut m, mill, upper_bridge, Mode::Car).unwrap();
    assert_eq!(along(&mut m, &r), ["Mill Road", "Church Lane", "Low Row", "Bridge Street"]);
    let turns: Vec<Turn> = r.steps.iter().map(|s| s.turn).collect();
    assert_eq!(turns, [Turn::Start(2), Turn::Right, Turn::Left, Turn::Left, Turn::End]);
    // From Church Lane one must go into High Row: down it and back to reach Fair Close.
    let r = go(&mut m, at(-29.996, 50.004), at(-29.997, 50.007), Mode::Car).unwrap();
    assert_eq!(along(&mut m, &r), ["Church Lane", "High Row", "Fair Close"]);
    assert!(r.steps.iter().any(|s| s.turn == Turn::Back));
    // Against the one way on foot, but not by bike.
    let (a, b) = (at(-29.994, 50.0065), at(-29.994, 50.0035));
    assert_eq!(go(&mut m, a, b, Mode::Foot).unwrap().edges.len(), 2);
    assert!(go(&mut m, a, b, Mode::Bike).unwrap().edges.len() > 2);
}

#[test]
fn roundabouts_count_exits() {
    let (_, mut m) = map();
    let from = at(-29.992, 50.005);
    for (to, exit, name) in [(at(-29.990, 50.0035), 1, "South Way"), (at(-29.9885, 50.005), 2, "East Way"), (at(-29.990, 50.0065), 3, "North Way")] {
        let r = go(&mut m, from, to, Mode::Car).unwrap();
        assert_eq!(r.steps[1].turn, Turn::Ring(exit), "{name}");
        assert_eq!(name_of(&mut m, r.steps[1].name.unwrap()), name);
        assert_eq!(r.steps.len(), 3);
    }
}

#[test]
fn names_and_numbers() {
    let (_, mut m) = map();
    let near = at(-29.995, 50.005);
    let f = find(&mut m, "unas lib", near, 5, |_| true);
    assert_eq!(f.hits[0].record.name, "Tom & Una's Library");
    assert_eq!(f.hits[0].town, "Little Fennel");
    assert_eq!(find(&mut m, "cafe aero", near, 5, |_| true).hits[0].record.name, "Café Ærø");
    assert_eq!(find(&mut m, "pond", near, 5, |_| true).hits[0].record.kind, Kind::Water);
    let f = find(&mut m, "14 mill road", near, 5, |_| true);
    assert_eq!((f.hits.len(), f.hits[0].number), (1, Some((14, true))));
    assert!(distance(f.hits[0].record.at, at(-29.997, 50.00515)) < 6);
    // 17 isn't in the data; there is no odd one to go by either. 16 lies between 14 and 20.
    assert!(find(&mut m, "17 mill road", near, 5, |_| true).hits.is_empty());
    let f = find(&mut m, "16 mill road", near, 5, |_| true);
    assert_eq!(f.hits[0].number, Some((16, false)));
    let mill = find(&mut m, "mill road", near, 5, |k| k == Kind::Street).hits.remove(0).record;
    let meets: Vec<String> = crossings(&mut m, mill.id, mill.at).iter().map(|c| name_of(&mut m, c.name)).collect();
    assert_eq!(meets, ["Church Lane", "Bridge Street"]);
}

#[test]
fn files_that_are_wrong_say_so() {
    for (text, why) in [
        ("", "isn't an OpenStreetMap file"),
        ("<html><body/></html>", "isn't an OpenStreetMap file"),
        ("<osm version='0.6'><node id='1' lat='1' lon='2'/>", "ends too early"),
        ("<osm>\n<node id='1' lat='x' lon='2'/></osm>", "line 2: lat of <node> isn't a number"),
        ("<osm>\n\n<node id='1' lat='1'/></osm>", "line 3: <node> has no lon"),
        ("<osm><node id='1' lat='89' lon='2'/></osm>", "beyond the edge"),
        ("<osm><tag k='a' v='&nope;'/></osm>", "&nope; isn't known"),
        ("<osm><way id='1", "ends in the middle"),
        ("<osm/>", "nothing in this file"),
    ] {
        let e = osm::read(text, "x").err().unwrap_or_default();
        assert!(e.contains(why), "{text}: {e}");
    }
    // Cut anywhere, it is refused or read, never a crash.
    for n in (0..FENNEL.len()).step_by(37) {
        assert!(osm::read(&FENNEL[..n], "x").is_err());
    }
}
