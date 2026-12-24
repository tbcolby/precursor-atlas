//! Both ends over a real socket on this computer, with everything that goes wrong.

use std::io::{Cursor, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;

use atlas_core::atlas::ORLOCK;
use atlas_core::format::{crc32, Header, HEADER};
use atlas_core::map::{Map, Source};
use atlas_core::shelf::{self, Card, Loose, Pieces, Shelf, PIECE};
use atlas_link::fetch::{ask, call, connect, fetch, Step, Trouble};
use atlas_link::serve::{serve, Desk};
use atlas_link::wire::{Code, LinkError};
use atlas_link::{card, Answer, Ask};

/// The island with a lot of noughts after it: three pieces.
fn large() -> Vec<u8> {
    let mut b = ORLOCK.to_vec();
    b.extend((0..2 * PIECE + 1234 - b.len() as u32).map(|i| (i * 7 + i / 251) as u8));
    let mut h = Header::read(&b).unwrap();
    h.length = b.len() as u32;
    h.id = crc32(&b[HEADER..]);
    b[..HEADER].copy_from_slice(&h.write());
    b
}

fn code(n: u8) -> Code { Code::new(core::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(n))) }

struct One {
    map: Vec<u8>,
    /// Bytes handed out.
    given: Arc<std::sync::atomic::AtomicUsize>,
}

impl Desk for One {
    fn look(&mut self) -> Answer { Answer::Ready(card(&self.map, 1_798_000_000).unwrap()) }

    fn part(&mut self, id: &str, at: u32, len: u32) -> Option<Vec<u8>> {
        let c = card(&self.map, 0).unwrap();
        self.given.fetch_add(len as usize, SeqCst);
        (id == c.id).then(|| self.map.get(at as usize..at as usize + len as usize).map(<[u8]>::to_vec))?
    }

    fn make(&mut self, place: &str, q: u32) -> Answer { Answer::Working(format!("{place} {q}")) }
}

struct Running {
    address: String,
    given: Arc<std::sync::atomic::AtomicUsize>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
        self.thread.take().map(|t| t.join());
    }
}

fn run(map: Vec<u8>) -> Running {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = door.local_addr().unwrap().to_string();
    let (given, stop) = (Arc::default(), Arc::new(AtomicBool::new(false)));
    let (g, s) = (Arc::clone(&given), stop.clone());
    let thread = std::thread::spawn(move || {
        let seed = std::cell::Cell::new(1);
        let random = || {
            seed.set(seed.get() + 1);
            [seed.get(); 32]
        };
        serve(&door, &code(1), random, &mut One { map, given: g }, &s, &mut |_| {}).unwrap();
    });
    Running { address, given, stop, thread: Some(thread) }
}

fn on(_: Step) -> bool { true }

#[test]
fn a_map_comes_over_whole() {
    let map = large();
    let r = run(map.clone());
    let mut talk = call(connect(&r.address).unwrap(), &code(1), [9; 32]).unwrap();
    let Answer::Ready(c) = ask(&mut talk, &Ask::Look).unwrap() else { panic!() };
    assert_eq!((c.pieces(), c.title.as_str()), (3, "Isle of Orlock"));
    let mut shelf = Loose::default();
    let mut steps = Vec::new();
    fetch(&mut talk, &c, &mut shelf, &mut |s| {
        steps.push(s);
        true
    }).unwrap();
    assert!(steps.contains(&Step::Getting { done: c.size, of: c.size }) && steps.iter().any(|s| matches!(s, Step::Checking { .. })));
    let list = shelf::list(&mut shelf).unwrap();
    assert_eq!((list.len(), list[0].whole, list[0].have), (1, true, 3));
    // Read across the pieces it is what was sent.
    let mut p = Pieces::open(shelf.clone(), &c.id).unwrap();
    let mut b = vec![0; 9000];
    for at in [0, PIECE - 4500, 2 * PIECE - 8000, c.size - 9000] {
        assert!(p.read(at, &mut b));
        assert_eq!(b, map[at as usize..at as usize + 9000]);
    }
    assert!(!p.read(c.size - 8999, &mut b) && !p.read(u32::MAX, &mut b));
    assert_eq!(Map::open(Box::new(p)).unwrap().header.title, "Isle of Orlock");
    // Again: nothing to do.
    let before = r.given.load(SeqCst);
    fetch(&mut talk, &c, &mut shelf, &mut on).unwrap();
    assert_eq!(r.given.load(SeqCst), before);
    assert_eq!(ask(&mut talk, &Ask::Make { place: "12345".into(), quarter_miles: 4 }).unwrap(), Answer::Working("12345 4".into()));
    assert!(shelf::remove(&mut shelf, &c.id));
    assert!(shelf.all.borrow().is_empty());
}

