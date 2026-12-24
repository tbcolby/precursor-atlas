//! Several files made into one map: as if they had never been apart.

use atlas_bake::{import, join, Cut};
use atlas_core::format::Mode;
use atlas_core::map::Map;
use atlas_core::route::{nearest, way};

const FENNEL: &str = include_str!("../fixtures/fennel.osm");
const PACKED: &[u8] = include_bytes!("../fixtures/fennel.osm.pbf");

fn value<'a>(s: &'a str, k: &str) -> Option<&'a str> { s.split_once(&format!("{k}=\""))?.1.split('"').next() }

/// Nodes, ways and relations of the village, each as it is written there.
fn things() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut open = false;
    for l in FENNEL.lines() {
        if open {
            let last = out.last_mut().unwrap();
            last.push_str(l);
            open = !l.trim().starts_with("</");
        } else if ["<node", "<way", "<relation"].iter().any(|t| l.trim().starts_with(t)) {
            out.push(l.into());
            open = !l.ends_with("/>");
        }
    }
    out
}

/// What lies between two longitudes, the way extracts are cut: streets that reach out of
/// it are kept whole.
fn between(west: f64, east: f64) -> String {
    let all = things();
    let id = |s: &str| value(s, "id").unwrap().to_string();
    let refs = |s: &str| s.split("ref=\"").skip(1).map(|r| r.split('"').next().unwrap().to_string()).collect::<Vec<_>>();
    let is = |s: &str, t: &str| s.trim().starts_with(t);
    let inside: Vec<String> = all.iter().filter(|t| is(t, "<node") && value(t, "lon").is_some() && (west..east).contains(&value(t, "lon").unwrap().parse::<f64>().unwrap())).map(|t| id(t)).collect();
    let ways: Vec<&String> = all.iter().filter(|t| is(t, "<way") && refs(t).iter().any(|r| inside.contains(r))).collect();
    let more: Vec<String> = ways.iter().flat_map(|w| refs(w)).collect();
    let mut out = format!("<osm version=\"0.6\"><bounds minlat=\"50.000\" minlon=\"{west}\" maxlat=\"50.010\" maxlon=\"{east}\"/>");
    out.extend(all.iter().filter(|t| is(t, "<node") && (inside.contains(&id(t)) || more.contains(&id(t)))).cloned());
    out.extend(ways.iter().map(|w| w.to_string()));
    out.extend(all.iter().filter(|t| is(t, "<relation") && ways.iter().any(|w| refs(t).contains(&id(w)))).cloned());
    out + "</osm>"
}

/// Ways between many places, in every mode, and what they are called.
fn same_ways(a: Vec<u8>, b: Vec<u8>) -> usize {
    let (mut a, mut b) = (Map::whole(a).unwrap(), Map::whole(b).unwrap());
    assert_eq!((a.header.min, a.header.max), (b.header.min, b.header.max));
    let (w, h) = a.header.max;
    let at = |i: i32| (w / 40 + w * (i % 6) / 6, h / 10 + h * (i / 6) / 5);
    let mut found = 0;
    for mode in [Mode::Foot, Mode::Bike, Mode::Car] {
        for i in 0..24 {
            for k in 0..24 {
                let go = |m: &mut Map| {
                    let (from, to) = (nearest(m, at(i), 4000, |e| e.open_to(mode, false))?, nearest(m, at(k), 4000, |e| e.open_to(mode, false))?);
                    let r = way(m, &from, &to, mode)?;
                    Some((r.cost, r.length, r.steps.iter().map(|s| s.name).filter(Option::is_some).count()))
                };
                let (one, other) = (go(&mut a), go(&mut b));
                assert_eq!(one, other, "{mode:?} from {:?} to {:?}", at(i), at(k));
                found += one.is_some() as usize;
            }
        }
    }
    found
}

#[test]
fn halves_make_the_whole() {
    let whole = import(FENNEL.as_bytes(), "Little Fennel", None).unwrap();
    // With a strip in both, and only just touching.
    for (a, b) in [(-29.99, -29.996), (-29.993, -29.993)] {
        let (west, east) = (between(-30.0, a), between(b, -29.98));
        assert!(import(west.as_bytes(), "x", None).unwrap().1.streets < whole.1.streets + 1);
        for turned in [false, true] {
            let (mut one, mut two) = (if turned { east.as_bytes() } else { west.as_bytes() }, if turned { west.as_bytes() } else { east.as_bytes() });
            let (map, s) = join(&mut [("west", &mut one), ("east", &mut two)], "Little Fennel", None).unwrap();
            assert_eq!(s, whole.1);
            assert!(same_ways(map, whole.0.clone()) > 500);
        }
    }
}

#[test]
fn the_same_twice_is_the_same_once() {
    // Plain and packed together, too.
    let once = import(PACKED, "Little Fennel", None).unwrap();
    let (mut a, mut b) = (FENNEL.as_bytes(), PACKED);
    assert!(join(&mut [("a", &mut a), ("b", &mut b)], "Little Fennel", None).unwrap() == once);
    let cut = Some(Cut { lat: 50.005, lon: -29.994, km: 0.3 });
    let (mut a, mut b) = (FENNEL.as_bytes(), PACKED);
    assert!(join(&mut [("a", &mut a), ("b", &mut b)], "x", cut).unwrap() == import(PACKED, "x", cut).unwrap());
}

#[test]
fn says_which_file_is_wrong() {
    let (mut a, mut b) = (FENNEL.as_bytes(), &b"PK\x03\x04 and more"[..]);
    let e = join(&mut [("a.osm", &mut a), ("b.zip", &mut b)], "x", None).unwrap_err();
    assert_eq!(e, "b.zip: This is a zip file. Unpack it first.");
}
