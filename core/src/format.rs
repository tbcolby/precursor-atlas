//! The map file: how it is laid out, and how its pieces are read. `bake` writes it.
//! `MAPFILE.md` describes the same in words.
//!
//! Anything read from a file may be damaged, so every read can fail and nothing
//! here may panic.

use crate::canvas::P;
use crate::geo::Corner;
use alloc::string::String;
use alloc::vec::Vec;

pub const MAGIC: [u8; 6] = *b"ATLMAP";
pub const VERSION: u16 = 1;
/// The header fills the first of these many bytes; a checksum ends it.
pub const HEADER: usize = 1024;

/// Parts of the file, in the order of the header's table.
pub const TILES: usize = 0;
pub const WORD_ROOT: usize = 1;
pub const WORDS: usize = 2;
pub const RECORDS: usize = 3;
pub const EDGES: usize = 4;
pub const JUNCTIONS: usize = 5;
pub const GRID: usize = 6;
/// One road network for each of the three ways to travel.
pub const GRAPH: usize = 7;
/// What there is around a place, by what it is good for, and when it is open. Maps
/// from before 0.5 have neither.
pub const PLACES: usize = 10;
pub const HOURS: usize = 11;
/// When buses and trains go, if somebody added it. Maps from 0.8 on may have it. It
/// isn't in the table of the others but after the corner, where older apps don't look.
pub const TIMES: usize = 12;
pub const SECTIONS: usize = 13;

/// Tiles are found through blocks of 16 by 16.
pub const BLOCK: u32 = 16;
/// `(offset, length)` of a tile: four and two bytes.
pub const ENTRY: usize = 6;
/// Instead of an offset: nothing here but sea.
pub const ALL_SEA: u32 = 1;

/// A page of the word index, and a key of its root.
pub const WORD_PAGE: usize = 2048;
pub const WORD_KEY: usize = 12;

/// Rows of the scale table, from the top of the map to the bottom.
pub const SCALES: usize = 9;

/// Parts of a tile.
pub mod part {
    pub const NAMES: u8 = 0;
    pub const WATER: u8 = 1;
    pub const WOOD: u8 = 2;
    pub const PARK: u8 = 3;
    pub const SAND: u8 = 4;
    pub const TOWN: u8 = 5;
    pub const BUILDING: u8 = 6;
    pub const ROAD: u8 = 7;
    pub const STREAM: u8 = 8;
    pub const RAIL: u8 = 9;
    pub const POINT: u8 = 10;
    pub const PIER: u8 = 11;
    /// How high the hills among the points are. From 0.7 on.
    pub const HEIGHT: u8 = 12;
}

/// How big and important a road is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Road {
    Motorway,
    Main,
    Second,
    Street,
    Service,
    Path,
    Steps,
    Ferry,
}

impl Road {
    pub fn from(n: u8) -> Self {
        use Road::*;
        [Motorway, Main, Second, Street, Service, Path, Steps, Ferry][n as usize & 7]
    }
}

/// Bits of an edge.
pub const ONE_WAY: u8 = 1;
pub const BIKE_BOTH_WAYS: u8 = 2;
pub const ROUNDABOUT: u8 = 4;
pub const BRIDGE: u8 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Mode {
    Foot,
    Bike,
    Car,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Foot, Mode::Bike, Mode::Car];

    pub fn bit(self) -> u8 { 1 << self as u8 }

    /// Hundredths of a second for a metre of road. For walking and riding it is
    /// longer beside fast traffic than it takes, so that quiet ways win.
    pub fn pace(self, road: Road) -> u32 {
        let table: [u32; 8] = match self {
            Mode::Foot => [160, 90, 80, 74, 74, 74, 110, 40],
            Mode::Bike => [60, 28, 25, 23, 28, 36, 240, 40],
            Mode::Car => [4, 6, 8, 13, 24, 60, 60, 40],
        };
        table[road as usize]
    }

    /// What an edge of `length` decimetres costs, in tenths of a second. Never nothing.
    pub fn cost(self, road: Road, length: u32) -> u32 {
        let wait = if road == Road::Ferry { 6000 } else { 0 };
        ((length as u64 * self.pace(road) as u64 / 100) as u32).max(1) + wait
    }
}

