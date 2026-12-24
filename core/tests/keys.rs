//! The app as someone uses it, and as someone who sits on the keyboard does.

use atlas_core::atlas::{Action, Atlas, ORLOCK};
use atlas_core::map::{Map, Source};
use atlas_core::maps::{Line, Order, Want, Wish};
use atlas_core::saved::{LoadError, Pin, Saved, MOST_PINS, VERSION};
use atlas_core::shelf::{Card, Kept, PIECE};
use precursor_appkit_core::keys::Key;

/// A pretend screen, as large as the one on a Precursor. The app asks for its size.
const WIDE: i32 = 336; // lint-allow(hardcoded-screen): no screen to ask here
const HIGH: i32 = 503;

struct Dice(u64);
impl Dice {
    fn upto(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n as u64) as usize
    }
}

fn app() -> Atlas {
    let mut a = Atlas::new(WIDE, HIGH, None);
    a.on_key(Key::Enter);
    a.draw(|_, _| {});
    a
}

fn press_all(a: &mut Atlas, keys: &[Key]) {
    for k in keys {
        a.on_key(*k);
    }
}

fn press(a: &mut Atlas, text: &str) {
    for c in text.chars() {
        a.on_key(Key::Char(c));
    }
}

fn key(d: &mut Dice) -> Key {
    match d.upto(24) {
        0..=2 => Key::Enter,
        3 | 4 => Key::Backspace,
        5 | 6 => Key::Up,
        7..=9 => Key::Down,
        10 => Key::Left,
        11 => Key::Right,
        n @ 12..=14 => Key::F(n as u8 - 11),
        15 => Key::Char('+'),
        16 => Key::Char('-'),
        17 => Key::Char(' '),
        18 => Key::Char(['m', 'x', 't', 'c', 'n', 'o', 'b'][d.upto(7)]),
        19 => Key::Char(['é', '€', '😀', '_', '\'', '"', '9'][d.upto(7)]),
        _ => Key::Char((b'a' + d.upto(26) as u8) as char),
    }
}

/// Whatever is pressed: no crash, a picture that is what the glass got, and a save
/// that opens as the same thing.
#[test]
fn any_keys_at_all() {
    let rounds = if cfg!(debug_assertions) { 6 } else { 60 };
    for seed in 0..rounds {
        let mut d = Dice(seed);
        let mut a = Atlas::new(WIDE, HIGH, None);
        let mut glass = vec![false; (WIDE * HIGH) as usize];
        a.clock((d.upto(3) > 0).then(|| 1_798_000_000 + d.upto(1 << 20) as u64));
        if seed % 3 == 1 {
            // To the pages of trips, which chance seldom finds.
            press_all(&mut a, &[Key::Enter, Key::F(1)]);
            press_all(&mut a, &[Key::Down; 8]);
            a.on_key(Key::Enter);
        }
        if seed % 6 == 4 {
            press_all(&mut a, &[Key::Backspace, Key::F(1)]);
            press_all(&mut a, &[Key::Down; 11]);
            press_all(&mut a, &[Key::Enter, Key::Enter]);
        }
        if seed % 3 == 2 {
            let mut s = a.to_saved();
            (s.look, s.greeted) = (d.upto(5) as u8, true);
            a.load(s).unwrap();
        }
        for n in 0..250 {
            if d.upto(4) == 0 {
                let most = [20, 2000][d.upto(2)];
                a.stepped(d.upto(most) as u32);
            }
            if a.on_key(key(&mut d)) == Action::Leave {
                a.repaint();
            }
            if a.order().is_some() || d.upto(30) == 0 {
                a.shelf((d.upto(9) > 0).then(|| (0..d.upto(40)).map(|i| kept(&format!("{i:08x}"), "Some name or other of a map that is long", i as u32 % 4)).collect()));
                let (done, of) = (d.upto(9) as u32, d.upto(9) as u32);
                a.line_news(match d.upto(7) {
                    5 => Line::Walk(["<gpx><trk>", GARDEN][d.upto(2)].into()),
                    6 => Line::Given("n".repeat(d.upto(200))),
                    0 => Line::Working("w".repeat(d.upto(300))),
                    1 => Line::Getting { done, of, left: (of > 3).then_some(of) },
                    2 => Line::Checking { id: format!("{done:08x}"), done: u32::MAX - done, of, left: None },
                    3 => Line::Done("00000001".into(), "A long name of a map ".repeat(d.upto(9))),
                    _ => Line::Failed("Why not. ".repeat(d.upto(60))),
                });
            }
            a.draw(|r, dark| {
                assert!(r.x0 >= 0 && r.y0 >= 0 && r.x1 < WIDE && r.y1 < HIGH && r.x0 <= r.x1 && r.y0 <= r.y1);
                for y in r.y0..=r.y1 {
                    glass[(y * WIDE + r.x0) as usize..=(y * WIDE + r.x1) as usize].fill(dark);
                }
            });
            if n % 25 == 0 {
                let c = a.picture();
                assert!((0..HIGH).all(|y| (0..WIDE).all(|x| c.get(x, y) == glass[(y * WIDE + x) as usize])), "the glass shows something else");
                let saved = a.to_saved();
                let text = serde_json::to_string(&saved).unwrap();
                let mut b = Atlas::new(WIDE, HIGH, None);
                b.load(serde_json::from_str(&text).unwrap()).unwrap();
                assert_eq!(b.to_saved(), saved);
            }
        }
    }
}

