//! An open map: reads it piece by piece and remembers the last few pieces.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;

use crate::canvas::P;
use crate::format::{crc32, part, Header, Level, Take, ALL_SEA, BLOCK, ENTRY, HEADER, TILES};

/// Where a map's bytes are: in the app itself, or in pieces in the device's storage.
pub trait Source {
    /// Fill `out` from `at`. False if that can't be done.
    fn read(&mut self, at: u32, out: &mut [u8]) -> bool;
    /// Bytes in the file. 0 if it can't be told.
    fn size(&mut self) -> u32;
}

impl Source for &'static [u8] {
    fn read(&mut self, at: u32, out: &mut [u8]) -> bool {
        let at = at as usize;
        match at.checked_add(out.len()).and_then(|end| self.get(at..end)) {
            Some(b) => {
                out.copy_from_slice(b);
                true
            }
            None => false,
        }
    }

    fn size(&mut self) -> u32 { <[u8]>::len(self) as u32 }
}

impl Source for Vec<u8> {
    fn read(&mut self, at: u32, out: &mut [u8]) -> bool {
        match (at as usize).checked_add(out.len()).and_then(|end| self.get(at as usize..end)) {
            Some(b) => {
                out.copy_from_slice(b);
                true
            }
            None => false,
        }
    }

    fn size(&mut self) -> u32 { <[u8]>::len(self) as u32 }
}

const PAGE: usize = 4096;
/// Pages kept for search, routes and tables: 40 KB.
const PAGES: usize = 8;
/// The same while a way is looked for, and no tiles are held.
const MOST_PAGES: usize = 12;
/// And for rides, where the ways to 32 stops are looked for, all over the same ground: with
/// 20 pages that reads three times as much as with these.
const RIDE_PAGES: usize = 28;
/// Bytes of tiles kept. A screen in the middle of a town needs about this much.
const TILE_BYTES: usize = 40 * 1024;

struct Page {
    number: u32,
    used: u32,
    bytes: Vec<u8>,
}

/// A tile in two halves: roads and houses, the greater part of a town, are wanted
/// only when new ground comes into view, and everything else for each picture.
struct Kept {
    key: (u8, u16, u16),
    bulk: bool,
    used: u32,
    tile: Tile,
}

/// Half a tile and where it is.
#[derive(Clone)]
pub struct Tile {
    pub bytes: Rc<[u8]>,
    pub origin: P,
    pub sea: bool,
}

/// Where the houses and roads of a tile begin and end. They stand side by side.
fn bulk_of(bytes: &[u8]) -> (usize, usize) {
    let mut t = Take::new(bytes);
    let mut found: Option<(usize, usize)> = None;
    loop {
        let from = bytes.len() - t.left.len();
        let (Some(kind), Some(n)) = (t.u8(), t.var()) else { break };
        if t.bytes(n as usize).is_none() {
            break;
        }
        let to = bytes.len() - t.left.len();
        match (&mut found, matches!(kind, part::BUILDING | part::ROAD)) {
            (None, true) => found = Some((from, to)),
            (Some(f), true) if f.1 == from => f.1 = to,
            _ => {}
        }
    }
    found.unwrap_or((bytes.len(), bytes.len()))
}

/// What has been read, for the curious and for the tests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reads {
    pub tiles: u32,
    pub pages: u32,
    pub bytes: u32,
    /// Reads that didn't work.
    pub failed: u32,
}

/// Slots in the table of crossings, a power of two, and bytes of them that are kept.
const SLOTS: usize = 4096;
const MOST_BYTES: usize = 40 * 1024;

/// Crossings of one network as they stand in the file, while a loop walk is looked for.
/// One search after another comes by the same ones, and a page of the file holds a
/// hundred of which it wants one.
#[derive(Default)]
pub(crate) struct Crossings {
    section: usize,
    /// A table with a hash: where each is in `bytes`, plus one. Empty: none are kept.
    slots: Vec<u16>,
    many: usize,
    /// Of each, where it is in the file, and then what it says there.
    bytes: Vec<u8>,
}

impl Crossings {
    fn slot(&self, at: u32) -> usize {
        let mut i = (at.wrapping_mul(0x9E37_79B1) >> 20) as usize % SLOTS;
        while let Some(from) = self.slots[i].checked_sub(1) {
            if self.bytes.get(from as usize..from as usize + 4) == Some(&at.to_le_bytes()[..]) {
                break;
            }
            i = (i + 1) % SLOTS;
        }
        i
    }

    /// The bytes from there to the end of all that is kept.
    pub fn get(&self, section: usize, at: u32) -> Option<&[u8]> {
        if self.slots.is_empty() || section != self.section {
            return None;
        }
        let from = self.slots[self.slot(at)].checked_sub(1)? as usize;
        self.bytes.get(from + 4..)
    }