/// What a thing with a name is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Kind {
    Street,
    City,
    Town,
    Village,
    Hamlet,
    District,
    Water,
    River,
    Bay,
    Wood,
    Park,
    Beach,
    Hill,
    Island,
    Library,
    Church,
    School,
    Pub,
    Cafe,
    Restaurant,
    Bakery,
    Shop,
    Market,
    Pharmacy,
    Hospital,
    Doctor,
    Police,
    PostOffice,
    TownHall,
    Museum,
    Theatre,
    Hotel,
    Campsite,
    Station,
    BusStop,
    FerryPort,
    Harbour,
    Lighthouse,
    Windmill,
    Viewpoint,
    Fountain,
    Monument,
    Castle,
    Playground,
    Toilets,
    BicycleShop,
    Bank,
    Address,
    Other,
    Grocer,
    Cash,
    Bench,
    Drinking,
    Spring,
}

const KINDS: [(Kind, &str); 54] = {
    use Kind::*;
    [
        (Street, "street"),
        (City, "city"),
        (Town, "town"),
        (Village, "village"),
        (Hamlet, "hamlet"),
        (District, "part of town"),
        (Water, "water"),
        (River, "river"),
        (Bay, "bay"),
        (Wood, "wood"),
        (Park, "park"),
        (Beach, "beach"),
        (Hill, "hill"),
        (Island, "island"),
        (Library, "library"),
        (Church, "church"),
        (School, "school"),
        (Pub, "pub"),
        (Cafe, "cafe"),
        (Restaurant, "restaurant"),
        (Bakery, "bakery"),
        (Shop, "shop"),
        (Market, "market"),
        (Pharmacy, "pharmacy"),
        (Hospital, "hospital"),
        (Doctor, "doctor"),
        (Police, "police"),
        (PostOffice, "post office"),
        (TownHall, "town hall"),
        (Museum, "museum"),
        (Theatre, "theatre"),
        (Hotel, "hotel"),
        (Campsite, "campsite"),
        (Station, "station"),
        (BusStop, "bus stop"),
        (FerryPort, "ferry"),
        (Harbour, "harbour"),
        (Lighthouse, "lighthouse"),
        (Windmill, "windmill"),
        (Viewpoint, "viewpoint"),
        (Fountain, "fountain"),
        (Monument, "monument"),
        (Castle, "castle"),
        (Playground, "playground"),
        (Toilets, "toilets"),
        (BicycleShop, "bicycle shop"),
        (Bank, "bank"),
        (Address, "address"),
        (Other, "place"),
        (Grocer, "food shop"),
        (Cash, "cash machine"),
        (Bench, "bench"),
        (Drinking, "drinking water"),
        (Spring, "spring"),
    ]
};

impl Kind {
    pub fn from(n: u8) -> Self { KINDS.get(n as usize).map_or(Kind::Other, |k| k.0) }

    /// What it is called on the screen.
    pub fn name(self) -> &'static str {
        match self {
            Kind::District => "neighborhood",
            Kind::Pub => "bar",
            Kind::Shop => "store",
            Kind::Theatre => "theater",
            Kind::Campsite => "campground",
            Kind::Harbour => "harbor",
            Kind::Viewpoint => "overlook",
            Kind::Toilets => "restroom",
            Kind::BicycleShop => "bike shop",
            Kind::Grocer => "grocery store",
            Kind::Cash => "ATM",
            _ => self.word(),
        }
    }

    /// What it is called in the index of words. Maps that are out there have these.
    pub fn word(self) -> &'static str { KINDS.get(self as usize).map_or("place", |k| k.1) }

    pub fn all() -> impl Iterator<Item = Kind> { KINDS.iter().map(|k| k.0) }

    /// A town or part of one.
    pub fn is_settled(self) -> bool { (Kind::City..=Kind::District).contains(&self) }

    /// Something of nature, or grass: named across its middle, without a sign.
    pub fn is_nature(self) -> bool { (Kind::Water..=Kind::Island).contains(&self) }
}

const CRC: [u32; 256] = {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = c >> 1 ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
};

/// Carry a checksum on over more bytes. Begin with 0.
pub fn crc32_on(crc: u32, bytes: &[u8]) -> u32 { !bytes.iter().fold(!crc, |c, &b| c >> 8 ^ CRC[(c as u8 ^ b) as usize]) }

pub fn crc32(bytes: &[u8]) -> u32 { crc32_on(0, bytes) }

/// Reads numbers off a slice. After the end everything is `None`.
#[derive(Clone)]
pub struct Take<'a> {
    pub left: &'a [u8],
}

