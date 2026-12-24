//! Search against a plain look through every name, and names on the map that never touch.

mod common;

use std::collections::BTreeMap;

use atlas_core::atlas::Atlas;
use atlas_core::canvas::{distance, Canvas, Rect};
use atlas_core::draw::Artist;
use atlas_core::format::Kind;
use atlas_core::look::Look;
use atlas_core::map::Map;
use atlas_core::say;
use atlas_core::search::{find, house, nearly, record, words};
use atlas_core::view::View;

/// A pretend screen, as large as the one on a Precursor. The app asks for its size.
const WIDE: i32 = 336; // lint-allow(hardcoded-screen): no screen to ask here

fn typo(d: &mut atlas_bake::names::Dice, w: &str) -> String {
    let mut b = w.as_bytes().to_vec();
    let i = d.upto(b.len());
    match d.upto(4) {
        0 => b[i] = b'a' + d.upto(26) as u8,
        1 => drop(b.remove(i)),
        2 => b.insert(i, b'a' + d.upto(26) as u8),
        _ => b.swap(i, (i + 1).min(w.len() - 1)),
    }
    String::from_utf8(b).unwrap()
}

#[test]
fn search_finds_what_is_there() {
    let big = common::big();
    let mut map = common::open(big.bytes);
    let mut d = common::dice(7);
    let named: Vec<(&str, Kind, (i32, i32))> = big.world.things.iter().filter(|t| !t.name.is_empty()).map(|t| (t.name.as_str(), t.kind, t.at)).collect();
    let mut dictionary: BTreeMap<String, u32> = BTreeMap::new();
    for w in named.iter().flat_map(|n| words(n.0)).chain(big.world.ways.iter().flat_map(|w| words(&w.name))) {
        *dictionary.entry(w).or_default() += 1;
    }
    let (mut pages, mut most, mut asked, mut wrong) = (0, 0, 0, 0);
    for _ in 0..600 {
        // The full name, asked for right beside it, comes first, or its namesake does.
        let &(name, kind, at) = d.pick(&named);
        let before = map.reads.pages;
        let f = find(&mut map, name, at, 8, |_| true);
        let used = map.reads.pages - before;
        (pages, most, asked) = (pages + used, most.max(used), asked + 1);
        assert!(!f.guessed, "{name}");
        assert!(f.hits.iter().any(|h| h.record.name == name && h.record.kind == kind), "{name} isn't in {:?}", f.hits.iter().map(|h| &h.record.name).collect::<Vec<_>>());
        for h in &f.hits {
            let have: Vec<String> = words(&h.record.name).into_iter().chain(words(h.record.kind.name())).collect();
            assert!(words(name).iter().all(|w| have.iter().any(|x| x.starts_with(w.as_str()))), "{name} gave {}", h.record.name);
            assert_eq!(record(&mut map, h.record.id).as_ref(), Some(&h.record));
        }
        // One wrong letter in the longest word.
        let long = words(name).into_iter().max_by_key(|w| w.len()).unwrap();
        if long.len() < 5 {
            continue;
        }
        let bad = typo(&mut d, &long);
        let f = find(&mut map, &bad, at, 8, |_| true);
        let direct = dictionary.keys().any(|w| w.starts_with(&bad));
        assert_eq!(f.guessed, !direct, "{long} as {bad}");
        assert!(!f.hits.is_empty(), "{long} as {bad} found nothing");
        if f.guessed {
            wrong += 1;
            assert!(f.hits.iter().all(|h| words(&h.record.name).iter().chain(&words(h.record.kind.name())).any(|w| nearly(bad.as_bytes(), w.as_bytes()))), "{bad}");
        }
    }
    println!("{asked} names found, {wrong} wrong letters forgiven, {} words; {} page reads on average, {most} at most", dictionary.len(), pages / asked);
}

#[test]
fn nearest_comes_first() {
    let big = common::big();
    let mut map = common::open(big.bytes);
    let mut d = common::dice(8);
    for text in ["lib", "pharm", "cafe", "school", "station"] {
        for _ in 0..40 {
            let near = d.pick(&big.world.things).at;
            let f = find(&mut map, text, near, 6, |k| !k.is_settled());
            // What a look at everything gives.
            let mut all: Vec<i64> = big.world.things.iter().filter(|t| !t.name.is_empty() && !t.kind.is_settled())
                .filter(|t| words(&t.name).iter().chain(&words(t.kind.name())).any(|w| w.starts_with(text))).map(|t| distance(t.at, near)).collect();
            all.extend(big.world.ways.iter().filter(|w| words(&w.name).iter().any(|w| w.starts_with(text))).map(|_| i64::MAX));
            all.sort_unstable();
            let first = f.hits.iter().filter(|h| h.record.kind != Kind::Street).map(|h| distance(h.record.at, near)).min().unwrap();
            // A place in the list is known to 1/256 of the island; the best few are then sorted exactly.
            assert!(first <= all[0] + 1700, "{text}: {first} and {}", all[0]);
        }
    }
}

