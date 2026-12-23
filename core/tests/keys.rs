//! The app as someone uses it, and as someone who sits on the keyboard does.

use atlas_core::atlas::{Action, Atlas, ORLOCK};
use atlas_core::map::{Map, Source};
use atlas_core::saved::{LoadError, Pin, Saved, MOST_PINS, VERSION};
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
        18 => Key::Char(['m', 'x', 't', 'c', 'n'][d.upto(5)]),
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
        for n in 0..250 {
            if a.on_key(key(&mut d)) == Action::Leave {
                a.repaint();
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

#[test]
fn old_and_strange_saves() {
    // Exactly what version 1 writes. This text must never change, and must always open.
    let old = r#"{"version":1,"map":"MAP","centre":[13500,17500],"shift":4,"miles":true,"mode":1,"here":[13000,17000],"journey":{"from":{"at":[13000,17000],"name":"where you are"},"to":{"at":[15000,9000],"name":"Somewhere"},"step":2},"pins":[{"map":"MAP","at":[13010,17020],"note":"Good soup"},{"map":"another","at":[1,2],"note":""}],"greeted":true}"#;
    let id = app().to_saved().map;
    let mut a = Atlas::new(WIDE, HIGH, None);
    a.load(serde_json::from_str(&old.replace("MAP", &id)).unwrap()).unwrap();
    let s = a.to_saved();
    assert_eq!((s.shift, s.miles, s.mode, s.here, s.pins.len()), (4, true, 1, Some((13000, 17000)), 2));
    assert_eq!(s.journey.unwrap().step, 2);
    // A pin of another map isn't lost.
    assert_eq!(s.pins[1].map, "another");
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