impl<'a> Take<'a> {
    pub fn new(left: &'a [u8]) -> Self { Self { left } }

    pub fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        if n > self.left.len() {
            self.left = &[];
            return None;
        }
        let (a, b) = self.left.split_at(n);
        self.left = b;
        Some(a)
    }

    pub fn u8(&mut self) -> Option<u8> { self.bytes(1).map(|b| b[0]) }

    pub fn u16(&mut self) -> Option<u16> { self.bytes(2).map(|b| u16::from_le_bytes([b[0], b[1]])) }

    pub fn u32(&mut self) -> Option<u32> { self.bytes(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])) }

    pub fn i32(&mut self) -> Option<i32> { self.u32().map(|v| v as i32) }

    /// Seven bits a byte, small numbers first.
    pub fn var(&mut self) -> Option<u32> {
        let mut v = 0u32;
        for i in 0..5 {
            let b = self.u8()?;
            v |= ((b & 127) as u32) << (7 * i);
            if b < 128 {
                return Some(v);
            }
        }
        None
    }

    /// A number that may be negative.
    pub fn zig(&mut self) -> Option<i32> { self.var().map(|v| (v >> 1) as i32 ^ -((v & 1) as i32)) }

    pub fn text(&mut self) -> Option<&'a str> {
        let n = self.u8()? as usize;
        core::str::from_utf8(self.bytes(n)?).ok()
    }

    /// Points as steps from `at`, each step in units of `1 << q`.
    pub fn points(&mut self, n: usize, at: P, q: u8, out: &mut Vec<P>) -> Option<()> {
        out.clear();
        let (mut x, mut y) = at;
        for _ in 0..n {
            x = x.wrapping_add(self.zig()?.wrapping_shl(q as u32));
            y = y.wrapping_add(self.zig()?.wrapping_shl(q as u32));
            out.push((x, y));
        }
        Some(())
    }
}

/// One set of tiles, for a range of zooms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Level {
    /// Used while a dot is `1 << lo` to `1 << hi` units wide.
    pub lo: u8,
    pub hi: u8,
    /// Tiles are `1 << tile` units wide.
    pub tile: u8,
    /// Points are on a grid of `1 << q` units.
    pub q: u8,
    pub cols: u16,
    pub rows: u16,
    /// Where its table of blocks is, from the start of `TILES`.
    pub at: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Header {
    pub length: u32,
    /// Tells one map from another, so that pins stay with theirs.
    pub id: u32,
    pub min: P,
    pub max: P,
    pub start: P,
    /// A dot is `1 << shift` units wide to begin with.
    pub shift: u8,
    /// Millimetres in 256 units, at rows spread evenly from top to bottom.
    pub scale: [u32; SCALES],
    pub sections: [(u32, u32); SECTIONS],
    pub levels: Vec<Level>,
    pub title: String,
    /// Who made the data. On screen whenever the map is about itself.
    pub credit: String,
    pub note: String,
    /// Where on the globe the point (0, 0) is, for GPX. Maps from before 0.6 don't say.
    pub corner: Option<Corner>,
}

impl Header {
    pub fn centre_row(&self) -> i32 { self.min.1 / 2 + self.max.1 / 2 }

    pub fn write(&self) -> Vec<u8> {
        let mut b: Vec<u8> = Vec::with_capacity(HEADER);
        b.extend(MAGIC);
        b.extend(VERSION.to_le_bytes());
        for v in [self.length, self.id] {
            b.extend(v.to_le_bytes());
        }
        for v in [self.min.0, self.min.1, self.max.0, self.max.1, self.start.0, self.start.1] {
            b.extend(v.to_le_bytes());
        }
        b.extend([self.shift, self.levels.len() as u8]);
        for v in self.scale.iter().copied().chain(self.sections[..TIMES].iter().flat_map(|s| [s.0, s.1])) {
            b.extend(v.to_le_bytes());
        }
        for l in &self.levels {
            b.extend([l.lo, l.hi, l.tile, l.q]);
            b.extend(l.cols.to_le_bytes());
            b.extend(l.rows.to_le_bytes());
            b.extend(l.at.to_le_bytes());
        }
        for s in [&self.title, &self.credit, &self.note] {
            let mut n = s.len().min(200);
            while !s.is_char_boundary(n) {
                n -= 1;
            }
            b.push(n as u8);
            b.extend(&s.as_bytes()[..n]);
        }
        if let Some(c) = self.corner {
            b.push(1);
            b.extend(c.west.to_le_bytes());
            b.extend(c.top.to_le_bytes());
        }
        let times = self.sections[TIMES];
        if times.1 > 0 {
            if self.corner.is_none() {
                b.push(0);
            }
            b.push(1);
            [times.0, times.1].iter().for_each(|v| b.extend(v.to_le_bytes()));
        }
        b.resize(HEADER - 4, 0);
        let sum = crc32(&b);
        b.extend(sum.to_le_bytes());
        b
    }

