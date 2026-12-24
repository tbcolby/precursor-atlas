//! An open map: reads it piece by piece and remembers the last few pieces.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;

use crate::canvas::P;
use crate::format::{crc32, Header, Level, Take, ALL_SEA, BLOCK, ENTRY, HEADER, SECTIONS, TILES};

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
/// Bytes of tiles kept. A screen in the middle of a town needs about this much.
const TILE_BYTES: usize = 48 * 1024;

struct Page {
    number: u32,
    used: u32,
    bytes: Vec<u8>,
}

struct Kept {
    key: (u8, u16, u16),
    used: u32,
    tile: Tile,
}

/// The bytes of a tile and where it is.
#[derive(Clone)]
pub struct Tile {
    pub bytes: Rc<[u8]>,
    pub origin: P,
    pub sea: bool,
}

/// What has been read, for the curious and for the tests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reads {
    pub tiles: u32,
    pub pages: u32,
    pub bytes: u32,
}

pub struct Map {
    source: Box<dyn Source>,
    pub header: Header,
    pages: Vec<Page>,
    tiles: Vec<Kept>,
    clock: u32,
    /// No pictures of the ground are wanted, so pages may have their room.
    searching: bool,
    pub reads: Reads,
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
        Ok(Self { source, header, pages: Vec::new(), tiles: Vec::new(), clock: 0, searching: false, reads: Reads::default() })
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

    /// `None`: nothing there, or it can't be read.
    pub fn tile(&mut self, level: u8, col: i32, row: i32) -> Option<Tile> {
        let l = *self.header.levels.get(level as usize)?;
        if col < 0 || row < 0 || col >= l.cols as i32 || row >= l.rows as i32 {
            return None;
        }
        self.clock += 1;
        let key = (level, col as u16, row as u16);
        if let Some(k) = self.tiles.iter_mut().find(|k| k.key == key) {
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
        let tile = match at {
            0 => return None,
            ALL_SEA => Tile { bytes: Rc::from(&[][..]), origin, sea: true },
            _ => {
                let start = self.place(TILES, at, n)?;
                let mut bytes = alloc::vec![0; n];
                self.reads.tiles += 1;
                self.reads.bytes += n as u32;
                if !self.source.read(start, &mut bytes) {
                    return None;
                }
                Tile { bytes: bytes.into(), origin, sea: false }
            }
        };
        // A search is over: its pages go.
        if core::mem::take(&mut self.searching) && self.pages.len() > PAGES {
            self.pages.sort_by_key(|p| core::cmp::Reverse(p.used));
            self.pages.truncate(PAGES);
            self.pages.shrink_to_fit();
        }
        let mut total = n + self.tiles.iter().map(|k| k.tile.bytes.len() + 48).sum::<usize>();
        while total > TILE_BYTES && !self.tiles.is_empty() {
            let old = (0..self.tiles.len()).min_by_key(|&i| self.tiles[i].used).unwrap_or(0);
            total -= self.tiles.swap_remove(old).tile.bytes.len() + 48;
        }
        self.tiles.push(Kept { key, used: self.clock, tile: tile.clone() });
        Some(tile)
    }

    /// Where `n` bytes at `at` of a section are in the file.
    fn place(&self, section: usize, at: u32, n: usize) -> Option<u32> {
        let (start, len) = *self.header.sections.get(section.min(SECTIONS))?;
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
        let mut bytes = if self.pages.len() < if self.searching { MOST_PAGES } else { PAGES } {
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
        self.searching = true;
    }

    /// Let go of what is kept.
    pub fn forget(&mut self) {
        self.pages = Vec::new();
        self.tiles = Vec::new();
    }
}
