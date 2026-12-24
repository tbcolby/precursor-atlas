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
pub const MOST_TRIPS: usize = 20;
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
    /// The corner one is walking to, and how many decimeters one has come from the one before.
    pub step: u32,
    pub along: u32,
    /// Between the two, in order. One without a name isn't a stop: it only says
    /// which way to go.
    pub stops: Vec<Place>,
    /// Of a round walk the length asked for, in decimetres, and which one it is.
    pub round: u32,
    pub turn: u32,
    /// A line from a file that isn't made of streets, instead of a way by them.
    pub line: Vec<P>,
    /// What someone called it.
    pub name: String,
}

/// A trip that was kept.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptTrip {
    pub map: String,
    pub mode: u8,
    pub journey: Journey,
}

impl Journey {
    pub fn between(from: Place, to: Place) -> Self { Self { from, to, ..Default::default() } }

    /// No longer than this app makes them, whatever the file says.
    fn trimmed(mut self) -> Self {
        self.stops.truncate(60);
        self.line.truncate(400);
        if self.line.len() < 2 {
            self.line.clear();
        }
        self
    }
}

pub(crate) fn sound(j: Option<Journey>) -> Option<Journey> { j.map(Journey::trimmed) }

/// Where one was on a map that isn't open now.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Left {
    pub map: String,
    pub centre: Option<P>,
    pub shift: u8,
    pub here: Option<P>,
    pub journey: Option<Journey>,
    /// The places of the trip being put together, and whether it goes back.
    pub plan: Vec<Place>,
    pub home: bool,
}

/// Fields that are missing get their usual value, and unknown ones are passed over,
/// so what an older version wrote always opens.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub version: u32,
    /// The map that was open last. Up to the plan the rest belongs to it.
    pub map: String,
    pub centre: Option<P>,
    pub shift: u8,
    /// Until 0.7 the only choice. Now true if miles were chosen, whatever the place.
    pub miles: bool,
    /// 0 as people do where the map is, 1 miles, 2 kilometers.
    pub units: u8,
    /// 0 as people do there, 1 to 12, 2 to 24.
    pub clock: u8,
    /// Millimeters of a step, 0 as long as nobody has walked, and whether not to count them.
    pub stride: u32,
    pub no_steps: bool,
    /// Large letters on every page.
    pub big: bool,
    /// How the map is drawn: 0 engraved, 1 bold, 2 night, 3 hiking.
    pub look: u8,
    /// 0 on foot, 1 by bike, 2 by car.
    pub mode: u8,
    pub here: Option<P>,
    pub journey: Option<Journey>,
    pub plan: Vec<Place>,
    pub home: bool,
    pub pins: Vec<Pin>,
    pub trips: Vec<KeptTrip>,
    /// The same for other maps, the last one left first.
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
