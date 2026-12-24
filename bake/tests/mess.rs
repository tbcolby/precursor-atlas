//! What goes wrong in real data, once each, in `fixtures/mess.osm`: names in other
//! letters or none, streets not built yet, private drives, loose ends, broken shapes.

mod common;

use atlas_bake::{build, osm, world::World, Cut};
use atlas_core::canvas::P;
use atlas_core::format::{each_height, part, tile_part, Kind, Mode, Road};
use atlas_core::map::Map;
use atlas_core::route::{crossings, nearest, way, Route, Turn};
use atlas_core::search::{find, name_of};

const MESS: &str = include_str!("../fixtures/mess.osm");

fn map() -> (World, Map) {
    let world = osm::read(MESS, "The Mess").unwrap();
    let bytes = Box::leak(build::build(&world).0.into_boxed_slice());
    (world, common::open(bytes))
}

/// Metres east and south of the top left corner, as the fixture was made.
fn at(x: f64, y: f64) -> P {
    let r = 2.0 * 6_378_137.0;
    let up = |lat: f64| (std::f64::consts::FRAC_PI_4 + lat.to_radians() / 2.0).tan().ln();
    ((r * (x / 71.7e3_f64).to_radians()).round() as i32, (r * (up(50.01) - up(50.01 - y / 111.25e3))).round() as i32)
}

fn go(m: &mut Map, a: P, b: P, mode: Mode) -> Option<Route> {
    let may = |e: &atlas_core::route::Edge| e.open_to(mode, false) || e.open_to(mode, true);
    let (a, b) = (nearest(m, a, 400, may)?, nearest(m, b, 400, may)?);
    way(m, &a, &b, mode)
}

fn told(m: &mut Map, r: &Route) -> Vec<(Turn, String)> { r.steps.iter().map(|s| (s.turn, s.name.map(|n| name_of(m, n)).unwrap_or_default())).collect() }

fn called(w: &World, name: &str) -> usize { w.ways.iter().filter(|x| x.name == name).count() }

#[test]
fn names_we_can_write() {
    let (w, mut m) = map();
    for (name, n) in [("High Street", 4), ("Peace Street", 1), ("K 9", 1), ("B 12 / B 14", 1), ("Twin Road", 1)] {
        assert!(called(&w, name) >= 1 && called(&w, name) <= n, "{name}: {}", called(&w, name));
    }
    assert!(w.ways.iter().all(|x| x.name.chars().all(atlas_core::font::knows)));
    assert!(w.things.iter().any(|t| t.kind == Kind::Cafe && t.name == "Café Lantern"));
    // The house number names the street as the file does.
    assert_eq!(w.houses.len(), 1);
    assert_eq!(w.ways[w.houses[0].way].name, "Peace Street");
    let f = find(&mut m, "7 peace street", at(0.0, 0.0), 5, |_| true);
    assert!(f.hits.first().is_some_and(|f| f.record.name.contains("Peace Street")), "{:?}", f.hits);
}

#[test]
fn what_isnt_there_isnt_shown() {
    let (w, _) = map();
    for name in ["Dream Avenue", "Mud Road", "Ghost Road"] {
        assert_eq!(called(&w, name), 0, "{name}");
    }
    assert!(!w.things.iter().any(|t| t.name == "Gone Bakery"));
}

#[test]
fn a_pavement_is_its_street() {
    let (w, mut m) = map();
    let north: Vec<_> = w.ways.iter().filter(|x| x.beside.is_some()).collect();
    assert_eq!(north.len(), 3, "the crossing of Low Lane too");
    assert!(north.iter().all(|x| x.name == "High Street" && x.town.is_none()));
    // Over two crossings and three pavements: one street, said once.
    let r = go(&mut m, at(120.0, 487.0), at(680.0, 487.0), Mode::Foot).unwrap();
    assert_eq!(told(&mut m, &r), [(Turn::Start(2), "High Street".into()), (Turn::End, "High Street".into())]);
    assert_eq!(r.steps.iter().map(|s| s.length).sum::<u32>(), r.length);
    // From a street, over the crossing: the corner is where the street is left.
    let r = go(&mut m, at(400.0, 300.0), at(680.0, 487.0), Mode::Foot).unwrap();
    assert_eq!(told(&mut m, &r), [(Turn::Start(4), "Low Lane".into()), (Turn::Left, "High Street".into()), (Turn::End, "High Street".into())]);
    // A corner is there once, though the pavement crosses beside it.
    let id = r.steps[0].name.unwrap();
    let c: Vec<String> = crossings(&mut m, id, at(400.0, 300.0)).iter().map(|c| c.name).map(|n| name_of(&mut m, n)).collect();
    assert_eq!(c.iter().filter(|n| *n == "High Street").count(), 1, "{c:?}");
}

