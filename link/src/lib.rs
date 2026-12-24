//! How a map goes from a computer to Atlas.

pub mod fetch;
pub mod serve;
pub mod wire;

use atlas_core::shelf::Card;
use serde::{Deserialize, Serialize};
use wire::LinkError;

/// Bytes of a map in one answer.
pub const CHUNK: u32 = 32 * 1024;

/// What the Precursor may ask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    /// How do things stand?
    Look,
    /// Part of a map: `len` bytes from `at`.
    Part { id: String, at: u32, len: u32 },
    /// Make a map of a place: a zip code, a few of them, or a latitude and longitude. The computer
    /// has to look for it on the internet.
    Make { place: String, quarter_miles: u32 },
    /// The walk that is offered, a GPX file.
    Walk,
    /// Keep this walk. Not longer than `LONGEST_WALK`.
    Keep { name: String, gpx: String },
}

/// Bytes of a GPX file that go through in one message.
pub const LONGEST_WALK: usize = 32 * 1024;

/// What the computer answers, but for the parts of a map, which come as they are.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Answer {
    Nothing,
    Working(String),
    Ready(Card),
    /// A GPX file, no longer than `LONGEST_WALK`.
    Walk(String),
    /// It is kept, in a file of this name.
    Kept(String),
    /// It didn't work, and why, in a sentence.
    No(String),
}

const WORDS: u8 = 0;
const PART: u8 = 1;

pub(crate) fn words(what: &impl Serialize) -> Result<Vec<u8>, LinkError> {
    let mut b = vec![WORDS];
    b.extend(serde_json::to_vec(what).map_err(|_| LinkError::Garbled)?);
    Ok(b)
}

pub fn sha256(b: &[u8]) -> String { hex(sha2::Digest::finalize(<sha2::Sha256 as sha2::Digest>::new_with_prefix(b)).as_slice()) }

pub(crate) fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }

/// What there is to say about a finished map file, or why it isn't one.
pub fn card(map: &[u8], made: u64) -> Result<Card, &'static str> {
    use atlas_core::{format, shelf};
    let head = atlas_core::map::Map::whole(map.to_vec())?.header;
    let title: String = head.title.chars().filter(|c| !c.is_control()).take(60).collect();
    let map = &map[..head.length as usize];
    if map.len() > shelf::LARGEST as usize {
        return Err("This map is too large for the device. Make it of a smaller piece.");
    }
    debug_assert_eq!(format::crc32(&map[1024..]), head.id);
    Ok(Card { version: 1, id: format!("{:08x}", head.id), title, size: map.len() as u32, made, hashes: map.chunks(shelf::PIECE as usize).map(sha256).collect() })
}
