//! Draws a view of a map to a picture: `peek FILE OUT.pgm X Y SHIFT [W H]`. For looking at, and for the tests' eyes.

use atlas_core::{canvas::Canvas, draw::Artist, map::Map, view::View};

/// A pretend screen, as large as the one on a Precursor. The app asks for its size.
const WIDE: i32 = 336; // lint-allow(hardcoded-screen): no screen to ask here

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let bytes: &'static [u8] = Box::leak(std::fs::read(&a[0]).expect("no such map").into_boxed_slice());
    let mut map = Map::open(Box::new(bytes)).expect("not a map");
    let n = |i: usize, or: i32| a.get(i).and_then(|v| v.parse().ok()).unwrap_or(or);
    let (w, h) = (n(5, WIDE), n(6, 480));
    let view = View { centre: (n(2, map.header.start.0), n(3, map.header.start.1)), shift: n(4, 3) as u8, w, h };
    let mut c = Canvas::new(w, h);
    let mut artist = Artist::new(w, h);
    artist.land(&mut map, &view, &mut c);
    artist.labels(&mut map, &view, &mut c, &[], None);
    let mut out = format!("P5 {w} {h} 255\n").into_bytes();
    out.extend((0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| if c.get(x, y) { 0u8 } else { 255 }));
    std::fs::write(&a[1], out).expect("couldn't write");
    println!("{:?}", map.reads);
}
