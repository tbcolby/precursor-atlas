//! Reads numbers one after another from a section of the map, wherever it is kept.

use alloc::string::String;
use alloc::vec::Vec;

use crate::map::Map;

pub struct Stream<'a> {
    map: &'a mut Map,
    section: usize,
    /// Where the next byte that isn't in `buf` is.
    at: u32,
    buf: [u8; 64],
    pos: usize,
    len: usize,
}

impl<'a> Stream<'a> {
    pub fn new(map: &'a mut Map, section: usize, at: u32) -> Self { Self { map, section, at, buf: [0; 64], pos: 0, len: 0 } }

    pub fn u8(&mut self) -> Option<u8> {
        if self.pos == self.len {
            self.len = self.map.read(self.section, self.at, &mut self.buf);
            self.pos = 0;
            self.at += self.len as u32;
        }
        let b = *self.buf[..self.len].get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    /// A number of `n` bytes, lowest first.
    pub fn fixed(&mut self, n: usize) -> Option<u32> { (0..n).try_fold(0, |v, i| Some(v | (self.u8()? as u32) << (8 * i))) }

    pub fn i32(&mut self) -> Option<i32> { self.fixed(4).map(|v| v as i32) }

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

    pub fn zig(&mut self) -> Option<i32> { self.var().map(|v| (v >> 1) as i32 ^ -((v & 1) as i32)) }

    pub fn text(&mut self) -> Option<String> {
        let n = self.u8()?;
        let bytes: Option<Vec<u8>> = (0..n).map(|_| self.u8()).collect();
        String::from_utf8(bytes?).ok()
    }
}
