//! Presses keys in the app and keeps pictures: `play MAP|- OUT key key ... shot ...`.
//! Keys are `up`, `down`, `left`, `right`, `enter`, `back`, `f1` to `f4`, `space`;
//! anything else is typed letter by letter. `down:3` presses it three times.

use atlas_core::atlas::Atlas;
use atlas_core::map::Map;
use precursor_appkit_core::keys::Key;

/// A pretend screen, as large as the one on a Precursor. The app asks for its size.
const WIDE: i32 = 336; // lint-allow(hardcoded-screen): no screen to ask here
const HIGH: i32 = 503;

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
            let mut rects = 0;
            app.draw(|_, _| rects += 1);
            if std::env::var_os("RECTS").is_some() {
                println!("{name}: {rects} rectangles");
            }
        }
    }
    println!("{n} pictures, {:?}", app.reads());
}
