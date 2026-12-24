//! The Precursor's end: call the computer, take a map piece by piece, check it.

use std::io::{Read, Write};

use atlas_core::format::{Header, HEADER};
use atlas_core::shelf::{self, piece, Card, Shelf};
use sha2::{Digest, Sha256};

use crate::wire::{Code, LinkError, Talk, PORT};
use crate::{hex, words, Answer, Ask, CHUNK, PART, WORDS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    Line(LinkError),
    /// You said so.
    Stopped,
    /// What was offered can't be right.
    Offer,
    /// Storage said no: full, or its compartment closed.
    Storage,
    /// Something else came out of storage than went in.
    Damaged,
}

impl Trouble {
    pub fn text(self) -> &'static str {
        match self {
            Self::Line(e) => e.text(),
            Self::Stopped => "Stopped. What came so far is kept.",
            Self::Offer => "What your computer offers isn't a map for this Atlas.",
            Self::Storage => "Storage didn't take it. Is there room? What came so far is kept.",
            Self::Damaged => "What was stored came out damaged. It isn't used.",
        }
    }

    /// Is it worth calling again by itself?
    pub fn passes(self) -> bool { matches!(self, Self::Damaged | Self::Line(LinkError::Line | LinkError::Left)) }
}

impl From<LinkError> for Trouble {
    fn from(e: LinkError) -> Self { Self::Line(e) }
}

/// How far it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Getting { done: u32, of: u32 },
    Checking { done: u32, of: u32 },
}

/// Call a computer: an address, with a port or without.
#[cfg(not(target_family = "wasm"))]
pub fn connect(address: &str) -> Result<std::net::TcpStream, LinkError> {
    use std::io::ErrorKind;
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;

    let with_port = if address.contains(':') { address.into() } else { format!("{address}:{PORT}") };
    let at = with_port.to_socket_addrs().ok().and_then(|mut a| a.next()).ok_or(LinkError::NoName)?;
    let s = TcpStream::connect_timeout(&at, Duration::from_secs(10)).map_err(|e| match e.kind() {
        ErrorKind::ConnectionRefused => LinkError::Closed,
        ErrorKind::NetworkUnreachable | ErrorKind::NetworkDown | ErrorKind::AddrNotAvailable => LinkError::NoNetwork,
        _ => LinkError::Line,
    })?;
    s.set_read_timeout(Some(Duration::from_secs(20)))?;
    s.set_write_timeout(Some(Duration::from_secs(20)))?;
    Ok(s)
}

/// A web page can't call anyone.
#[cfg(target_family = "wasm")]
pub fn connect(address: &str) -> Result<std::io::Cursor<Vec<u8>>, LinkError> {
    let _ = (address, PORT);
    Err(LinkError::NoNetwork)
}

pub fn call<S: Read + Write>(line: S, code: &Code, random: [u8; 32]) -> Result<Talk<S>, LinkError> { Talk::call(line, code, random) }

pub fn ask<S: Read + Write>(talk: &mut Talk<S>, what: &Ask) -> Result<Answer, LinkError> {
    talk.send(&words(what)?)?;
    match talk.receive()?.split_first() {
        Some((&WORDS, b)) => serde_json::from_slice(b).map_err(|_| LinkError::Garbled),
        _ => Err(LinkError::Garbled),
    }
}

/// Bring a map over, or what is still missing of it, and check it. `tell` hears how
/// far it is and says whether to go on.
pub fn fetch<S: Read + Write>(talk: &mut Talk<S>, card: &Card, shelf: &mut dyn Shelf, tell: &mut dyn FnMut(Step) -> bool) -> Result<(), Trouble> {
    bring(talk, card, shelf, tell)?;
    match keep(card, shelf, tell) {
        Err(Trouble::Damaged) => {
            bring(talk, card, shelf, tell)?;
            keep(card, shelf, tell)
        }
        done => done,
    }
}

