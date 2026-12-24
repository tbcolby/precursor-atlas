//! Writing to the PDDB the way the standard library's files do. A write through
//! `PddbKey` makes the PDDB put its whole table of pages away each time, for every
//! 4 KB. Here it does so when it is asked to, once for each piece of a map.

use xous::{MemoryFlags, MemoryRange, Message, Result as Said, CID};

/// Its name, and what it calls these three, are what the standard library goes by too.
const PDDB: &str = "_Plausibly Deniable Database_";
const OPEN: usize = 30;
const WRITE: usize = 32;
const CLOSE: usize = 34;
const PAGE: usize = 4096;
/// What is handed over in one go.
const MOST: usize = 8 * PAGE;

pub struct File {
    conn: CID,
    fd: usize,
    room: Room,
}

/// Pages that can be lent to another program.
struct Room(MemoryRange);

impl Room {
    fn new() -> Option<Self> { xous::map_memory(None, None, MOST, MemoryFlags::R | MemoryFlags::W).ok().map(Self) }

    fn bytes(&mut self) -> &mut [u8] {
        // Safety: the range is ours, and any byte is a good u8.
        unsafe { self.0.as_slice_mut() }
    }

    /// Lend the first `pages`, and get back how many bytes the other end speaks of.
    fn lend(&mut self, conn: CID, op: usize, pages: usize, valid: usize) -> Option<usize> {
        // Safety: a part of a range that is ours.
        let part = unsafe { MemoryRange::new(self.0.as_ptr() as usize, pages * PAGE) }.ok()?;
        match xous::send_message(conn, Message::new_lend_mut(op, part, None, xous::MemorySize::new(valid))) {
            // An offset is an error's number.
            Ok(Said::MemoryReturned(None, n)) => Some(n.map_or(0, |n| n.get())),
            _ => None,
        }
    }
}

impl Drop for Room {
    fn drop(&mut self) { xous::unmap_memory(self.0).ok(); }
}

impl File {
    /// A key that is there already, from its beginning.
    pub fn open(basis: &str, dict: &str, key: &str) -> Option<Self> {
        let conn = xous_names::XousNames::new().ok()?.request_connection_blocking(PDDB).ok()?;
        let mut room = Room::new()?;
        let path = format!(":{basis}:{dict}:{key}");
        // Magic, what follows, the path; then five times no, no size, no one to call back.
        let mut ask = 0x344c_b6cau32.to_le_bytes().to_vec();
        ask.extend(b"KyOQ");
        ask.extend((path.len() as u32).to_le_bytes());
        ask.extend(path.as_bytes());
        ask.extend([0; 5]);
        ask.resize(ask.len().next_multiple_of(8) + 9, 0);
        let page = room.bytes().get_mut(..PAGE)?;
        page.fill(0);
        page.get_mut(..ask.len())?.copy_from_slice(&ask);
        room.lend(conn, OPEN, 1, 0)?;
        let b = room.bytes();
        (&b[4..8] == b"KyOR").then(|| usize::from(u16::from_le_bytes([b[8], b[9]]))).map(|fd| Self { conn, fd, room })
    }

    /// Goes on where the last write ended.
    pub fn write(&mut self, bytes: &[u8]) -> bool {
        bytes.chunks(MOST).all(|b| {
            self.room.bytes()[..b.len()].copy_from_slice(b);
            self.room.lend(self.conn, WRITE | self.fd << 16, b.len().div_ceil(PAGE), b.len()) == Some(b.len())
        })
    }
}

impl Drop for File {
    fn drop(&mut self) { xous::send_message(self.conn, Message::new_blocking_scalar(CLOSE | self.fd << 16, 0, 0, 0, 0)).ok(); }
}
