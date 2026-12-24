//! Large letters: on no page do two texts touch, or leave the screen. In a file of its own,
//! for the size of the letters holds for the whole program.

use atlas_core::atlas::Atlas;
use atlas_core::maps::Line;
use atlas_core::shelf::{Card, Kept, PIECE};
use precursor_appkit_core::keys::Key;

const HIGH: i32 = 503;
const WIDE: i32 = 336; // lint-allow(hardcoded-screen): no screen to ask here

fn page(a: &mut Atlas, name: &str, bad: &mut Vec<String>) {
    let all = a.texts();
    assert!(!all.is_empty(), "{name}: nothing on it");
    for (i, (r, t)) in all.iter().enumerate() {
        if r.x0 < 0 || r.y0 < 0 || r.x1 >= WIDE || r.y1 >= HIGH {
            bad.push(format!("{name}: \"{t}\" leaves the page: {r:?}"));
        }
        if t.ends_with("...") && !["board", "ride", "trip", "maps, some"].iter().any(|n| name.starts_with(n)) {
            bad.push(format!("{name}: \"{t}\" is cut"));
        }
        for (o, u) in &all[i + 1..] {
            if r.meets(o) && !t.trim().is_empty() && !u.trim().is_empty() {
                bad.push(format!("{name}: \"{t}\" {r:?} touches \"{u}\" {o:?}"));
            }
        }
    }
}

fn keys(a: &mut Atlas, all: &str) {
    for k in all.split(' ').filter(|k| !k.is_empty()) {
        let (k, n) = k.split_once('*').map_or((k, 1), |(k, n)| (k, n.parse().unwrap()));
        if k == "f1" {
            // Off a page where one types.
            (0..12).for_each(|_| { a.on_key(Key::Backspace); });
        }
        for _ in 0..n {
            a.on_key(match k {
                "up" => Key::Up,
                "down" => Key::Down,
                "left" => Key::Left,
                "right" => Key::Right,
                "enter" => Key::Enter,
                "back" => Key::Backspace,
                "f1" => Key::F(1),
                "f2" => Key::F(2),
                "f3" => Key::F(3),
                k => Key::Char(k.chars().next().unwrap()),
            });
        }
    }
}

fn all_pages(big: bool, miles: u8) -> Vec<String> {
    let mut bad = Vec::new();
    let mut a = Atlas::new(WIDE, HIGH, None);
    a.clock(Some(1_798_030_800));
    page(&mut a, "welcome", &mut bad);
    let mut s = a.to_saved();
    (s.big, s.greeted, s.units, s.clock) = (big, true, miles, miles);
    a.load(s).unwrap();
    // From the map to each page, and what it is called.
    let road = [
        ("map", ""), ("card", "enter"), ("card, more", "down*3"), ("menu", "f1"), ("find, empty", "f2"), ("find", "l i b"), ("nothing", "q q x z q"), ("one found", "back*5 m a r s h"),
        ("kinds", "f1 down enter"), ("near", "down*2 enter"), ("open only", "o right*3"), ("near, on the map", "enter"), ("its card", "enter"), ("hours", "down*4 enter"),
        ("where am I", "f1 down*3 enter"), ("streets", "enter m i l l"), ("cross", "enter"), ("maps", "f1 down*7 enter"), ("form", "down enter"), ("settings", "f1 down*10 enter"), ("settings 2", "down*2"), ("settings 3", "down"),
        ("looks", "f1 down*9 enter"), ("pins, none", "f1 down*4 enter"), ("note", "back enter down*2 enter n i c e"), ("pins", "enter f1 down*4 enter"), ("measure", "f1 down*5 enter enter right*3 enter down*2 enter"),
        ("trips", "f1 down*8 enter"), ("plan, empty", "enter"), ("plan", "a l i b enter a m a r enter a h a r enter"), ("trip", "enter"), ("walking", "enter"), ("walking 2", "enter"), ("walking 3", "enter"), ("moved", "up*3"), ("turns", "t"), ("turns 2", "right"), ("name", "back s"), ("kept", "n i c e enter f1 down*8 enter"),
        ("lost", "f3 enter f3"), ("loop", "f1 down*8 enter down enter"), ("loop walk", "enter"), ("buses", "f1 down*11 enter"), ("board", "down enter"), ("board later", "right*3"), ("trail", "enter"), ("way", "f1 f3"), ("ride", "b"), ("ride, sel", "down*2"), ("gpx", "back g"),
        ("about", "f1 down*13 enter"),
    ];
    for (name, path) in road {
        keys(&mut a, path);
        page(&mut a, name, &mut bad);
    }
    for n in 0..9 {
        keys(&mut a, "f1 down*12 enter");
        keys(&mut a, &format!("down*{n}"));
        page(&mut a, &format!("help {n}"), &mut bad);
    }
    let kept = |i: u32, have| Kept { card: Card { version: 1, id: format!("{i:08x}"), title: ["Little Fennel 00000", "A town with quite a long name in it"][i as usize % 2].into(), size: 2 * PIECE + 5, made: 1_798_022_400, hashes: vec!["0".repeat(64); 3] }, whole: have == 3, have };
    keys(&mut a, "f1 down*7 enter");
    a.shelf(Some((0..6).map(|i| kept(i, i % 4)).collect()));
    page(&mut a, "maps, some", &mut bad);
    keys(&mut a, "down d");
    page(&mut a, "delete", &mut bad);
    keys(&mut a, "back up*9 down*7 enter 1 2 7 . 0 . 0 . 1 enter 7*16 down 0*5 enter");
    for (name, l) in [
        ("calling", Line::Calling),
        ("working", Line::Working("Asking OpenStreetMap for the streets around 00000, 1 mile each way.".into())),
        ("getting", Line::Getting { done: 3_300_000, of: 5_800_000, left: Some(74) }),
        ("checking", Line::Checking { id: "00000001".into(), done: 1_300_000, of: 5_800_000, left: Some(74) }),
        ("given", Line::Given("a-walk-with-a-long-name-of-its-own.gpx".into())),
        ("failed", Line::Failed("Nothing was heard from your computer for a minute. Is it awake, and on the same network? What came so far is kept.".into())),
        ("done", Line::Done("00000001".into(), "A town with quite a long name in it".into())),
    ] {
        a.line_news(l);
        page(&mut a, name, &mut bad);
    }
    bad
}

/// The size of the letters is one for the whole program, so this can't go in turns with
/// the other tests: the save of 0.10 has them large.
fn a_save_with_large_letters() {
    let mut a = Atlas::new(WIDE, HIGH, None);
    let id = a.to_saved().map;
    a.load(serde_json::from_str(&include_str!("saves/0.10.json").replace("MAP", &id)).unwrap()).unwrap();
    let s = a.to_saved();
    assert!(s.big && s.pins.len() == 2 && s.trips.len() == 2 && s.stride == 681 && s.journey.is_some_and(|j| j.step == 2 && j.along == 45));
    let small: atlas_core::saved::Saved = serde_json::from_str(include_str!("saves/0.9.json")).unwrap();
    a.load(small).unwrap();
    assert!(!a.to_saved().big);
}

#[test]
fn no_text_touches_another() {
    a_save_with_large_letters();
    let mut bad = Vec::new();
    for (big, miles) in [(false, 1), (false, 2), (true, 1), (true, 2)] {
        bad.extend(all_pages(big, miles).into_iter().map(|b| format!("{} {b}", ["small", "large"][big as usize])));
    }
    bad.dedup();
    assert!(bad.is_empty(), "{} things:\n{}", bad.len(), bad.join("\n"));
}