#[test]
fn a_way_from_the_first_key_to_the_door() {
    let mut a = app();
    press(&mut a, "lib");
    a.on_key(Key::Enter); // the nearest library
    a.on_key(Key::Enter); // the way there
    a.on_key(Key::Down); // find a name
    a.on_key(Key::Enter);
    press(&mut a, "tansy quay sta");
    a.on_key(Key::Enter);
    let j = a.to_saved().journey.expect("a way");
    assert_eq!((j.from.name.as_str(), j.to.name.as_str()), ("Tansy Quay Station", "Harrowmere Library"));
    a.on_key(Key::Enter); // walk
    let mut corners = 0;
    while a.to_saved().journey.is_some() {
        a.on_key(Key::Enter);
        a.draw(|_, _| {});
        corners += 1;
        assert!(corners < 200, "it never ends");
    }
    assert!(corners > 5);
    // There, and the map knows it.
    let here = a.to_saved().here.unwrap();
    let far = ((here.0 - j.to.at.0) as f64).hypot((here.1 - j.to.at.1) as f64);
    assert!(far < 200.0, "{far} units from the door");
}

/// A Wednesday, twenty past two.
const NOW: u64 = 1_797_984_000 + 14 * 3600 + 20 * 60;

#[test]
fn by_bus_with_a_change_and_back() {
    let mut a = app();
    a.clock(Some(NOW));
    press(&mut a, "marrowick");
    press_all(&mut a, &[Key::Enter, Key::Enter, Key::Down, Key::Enter]);
    press(&mut a, "orlock");
    a.on_key(Key::Enter);
    let way = a.to_saved().journey.expect("a way");
    let mut seen = Vec::new();
    let mut look = |a: &mut Atlas| {
        a.draw(|_, _| {});
        seen.push(a.picture().clone());
        seen.iter().position(|s| *s == seen[seen.len() - 1]).unwrap()
    };
    a.on_key(Key::Char('b'));
    let first = look(&mut a);
    // Later ones, and the same ones back.
    a.on_key(Key::Right);
    let second = look(&mut a);
    a.on_key(Key::Right);
    let third = look(&mut a);
    assert!(first < second && second < third);
    press_all(&mut a, &[Key::Left]);
    assert_eq!(look(&mut a), second);
    a.on_key(Key::Char('n'));
    assert_eq!(look(&mut a), first);
    // Where the bus goes, and back; then the walk to it, which is a way like any other.
    a.on_key(Key::Down);
    let on = look(&mut a);
    a.on_key(Key::Enter);
    assert!(look(&mut a) > on);
    a.on_key(Key::Backspace);
    assert_eq!(look(&mut a), on);
    press_all(&mut a, &[Key::Up, Key::Enter]);
    let walk = a.to_saved().journey.unwrap();
    assert!(walk.from == way.from && walk.to != way.to);
    // The ride is still there, first in the list.
    press_all(&mut a, &[Key::F(1)]);
    press_all(&mut a, &[Key::Down; 11]);
    press_all(&mut a, &[Key::Enter, Key::Enter]);
    assert_eq!(look(&mut a), first);
}