#[test]
fn house_numbers() {
    let big = common::big();
    let mut map = common::open(big.bytes);
    let mut d = common::dice(9);
    let mut sure = 0;
    for _ in 0..500 {
        let h = d.pick(&big.world.houses);
        let street = &big.world.ways[h.way].name;
        if street.is_empty() {
            continue;
        }
        let f = find(&mut map, &format!("{} {street}", h.number), h.at, 5, |_| true);
        let hit = f.hits.first().unwrap_or_else(|| panic!("{} {street}", h.number));
        assert_eq!(hit.number, Some((h.number, true)));
        assert!(distance(hit.record.at, h.at) < 60 || f.hits.iter().any(|x| distance(x.record.at, h.at) < 60), "{} {street}", h.number);
        sure += 1;
        assert_eq!(house(&mut map, hit.record.id, 99_999), None);
    }
    assert!(sure > 400);
}

/// A thousand views at random, and no two names touch, nor leave the screen.
#[test]
fn names_never_touch() {
    let big = common::big();
    let mut map = common::open(big.bytes);
    let mut d = common::dice(10);
    let (w, h) = (WIDE, 480);
    let (mut artist, mut c) = (Artist::new(w, h), Canvas::new(w, h));
    let (mut names, mut most) = (0, 0);
    for round in 0..1000 {
        let near = d.pick(&big.world.nodes);
        let view = View { centre: (near.0 + d.upto(400) as i32 - 200, near.1 + d.upto(400) as i32 - 200), shift: (round % 10) as u8, w, h };
        let mut placed = Vec::new();
        artist.look = Look::ALL[round / 10 % 4];
        artist.cross = round % 3 == 0;
        artist.way = round % 80 >= 40;
        artist.land(&mut map, &view, &mut c);
        let before = c.clone();
        artist.labels(&mut map, &view, &mut c, &[], Some(&mut placed));
        let boxes: Vec<(usize, Rect)> = placed.iter().enumerate().flat_map(|(i, p)| p.boxes.iter().map(move |b| (i, *b))).collect();
        for (n, (i, a)) in boxes.iter().enumerate() {
            assert!(a.x0 >= 0 && a.y0 >= 0 && a.x1 < w && a.y1 < h, "{} leaves the screen", placed[*i].text);
            for (j, b) in &boxes[n + 1..] {
                assert!(i == j || !a.meets(b), "round {round}: {} touches {}", placed[*i].text, placed[*j].text);
            }
        }
        // What was drawn is where it says it is.
        for y in 0..h {
            for x in 0..w {
                if c.get(x, y) != before.get(x, y) {
                    let rim = !c.get(x, y) as i32;
                    assert!(boxes.iter().any(|b| b.1.grow(rim).has((x, y))), "round {round}: ink at {x}, {y} outside of all names");
                }
            }
        }
        names += placed.len();
        most = most.max(placed.len());
    }
    assert!(names > 8000, "only {names} names");
    println!("{names} names in 1000 views, {most} at most in one");
}

/// However one came to a place, by small steps or large, there and back, the picture is
/// the one that somebody sees who begins there.
#[test]
fn a_moved_picture_is_a_new_one() {
    let big = common::big();
    for mut map in [common::open(big.bytes), common::city()] {
        let mut d = common::dice(12);
        let (w, h) = (WIDE, 460);
        let (mut artist, mut c) = (Artist::new(w, h), Canvas::new(w, h));
        for round in 0..60 {
            let near = if round % 2 == 0 { map.header.start } else { (map.header.min.0 + d.upto((map.header.max.0 - map.header.min.0) as usize) as i32, map.header.min.1 + d.upto((map.header.max.1 - map.header.min.1) as usize) as i32) };
            let shift = (round % 7) as u8;
            let mut view = View { centre: near, shift, w, h };
            artist.look = Look::ALL[round / 7 % 4];
            for step in 0..12 {
                let far = [3, 64, 200, 400][d.upto(4)];
                view.centre.0 += (d.upto(2 * far) as i32 - far as i32) << shift;
                view.centre.1 += (d.upto(2 * far) as i32 - far as i32) << shift;
                let mut placed = [Vec::new(), Vec::new()];
                artist.land(&mut map, &view, &mut c);
                artist.labels(&mut map, &view, &mut c, &[], Some(&mut placed[0]));
                let (mut new, mut fresh) = (Artist::new(w, h), Canvas::new(w, h));
                new.look = artist.look;
                new.land(&mut map, &view, &mut fresh);
                new.labels(&mut map, &view, &mut fresh, &[], Some(&mut placed[1]));
                let other = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).filter(|p| c.get(p.0, p.1) != fresh.get(p.0, p.1)).count();
                assert_eq!(other, 0, "{} round {round} step {step}, zoom {shift}, {:?}", map.header.title, artist.look);
            }
        }
    }
}

