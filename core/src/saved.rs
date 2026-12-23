//! What is kept between visits.

use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use crate::canvas::P;
use crate::format::Mode;

/// 2: every map keeps its own place.
pub const VERSION: u32 = 2;
pub const MOST_PINS: usize = 200;
pub const MOST_LEFT: usize = 30;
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

/// Where one was on a map that isn't open now.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Left {
    pub map: String,
    pub centre: Option<P>,
    pub shift: u8,
    pub here: Option<P>,
    pub journey: Option<Journey>,
}

/// Fields that are missing get their usual value, and unknown ones are passed over,
/// so what an older version wrote always opens.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub version: u32,
    /// The map that was open last. The four after it belong to it.
    pub map: String,
    pub centre: Option<P>,
    pub shift: u8,
    pub miles: bool,
    /// 0 on foot, 1 by bike, 2 by car.
    pub mode: u8,
    pub here: Option<P>,
    pub journey: Option<Journey>,
    pub pins: Vec<Pin>,
    /// The same four for other maps, the last one left first.
    pub elsewhere: Vec<Left>,
    /// The map chosen last. Not the same as `map` while its compartment is closed.
    pub last: String,
    /// The address of the computer a map came from last.
    pub computer: String,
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