    pub fn read(b: &[u8]) -> Result<Self, &'static str> {
        const DAMAGED: &str = "This map file is damaged.";
        if b.len() < HEADER || b[..6] != MAGIC {
            return Err("This is not a map file.");
        }
        if u16::from_le_bytes([b[6], b[7]]) > VERSION {
            return Err("This map needs a newer Atlas.");
        }
        let (body, sum) = b[..HEADER].split_at(HEADER - 4);
        if crc32(body).to_le_bytes() != sum {
            return Err(DAMAGED);
        }
        Self::parse(&body[8..]).filter(Self::makes_sense).ok_or(DAMAGED)
    }

    fn parse(b: &[u8]) -> Option<Self> {
        let mut t = Take::new(b);
        let mut h = Header { length: t.u32()?, id: t.u32()?, ..Default::default() };
        h.min = (t.i32()?, t.i32()?);
        h.max = (t.i32()?, t.i32()?);
        h.start = (t.i32()?, t.i32()?);
        h.shift = t.u8()?;
        let levels = t.u8()?;
        for v in h.scale.iter_mut() {
            *v = t.u32()?;
        }
        for s in h.sections[..TIMES].iter_mut() {
            *s = (t.u32()?, t.u32()?);
        }
        for _ in 0..levels {
            h.levels.push(Level { lo: t.u8()?, hi: t.u8()?, tile: t.u8()?, q: t.u8()?, cols: t.u16()?, rows: t.u16()?, at: t.u32()? });
        }
        h.title = t.text()?.into();
        h.credit = t.text()?.into();
        h.note = t.text()?.into();
        if t.u8() == Some(1) {
            let mut f = || t.bytes(8).and_then(|b| b.try_into().ok()).map(f64::from_le_bytes);
            h.corner = f().zip(f()).map(|(west, top)| Corner { west, top }).filter(Corner::makes_sense);
        }
        if t.u8() == Some(1) {
            h.sections[TIMES] = (t.u32()?, t.u32()?);
        }
        Some(h)
    }

    /// Limits that the arithmetic elsewhere counts on.
    fn makes_sense(&self) -> bool {
        let far = 1 << 28;
        let near = |p: P| p.0.abs() < far && p.1.abs() < far;
        near(self.min)
            && near(self.max)
            && near(self.start)
            && self.min.0 < self.max.0
            && self.min.1 < self.max.1
            && !self.levels.is_empty()
            && self.levels[0].lo == 0
            && self.levels.windows(2).all(|w| w[1].lo == w[0].hi + 1)
            && self.levels.iter().all(|l| l.lo <= l.hi && l.hi < 16 && l.tile == l.hi + 8 && l.q <= l.lo && l.cols > 0 && l.rows > 0)
            && self.scale.iter().all(|&s| s > 0 && s < 1 << 24)
            && self.sections.iter().all(|s| s.0.checked_add(s.1).is_some_and(|e| e <= self.length))
    }

    /// Millimetres in 256 units at height `y`.
    pub fn scale_at(&self, y: i32) -> u32 {
        let tall = (self.max.1 - self.min.1) as i64;
        let at = (y.clamp(self.min.1, self.max.1) - self.min.1) as i64 * (SCALES as i64 - 1) * 256 / tall;
        let i = ((at / 256) as usize).min(SCALES - 2);
        let part = at - i as i64 * 256;
        ((self.scale[i] as i64 * (256 - part) + self.scale[i + 1] as i64 * part) / 256) as u32
    }

    /// Decimetres between two points, straight.
    pub fn decimetres(&self, a: P, b: P) -> u32 {
        let d = crate::canvas::distance(a, b);
        (d * self.scale_at(((a.1 as i64 + b.1 as i64) / 2) as i32) as i64 / 25_600) as u32
    }

    /// How many units are `metres` long at height `y`.
    pub fn units(&self, metres: u32, y: i32) -> i32 { (metres as u64 * 256_000 / self.scale_at(y).max(1) as u64) as i32 }
}