/// The first half, the only one that needs the line.
pub fn bring<S: Read + Write>(talk: &mut Talk<S>, card: &Card, shelf: &mut dyn Shelf, tell: &mut dyn FnMut(Step) -> bool) -> Result<(), Trouble> {
    if !card.makes_sense() {
        return Err(Trouble::Offer);
    }
    if shelf::whole(shelf, &card.id).is_some_and(|c| c.hashes == card.hashes) {
        shelf::tidy(shelf, &card.id);
        return Ok(());
    }
    if !shelf::start(shelf, card) {
        return Err(Trouble::Storage);
    }
    (0..card.pieces()).try_for_each(|n| get(talk, card, n, shelf, tell))
}

/// The second: read all of it back, and offer it from now on. Hang up before, for it
/// takes a while, and a line that is silent for long goes dead. After `Damaged` the
/// pieces that were bad are gone, and `bring` gets them again.
pub fn keep(card: &Card, shelf: &mut dyn Shelf, tell: &mut dyn FnMut(Step) -> bool) -> Result<(), Trouble> {
    if shelf::whole(shelf, &card.id).is_some_and(|c| c.hashes == card.hashes) {
        return Ok(());
    }
    let bad = check(card, shelf, tell)?;
    if !bad.is_empty() {
        for n in bad {
            shelf.remove(&piece(&card.id, n));
        }
        return Err(Trouble::Damaged);
    }
    let mut head = vec![0; HEADER];
    let real = shelf.read(&piece(&card.id, 0), 0, &mut head) && Header::read(&head).is_ok_and(|h| h.length == card.size && format!("{:08x}", h.id) == card.id);
    if !real {
        shelf::remove(shelf, &card.id);
        return Err(Trouble::Offer);
    }
    if shelf::finish(shelf, card) { Ok(()) } else { Err(Trouble::Storage) }
}

fn get<S: Read + Write>(talk: &mut Talk<S>, card: &Card, n: u32, shelf: &mut dyn Shelf, tell: &mut dyn FnMut(Step) -> bool) -> Result<(), Trouble> {
    let (name, long, start) = (piece(&card.id, n), card.length(n), n * shelf::PIECE);
    if !tell(Step::Getting { done: start, of: card.size }) {
        return Err(Trouble::Stopped);
    }
    if shelf.size(&name) == Some(long) {
        return Ok(());
    }
    if !shelf.begin(&name, long) {
        return Err(Trouble::Storage);
    }
    // Making room may have taken long. Whoever hears this knows if the line still lives.
    if !tell(Step::Getting { done: start, of: card.size }) {
        return Err(Trouble::Stopped);
    }
    let mut at = 0;
    while at < long {
        let len = CHUNK.min(long - at);
        talk.send(&words(&Ask::Part { id: card.id.clone(), at: start + at, len })?)?;
        let got = talk.receive()?;
        let part = match got.split_first() {
            Some((&PART, b)) if b.len() == len as usize => b,
            // It has another map by now.
            Some((&WORDS, _)) => return Err(Trouble::Offer),
            _ => return Err(LinkError::Garbled.into()),
        };
        if !shelf.add(part) {
            return Err(Trouble::Storage);
        }
        at += len;
        if !tell(Step::Getting { done: start + at, of: card.size }) {
            return Err(Trouble::Stopped);
        }
    }
    if shelf.settle() { Ok(()) } else { Err(Trouble::Storage) }
}

/// Read everything back and compare. Gives the pieces that differ.
fn check(card: &Card, shelf: &mut dyn Shelf, tell: &mut dyn FnMut(Step) -> bool) -> Result<Vec<u32>, Trouble> {
    let mut bad = Vec::new();
    let mut b = vec![0; 16 * 1024];
    for n in 0..card.pieces() {
        let (name, long) = (piece(&card.id, n), card.length(n));
        let (mut sum, mut at) = (Sha256::new(), 0);
        while at < long {
            let len = (b.len() as u32).min(long - at);
            if !shelf.read(&name, at, &mut b[..len as usize]) {
                return Err(Trouble::Storage);
            }
            sum.update(&b[..len as usize]);
            at += len;
            if at % (64 * 1024) == 0 && !tell(Step::Checking { done: n * shelf::PIECE + at, of: card.size }) {
                return Err(Trouble::Stopped);
            }
        }
        if hex(&sum.finalize()) != card.hashes[n as usize] {
            bad.push(n);
        }
    }
    Ok(bad)
}