#[test]
fn units_by_country_or_by_choice() {
    let mut a = app();
    a.on_key(Key::F(1));
    press_all(&mut a, &[Key::Down; 10]);
    a.on_key(Key::Enter);
    let units = |a: &Atlas| (a.to_saved().units, a.to_saved().miles, a.to_saved().clock);
    assert_eq!(units(&a), (0, false, 0));
    a.on_key(Key::Right);
    assert_eq!(units(&a), (1, true, 0));
    press_all(&mut a, &[Key::Right, Key::Down, Key::Left]);
    assert_eq!(units(&a), (2, false, 2));
    // Miles from before there was a choice of three stay miles.
    let mut old = a.to_saved();
    (old.units, old.miles) = (0, true);
    let mut b = app();
    b.load(old).unwrap();
    assert_eq!(units(&b), (1, true, 2));
}

#[test]
fn a_pin_and_its_note_stay() {
    let mut a = app();
    a.on_key(Key::Enter);
    a.on_key(Key::Down);
    a.on_key(Key::Down);
    a.on_key(Key::Enter);
    press(&mut a, "Good soup");
    a.on_key(Key::Enter);
    let s = a.to_saved();
    assert_eq!(s.pins.len(), 1);
    assert_eq!(s.pins[0].note, "Good soup");
    let mut b = Atlas::new(WIDE, HIGH, None);
    b.load(serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap()).unwrap();
    assert_eq!(b.to_saved(), s);
    // Two times Backspace in an empty note is no pin at all.
    let mut a = app();
    press_all(&mut a, &[Key::Enter, Key::Down, Key::Down, Key::Enter, Key::Char('x'), Key::Backspace, Key::Backspace]);
    assert!(a.to_saved().pins.is_empty());
}

const SAVES: &[&str] = &[include_str!("saves/0.1.json"), include_str!("saves/0.2.json"), include_str!("saves/0.3.json"), include_str!("saves/0.4.json"), include_str!("saves/0.5.json"), include_str!("saves/0.6.json"), include_str!("saves/0.7.json"), include_str!("saves/0.8.json"), include_str!("saves/0.9.json")];

