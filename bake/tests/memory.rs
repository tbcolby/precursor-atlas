//! How much memory the whole app takes on the big island, at the worst moment.

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use atlas_core::format::Header;
use atlas_core::atlas::Atlas;
use precursor_appkit_core::keys::Key;

/// A pretend screen, as large as the one on a Precursor. The app asks for its size.
const WIDE: i32 = 336; // lint-allow(hardcoded-screen): no screen to ask here
const HIGH: i32 = 503;

struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        MOST.fetch_max(NOW.fetch_add(l.size(), SeqCst) + l.size(), SeqCst);
        System.alloc(l)
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), SeqCst);
        System.dealloc(p, l)
    }
}

#[global_allocator]
static A: Counting = Counting;

/// A city's timetable: 1,200 stops and more than 100,000 times. One test, for memory is
/// counted for all of the program.
fn buses(limit: usize) {
    let map = common::city_bytes();
    let t = atlas_bake::gtfs::read(&mut common::feed::feed(&map, 5, 1200, 40), &atlas_core::format::Header::read(&map).unwrap()).unwrap();
    let (map, added) = atlas_bake::times::add(map, &t).unwrap();
    drop(t);
    println!("{added:?}");
    let map: &'static [u8] = Box::leak(map.into_boxed_slice());
    let base = NOW.load(SeqCst);
    let mut a = Atlas::new(WIDE, HIGH, Some(common::open(map)));
    a.clock(Some(1_797_984_000 + 14 * 3600));
    let go = |a: &mut Atlas, what: &str, keys: &[Key], most_read: u32| {
        MOST.store(NOW.load(SeqCst), SeqCst);
        let before = a.reads();
        for k in keys {
            a.on_key(*k);
            a.draw(|_, _| {});
        }
        let (used, r) = (MOST.load(SeqCst) - base, a.reads());
        let read = (r.bytes - before.bytes) / 1024;
        println!("{what:28} {:4} KB at most, {read} KB read", used / 1024);
        assert!(used < limit && read < most_read, "{what}: {used} bytes, {read} KB read");
    };
    go(&mut a, "a town with buses", &[Key::Enter], 200);
    go(&mut a, "the stops", &[vec![Key::F(1)], vec![Key::Down; 11], vec![Key::Enter]].concat(), 200);
    go(&mut a, "what leaves next", &[Key::Enter], 100);
    go(&mut a, "an hour later", &[Key::Right], 100);
    go(&mut a, "one of them", &[Key::Enter, Key::Backspace, Key::Backspace, Key::Backspace], 300);
    // From one corner of the town to the other.
    let mut s = a.to_saved();
    let h = Header::read(map).unwrap();
    let part = |n: i32| (h.min.0 + (h.max.0 - h.min.0) / 8 * n, h.min.1 + (h.max.1 - h.min.1) / 8 * n);
    let place = |at, name: &str| atlas_core::saved::Place { at, name: name.into() };
    s.journey = Some(atlas_core::saved::Journey { from: place(part(1), "here"), to: place(part(7), "there"), ..Default::default() });
    a.load(s).unwrap();
    go(&mut a, "the way on foot", &[Key::F(3)], 2000);
    let foot = a.picture().clone();
    go(&mut a, "by bus", &[Key::Char('b')], 2500);
    assert!(*a.picture() != foot);
    go(&mut a, "the one after", &[Key::Right], 2500);
}