    pub fn put(&mut self, section: usize, at: u32, b: &[u8]) {
        if self.slots.is_empty() || b.len() > 2048 {
            return;
        }
        if section != self.section || self.many >= SLOTS * 3 / 4 || self.bytes.len() + b.len() + 4 > MOST_BYTES {
            self.slots.fill(0);
            self.bytes.clear();
            (self.section, self.many) = (section, 0);
        }
        let i = self.slot(at);
        self.slots[i] = self.bytes.len() as u16 + 1;
        self.bytes.extend_from_slice(&at.to_le_bytes());
        self.bytes.extend_from_slice(b);
        self.many += 1;
    }
}

pub struct Map {
    source: Box<dyn Source>,
    pub header: Header,
    pages: Vec<Page>,
    tiles: Vec<Kept>,
    clock: u32,
    /// Where the clock stood when this picture was begun.
    picture: u32,
    /// How many pages there may be. More than `PAGES` while no pictures of the ground
    /// are wanted, and they may have their room.
    room: usize,
    pub reads: Reads,
    /// Crossings of the networks that were looked at last.
    pub(crate) crossings: Crossings,
}

impl Map {
    pub fn open(mut source: Box<dyn Source>) -> Result<Self, &'static str> {
        let mut head = alloc::vec![0; HEADER];
        if !source.read(0, &mut head) {
            return Err("This is not a map file.");
        }
        let header = Header::read(&head)?;
        if source.size() < header.length {
            return Err("Part of this map is missing.");
        }
        Ok(Self { source, header, pages: Vec::new(), tiles: Vec::new(), clock: 0, picture: 0, room: PAGES, reads: Reads::default(), crossings: Crossings::default() })
    }

    /// A whole file from elsewhere: every byte of it is checked first.
    pub fn whole(bytes: Vec<u8>) -> Result<Self, &'static str> {
        let id = Header::read(&bytes)?;
        match bytes.get(HEADER..id.length as usize) {
            None => Err("Part of this map is missing."),
            Some(body) if crc32(body) != id.id => Err("This map file is damaged."),
            Some(_) => Self::open(Box::new(bytes)),
        }
    }

    /// The level to draw when a dot is `1 << shift` units wide.
    pub fn level_for(&self, shift: u8) -> (u8, Level) {
        let i = self.header.levels.iter().position(|l| shift <= l.hi).unwrap_or(self.header.levels.len() - 1);
        (i as u8, self.header.levels[i])
    }

    /// Zoomed out as far as there are tiles for.
    pub fn widest(&self) -> u8 { self.header.levels.last().map_or(8, |l| l.hi) }

    /// From here on what was used for the last picture may go.
    pub fn new_picture(&mut self) { self.picture = self.clock; }

    /// A tile without its roads and houses. `None`: nothing there, or it can't be read.
    pub fn tile(&mut self, level: u8, col: i32, row: i32) -> Option<Tile> { self.half(level, col, row, false) }

    /// Only the roads and houses of a tile.
    pub fn bulk(&mut self, level: u8, col: i32, row: i32) -> Option<Tile> { self.half(level, col, row, true) }

    fn half(&mut self, level: u8, col: i32, row: i32, bulk: bool) -> Option<Tile> {
        let l = *self.header.levels.get(level as usize)?;
        if col < 0 || row < 0 || col >= l.cols as i32 || row >= l.rows as i32 {
            return None;
        }
        self.clock += 1;
        let key = (level, col as u16, row as u16);
        if let Some(k) = self.tiles.iter_mut().find(|k| k.key == key && k.bulk == bulk) {
            k.used = self.clock;
            return Some(k.tile.clone());
        }
        let origin = (((self.header.min.0 >> l.tile) + col) << l.tile, ((self.header.min.1 >> l.tile) + row) << l.tile);
        let (c, r) = (col as u32, row as u32);
        let wide = (l.cols as u32).div_ceil(BLOCK);
        let block = u32::from_le_bytes(self.get::<4>(TILES, l.at.checked_add((r / BLOCK * wide + c / BLOCK) * 4)?)?);
        if block == 0 {
            return None;
        }
        let entry = self.get::<ENTRY>(TILES, block.checked_add((r % BLOCK * BLOCK + c % BLOCK) * ENTRY as u32)?)?;
        let mut t = Take::new(&entry);
        let (at, n) = (t.u32()?, t.u16()? as usize);
        let half = |bytes: &[&[u8]], sea| Tile { bytes: bytes.concat().into(), origin, sea };
        let [rest, heavy] = match at {
            0 => return None,
            ALL_SEA => [half(&[], true), half(&[], true)],
            _ => {
                let start = self.place(TILES, at, n)?;
                let mut bytes = alloc::vec![0; n];
                self.reads.tiles += 1;
                self.reads.bytes += n as u32;
                if !self.source.read(start, &mut bytes) {
                    self.reads.failed += 1;
                    return None;
                }
                let (a, b) = bulk_of(&bytes);
                [half(&[&bytes[..a], &bytes[b..]], false), half(&[&bytes[a..b]], false)]
            }
        };
        // A search is over: its pages go.
        if core::mem::replace(&mut self.room, PAGES) > PAGES && self.pages.len() > PAGES {
            self.pages.sort_by_key(|p| core::cmp::Reverse(p.used));
            self.pages.truncate(PAGES);
            self.pages.shrink_to_fit();
        }
        let out = if bulk { heavy.clone() } else { rest.clone() };
        self.keep(key, false, rest);
        self.keep(key, true, heavy);
        Some(out)
    }

    /// Keep half a tile if there is room, or if something of an older picture can go
    /// for it. Throwing out what this picture still needs would only mean that it is
    /// read again a moment later.
    fn keep(&mut self, key: (u8, u16, u16), bulk: bool, tile: Tile) {
        if self.tiles.iter().any(|k| k.key == key && k.bulk == bulk) {
            return;
        }
        let size = |t: &Tile| t.bytes.len() + 48;
        let mut total = size(&tile) + self.tiles.iter().map(|k| size(&k.tile)).sum::<usize>();
        while total > TILE_BYTES {
            // Roads and houses first, for they have been drawn.
            let may = |k: &Kept| k.used <= self.picture || k.bulk && !bulk;
            let Some(i) = (0..self.tiles.len()).filter(|&i| may(&self.tiles[i])).min_by_key(|&i| (!self.tiles[i].bulk, self.tiles[i].used)) else { return };
            total -= size(&self.tiles.swap_remove(i).tile);
        }
        self.tiles.push(Kept { key, bulk, used: self.clock, tile });
    }

    /// Where `n` bytes at `at` of a section are in the file.
    fn place(&self, section: usize, at: u32, n: usize) -> Option<u32> {
        let (start, len) = *self.header.sections.get(section)?;
        (at.checked_add(n as u32)? <= len).then(|| start + at)
    }

    pub fn section_len(&self, section: usize) -> u32 { self.header.sections[section].1 }

    /// Up to `out.len()` bytes from a section, through the page cache. Fewer at its end.
    pub fn read(&mut self, section: usize, at: u32, out: &mut [u8]) -> usize {
        let (start, len) = self.header.sections[section];
        let want = out.len().min(len.saturating_sub(at) as usize);
        let mut done = 0;
        while done < want {
            let from = start + at + done as u32;
            let Some(page) = self.page(from / PAGE as u32) else { return done };
            let i = from as usize % PAGE;
            let Some(b) = page.get(i..).filter(|b| !b.is_empty()) else { return done };
            let n = b.len().min(want - done);
            out[done..done + n].copy_from_slice(&b[..n]);
            done += n;
        }
        done
    }

    pub fn get<const N: usize>(&mut self, section: usize, at: u32) -> Option<[u8; N]> {
        let mut b = [0; N];
        (self.read(section, at, &mut b) == N).then_some(b)
    }

    fn page(&mut self, number: u32) -> Option<&[u8]> {
        self.clock += 1;
        if let Some(i) = self.pages.iter().position(|p| p.number == number) {
            self.pages[i].used = self.clock;
            return Some(&self.pages[i].bytes);
        }
        let at = number * PAGE as u32;
        let n = self.header.length.saturating_sub(at).min(PAGE as u32) as usize;
        // The oldest page's memory is used again.
        let mut bytes = if self.pages.len() < self.room {
            Vec::with_capacity(PAGE)
        } else {
            let old = (0..self.pages.len()).min_by_key(|&i| self.pages[i].used)?;
            self.pages.swap_remove(old).bytes
        };
        bytes.clear();
        bytes.resize(n, 0);
        self.reads.pages += 1;
        self.reads.bytes += n as u32;
        if n == 0 || !self.source.read(at, &mut bytes) {
            self.reads.failed += 1;
            return None;
        }
        self.pages.push(Page { number, used: self.clock, bytes });
        self.pages.last().map(|p| &p.bytes[..])
    }

    /// Let go of the pictures of the ground: they are read again when they are needed.
    pub fn forget_tiles(&mut self) { self.tiles = Vec::new(); }

    /// The same, and more pages are kept until the next picture: ways are looked for.
    pub fn for_ways(&mut self) {
        self.forget_tiles();
        self.room = MOST_PAGES;
        self.pages.truncate(MOST_PAGES);
    }

    /// The same for loop walks, a dozen searches in one place: crossings are kept too.
    pub fn for_loops(&mut self) {
        self.for_ways();
        self.crossings = Crossings { slots: alloc::vec![0; SLOTS], bytes: Vec::with_capacity(MOST_BYTES), ..Default::default() };
    }

    /// Done with looking.
    pub fn found(&mut self) {
        self.crossings = Crossings::default();
        self.pages.truncate(PAGES);
    }

    /// And still more, for rides.
    pub fn for_rides(&mut self) {
        self.forget_tiles();
        self.room = RIDE_PAGES;
    }

    /// Let go of what is kept.
    pub fn forget(&mut self) {
        self.crossings = Crossings::default();
        self.pages = Vec::new();
        self.tiles = Vec::new();
    }
}