#[test]
fn old_and_strange_saves() {
    let id = app().to_saved().map;
    // Exactly what each release writes. These files must never change, and must always open.
    for old in SAVES {
    let mut a = Atlas::new(WIDE, HIGH, None);
    a.load(serde_json::from_str(&old.replace("MAP", &id)).unwrap()).unwrap();
    let s = a.to_saved();
    if old.contains("trips") {
        assert_eq!((s.trips.len(), s.trips[1].journey.line.len(), s.plan.len(), s.home), (2, 3, 2, true));
        assert_eq!(s.journey.as_ref().unwrap().stops.len(), 2);
    }
    assert_eq!(s.elsewhere.len(), old.matches("elsewhere").count());
    assert_eq!((s.shift, s.miles, s.mode, s.here, s.pins.len()), (4, true, 1, Some((13000, 17000)), 2));
    assert_eq!(s.look, if old.contains("look") { 3 } else { 0 });
    let j = s.journey.unwrap();
    assert_eq!((j.step, j.along, s.stride, s.no_steps), if old.contains("stride") { (2, 45, 681, true) } else { (2, 0, 0, false) });
    // A map that isn't here now, because its compartment is closed, stays the one that was chosen.
    assert_eq!(s.last, if old.contains("last") { "0badcafe".into() } else { id.clone() });
    // A pin of another map isn't lost.
    assert_eq!(s.pins[1].map, "another");
    }
    // What was kept of the island as it was until 0.4 belongs to the island there is now.
    let mut a = Atlas::new(WIDE, HIGH, None);
    a.load(serde_json::from_str(&SAVES[3].replace("MAP", "f09f5d54").replace("0badcafe", "f09f5d54")).unwrap()).unwrap();
    let s = a.to_saved();
    assert_eq!((&s.map, &s.last, &s.pins[0].map, s.here), (&id, &id, &id, Some((13000, 17000))));
    assert!(s.journey.is_some() && !Atlas::is_other("f09f5d54"));
    // Nothing, a part, too much.
    for text in ["{}", r#"{"version":1}"#, r#"{"version":0,"pins":[{}],"new":[1,2,{"a":null}]}"#] {
        let mut a = Atlas::new(WIDE, HIGH, None);
        a.load(serde_json::from_str(text).unwrap()).unwrap();
        a.draw(|_, _| {});
    }
    // Numbers beyond all sense.
    let mut a = Atlas::new(WIDE, HIGH, None);
    let far = (i32::MAX, i32::MIN);
    let pins = vec![Pin { map: id.clone(), at: far, note: "x".repeat(500) }; MOST_PINS * 2];
    let wild = atlas_core::saved::Journey { from: atlas_core::saved::Place { at: far, name: String::new() }, step: u32::MAX, ..Default::default() };
    a.load(Saved { version: 1, map: id, centre: Some(far), shift: 255, mode: 77, here: Some(far), pins, journey: Some(wild), ..Default::default() }).unwrap();
    let mut d = Dice(5);
    for _ in 0..60 {
        a.on_key(key(&mut d));
        a.draw(|_, _| {});
    }
    // Newer than this app: hands off.
    let mut a = app();
    let before = a.to_saved();
    assert_eq!(a.load(Saved { version: VERSION + 1, ..Default::default() }), Err(LoadError::NewerVersion(VERSION + 1)));
    assert_eq!(a.to_saved(), before);
}

/// The island as a map from before 0.5: without what is near, and when it is open.
fn older() -> Map {
    let mut h = atlas_core::format::Header::read(ORLOCK).unwrap();
    h.sections[10..].fill((0, 0));
    h.corner = None;
    let mut b = h.write();
    b.extend(&ORLOCK[1024..]);
    Map::open(Box::new(b)).unwrap()
}

/// A line along no street at all, with a place on it.
const GARDEN: &str = "<gpx><wpt lat='-0.05' lon='-24.95'><name>Bench</name></wpt><trk><name>Over the lawn</name><trkseg><trkpt lat='-0.05' lon='-24.95'/><trkpt lat='-0.0502' lon='-24.9501'/><trkpt lat='-0.0504' lon='-24.9497'/></trkseg></trk></gpx>";

fn to_trips(a: &mut Atlas) {
    a.on_key(Key::F(1));
    press_all(a, &[Key::Down; 8]);
    a.on_key(Key::Enter);
}

fn add(a: &mut Atlas, name: &str) {
    a.on_key(Key::Char('a'));
    press(a, name);
    a.on_key(Key::Enter);
}