#[test]
fn under_300_kb() {
    let big = common::big();
    let map = common::open(big.bytes);
    // The two named streets that are furthest apart, among a few hundred.
    let named: Vec<_> = big.world.houses.iter().step_by(97).map(|h| (h.number, &big.world.ways[h.way].name, h.at)).filter(|h| !h.1.is_empty()).collect();
    let low = named.iter().min_by_key(|h| h.2 .0 as i64 + h.2 .1 as i64).unwrap();
    let high = named.iter().max_by_key(|h| h.2 .0 as i64 + h.2 .1 as i64).unwrap();
    let base = NOW.load(SeqCst);
    let mut worst = (0, String::new());
    let mut a = Atlas::new(WIDE, HIGH, Some(map));
    a.clock(Some(1_797_984_000 + 14 * 3600));
    let mut go = |a: &mut Atlas, what: &str, keys: &[Key]| {
        MOST.store(NOW.load(SeqCst), SeqCst);
        let before = a.reads();
        for k in keys {
            a.on_key(*k);
            a.draw(|_, _| {});
        }
        let used = MOST.load(SeqCst) - base;
        let r = a.reads();
        println!("{what:28} {:4} KB at most, {:3} KB kept, {} tiles, {} pages, {} KB read", used / 1024, (NOW.load(SeqCst) - base) / 1024, r.tiles - before.tiles, r.pages - before.pages, (r.bytes - before.bytes) / 1024);
        if used > worst.0 {
            worst = (used, what.into());
        }
    };
    let text = |s: String| -> Vec<Key> { s.chars().map(Key::Char).collect() };
    go(&mut a, "opening", &[Key::Enter]);
    go(&mut a, "ten steps of panning", &[Key::Right; 10]);
    for z in 0..10 {
        go(&mut a, &format!("zoom {z}, there and back"), &[Key::Char('-'), Key::Left, Key::Down, Key::Right]);
    }
    for look in 1..4 {
        let mut s = a.to_saved();
        s.look = look;
        a.load(s).unwrap();
        go(&mut a, &format!("look {look}, in and out"), &[[Key::Char('+'); 10], [Key::Char('-'); 10]].concat());
    }
    let mut s = a.to_saved();
    s.look = 0;
    a.load(s).unwrap();
    go(&mut a, "nearest", &[Key::Char('+'); 10]);
    go(&mut a, "typing a name", &text("saint".into()));
    go(&mut a, "a wrong letter", &text("x".into()));
    go(&mut a, "two common words", &[vec![Key::F(2)], text("s l".into())].concat());
    go(&mut a, "one end of the island", &[vec![Key::F(2)], text(format!("{} {}", low.0, low.1)), vec![Key::Enter]].concat());
    // Whichever of the same name comes first: say where it starts by its place.
    go(&mut a, "a way from here", &[Key::Down, Key::Enter]);
    go(&mut a, "the other end", &text(format!("{} {}", high.0, high.1)));
    let mut far = 0;
    // Of streets with one name, the one that is furthest from here.
    go(&mut a, "down the list", &[Key::Down; 12]);
    go(&mut a, "the way across", &[Key::Enter]);
    if let Some(j) = a.to_saved().journey {
        far = atlas_core::canvas::distance(j.from.at, j.to.at);
    }
    go(&mut a, "all the turns", &[Key::Char('t'), Key::Down, Key::Right, Key::Right]);
    go(&mut a, "walking", &[Key::Enter, Key::Enter, Key::Enter, Key::Enter]);
    go(&mut a, "what is near", &[Key::F(1), Key::Down, Key::Enter]);
    go(&mut a, "something to eat", &[Key::Enter, Key::Right, Key::Right, Key::Char('o')]);
    go(&mut a, "one of them", &[Key::Down, Key::Enter]);
    let trips = [vec![Key::F(1)], vec![Key::Down; 8], vec![Key::Enter]].concat();
    go(&mut a, "trips", &[trips.clone(), vec![Key::Down, Key::Enter]].concat());
    go(&mut a, "a round walk of 20 km", &[vec![Key::Right; 40], vec![Key::Enter]].concat());
    go(&mut a, "another", &[Key::Char('n')]);
    go(&mut a, "ten stops", &[trips, vec![Key::Enter]].concat());
    for h in named.iter().step_by(named.len() / 11).take(10) {
        go(&mut a, "one more", &[vec![Key::Char('a')], text(format!("{} {}", h.0, h.1)), vec![Key::Enter]].concat());
    }
    go(&mut a, "in the best order", &[Key::Enter]);
    assert!(a.to_saved().journey.is_some_and(|j| j.stops.len() > 6));
    println!("the way was {} km as the crow flies; the most was {} KB, for {}", far / 2000, worst.0 / 1024, worst.1);
    assert!(far > 20_000, "not much of a way: {far}");
    assert!(worst.0 < 300 * 1024, "{} bytes for {}", worst.0, worst.1);
    drop(a);
    buses(300 * 1024);
}