/// Every top on the map for hiking says its own height, in metres or feet, and so does
/// the line under the cross. On the other maps no height is written.
#[test]
fn tops_say_their_height() {
    let world = atlas_bake::island::make(&atlas_bake::island::Plan::small());
    let bytes = Box::leak(atlas_bake::build::build(&world).0.into_boxed_slice());
    let mut a = Atlas::new(WIDE, 503, Some(common::open(bytes)));
    let hills: Vec<_> = world.things.iter().filter(|t| t.kind == Kind::Hill).collect();
    let (mut views, mut shown) = (0, 0);
    for look in Look::ALL {
        for miles in [false, true] {
            let said: Vec<String> = hills.iter().map(|t| format!("{} {}", t.name, say::height(t.height.unwrap(), miles)).trim().to_string()).collect();
            for h in &hills {
                for shift in [1, 4, 6] {
                    let mut s = a.to_saved();
                    (s.centre, s.shift, s.miles, s.look, s.greeted) = (Some(h.at), shift, miles, look as u8, true);
                    a.load(s).unwrap();
                    a.draw(|_, _| {});
                    let unit = if miles { " ft" } else { " m" };
                    for p in a.names_shown() {
                        let text = p.text.replace('\u{a0}', " ");
                        if text.strip_suffix(unit).is_some_and(|t| t.ends_with(|c: char| c.is_ascii_digit())) {
                            assert!(look == Look::Hiking && said.contains(&text), "{text} is no top, or this is no map for hiking");
                            shown += 1;
                        }
                    }
                    views += (look == Look::Hiking) as usize;
                }
            }
        }
    }
    assert!(shown > views, "{shown} heights in {views} views");
}

/// Reads that fail, or a file with wrong bytes in it, give less on the screen and nothing worse.
#[test]
fn damage_is_survived() {
    let small = atlas_bake::build::build(&atlas_bake::island::make(&atlas_bake::island::Plan::small())).0;
    let mut d = common::dice(11);
    let (mut artist, mut c) = (Artist::new(WIDE, 480), Canvas::new(WIDE, 480));
    for round in 0..150 {
        let mut bytes = small.clone();
        for _ in 0..1 + d.upto(300) {
            let i = 1024 + d.upto(bytes.len() - 1024);
            bytes[i] = d.upto(256) as u8;
        }
        if round % 5 == 0 {
            bytes.truncate(1024 + d.upto(bytes.len() - 1024));
        }
        let Ok(mut map) = Map::open(Box::new(&*Box::leak(bytes.into_boxed_slice()))) else { continue };
        let at = |d: &mut atlas_bake::names::Dice, m: &Map| (m.header.min.0 + d.upto((m.header.max.0 - m.header.min.0) as usize) as i32, m.header.min.1 + d.upto((m.header.max.1 - m.header.min.1) as usize) as i32);
        artist.forget();
        for shift in 0..10 {
            let view = View { centre: at(&mut d, &map), shift, w: WIDE, h: 480 };
            artist.look = Look::ALL[d.upto(4)];
            artist.land(&mut map, &view, &mut c);
            artist.labels(&mut map, &view, &mut c, &[], None);
        }
        for text in ["harbour", "lib", "14 mill", "xarbour"] {
            find(&mut map, text, (0, 0), 8, |_| true);
        }
        for mode in atlas_core::format::Mode::ALL {
            let (a, b) = (at(&mut d, &map), at(&mut d, &map));
            let mut spot = |p| atlas_core::route::nearest(&mut map, p, 1 << 13, |e| e.open_to(mode, false));
            if let (Some(a), Some(b)) = (spot(a), spot(b)) {
                atlas_core::route::way(&mut map, &a, &b, mode);
            }
        }
    }
}