#[test]
fn a_trip_with_stops_kept_and_walked() {
    let mut a = app();
    to_trips(&mut a);
    a.on_key(Key::Enter);
    let empty = see(&mut a);
    // One place is no trip.
    a.on_key(Key::Enter);
    assert!(a.to_saved().journey.is_none());
    for n in ["tansy quay sta", "library", "museum", "market"] {
        add(&mut a, n);
    }
    assert!(see(&mut a) != empty);
    assert_eq!(a.to_saved().plan.len(), 4);
    a.on_key(Key::Char('h'));
    a.on_key(Key::Enter);
    let j = a.to_saved().journey.expect("a way");
    assert_eq!((j.stops.len(), j.from.name.as_str(), j.from.at), (3, "Tansy Quay Station", j.to.at));
    // The order one chooses is never better than the one Atlas finds.
    let best = a.route_length().unwrap();
    for left in 1..4 {
        a.on_key(Key::Char('n'));
        press_all(&mut a, &[Key::Up; 9]);
        press_all(&mut a, &vec![Key::Down; left]);
        a.on_key(if left == 1 { Key::Right } else { Key::Left });
        a.on_key(Key::Enter);
        assert!(a.route_length().unwrap() + best / 100 >= best, "{left}");
    }
    // Kept, found again after a restart, and walked: it halts at each stop.
    a.on_key(Key::Char('s'));
    press_all(&mut a, &vec![Key::Backspace; j.to.name.chars().count()]);
    press(&mut a, "Errands");
    a.on_key(Key::Enter);
    let s = a.to_saved();
    assert_eq!((s.trips.len(), s.trips[0].journey.name.as_str()), (1, "Errands"));
    let mut b = Atlas::new(WIDE, HIGH, None);
    b.load(serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap()).unwrap();
    assert_eq!(b.to_saved(), s);
    to_trips(&mut b);
    press_all(&mut b, &[Key::Down, Key::Down, Key::Enter, Key::Char('c')]);
    assert!(b.to_saved().journey.is_none());
    to_trips(&mut b);
    press_all(&mut b, &[Key::Down, Key::Down, Key::Enter]);
    assert_eq!(b.to_saved().journey.map(|j| (j.name, j.stops.len())), Some(("Errands".into(), 3)));
    b.on_key(Key::Enter);
    let mut n = 0;
    while b.to_saved().journey.is_some() {
        b.on_key(Key::Enter);
        b.draw(|_, _| {});
        n += 1;
        assert!(n < 400, "it never ends");
    }
    assert!(n > 10);
    // And taken away.
    to_trips(&mut b);
    press_all(&mut b, &[Key::Down, Key::Down, Key::Char('d')]);
    assert!(b.to_saved().trips.is_empty());
}

#[test]
fn round_walks_from_the_keys() {
    let mut a = app();
    to_trips(&mut a);
    press_all(&mut a, &[Key::Down, Key::Enter, Key::Right, Key::Left, Key::Left, Key::Enter]);
    let first = a.to_saved().journey.expect("a loop walk");
    assert!(first.from.at == first.to.at && first.round > 0 && !first.stops.is_empty());
    let long = a.route_length().unwrap();
    assert!(long.abs_diff(first.round) * 2 <= first.round, "{long} for {}", first.round);
    a.on_key(Key::Char('n'));
    let second = a.to_saved().journey.unwrap();
    assert!(second.stops != first.stops && second.round == first.round);
}

#[test]
fn a_walk_as_gpx_out_and_in() {
    let mut a = app();
    assert!(a.trip_gpx().is_err() && a.take_gpx("hello").is_err());
    to_trips(&mut a);
    a.on_key(Key::Enter);
    for n in ["tansy quay sta", "museum", "library"] {
        add(&mut a, n);
    }
    a.on_key(Key::Enter);
    let long = a.route_length().unwrap();
    let (_, text) = a.trip_gpx().unwrap();
    let mut b = app();
    b.take_gpx(&text).unwrap();
    // By the streets, not a line over the roofs, with the stop where it was.
    let j = b.to_saved().journey.unwrap();
    assert_eq!(j.from.name, "Tansy Quay Station");
    assert!(j.line.is_empty() && j.stops.iter().filter(|s| !s.name.is_empty()).count() == 1);
    assert!(b.route_length().unwrap().abs_diff(long) * 20 < long);
    // A line that no street follows is shown as it is, and survives a restart.
    b.take_gpx(GARDEN).unwrap();
    let s = b.to_saved();
    assert!(s.journey.as_ref().is_some_and(|j| j.line.len() == 3 && j.name == "Over the lawn"));
    let mut c = Atlas::new(WIDE, HIGH, None);
    c.load(serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap()).unwrap();
    assert_eq!(c.to_saved(), s);
    // Somewhere else in the world, nothing changes.
    let far = GARDEN.replace("-24.9", "12.4");
    assert!(b.take_gpx(&far).is_err());
    assert_eq!(b.to_saved(), s);
    // A map from before says why it can't.
    let mut o = Atlas::new(WIDE, HIGH, Some(older()));
    assert!(o.take_gpx(&text).unwrap_err().contains("0.6"));
}

