//! How much is read from storage while someone looks around a dense town.

mod common;

use atlas_core::atlas::Atlas;
use atlas_core::format::{part, tile_part};
use atlas_core::map::Map;
use precursor_appkit_core::keys::Key;

/// A pretend screen, as large as the one on a Precursor. The app asks for its size.
const WIDE: i32 = 336; // lint-allow(hardcoded-screen): no screen to ask here
const HIGH: i32 = 503;

fn dense() -> Map {
    match std::env::var("ATLAS_MAP") {
        // A map of a real place, by hand.
        Ok(path) => common::open(Box::leak(std::fs::read(path).unwrap().into_boxed_slice())),
        Err(_) => common::city(),
    }
}

/// What the tiles in the middle of town are made of.
#[test]
fn what_tiles_hold() {
    let mut m = dense();
    let at = m.header.start;
    for l in 0..m.header.levels.len() as u8 {
        let level = m.header.levels[l as usize];
        let (c, r) = ((at.0 >> level.tile) - (m.header.min.0 >> level.tile), (at.1 >> level.tile) - (m.header.min.1 >> level.tile));
        let (mut sums, mut all, mut n) = ([0usize; 13], 0, 0);
        for (dc, dr) in (-1..2).flat_map(|r| (-1..2).map(move |c| (c, r))) {
            let Some(t) = m.tile(l, c + dc, r + dr) else { continue };
            (0..13).for_each(|p| sums[p as usize] += tile_part(&t.bytes, p).len());
            all += t.bytes.len();
            n += 1;
        }
        println!("level {l} (zoom {} to {}): {n} tiles, {all} bytes; buildings {}, roads {}, names {}, points {}, water {}, park {}, town {}", level.lo, level.hi, sums[part::BUILDING as usize], sums[part::ROAD as usize], sums[0], sums[10], sums[1], sums[3], sums[5]);
    }
}

#[test]
fn a_walk_around() {
    let mut a = Atlas::new(WIDE, HIGH, Some(dense()));
    a.on_key(Key::Enter);
    let mut go = |what: &str, keys: &[Key]| {
        let before = a.reads();
        for k in keys {
            a.on_key(*k);
            a.draw(|_, _| {});
        }
        let r = a.reads();
        println!("{what:32} {:5} KB, {} tiles, {} pages for {} pictures", (r.bytes - before.bytes) / 1024, r.tiles - before.tiles, r.pages - before.pages, keys.len());
        r.bytes - before.bytes
    };
    let around = [Key::Right, Key::Down, Key::Left, Key::Left, Key::Up, Key::Up, Key::Right, Key::Down];
    let mut all = go("the first picture", &[Key::Char(' ')]);
    go("small steps off", &[Key::Char(' ')]);
    for zoom in ["at the start", "one further", "two further", "three further"] {
        all += go(zoom, &around);
        all += go("  out", &[Key::Char('-')]);
    }
    for _ in 0..6 {
        go("in", &[Key::Char('+')]);
    }
    all += go("from close by", &around);
    println!("all: {} KB", all / 1024);
    // It was 7,475 KB in 0.7, and is 1,331 now.
    if std::env::var_os("ATLAS_MAP").is_none() {
        assert!(all < 2000 * 1024, "{} KB", all / 1024);
    }
}