/// One part of a tile, or nothing if it has none.
pub fn tile_part(tile: &[u8], want: u8) -> &[u8] {
    let mut t = Take::new(tile);
    while let (Some(id), Some(n)) = (t.u8(), t.var()) {
        let Some(b) = t.bytes(n as usize) else { break };
        if id == want {
            return b;
        }
    }
    &[]
}

/// Call `f` with each ring of each shape; `true` marks the last ring of a shape.
pub fn each_ring(data: &[u8], origin: P, q: u8, buf: &mut Vec<P>, mut f: impl FnMut(&[P], bool)) {
    let mut t = Take::new(data);
    while let Some(rings) = t.var().filter(|_| !data.is_empty()) {
        for i in 0..rings {
            let Some(n) = t.var() else { return };
            if t.points(n as usize, origin, q, buf).is_none() {
                return;
            }
            f(buf, i + 1 == rings);
        }
        if t.left.is_empty() {
            return;
        }
    }
}

/// Call `f` with each line: its class and bits, its name's number (0 is none), its points.
pub fn each_line(data: &[u8], origin: P, q: u8, buf: &mut Vec<P>, mut f: impl FnMut(u8, u32, &[P])) {
    let mut t = Take::new(data);
    while let Some(class) = t.u8() {
        let (Some(name), Some(n)) = (t.var(), t.var()) else { return };
        if t.points(n as usize, origin, q, buf).is_none() {
            return;
        }
        f(class, name, buf);
    }
}

/// A named thing, or a hill, at one point of a tile.
#[derive(Debug, Clone, Copy)]
pub struct Spot {
    pub kind: Kind,
    /// Size of a town, height of a hill, width of a lake: 0 to 255.
    pub rank: u8,
    pub name: u32,
    pub at: P,
}

pub fn each_spot(data: &[u8], origin: P, q: u8, mut f: impl FnMut(Spot)) {
    let mut t = Take::new(data);
    while let Some(kind) = t.u8() {
        let (Some(rank), Some(name), Some(x), Some(y)) = (t.u8(), t.var(), t.zig(), t.zig()) else { return };
        let at = (origin.0.wrapping_add(x.wrapping_shl(q as u32)), origin.1.wrapping_add(y.wrapping_shl(q as u32)));
        f(Spot { kind: Kind::from(kind), rank, name, at });
    }
}

/// Tops and their height in metres. Each stands exactly where a point does.
pub fn each_height(data: &[u8], origin: P, q: u8, mut f: impl FnMut(P, i32)) {
    let mut t = Take::new(data);
    while let (Some(x), Some(y), Some(m)) = (t.zig(), t.zig(), t.zig()) {
        f((origin.0.wrapping_add(x.wrapping_shl(q as u32)), origin.1.wrapping_add(y.wrapping_shl(q as u32))), m);
    }
}

/// Name number `n` of a tile. The first is number 1, and 0 is none. Those before it are
/// passed over without a look at their letters.
pub fn name(data: &[u8], n: u32) -> Option<&str> {
    let mut t = Take::new(data);
    for _ in 1..n {
        let long = t.u8()? as usize;
        t.bytes(long)?;
    }
    if n == 0 { None } else { t.text() }
}

/// For writing the same.
pub trait Put {
    fn var(&mut self, v: u32);
    fn zig(&mut self, v: i32);
}

impl Put for Vec<u8> {
    fn var(&mut self, mut v: u32) {
        while v > 127 {
            self.push(v as u8 | 128);
            v >>= 7;
        }
        self.push(v as u8);
    }

    fn zig(&mut self, v: i32) { self.var((v << 1 ^ v >> 31) as u32); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_in_order() {
        for (i, k) in Kind::all().enumerate() {
            assert_eq!(k as usize, i);
            assert_eq!(Kind::from(i as u8), k);
        }
        assert_eq!(Kind::from(250), Kind::Other);
        assert_eq!(Kind::Spring as usize + 1, KINDS.len());
    }

    #[test]
    fn numbers_come_back() {
        let mut b = Vec::new();
        let all = [0, 1, -1, 63, 64, -64, -65, 8191, i32::MAX, i32::MIN];
        all.iter().for_each(|&v| b.zig(v));
        let mut t = Take::new(&b);
        all.iter().for_each(|&v| assert_eq!(t.zig(), Some(v)));
        assert_eq!(t.u8(), None);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