fn see(a: &mut Atlas) -> Vec<bool> {
    a.draw(|_, _| {});
    let c = a.picture();
    (0..HIGH).flat_map(|y| (0..WIDE).map(move |x| (x, y))).map(|(x, y)| c.get(x, y)).collect()
}

#[test]
fn what_is_near_and_open() {
    let to_list: &[Key] = &[Key::F(1), Key::Down, Key::Enter, Key::Enter];
    // Wednesday 23 December 2026: at noon, and at three in the night.
    let (noon, night) = (1_797_984_000 + 12 * 3600, 1_797_984_000 + 3 * 3600);
    let mut a = app();
    a.clock(Some(noon));
    press_all(&mut a, to_list);
    let day = see(&mut a);
    a.on_key(Key::Char('o'));
    let open = see(&mut a);
    assert!(day != open, "some are closed at noon");
    // Another hour changes what is listed, and N comes back to now.
    press_all(&mut a, &[Key::Left; 9]);
    let three = see(&mut a);
    assert!(three != open);
    a.on_key(Key::Char('n'));
    assert!(see(&mut a) == open);
    // The same hour by the clock shows the same, but for the word before it.
    let mut b = app();
    b.clock(Some(night));
    press_all(&mut b, to_list);
    b.on_key(Key::Char('o'));
    let clock = see(&mut b);
    let below = |v: &[bool]| v[(WIDE * 54) as usize..].to_vec();
    assert!(below(&clock) == below(&three));
    // To one of them, and the way there starts as from anywhere else.
    a.on_key(Key::Enter);
    a.on_key(Key::Enter);
    press(&mut a, "");
    a.on_key(Key::Down);
    a.on_key(Key::Enter);
    press(&mut a, "library");
    a.on_key(Key::Enter);
    assert!(a.to_saved().journey.is_some());
    // Without a clock nothing is said to be open.
    let mut c = app();
    press_all(&mut c, to_list);
    let before = see(&mut c);
    c.on_key(Key::Char('o'));
    let word = see(&mut c);
    c.on_key(Key::Up);
    assert!(word != before && see(&mut c) == before);
}

#[test]
fn an_older_map_says_so() {
    let mut a = Atlas::new(WIDE, HIGH, Some(older()));
    a.on_key(Key::Enter);
    let map = see(&mut a);
    press_all(&mut a, &[Key::F(1), Key::Down, Key::Enter]);
    assert!(see(&mut a) != map, "it says why there is no list");
    a.on_key(Key::Backspace);
    a.on_key(Key::Enter);
    press(&mut a, "cafe");
    a.on_key(Key::Enter);
    a.on_key(Key::Enter);
}

/// A map on storage that stops answering.
struct Broken {
    left: u32,
}

impl Source for Broken {
    fn read(&mut self, at: u32, out: &mut [u8]) -> bool {
        self.left = self.left.saturating_sub(1);
        match ORLOCK.get(at as usize..at as usize + out.len()) {
            Some(b) if self.left > 0 => {
                out.copy_from_slice(b);
                true
            }
            _ => false,
        }
    }

    fn size(&mut self) -> u32 { ORLOCK.len() as u32 }
}

#[test]
fn a_map_that_stops_answering() {
    for left in [2, 3, 5, 9, 17, 40, 90] {
        let Ok(map) = Map::open(Box::new(Broken { left })) else { continue };
        let mut a = Atlas::new(WIDE, HIGH, Some(map));
        let mut d = Dice(left as u64);
        for _ in 0..80 {
            a.on_key(key(&mut d));
            a.draw(|_, _| {});
        }
    }
}