#[test]
fn nobody_is_sent_up_a_private_drive() {
    let (w, mut m) = map();
    let drive = w.ways.iter().find(|x| x.road == Road::Service).unwrap();
    assert!(drive.access == 0 && drive.minor);
    for mode in Mode::ALL {
        let r = go(&mut m, at(120.0, 500.0), at(380.0, 615.0), mode).unwrap();
        // To the street it is on, not up to the door.
        assert!(r.line.iter().all(|p| p.1 < at(0.0, 612.0).1) || mode == Mode::Foot, "{mode:?}");
    }
    // Cars only on a fast road.
    let fast = w.ways.iter().find(|x| x.name == "Fast Road").unwrap();
    assert_eq!(fast.access, Mode::Car.bit());
}

#[test]
fn loose_ends_are_tied_or_left_alone() {
    let (w, mut m) = map();
    // Five metres short of the street.
    let r = go(&mut m, at(600.0, 695.0), at(120.0, 500.0), Mode::Foot).expect("the path is joined to the street");
    assert!((6300..7000).contains(&r.length), "{}", r.length);
    // The same corner under two numbers.
    let r = go(&mut m, at(800.0, 500.0), at(1200.0, 350.0), Mode::Car).expect("the same place is the same corner");
    assert!((5200..5800).contains(&r.length), "{}", r.length);
    // A path that leads nowhere: there, but no way starts on it.
    let alone = w.ways.iter().find(|x| x.nodes.iter().all(|&n| w.nodes[n as usize].1 > at(0.0, 980.0).1)).unwrap();
    assert_eq!(alone.access, 0);
    // The square can be walked round.
    assert!(w.ways.iter().any(|x| x.name == "Fair Square" && x.road == Road::Path));
}

fn covered(w: &World, kind: u8, p: P) -> bool {
    let inside = |r: &Vec<P>| {
        (0..r.len()).filter(|&i| {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            (a.1 > p.1) != (b.1 > p.1) && (p.0 as f64) < a.0 as f64 + (p.1 - a.1) as f64 * (b.0 - a.0) as f64 / (b.1 - a.1) as f64
        }).count() % 2 == 1
    };
    w.areas.iter().filter(|a| a.part == kind).any(|a| a.rings.iter().filter(|r| inside(r)).count() % 2 == 1)
}

#[test]
fn broken_shapes_are_mended_or_left_out() {
    let (w, _) = map();
    // The lake goes on to the edge of the map, and only there.
    assert!(covered(&w, part::WATER, at(1400.0, 660.0)) && covered(&w, part::WATER, at(1430.0, 660.0)));
    assert!(!covered(&w, part::WATER, at(1400.0, 500.0)) && !covered(&w, part::WATER, at(100.0, 100.0)) && !covered(&w, part::WATER, at(1400.0, 900.0)));
    // Both halves of the bow tie, and not what is between them.
    assert!(covered(&w, part::WOOD, at(150.0, 975.0)) != covered(&w, part::WOOD, at(110.0, 1000.0)));
    // A gap of five metres in 400, and one that is most of the shape.
    assert!(covered(&w, part::WOOD, at(350.0, 1000.0)));
    assert!(!covered(&w, part::WOOD, at(680.0, 980.0)));
}

