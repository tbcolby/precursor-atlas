//! Presses keys in the app and keeps pictures: `play MAP|- OUT key key ... shot ...`.
//! Keys are `up`, `down`, `left`, `right`, `enter`, `back`, `f1` to `f4`, `space`;
//! `~calling`, `~getting` and the like are news from a computer; anything else is
//! typed letter by letter. `down:3` presses it three times.

use atlas_core::atlas::Atlas;
use atlas_core::map::Map;
use atlas_core::maps::{Line, Order};
use atlas_core::shelf::{Card, Kept, PIECE};
use precursor_appkit_core::keys::Key;

/// A pretend screen, as large as the one on a Precursor. The app asks for its size.
const WIDE: i32 = 336; // lint-allow(hardcoded-screen): no screen to ask here
const HIGH: i32 = 503;

/// Maps for the page of maps.
fn shelf() -> Vec<Kept> {
    let map = |id: &str, title: &str, size: u32, have: u32| {
        let card = Card { version: 1, id: id.into(), title: title.into(), size, made: 1_798_022_400, hashes: Vec::new() };
        Kept { whole: have == size.div_ceil(PIECE), have, card }
    };
    vec![map("00000001", "Little Fennel", 21_300, 1), map("00000002", "Great Quern", 4_900_000, 5), map("00000003", "The Long Coast from Harrow to Saint Aldhelm", 18_400_000, 7)]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [map, out, keys @ ..] = &args[..] else {
        eprintln!("play MAP|- OUT key key ... shot ...");
        std::process::exit(2);
    };
    let map = (map != "-").then(|| {
        let bytes: &'static [u8] = Box::leak(std::fs::read(map).expect("can't read the map").into_boxed_slice());
        Map::open(Box::new(bytes)).expect("not a map")
    });
    let mut app = Atlas::new(WIDE, HIGH, map);
    // A Wednesday, 14:20.
    app.clock(std::env::var_os("NOCLOCK").is_none().then_some(1_797_984_000 + 14 * 3600 + 20 * 60));
    app.draw(|_, _| {});
    let mut n = 0;
    for word in keys {
        let (name, times) = word.split_once(':').and_then(|(k, t)| Some((k, t.parse().ok()?))).unwrap_or((word, 1));
        let key = match name {
            "up" => Key::Up,
            "down" => Key::Down,
            "left" => Key::Left,
            "right" => Key::Right,
            "enter" => Key::Enter,
            "back" => Key::Backspace,
            "space" => Key::Char(' '),
            "f1" => Key::F(1),
            "f2" => Key::F(2),
            "f3" => Key::F(3),
            "f4" => Key::F(4),
            "shot" => {
                let c = app.picture();
                let mut b = format!("P5 {} {} 255\n", c.w, c.h).into_bytes();
                b.extend((0..c.h).flat_map(|y| (0..c.w).map(move |x| (x, y))).map(|(x, y)| if c.get(x, y) { 0 } else { 255 }));
                std::fs::write(format!("{out}{n:02}.pgm"), b).expect("can't write the picture");
                n += 1;
                continue;
            }
            // What a computer on the line would bring about.
            "~calling" => {
                app.line_news(Line::Calling);
                app.draw(|_, _| {});
                continue;
            }
            "~working" => {
                app.line_news(Line::Working("Asking OpenStreetMap for the streets around 00000, 1 mile each way.".into()));
                app.draw(|_, _| {});
                continue;
            }
            "~getting" => {
                app.line_news(Line::Getting { done: 3_300_000, of: 5_800_000, left: Some(74) });
                app.draw(|_, _| {});
                continue;
            }
            "~checking" => {
                app.line_news(Line::Checking { id: "00000001".into(), done: 1_300_000, of: 5_800_000, left: Some(74) });
                app.draw(|_, _| {});
                continue;
            }
            "~done" => {
                app.line_news(Line::Done("00000001".into(), "Little Fennel".into()));
                app.draw(|_, _| {});
                continue;
            }
            "~failed" => {
                app.line_news(Line::Failed("That computer is there, but atlas-send isn't running on it.".into()));
                app.draw(|_, _| {});
                continue;
            }
            // "~200" is so many steps.
            text if text.starts_with('~') => {
                app.stepped(text[1..].parse().expect("not a number of steps"));
                app.draw(|_, _| {});
                continue;
            }
            text => {
                for c in text.chars() {
                    app.on_key(Key::Char(c));
                    app.draw(|_, _| {});
                }
                continue;
            }
        };
        for _ in 0..times {
            app.on_key(key);
            if app.order() == Some(Order::List) {
                app.shelf(Some(shelf()));
            }
            let mut rects = 0;
            app.draw(|_, _| rects += 1);
            if std::env::var_os("RECTS").is_some() {
                println!("{name}: {rects} rectangles");
            }
        }
    }
    println!("{n} pictures, {:?}", app.reads());
}