/// Moving the map a step at a time never paints the whole glass light and dark in turns.
#[test]
fn nothing_flashes() {
    let mut a = app();
    let ink = |a: &Atlas| (0..HIGH).map(|y| a.picture().row(y).iter().map(|w| w.count_ones()).sum::<u32>()).sum::<u32>() as i64;
    let mut last = ink(&a);
    let mut d = Dice(3);
    for _ in 0..40 {
        a.on_key([Key::Left, Key::Right, Key::Up, Key::Down][d.upto(4)]);
        a.draw(|_, _| {});
        let now = ink(&a);
        assert!((now - last).abs() < (WIDE * HIGH) as i64 / 4, "{last} dark dots, then {now}");
        last = now;
    }
}

/// Pins and places belong to their own map, and a bad file changes nothing.
#[test]
fn going_to_another_map_and_back() {
    let mut a = app();
    press(&mut a, "lib");
    press_all(&mut a, &[Key::Enter, Key::Backspace, Key::Left]);
    let before = a.to_saved();
    // The same island with another name is another map.
    let mut other = ORLOCK.to_vec();
    let n = other.len();
    other.extend([0; 4]);
    let mut h = atlas_core::format::Header::read(&other).unwrap();
    h.length = other.len() as u32;
    h.id = atlas_core::format::crc32(&other[1024..]);
    other[..1024].copy_from_slice(&h.write());
    for bad in [vec![], b"hello".to_vec(), other[..n / 2].to_vec(), { let mut b = other.clone(); b[n / 2] ^= 1; b }] {
        assert!(Map::whole(bad).is_err());
    }
    a.open_map(Some(Map::whole(other.clone()).unwrap()));
    a.draw(|_, _| {});
    let there = a.to_saved();
    assert_ne!(there.map, before.map);
    assert_eq!(there.elsewhere.len(), 1);
    a.on_key(Key::Right);
    let moved = a.to_saved();
    a.open_map(None);
    assert_eq!(a.to_saved().centre, before.centre);
    // Closed while the island was open: the other one still knows its place.
    let mut b = Atlas::new(WIDE, HIGH, Some(Map::whole(other).unwrap()));
    b.load(a.to_saved()).unwrap();
    assert_eq!(b.to_saved().centre, moved.centre);
    b.open_map(None);
    assert_eq!(b.to_saved().centre, before.centre);
}

fn kept(id: &str, title: &str, have: u32) -> Kept {
    let card = Card { version: 1, id: id.into(), title: title.into(), size: 2 * PIECE + 5, made: 1_798_022_400, hashes: vec![] };
    Kept { whole: have == 3, have, card }
}