/// A line that breaks after so many bytes have come in.
struct Thin<S>(S, usize);
impl<S: Read> Read for Thin<S> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        if self.1 == 0 {
            return Err(std::io::ErrorKind::ConnectionReset.into());
        }
        let n = b.len().min(self.1);
        let n = self.0.read(&mut b[..n])?;
        self.1 -= n;
        Ok(n)
    }
}
impl<S: Write> Write for Thin<S> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { self.0.write(b) }
    fn flush(&mut self) -> std::io::Result<()> { self.0.flush() }
}

#[test]
fn after_a_break_it_goes_on() {
    let map = large();
    let c = card(&map, 0).unwrap();
    let r = run(map);
    let mut shelf = Loose::default();
    let mut breaks = 0;
    for n in 0.. {
        let mut talk = call(Thin(connect(&r.address).unwrap(), 1_300_000), &code(1), [n; 32]).unwrap();
        match fetch(&mut talk, &c, &mut shelf, &mut on) {
            Ok(()) => break,
            Err(e) => {
                assert!(e.passes(), "{e:?}");
                breaks += 1;
                let k = &shelf::list(&mut shelf).unwrap()[0];
                assert!(!k.whole && k.have > n as u32);
                assert!(Pieces::open(shelf.clone(), &c.id).is_none_or(|p| !p.checked && k.have == 3), "half a map is never opened");
            }
        }
        assert!(breaks < 5);
    }
    assert_eq!(breaks, 1);
    // What had come wasn't asked for again, but for the piece it broke in.
    assert!(r.given.load(SeqCst) < c.size as usize + PIECE as usize);
    // Stopped by hand: the same.
    shelf::remove(&mut shelf, &c.id);
    let mut talk = call(connect(&r.address).unwrap(), &code(1), [77; 32]).unwrap();
    assert_eq!(fetch(&mut talk, &c, &mut shelf, &mut |s| !matches!(s, Step::Getting { done, .. } if done > PIECE)), Err(Trouble::Stopped));
    assert_eq!(shelf::list(&mut shelf).unwrap()[0].have, 2);
    // An unfinished one can go too.
    assert!(shelf::remove(&mut shelf, &c.id) && shelf.all.borrow().is_empty());
}

#[test]
fn another_code_or_nobody() {
    let r = run(large());
    assert_eq!(call(connect(&r.address).unwrap(), &code(2), [9; 32]).err(), Some(LinkError::Code));
    let gone = r.address.clone();
    drop(r);
    assert_eq!(connect(&gone).err(), Some(LinkError::Closed));
    assert_eq!(connect("no such place.invalid").err(), Some(LinkError::NoName));
    // Something else that answers.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = l.local_addr().unwrap();
    let t = std::thread::spawn(move || l.accept().unwrap().0.write_all(&[b'x'; 64]).ok());
    assert_eq!(call(TcpStream::connect(at).unwrap(), &code(1), [9; 32]).err(), Some(LinkError::Stranger));
    t.join().unwrap();
}

/// Storage with something wrong: it fails after so many bytes, or changes one.
struct Poor {
    good: Loose,
    room: usize,
    spoil: u32,
}
impl Shelf for Poor {
    fn names(&mut self) -> Option<Vec<String>> { self.good.names() }
    fn size(&mut self, n: &str) -> Option<u32> { self.good.size(n) }
    fn read(&mut self, n: &str, at: u32, out: &mut [u8]) -> bool { self.good.read(n, at, out) }
    fn begin(&mut self, n: &str, size: u32) -> bool { self.good.begin(n, size) }
    fn add(&mut self, b: &[u8]) -> bool {
        self.room = self.room.saturating_sub(b.len());
        let mut b = b.to_vec();
        if self.spoil > 0 && b.len() > 5000 {
            self.spoil -= 1;
            b[4000] ^= 1;
        }
        self.room > 0 && self.good.add(&b)
    }
    fn settle(&mut self) -> bool { true }
    fn remove(&mut self, n: &str) -> bool { self.good.remove(n) }
}

