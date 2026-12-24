//! Maps in the device's storage: in pieces, with a card for each that says what it is.
//!
//! `<id>.000`, `<id>.001` and so on are the pieces, 1 MB each. While a map is on its
//! way its card is `<id>.part`. Only when every piece has been checked is the card
//! written as `<id>`. A map that is all there can be looked at before that. Taking a map away goes the
//! other way round, so whenever the battery runs out there is either a whole map or
//! one that says it isn't.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use crate::map::Source;

pub const PIECE: u32 = 1 << 20;
/// No larger, whatever is offered.
pub const LARGEST: u32 = 60 << 20;
const PART: &str = ".part";

/// Somewhere that keeps bytes by name.
pub trait Shelf {
    /// All names. `None` if that can't be told now.
    fn names(&mut self) -> Option<Vec<String>>;
    fn size(&mut self, name: &str) -> Option<u32>;
    /// Fill `out` from `at`. False if that can't be done.
    fn read(&mut self, name: &str, at: u32, out: &mut [u8]) -> bool;
    /// An empty one of this name, `size` bytes to come, in place of an old one.
    fn begin(&mut self, name: &str, size: u32) -> bool;
    /// More bytes for the one begun last.
    fn add(&mut self, bytes: &[u8]) -> bool;
    /// What was written is to survive the battery.
    fn settle(&mut self) -> bool;
    fn remove(&mut self, name: &str) -> bool;
}

/// What is known of a map without opening it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub version: u8,
    pub id: String,
    pub title: String,
    pub size: u32,
    /// When it was made: seconds since 1970, by the computer's clock. 0: not known.
    pub made: u64,
    /// SHA-256 of each piece.
    pub hashes: Vec<String>,
}

impl Card {
    pub fn pieces(&self) -> u32 { self.size.div_ceil(PIECE) }

    /// Bytes in piece `n`.
    pub fn length(&self, n: u32) -> u32 { self.size.saturating_sub(n.saturating_mul(PIECE)).min(PIECE) }

    /// Can this be? Cards come over the line.
    pub fn makes_sense(&self) -> bool {
        self.version == 1
            && is_id(&self.id)
            && (1..=LARGEST).contains(&self.size)
            && self.hashes.len() == self.pieces() as usize
            && self.hashes.iter().all(|h| h.len() == 64)
            && self.title.chars().count() <= 60
            && !self.title.chars().any(char::is_control)
    }
}

/// Eight digits, as `Atlas::map_id` writes them. Names on the shelf are made of it.
fn is_id(id: &str) -> bool { id.len() == 8 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) }

pub fn piece(id: &str, n: u32) -> String { format!("{id}.{n:03}") }

/// A map on the shelf, or part of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub card: Card,
    pub whole: bool,
    /// Pieces that are there.
    pub have: u32,
}

impl Kept {
    /// Can it be opened? One that is all there can, even if nobody has checked it yet.
    pub fn usable(&self) -> bool { self.whole || self.card.size > 0 && self.have == self.card.pieces() }
}

fn card(shelf: &mut dyn Shelf, name: &str) -> Option<Card> {
    let size = shelf.size(name).filter(|&n| n < 64 * 1024)?;
    let mut b = alloc::vec![0; size as usize];
    let read = shelf.read(name, 0, &mut b);
    let card: Card = serde_json::from_slice(&b).ok().filter(|_| read)?;
    (card.makes_sense() && name.starts_with(&card.id)).then_some(card)
}

fn put_card(shelf: &mut dyn Shelf, name: &str, card: &Card) -> bool {
    let Ok(b) = serde_json::to_vec(card) else { return false };
    shelf.begin(name, b.len() as u32) && shelf.add(&b) && shelf.settle()
}

/// Everything there is, by title. `None` if that can't be told now.
pub fn list(shelf: &mut dyn Shelf) -> Option<Vec<Kept>> {
    let names = shelf.names()?;
    let mut out: Vec<Kept> = Vec::new();
    for id in names.iter().map(|n| n.split('.').next().unwrap_or("")).filter(|id| is_id(id)) {
        if out.iter().any(|k| k.card.id == id) {
            continue;
        }
        // A card that was being written when the battery ran out can't be read. The other
        // one is still there then.
        let done = card(shelf, id);
        let whole = done.is_some();
        // Pieces with no card still take up room: show them, so that they can go.
        let lost = || Card { id: id.to_string(), title: "Remains of a map".to_string(), ..Default::default() };
        let card = done.or_else(|| card(shelf, &format!("{id}{PART}"))).unwrap_or_else(lost);
        let have = names.iter().filter(|n| n.strip_prefix(id).and_then(|n| n.strip_prefix('.')).is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))).count() as u32;
        out.push(Kept { whole: whole && have == card.pieces(), card, have });
    }
    out.sort_by(|a, b| (!a.whole, a.card.title.to_lowercase(), &a.card.id).cmp(&(!b.whole, b.card.title.to_lowercase(), &b.card.id)));
    Some(out)
}

