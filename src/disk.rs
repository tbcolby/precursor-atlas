//! Maps in the PDDB. The appkit's `Store` reads and writes whole keys; a map is far
//! larger than this app's memory, so here keys are read from the middle.

use std::cell::RefCell;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};

use atlas_core::shelf::Shelf;

use crate::file::File;

const DICT: &str = "atlas.maps";

pub struct Disk {
    pddb: pddb::Pddb,
    /// The key begun last.
    begun: RefCell<Option<Begun>>,
}

struct Begun {
    name: String,
    size: u32,
    home: String,
    /// How much of it is written.
    at: u64,
    /// The quick way in, if there is one.
    file: Option<File>,
}

impl Default for Disk {
    fn default() -> Self { Self { pddb: pddb::Pddb::new(), begun: RefCell::new(None) } }
}

impl Clone for Disk {
    fn clone(&self) -> Self { Self::default() }
}

impl Disk {
    fn key(&self, name: &str) -> std::io::Result<pddb::PddbKey<'_>> { self.pddb.get(DICT, name, None, false, false, None, None::<fn()>) }

    fn basis(&self, name: &str) -> Option<String> { self.key(name).and_then(|k| k.attributes()).ok().map(|a| a.basis) }

    /// Take a key away. The PDDB writes down every page it lets go, in a log with room
    /// for 3,328, and stops for good when that is full (seen in 0.10.2: `fast_space_free`
    /// doesn't look). A piece is 260 pages. So the log is emptied before each one.
    fn drop_key(&self, name: &str, basis: &str) -> bool {
        self.pddb.flush_space_update();
        self.pddb.delete_key(DICT, name, Some(basis)).is_ok()
    }

    /// All of a map belongs in one compartment: where its card is, or, for a new
    /// one, where the PDDB puts new things now.
    fn home(&self, name: &str) -> Option<String> {
        let id = name.split('.').next().unwrap_or(name);
        self.basis(&format!("{id}.part")).or_else(|| self.basis(id)).or_else(|| self.pddb.latest_basis())
    }
}

impl Shelf for Disk {
    fn names(&mut self) -> Option<Vec<String>> {
        // The PDDB lists keys for one program at a time.
        for _ in 0..20 {
            match self.pddb.list_keys(DICT, None) {
                Ok(all) => return Some(all),
                Err(e) if e.kind() == ErrorKind::NotFound => return Some(Vec::new()),
                Err(e) if e.kind() == ErrorKind::PermissionDenied => std::thread::sleep(std::time::Duration::from_millis(100)),
                Err(e) => {
                    log::warn!("can't list maps: {:?}", e.kind());
                    return None;
                }
            }
        }
        None
    }

    fn size(&mut self, name: &str) -> Option<u32> { self.key(name).and_then(|k| k.attributes()).ok().map(|a| a.len as u32) }

    fn read(&mut self, name: &str, at: u32, out: &mut [u8]) -> bool {
        let read = self.key(name).and_then(|mut k| {
            k.seek(SeekFrom::Start(at as u64))?;
            k.read_exact(out)
        });
        read.is_ok()
    }

    fn begin(&mut self, name: &str, size: u32) -> bool {
        // Making room can take so long that the line dies. After the next call it is there.
        if self.begun.borrow().as_ref().is_some_and(|b| b.name == name && b.size == size && b.at == 0) {
            return true;
        }
        self.begun.replace(None);
        let Some(home) = self.home(name) else { return false };
        // The PDDB can't shorten a key, so an old one goes first.
        if let Some(old) = self.basis(name) {
            if !self.drop_key(name, &old) {
                return false;
            }
        }
        match self.pddb.get(DICT, name, Some(&home), true, true, Some(size as usize), None::<fn()>) {
            Ok(_) => {
                *self.begun.borrow_mut() = Some(Begun { name: name.into(), size, file: File::open(&home, DICT, name), home, at: 0 });
                true
            }
            Err(e) => {
                log::warn!("can't begin a piece: {:?}", e.kind());
                false
            }
        }
    }

    fn add(&mut self, bytes: &[u8]) -> bool {
        let mut begun = self.begun.borrow_mut();
        let Some(Begun { name, home, at, file, .. }) = begun.as_mut() else { return false };
        if let Some(f) = file {
            *at += bytes.len() as u64;
            return f.write(bytes);
        }
        let wrote = self.pddb.get(DICT, name, Some(home), false, false, None, None::<fn()>).and_then(|mut k| {
            k.seek(SeekFrom::Start(*at))?;
            k.write_all(bytes)
        });
        *at += bytes.len() as u64;
        wrote.map_err(|e| log::warn!("can't write a piece: {:?}", e.kind())).is_ok()
    }

    fn settle(&mut self) -> bool {
        // The file is closed first.
        self.begun.replace(None);
        self.pddb.sync().is_ok()
    }

    fn remove(&mut self, name: &str) -> bool {
        self.begun.replace(None);
        match self.basis(name) {
            Some(b) => self.drop_key(name, &b),
            None => false,
        }
    }
}