#[test]
fn storage_that_fails_is_noticed() {
    let map = large();
    let c = card(&map, 0).unwrap();
    let r = run(map);
    let mut talk = call(connect(&r.address).unwrap(), &code(1), [9; 32]).unwrap();
    let mut full = Poor { good: Loose::default(), room: 1_500_000, spoil: 0 };
    assert_eq!(fetch(&mut talk, &c, &mut full, &mut on), Err(Trouble::Storage));
    assert!(!shelf::list(&mut full).unwrap()[0].whole);
    // One bad bit is found at the end, and that piece comes again.
    let mut odd = Poor { good: Loose::default(), room: usize::MAX, spoil: 1 };
    fetch(&mut talk, &c, &mut odd, &mut on).unwrap();
    assert!(shelf::whole(&mut odd, &c.id).is_some());
    let mut bad = Poor { good: Loose::default(), room: usize::MAX, spoil: u32::MAX };
    assert_eq!(fetch(&mut talk, &c, &mut bad, &mut on), Err(Trouble::Damaged));
    assert!(!shelf::list(&mut bad).unwrap()[0].whole);
}

#[test]
fn offers_that_cannot_be() {
    let map = large();
    let good = card(&map, 0).unwrap();
    let r = run(map);
    let mut talk = call(connect(&r.address).unwrap(), &code(1), [9; 32]).unwrap();
    let mut shelf = Loose::default();
    let odd: [&dyn Fn(&mut Card); 7] = [
        &|c| c.id = "../../x".into(),
        &|c| c.id = "0000000".into(),
        &|c| c.size = u32::MAX,
        &|c| c.size = 0,
        &|c| drop(c.hashes.pop()),
        &|c| c.title = "a\u{1b}[2J".into(),
        &|c| c.version = 2,
    ];
    for f in odd {
        let mut c = good.clone();
        f(&mut c);
        assert_eq!(fetch(&mut talk, &c, &mut shelf, &mut on), Err(Trouble::Offer));
    }
    assert!(shelf.all.borrow().is_empty());
    // Right sums, but no map in it.
    let junk = vec![7u8; 5000];
    let c = Card { size: 5000, hashes: vec![atlas_link::sha256(&junk)], ..good };
    struct Junk(Card, Vec<u8>);
    impl Desk for Junk {
        fn look(&mut self) -> Answer { Answer::Ready(self.0.clone()) }
        fn part(&mut self, _: &str, at: u32, len: u32) -> Option<Vec<u8>> { Some(self.1[at as usize..(at + len) as usize].to_vec()) }
        fn make(&mut self, _: &str, _: u32) -> Answer { Answer::Nothing }
    }
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = l.local_addr().unwrap().to_string();
    let d = c.clone();
    let t = std::thread::spawn(move || atlas_link::serve::answer(l.accept().unwrap().0, &code(1), [3; 32], &mut Junk(d, junk)));
    let mut talk = call(connect(&at).unwrap(), &code(1), [9; 32]).unwrap();
    assert_eq!(fetch(&mut talk, &c, &mut shelf, &mut on), Err(Trouble::Offer));
    assert!(shelf.all.borrow().is_empty());
    drop(talk);
    t.join().unwrap().unwrap();
    assert!(card(b"hello", 0).is_err());
}