/// The card of a map that is all there and was checked.
pub fn whole(shelf: &mut dyn Shelf, id: &str) -> Option<Card> { here(shelf, id).filter(|h| h.1).map(|h| h.0) }

/// The card of a map that is all there, and whether it was checked. One that wasn't may
/// have wrong bytes in it. Every read is made to bear that, so it can be looked at.
pub fn here(shelf: &mut dyn Shelf, id: &str) -> Option<(Card, bool)> {
    if !is_id(id) {
        return None;
    }
    let (c, checked) = match card(shelf, id) {
        Some(c) => (c, true),
        None => (card(shelf, &format!("{id}{PART}"))?, false),
    };
    (0..c.pieces()).all(|n| shelf.size(&piece(id, n)) == Some(c.length(n))).then_some((c, checked))
}

/// The same map as was begun: go on with it. Another: begin again.
pub fn start(shelf: &mut dyn Shelf, new: &Card) -> bool {
    let name = format!("{}{PART}", new.id);
    if card(shelf, &name).is_some_and(|old| old.hashes == new.hashes) {
        return true;
    }
    remove(shelf, &new.id) && put_card(shelf, &name, new)
}

/// Every piece has been checked: from now on it is a map.
pub fn finish(shelf: &mut dyn Shelf, card: &Card) -> bool { put_card(shelf, &card.id, card) && shelf.remove(&format!("{}{PART}", card.id)) && shelf.settle() }

/// The battery may have run out between the two steps of `finish`.
pub fn tidy(shelf: &mut dyn Shelf, id: &str) {
    let part = format!("{id}{PART}");
    if shelf.size(&part).is_some() {
        shelf.remove(&part);
        shelf.settle();
    }
}

/// Take a map away, whole or not.
pub fn remove(shelf: &mut dyn Shelf, id: &str) -> bool {
    let Some(names) = shelf.names() else { return false };
    let mine = |n: &&String| n.split('.').next() == Some(id);
    if !names.iter().any(|n| mine(&n)) {
        return true;
    }
    let part = format!("{id}{PART}");
    // First it stops being a map, last it stops being there.
    if let Some(c) = card(shelf, id).filter(|_| !names.contains(&part)) {
        if !put_card(shelf, &part, &c) {
            return false;
        }
    }
    let gone = (!names.iter().any(|n| n == id) || shelf.remove(id)) && shelf.settle();
    gone && names.iter().filter(mine).filter(|n| *n != id && **n != part).all(|n| shelf.remove(n)) && (shelf.size(&part).is_none() || shelf.remove(&part)) && shelf.settle()
}

/// A map read from its pieces.
pub struct Pieces<S> {
    shelf: S,
    id: String,
    size: u32,
    /// Every byte is known to be as it was sent.
    pub checked: bool,
}

impl<S: Shelf> Pieces<S> {
    pub fn open(mut shelf: S, id: &str) -> Option<Self> {
        let (card, checked) = here(&mut shelf, id)?;
        Some(Self { shelf, id: card.id, size: card.size, checked })
    }
}

impl<S: Shelf> Source for Pieces<S> {
    fn read(&mut self, at: u32, out: &mut [u8]) -> bool {
        if at.checked_add(out.len() as u32).is_none_or(|end| end > self.size) {
            return false;
        }
        let (mut at, mut left) = (at, out);
        while !left.is_empty() {
            let n = left.len().min((PIECE - at % PIECE) as usize);
            let (now, rest) = left.split_at_mut(n);
            if !self.shelf.read(&piece(&self.id, at / PIECE), at % PIECE, now) {
                return false;
            }
            at += n as u32;
            left = rest;
        }
        true
    }

    fn size(&mut self) -> u32 { self.size }
}

/// A shelf in memory: for tests, and where there is no storage.
#[derive(Clone, Default)]
pub struct Loose {
    pub all: alloc::rc::Rc<core::cell::RefCell<alloc::collections::BTreeMap<String, Vec<u8>>>>,
    last: String,
}

impl Shelf for Loose {
    fn names(&mut self) -> Option<Vec<String>> { Some(self.all.borrow().keys().cloned().collect()) }

    fn size(&mut self, name: &str) -> Option<u32> { self.all.borrow().get(name).map(|b| b.len() as u32) }

    fn read(&mut self, name: &str, at: u32, out: &mut [u8]) -> bool {
        let all = self.all.borrow();
        let from = all.get(name).and_then(|b| b.get(at as usize..(at as usize).checked_add(out.len())?));
        from.map(|f| out.copy_from_slice(f)).is_some()
    }

    fn begin(&mut self, name: &str, size: u32) -> bool {
        self.last = name.to_string();
        self.all.borrow_mut().insert(self.last.clone(), Vec::with_capacity(size as usize));
        true
    }

    fn add(&mut self, bytes: &[u8]) -> bool { self.all.borrow_mut().get_mut(&self.last).map(|b| b.extend_from_slice(bytes)).is_some() }

    fn settle(&mut self) -> bool { true }

    fn remove(&mut self, name: &str) -> bool { self.all.borrow_mut().remove(name).is_some() }
}
