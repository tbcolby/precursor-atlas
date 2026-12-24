//! What is near, against a look at everything; and what a file says about it.

mod common;

use atlas_bake::{build, hours, osm, world::World};
use atlas_core::canvas::distance;
use atlas_core::format::Kind;
use atlas_core::hours::{read, State, WEEK};
use atlas_core::map::Map;
use atlas_core::near::{group, known, nearest, GROUPS, REST};
use atlas_core::search::name_of;

#[test]
fn the_nearest_is_the_nearest() {
    let big = common::big();
    let mut map = common::open(big.bytes);
    let mut d = common::dice(21);
    let (mut asked, mut open, mut pages) = (0, 0, 0);
    for _ in 0..400 {
        let at = d.pick(&big.world.things).at;
        let at = (at.0 + d.upto(4000) as i32 - 2000, at.1 + d.upto(4000) as i32 - 2000);
        let (g, most, now) = (d.upto(GROUPS.len()), 1 + d.upto(40), d.upto(WEEK as usize) as u32);
        let only_open = d.chance(0.5);
        let is_open = |text: &str| hours::read(text).is_some_and(|h| matches!(h.state(now), State::Open(_)));
        let mut all: Vec<_> = big.world.things.iter().filter(|t| group(t.kind) == g && (!only_open || is_open(&t.hours))).map(|t| (distance(at, t.at), t.at)).filter(|f| f.0 <= 30_000).collect();
        all.sort_unstable();
        all.truncate(most);
        map.forget();
        let before = map.reads.pages;
        let found = nearest(&mut map, g, at, 30_000, most, |map, n| !only_open || n.hours.is_some_and(|h| matches!(read(map, h).unwrap().state(now), State::Open(_))));
        pages += map.reads.pages - before;
        assert_eq!(found.iter().map(|n| (n.far, n.at)).collect::<Vec<_>>(), all, "{:?} from {at:?}", GROUPS[g].0);
        for n in &found {
            let t = big.world.things.iter().find(|t| t.at == n.at && t.kind == n.kind).unwrap();
            assert_eq!(n.record.map(|r| name_of(&mut map, r)).unwrap_or_default(), t.name);
            assert_eq!(n.hours.map(|h| read(&mut map, h).unwrap()), hours::read(&t.hours));
        }
        asked += found.len();
        open += if only_open { found.len() } else { 0 };
    }
    println!("{asked} things found, {open} of them open; {} pages read on average", pages / 400);
    assert!(asked > 4000 && open > 500);
    assert!(big.world.things.iter().any(|t| group(t.kind) == REST && !t.hours.is_empty()));
}

/// Shops, taps and toilets as people write them down, all invented.
fn town(list: &[&str]) -> (World, Map) {
    let mut text = String::from("<osm><bounds minlat='50.0' minlon='-30.0' maxlat='50.01' maxlon='-29.98'/>");
    for (i, tags) in list.iter().enumerate() {
        text += &format!("<node id='{}' lat='{:.5}' lon='-29.99'>", i + 1, 50.0005 + i as f64 * 0.0003);
        for t in tags.split('|') {
            let (k, v) = t.split_once('=').unwrap();
            text += &format!("<tag k='{k}' v='{v}'/>");
        }
        text += "</node>";
    }
    let world = osm::read(&(text + "</osm>"), "Shops").unwrap();
    let bytes = Box::leak(build::build(&world).0.into_boxed_slice());
    (world, common::open(bytes))
}

#[test]
fn what_a_file_says() {
    let list = [
        "amenity=drinking_water", "amenity=drinking_water|access=private", "amenity=drinking_water|drinking_water=no", "amenity=fountain", "amenity=fountain|drinking_water=yes", "man_made=water_tap|drinking_water=yes", "man_made=water_tap",
        "natural=spring|name=Cold Well", "natural=spring|drinking_water=yes", "amenity=toilets|opening_hours=24/7", "amenity=toilets|access=customers", "amenity=toilets|access=yes", "amenity=bench", "amenity=atm",
        "shop=supermarket|name=Turnip Hall|opening_hours=Mo-Sa 08:00-20:00", "shop=convenience", "shop=shoes|name=Two Feet|opening_hours=by appointment", "shop=shoes|name=Three Feet", "amenity=pharmacy|disused=yes|name=Gone",
    ];
    let (w, mut m) = town(&list);
    let count = |k: Kind| w.things.iter().filter(|t| t.kind == k).count();
    assert_eq!([Kind::Drinking, Kind::Fountain, Kind::Spring, Kind::Toilets, Kind::Bench, Kind::Cash, Kind::Grocer, Kind::Pharmacy].map(count), [4, 1, 1, 2, 1, 1, 2, 0]);
    assert!(known(&m));
    let from = w.things[0].at;
    let mut all = |g: usize| nearest(&mut m, g, from, 1 << 20, 50, |_, _| true);
    assert_eq!([0, 1, 2, 3, 4, 5, 6, 7, 8].map(|g| all(g).len()), [0, 4, 2, 2, 0, 0, 0, 1, 1]);
    // Of the rest only those that say when they are open.
    let rest = all(REST);
    assert_eq!(rest.len(), 1);
    let h = read(&mut m, rest[0].hours.unwrap()).unwrap();
    assert_eq!((h.text.as_str(), h.state(700)), ("by appointment", State::Unknown));
    // A tap has no name: no record, and it isn't given one.
    assert!(nearest(&mut m, 1, from, 1 << 20, 50, |_, _| true).iter().all(|n| n.record.is_none() && n.hours.is_none()));
}

#[test]
fn none_at_all() {
    let (_, mut m) = town(&["place=village|name=Nowhere"]);
    assert!(known(&m));
    assert!((0..=REST + 3).all(|g| nearest(&mut m, g, (0, 0), i64::MAX, 9, |_, _| true).is_empty()));
}