/// The battery may run out at any moment of taking a map away or putting one on.
#[test]
fn never_half_a_map_that_looks_whole() {
    struct Dying(Loose, usize);
    impl Dying {
        fn alive(&mut self) -> bool {
            self.1 = self.1.saturating_sub(1);
            self.1 > 0
        }
    }
    impl Shelf for Dying {
        fn names(&mut self) -> Option<Vec<String>> { self.0.names() }
        fn size(&mut self, n: &str) -> Option<u32> { self.0.size(n) }
        fn read(&mut self, n: &str, at: u32, out: &mut [u8]) -> bool { self.0.read(n, at, out) }
        fn begin(&mut self, n: &str, s: u32) -> bool { self.alive() && self.0.begin(n, s) }
        fn add(&mut self, b: &[u8]) -> bool { self.alive() && self.0.add(b) }
        fn settle(&mut self) -> bool { self.alive() }
        fn remove(&mut self, n: &str) -> bool { self.alive() && self.0.remove(n) }
    }
    let map = large();
    let c = card(&map, 0).unwrap();
    let mut full = Loose::default();
    assert!(shelf::start(&mut full, &c));
    for (n, p) in map.chunks(PIECE as usize).enumerate() {
        assert!(full.begin(&shelf::piece(&c.id, n as u32), 0) && full.add(p));
    }
    let before = full.all.borrow().clone();
    assert!(shelf::finish(&mut full, &c));
    let after = full.all.borrow().clone();
    let mut ends = [0, 0];
    for (k, all) in [(0, before), (1, after)] {
        for life in 1..30 {
            let s = Loose::default();
            *s.all.borrow_mut() = all.clone();
            let mut d = Dying(s, life);
            let done = if k == 0 { shelf::finish(&mut d, &c) } else { shelf::remove(&mut d, &c.id) };
            let mut s = d.0;
            let list = shelf::list(&mut s).unwrap();
            assert!(list.len() == 1 || k == 1, "{k} {life} {list:?}");
            if list.iter().any(|l| l.whole) {
                assert!(Pieces::open(s.clone(), &c.id).is_some());
            }
            // Whatever was left, it can be taken away.
            assert!(shelf::remove(&mut s, &c.id), "{k} {life}");
            assert!(s.all.borrow().is_empty(), "{k} {life} {:?}", s.all.borrow().keys());
            ends[k] += done as u32;
        }
    }
    assert!(ends[0] > 10 && ends[1] > 10);
}

// What Pocket's tests ask of the line, asked of this one.
struct Tap {
    input: Cursor<Vec<u8>>,
    output: Vec<u8>,
}
impl Read for Tap {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> { self.input.read(b) }
}
impl Write for Tap {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { self.output.write(b) }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

#[test]
fn a_recording_is_useless_and_a_changed_byte_is_noticed() {
    use atlas_link::wire::Talk;
    // The computer's side of a call to a device with this randomness.
    let mut start = b"ATL1".to_vec();
    let mut d = Tap { input: Cursor::new(vec![]), output: vec![] };
    let _ = Talk::call(&mut d, &code(1), [8; 32]);
    start.extend(&d.output[4..]);
    let tap = Tap { input: Cursor::new(start), output: vec![] };
    let mut tap = tap;
    let mut l = Talk::answer(&mut tap, &code(1), [7; 32]).unwrap();
    l.send(b"Little Fennel").unwrap();
    drop(l);
    let record = tap.output;
    assert!(!record.windows(6).any(|w| w == b"Fennel"));
    let hear = |b: &[u8], random: u8, c: u8| -> Result<Vec<u8>, LinkError> { Talk::call(Tap { input: Cursor::new(b.to_vec()), output: vec![] }, &code(c), [random; 32])?.receive() };
    assert_eq!(hear(&record, 8, 1).unwrap(), b"Little Fennel");
    assert_eq!(hear(&record, 9, 1), Err(LinkError::Code));
    assert_eq!(hear(&record, 8, 2), Err(LinkError::Code));
    for i in 0..record.len() {
        let mut b = record.clone();
        b[i] ^= 1;
        assert!(hear(&b, 8, 1).is_err(), "byte {i}");
        assert!(hear(&record[..i], 8, 1).is_err(), "cut at {i}");
    }
}

#[test]
fn the_code_survives_typing() {
    let c = code(3);
    assert_eq!(c.text().len(), 19);
    let sloppy = c.text().to_lowercase().replace(' ', "-").replace('0', "o").replace('1', "l");
    assert_eq!(Code::parse(&sloppy), Some(c.clone()));
    let right = c.text().replace(' ', "");
    for i in 0..16 {
        for s in b"0123456789ABCDEFGHJKMNPQRSTVWXYZ" {
            let mut t = right.clone().into_bytes();
            if t[i] != *s {
                t[i] = *s;
                assert_eq!(Code::parse(core::str::from_utf8(&t).unwrap()), None);
            }
        }
    }
    assert!(Code::parse("").is_none() && !format!("{c:?}").contains(&c.text()[..4]));
}

/// Storage whose battery gives out at some step: what was settled is there afterwards, of
/// the rest maybe nothing, maybe half, maybe noise.
struct Mortal {
    safe: std::collections::BTreeMap<String, Vec<u8>>,
    now: std::collections::BTreeMap<String, Vec<u8>>,
    begun: String,
    left: u32,
}

impl Mortal {
    fn step(&mut self) -> bool {
        self.left = self.left.saturating_sub(1);
        self.left > 0
    }