#[test]
fn choosing_getting_and_deleting_maps() {
    let mut a = app();
    press(&mut a, "");
    press_all(&mut a, &[Key::F(1), Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Enter]);
    assert_eq!(a.order(), Some(Order::List));
    assert_eq!(a.order(), None);
    a.shelf(Some(vec![kept("0000000a", "Fennel", 3), kept("0000000b", "Half", 1)]));
    // The first is the island, the last is getting one.
    press_all(&mut a, &[Key::Down, Key::Enter]);
    assert_eq!(a.order(), Some(Order::Open(Some("0000000a".into()))));
    assert_eq!(a.to_saved().last, "0000000a");
    // Deleting asks, and Backspace means no.
    press_all(&mut a, &[Key::F(1), Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Enter]);
    a.shelf(Some(vec![kept("0000000a", "Fennel", 3), kept("0000000b", "Half", 1)]));
    a.order();
    press_all(&mut a, &[Key::Down, Key::Char('d'), Key::Backspace]);
    assert_eq!(a.order(), None);
    press_all(&mut a, &[Key::Char('d'), Key::Enter]);
    assert_eq!(a.order(), Some(Order::Remove("0000000a".into())));
    // The island stays; half a map isn't opened but leads to the form.
    press_all(&mut a, &[Key::Up, Key::Up, Key::Char('d')]);
    assert_eq!(a.order(), None);
    press_all(&mut a, &[Key::Down, Key::Down, Key::Enter]);
    assert_eq!(a.order(), None);
        press(&mut a, "192.168.1.20");
    // Enter goes to what is missing, never calls with half of it.
    press_all(&mut a, &[Key::Enter]);
    assert_eq!(a.order(), None);
    press(&mut a, "abcd-efgh jkmn");
    press_all(&mut a, &[Key::Enter]);
    assert_eq!(a.order(), None);
    press(&mut a, "pqrsxxx");
    press_all(&mut a, &[Key::Enter]);
    let plain = Wish { address: "192.168.1.20".into(), code: "ABCD EFGH JKMN PQRS".into(), place: String::new(), quarter_miles: 4, want: Want::Map };
    assert_eq!(a.order(), Some(Order::Get(plain.clone())));
    // It fails; change the place; it works; open it.
    assert!(a.line_news(Line::Failed("No.".into())));
    assert!(!a.line_news(Line::Failed("No.".into())), "the same again is no news");
    press_all(&mut a, &[Key::Backspace]);
    press(&mut a, "1234");
    press_all(&mut a, &[Key::Enter]);
    assert_eq!(a.order(), None);
    press(&mut a, "5");
    press_all(&mut a, &[Key::Down, Key::Backspace]);
    press(&mut a, "2.5");
    press_all(&mut a, &[Key::Enter]);
    assert_eq!(a.order(), Some(Order::Get(Wish { place: "12345".into(), quarter_miles: 10, ..plain })));
    a.line_news(Line::Getting { done: 5, of: 10, left: None });
    // Looking at the map in between doesn't stop it.
    press_all(&mut a, &[Key::F(1), Key::Backspace]);
    assert_eq!(a.order(), None);
    assert!(!a.line_news(Line::Done("0000000c".into(), "New".into())), "not on that page");
    press_all(&mut a, &[Key::F(1), Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Enter]);
    a.shelf(Some(vec![kept("0000000a", "Fennel", 3), kept("0000000b", "Half", 1)]));
    a.order();
    a.line_news(Line::Getting { done: 6, of: 10, left: None });
    press_all(&mut a, &[Key::Down, Key::Down, Key::Down, Key::Enter, Key::Backspace]);
    assert_eq!(a.order(), Some(Order::Stop));
    // The address is remembered, the code isn't.
    let saved = serde_json::to_string(&a.to_saved()).unwrap();
    assert!(saved.contains("192.168.1.20") && !saved.contains("ABCD") && !saved.contains("12345"));
}

/// Each look is another picture of the same place, Backspace takes it back, Enter keeps
/// it, and night is dark on every page.
#[test]
fn four_looks() {
    let ink = |a: &Atlas| (0..HIGH).map(|y| (0..WIDE).filter(|x| a.picture().get(*x, y)).count() as i32).sum::<i32>();
    let looks = |a: &mut Atlas| {
        a.on_key(Key::F(1));
        press_all(a, &[Key::Down; 9]);
        a.on_key(Key::Enter);
    };
    let mut a = app();
    let plain = a.picture().clone();
    looks(&mut a);
    let mut seen = Vec::new();
    for look in 0..4 {
        assert_eq!(a.to_saved().look, look);
        a.draw(|_, _| {});
        assert!(!seen.contains(a.picture()));
        seen.push(a.picture().clone());
        a.on_key(Key::Down);
    }
    // The list has an end, and doesn't go round.
    assert_eq!(a.to_saved().look, 3);
    a.on_key(Key::Backspace);
    a.draw(|_, _| {});
    assert!(a.to_saved().look == 0 && *a.picture() == plain);
    looks(&mut a);
    press_all(&mut a, &[Key::Down, Key::Down, Key::Enter]);
    assert_eq!(a.to_saved().look, 2);
    let all = WIDE * HIGH;
    for keys in [&[][..], &[Key::F(1)], &[Key::F(2)], &[Key::F(3)], &[Key::F(1), Key::Down, Key::Enter]] {
        press_all(&mut a, &[Key::Backspace; 4]);
        press_all(&mut a, keys);
        a.draw(|_, _| {});
        assert!(ink(&a) > all * 7 / 10, "{keys:?} is light: {} of {all}", ink(&a));
    }
    // One that a later release may add.
    let mut s = a.to_saved();
    s.look = 77;
    a.load(s).unwrap();
    assert_eq!(a.to_saved().look, 0);
}