/// A wood of 200,000 points with 300 clearings, far larger than the map cut from it.
#[test]
fn a_huge_wood() {
    use std::fmt::Write;
    let (mut nodes, mut ways, mut members) = (String::new(), String::new(), String::new());
    let mut id = 0;
    let mut ring = |x: f64, y: f64, size: f64, n: usize, role: &str| {
        let first = id + 1;
        for k in 0..n {
            id += 1;
            let t = k as f64 / n as f64 * std::f64::consts::TAU;
            let far = size * (1.0 + 0.02 * (t * 400.0).sin());
            writeln!(nodes, "<node id='{id}' lat='{:.7}' lon='{:.7}'/>", y + far * t.sin(), x + far * t.cos()).unwrap();
        }
        // In pieces of 2,000 points, as real ones are.
        let all: Vec<usize> = (first..=id).chain([first]).collect();
        for piece in all.chunks(1999).enumerate().map(|(i, _)| &all[i * 1999..((i + 1) * 1999 + 1).min(all.len())]).filter(|p| p.len() > 1) {
            let w = 1_000_000 + piece[0];
            writeln!(ways, "<way id='{w}'>{}</way>", piece.iter().map(|n| format!("<nd ref='{n}'/>")).collect::<String>()).unwrap();
            write!(members, "<member type='way' ref='{w}' role='{role}'/>").unwrap();
        }
    };
    ring(10.0, 45.0, 1.0, 200_000, "outer");
    for i in 0..300 {
        ring(10.0 + (i % 20) as f64 * 0.01 - 0.095, 45.0 + (i / 20) as f64 * 0.01 - 0.075, 0.002, 60, "inner");
    }
    let text = format!("<osm version='0.6'>{nodes}{ways}<relation id='1'>{members}<tag k='type' v='multipolygon'/><tag k='natural' v='wood'/><tag k='name' v='Great Wood'/></relation></osm>");
    let world = osm::read_from(&mut atlas_bake::xml::Xml::from(&text[..]), "Wood", Some(Cut { lat: 45.0, lon: 10.0, km: 3.0 })).unwrap();
    assert_eq!(world.areas.len(), 1);
    assert!(world.areas[0].rings.len() < 100, "only the clearings in view");
    let (bytes, _) = build::build(&world);
    assert!(bytes.len() < 200_000, "{}", bytes.len());
    let clear = |x: f64, y: f64| {
        let w = world.max.0 as f64 / (2.0 * 3.0 / (111.32 * 45f64.to_radians().cos()));
        ((world.max.0 as f64 / 2.0 + (x - 10.0) * w) as i32, (world.max.1 as f64 / 2.0 - (y - 45.0) * w / 45f64.to_radians().cos()) as i32)
    };
    assert!(!covered(&world, part::WOOD, clear(10.005, 45.005)));
    assert!(covered(&world, part::WOOD, clear(10.0, 45.0)));
}

/// Heights as people write them. What makes no sense is no height, and never a wrong one.
#[test]
fn heights() {
    for (ele, want) in [("412", Some(412)), ("412.6 m", Some(413)), ("412,6", Some(413)), ("1,352 ft", Some(412)), ("1352'", Some(412)), ("-3", Some(-3)), ("", None), ("high", None), ("99999", None), ("400;412", None), ("400-412", None), ("1,352", None)] {
        let text = format!("<osm version='0.6'><node id='1' lat='50' lon='0'/><node id='2' lat='50.01' lon='0.01'/><node id='3' lat='50.005' lon='0.005'><tag k='natural' v='peak'/><tag k='name' v='Old Tor'/><tag k='ele' v=\"{ele}\"/></node><way id='1'><nd ref='1'/><nd ref='2'/><tag k='highway' v='path'/></way></osm>");
        let world = osm::read(&text, "Tor").unwrap();
        let top = world.things.iter().find(|t| t.kind == Kind::Hill).unwrap();
        assert_eq!(top.height, want, "{ele:?}");
        // And it comes out of the file as it went in.
        let mut m = common::open(Box::leak(build::build(&world).0.into_boxed_slice()));
        let (level, mut got) = (m.header.levels[0], Vec::new());
        let min = m.header.min;
        let tile = m.tile(0, (top.at.0 >> level.tile) - (min.0 >> level.tile), (top.at.1 >> level.tile) - (min.1 >> level.tile)).unwrap();
        each_height(tile_part(&tile.bytes, part::HEIGHT), tile.origin, level.q, |p, h| got.push((atlas_core::canvas::distance(p, top.at) < 8, h)));
        assert_eq!(got, want.map(|h| (true, h)).into_iter().collect::<Vec<_>>(), "{ele:?}");
    }
}
