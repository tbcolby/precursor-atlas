//! What is kept between visits.

use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use crate::canvas::P;
use crate::format::Mode;

pub const VERSION: u32 = 1;
pub const MOST_PINS: usize = 200;
pub const LONGEST_NOTE: usize = 60;

/// A place someone chose, and what they saw there.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub at: P,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Pin {
    /// Which map it is on.
    pub map: String,
    pub at: P,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Journey {
    pub from: Place,
    pub to: Place,
    /// The corner one is walking to.
    pub step: u32,
}

/// Fields that are missing get their usual value, and unknown ones are passed over,
/// so what an older version wrote always opens.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub version: u32,
    pub map: String,
    pub centre: Option<P>,
    pub shift: u8,
    pub miles: bool,
    /// 0 on foot, 1 by bike, 2 by car.
    pub mode: u8,
    pub here: Option<P>,
    pub journey: Option<Journey>,
    pub pins: Vec<Pin>,
    /// The first words have been read.
    pub greeted: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LoadError {
    /// Written by a newer version: use nothing of it and don't write over it.
    NewerVersion(u32),
}

pub fn mode(n: u8) -> Mode { Mode::ALL.get(n as usize).copied().unwrap_or(Mode::Foot) }

/// No more than `most` letters.
pub fn clip(s: &mut String, most: usize) {
    if let Some((i, _)) = s.char_indices().nth(most) {
        s.truncate(i);
    }
}
