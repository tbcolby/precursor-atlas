//! What a file of OpenStreetMap data says, one thing after another, whichever
//! way it is written. A file is gone through several times, and little of it is
//! ever held.

/// All we ever ask about. Other keys are thrown away on the way in.
#[rustfmt::skip]
const KEYS: &[&str] = &[
    "abandoned", "access", "addr:housenumber", "addr:street", "amenity", "area", "bicycle", "boundary", "bridge", "building", "construction", "cycleway", "disused", "drinking_water", "ele", "except", "ferry",
    "foot", "footway", "highway", "historic", "int_name", "junction", "landuse", "layer", "leisure", "loc_name", "man_made", "motor_vehicle", "motorcar",
    "motorroad", "name", "name:en", "natural", "oneway", "oneway:bicycle", "opening_hours", "place", "population", "proposed", "railway", "ref", "restriction", "restriction:motorcar",
    "route", "service", "shop", "tourism", "tunnel", "type", "vehicle", "waterway", "width",
];

/// The same word, but one that stays. `None`: nothing we ask about.
pub fn key(k: &str) -> Option<&'static str> { KEYS.binary_search(&k).ok().map(|i| KEYS[i]) }

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tags(Vec<(&'static str, String)>);

impl Tags {
    /// Nothing: an empty text.
    pub fn get(&self, k: &'static str) -> &str {
        debug_assert!(key(k).is_some(), "{k} is thrown away");
        self.0.iter().find(|t| t.0 == k).map_or("", |t| t.1.as_str())
    }

    /// The last word on something counts.
    pub fn put(&mut self, k: &'static str, v: String) {
        match self.0.iter_mut().find(|t| t.0 == k) {
            Some(t) => t.1 = v,
            None => self.0.push((k, v)),
        }
    }

    pub fn is_empty(&self) -> bool { self.0.is_empty() }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Node,
    Way,
    Relation,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub sort: Sort,
    pub id: i64,
    pub role: String,
}

/// `West, south, east, north` in degrees.
pub type Bounds = [f64; 4];

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Bounds(Bounds),
    Node { id: i64, lon: f64, lat: f64, tags: Tags },
    Way { id: i64, nodes: Vec<i64>, tags: Tags },
    Relation { id: i64, members: Vec<Member>, tags: Tags },
}

/// Which of them one wants to hear about this time. The bounds always come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Want {
    pub nodes: bool,
    pub ways: bool,
    pub relations: bool,
}

pub trait Feed {
    fn pass(&mut self, want: Want, each: &mut dyn FnMut(Item) -> Result<(), String>) -> Result<(), String>;
}

/// Several files, one after another, as if they were one. What more than one of them
/// says is told more than once.
pub struct Several<'a>(pub Vec<Box<dyn Feed + 'a>>);

impl Feed for Several<'_> {
    fn pass(&mut self, want: Want, each: &mut dyn FnMut(Item) -> Result<(), String>) -> Result<(), String> { self.0.iter_mut().try_for_each(|f| f.pass(want, each)) }
}

/// Bytes that needn't be in memory.
pub trait Bytes {
    fn size(&self) -> u64;
    fn read(&mut self, at: u64, out: &mut [u8]) -> Result<(), String>;
}

impl Bytes for &[u8] {
    fn size(&self) -> u64 { self.len() as u64 }

    fn read(&mut self, at: u64, out: &mut [u8]) -> Result<(), String> {
        let from = usize::try_from(at).ok().and_then(|at| self.get(at..at.checked_add(out.len())?));
        out.copy_from_slice(from.ok_or("the file ends too early")?);
        Ok(())
    }
}

#[test]
fn keys_are_in_order() { assert!(KEYS.windows(2).all(|k| k[0] < k[1])); }
