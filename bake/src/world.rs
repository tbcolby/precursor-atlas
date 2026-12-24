//! What a map is made from, whether read or invented. Everything is in the
//! map's own units, `y` growing southwards.

use atlas_core::canvas::P;
use atlas_core::format::{Kind, Road, SCALES};

pub struct Way {
    /// Numbers of `World::nodes`. Ways meet where they share one.
    pub nodes: Vec<u32>,
    pub road: Road,
    pub name: String,
    /// Which `World::things` it is in.
    pub town: Option<usize>,
    pub one_way: bool,
    /// Bicycles may go both ways all the same.
    pub bike_both: bool,
    pub roundabout: bool,
    pub bridge: bool,
    /// `Mode::bit` of all who may use it.
    pub access: u8,
    /// The street whose pavement this is. It has its name from there.
    pub beside: Option<usize>,
    /// Not worth drawing from further off: a drive, a pavement, a lane between parked cars.
    pub minor: bool,
}

pub struct Area {
    /// One of `format::part`.
    pub part: u8,
    /// Rings inside rings are holes.
    pub rings: Vec<Vec<P>>,
}

pub struct Line {
    pub part: u8,
    /// Metres wide, for rivers.
    pub wide: u8,
    pub name: String,
    pub points: Vec<P>,
}

/// Something with a name, or a hill.
#[derive(Clone)]
pub struct Thing {
    pub kind: Kind,
    pub rank: u8,
    pub name: String,
    pub at: P,
    pub town: Option<usize>,
    /// When it is open, in OpenStreetMap's way of writing.
    pub hours: String,
    /// Metres above the sea, of a hill.
    pub height: Option<i32>,
}

/// A house and the way it stands on.
pub struct House {
    pub way: usize,
    pub number: u32,
    pub at: P,
}

/// Coming along `from`, at `via`, one may not turn into `to` (or into nothing else, if `only`).
pub struct Ban {
    pub from: usize,
    pub via: u32,
    pub to: usize,
    pub only: bool,
    pub modes: u8,
}

pub struct World {
    pub title: String,
    pub credit: String,
    pub note: String,
    /// Where on the globe (0, 0) is.
    pub corner: Option<atlas_core::geo::Corner>,
    pub min: P,
    pub max: P,
    pub start: P,
    pub shift: u8,
    pub scale: [u32; SCALES],
    pub nodes: Vec<P>,
    pub ways: Vec<Way>,
    pub areas: Vec<Area>,
    pub lines: Vec<Line>,
    pub things: Vec<Thing>,
    pub houses: Vec<House>,
    pub bans: Vec<Ban>,
}

impl World {
    /// Streets with a name, each counted once a town.
    pub fn streets(&self) -> usize {
        let named = self.ways.iter().filter(|w| !w.name.is_empty());
        named.map(|w| (&w.name, w.town)).collect::<std::collections::HashSet<_>>().len()
    }
}