    /// Switched on again.
    fn wake(self, seed: u32) -> Loose {
        let mut roll = seed;
        let mut dice = |n: u32| {
            roll = roll.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (roll >> 16) % n
        };
        let mut all = self.safe.clone();
        for (name, b) in &self.now {
            if self.safe.get(name) == Some(b) {
                continue;
            }
            match dice(4) {
                0 => {}
                1 => drop(all.insert(name.clone(), b[..dice(b.len() as u32 + 1) as usize].to_vec())),
                2 => {
                    let mut b = b.clone();
                    let from = dice(b.len() as u32 + 1) as usize;
                    b[from..].fill(0xFF);
                    all.insert(name.clone(), b);
                }
                _ => drop(all.insert(name.clone(), b.clone())),
            }
        }
        for name in self.safe.keys().filter(|n| !self.now.contains_key(*n)) {
            if dice(2) == 0 {
                all.remove(name);
            }
        }
        let shelf = Loose::default();
        *shelf.all.borrow_mut() = all;
        shelf
    }
}

impl Shelf for Mortal {
    fn names(&mut self) -> Option<Vec<String>> { Some(self.now.keys().cloned().collect()) }
    fn size(&mut self, n: &str) -> Option<u32> { self.now.get(n).map(|b| b.len() as u32) }
    fn read(&mut self, n: &str, at: u32, out: &mut [u8]) -> bool { self.now.get(n).and_then(|b| b.get(at as usize..at as usize + out.len())).map(|b| out.copy_from_slice(b)).is_some() }
    fn begin(&mut self, n: &str, _: u32) -> bool {
        self.begun = n.into();
        self.step() && self.now.insert(n.into(), Vec::new()).is_none_or(|_| true)
    }
    fn add(&mut self, b: &[u8]) -> bool { self.step() && self.now.get_mut(&self.begun).map(|x| x.extend_from_slice(b)).is_some() }
    fn settle(&mut self) -> bool {
        let alive = self.step();
        if alive {
            self.safe = self.now.clone();
        }
        alive
    }
    fn remove(&mut self, n: &str) -> bool { self.step() && self.now.remove(n).is_some() }
}

#[test]
fn the_battery_may_give_out_at_any_step() {
    let map = large();
    let c = card(&map, 0).unwrap();
    let r = run(map.clone());
    let (mut usable, mut finished) = (0, 0);
    let new = |left| Mortal { safe: Default::default(), now: Default::default(), begun: String::new(), left };
    // How many steps there are in all.
    let mut count = new(u32::MAX);
    let mut talk = call(connect(&r.address).unwrap(), &code(1), [200; 32]).unwrap();
    fetch(&mut talk, &c, &mut count, &mut on).unwrap();
    drop(talk);
    let steps = u32::MAX - count.left;
    // Each of the last ones, where cards are written, and some of all the others.
    for seed in 0..30u32 {
        let left = if seed < 14 { steps + 1 - seed } else { 2 + (seed - 14) * steps / 16 };
        let mut shelf = new(left);
        let mut talk = call(connect(&r.address).unwrap(), &code(1), [seed as u8; 32]).unwrap();
        let end = fetch(&mut talk, &c, &mut shelf, &mut on);
        // The computer talks to one at a time.
        drop(talk);
        let mut shelf = shelf.wake(seed + 1);
        // Whatever is left: a map that says it is whole is whole, bit by bit.
        let list = shelf::list(&mut shelf).unwrap();
        assert!(list.len() <= 1 && list.iter().all(|k| k.whole == shelf::whole(&mut shelf, &c.id).is_some()));
        let mut all = vec![0; map.len()];
        if shelf::whole(&mut shelf, &c.id).is_some() {
            finished += 1;
            assert!(Pieces::open(shelf.clone(), &c.id).unwrap().read(0, &mut all) && all == map, "seed {seed}");
        } else {
            assert!(end.is_err(), "seed {seed}: it was finished, and is gone");
        }
        // One that is all there but not checked can be looked at.
        if let Some(p) = Pieces::open(shelf.clone(), &c.id).filter(|p| !p.checked) {
            usable += 1;
            assert!(list[0].usable() && !list[0].whole);
            if let Ok(m) = Map::open(Box::new(p)) {
                let mut a = atlas_core::atlas::Atlas::new(320, 480, Some(m));
                a.draw(|_, _| {});
            }
        }
        // And it goes on from there to the end.
        let mut talk = call(connect(&r.address).unwrap(), &code(1), [seed as u8 + 100; 32]).unwrap();
        fetch(&mut talk, &c, &mut shelf, &mut on).unwrap();
        let mut p = Pieces::open(shelf.clone(), &c.id).unwrap();
        assert!(p.checked && p.read(0, &mut all) && all == map, "seed {seed}");
        assert_eq!(shelf.all.borrow().len(), 4, "something was left behind");
    }
    assert!(usable > 1 && finished > 1, "{usable} {finished}");
}

/// The map is open while it is checked, and a bad piece is found.
#[test]
fn a_map_in_use_that_turns_out_bad() {
    use atlas_core::atlas::Atlas;
    use atlas_core::maps::Line;
    let map = large();
    let c = card(&map, 0).unwrap();
    let r = run(map);
    let mut talk = call(connect(&r.address).unwrap(), &code(1), [5; 32]).unwrap();
    let mut shelf = Loose::default();
    atlas_link::fetch::bring(&mut talk, &c, &mut shelf, &mut on).unwrap();
    let look = |shelf: &Loose| {
        let p = Pieces::open(shelf.clone(), &c.id).unwrap();
        assert!(!p.checked);
        let mut a = Atlas::new(320, 480, Some(Map::open(Box::new(p)).unwrap()));
        a.not_checked();
        a.line_news(Line::Checking { id: c.id.clone(), done: 5, of: c.size, left: None });
        assert_eq!(a.to_check(), None, "somebody is at it");
        a
    };
    // All is well.
    let mut a = look(&shelf);
    atlas_link::fetch::keep(&c, &mut shelf.clone(), &mut on).unwrap();
    a.line_news(Line::Done(c.id.clone(), c.title.clone()));
    assert_eq!((a.to_check(), a.to_saved().map), (None, c.id.clone()));
    // And here it isn't: the map is closed, the rest stays, and the piece is asked for again.
    shelf::remove(&mut shelf, &c.id);
    drop(talk);
    let mut talk = call(connect(&r.address).unwrap(), &code(1), [6; 32]).unwrap();
    atlas_link::fetch::bring(&mut talk, &c, &mut shelf, &mut on).unwrap();
    shelf.all.borrow_mut().get_mut(&shelf::piece(&c.id, 1)).unwrap()[77] ^= 4;
    let mut a = look(&shelf);
    assert_eq!(atlas_link::fetch::keep(&c, &mut shelf.clone(), &mut on), Err(Trouble::Damaged));
    a.line_news(Line::Failed("Damaged".into()));
    assert!(a.to_saved().map != c.id);
    assert_eq!(shelf::list(&mut shelf).unwrap()[0].have, 2);
    fetch(&mut talk, &c, &mut shelf, &mut on).unwrap();
    assert!(Pieces::open(shelf, &c.id).unwrap().checked);
}
