//! Turns a described piece of the world into a map file for Atlas.

pub mod build;
pub mod feed;
pub mod graph;
pub mod gtfs;
pub mod hours;
pub mod index;
pub mod inflate;
#[allow(clippy::type_complexity, clippy::needless_range_loop, clippy::approx_constant)]
pub mod island;
pub mod island_times;
pub mod names;
pub mod osm;
pub mod pbf;
pub mod places;
pub mod shapes;
pub mod sides;
pub mod tidy;
pub mod times;
pub mod world;
pub mod xml;

/// A square to keep, `km` kilometres each way from its middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cut {
    pub lat: f64,
    pub lon: f64,
    pub km: f64,
}

impl Cut {
    /// West, south, east and north of it, in degrees.
    pub fn square(&self) -> Result<feed::Bounds, String> { osm::square(*self) }
}

/// What is on a map that was made.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    pub streets: usize,
    pub places: usize,
    pub houses: usize,
}

/// A map larger than this is slow to bring over and takes much of the device's room.
pub const LARGE: usize = 20 << 20;

/// If a map came out larger than that: a distance that would do, about.
pub fn smaller(size: usize, km: f64) -> Option<f64> { (size > LARGE).then(|| (km * (LARGE as f64 / size as f64).sqrt() * 0.95 * 10.0).floor() / 10.0) }

/// Make a map file of OpenStreetMap data, XML or PBF, whichever `bytes` are.
pub fn import(bytes: &[u8], title: &str, cut: Option<Cut>) -> Result<(Vec<u8>, Summary), String> { import_from(&mut &*bytes, title, cut) }

/// The same without holding a packed file in memory: it is read in blocks.
pub fn import_from(from: &mut dyn feed::Bytes, title: &str, cut: Option<Cut>) -> Result<(Vec<u8>, Summary), String> { join(&mut [("", from)], title, cut) }

/// One map of several files, each with a name for when something is wrong with it. Where
/// they overlap or meet, streets go on from one to the next.
pub fn join(files: &mut [(&str, &mut dyn feed::Bytes)], title: &str, cut: Option<Cut>) -> Result<(Vec<u8>, Summary), String> {
    let mut all = Vec::new();
    for (name, from) in files {
        all.push(open(*from).map_err(|e| if name.is_empty() { sentence(e) } else { format!("{name}: {}", sentence(e)) })?);
    }
    let world = osm::read_from(&mut feed::Several(all), title, cut).map_err(sentence)?;
    let summary = Summary { streets: world.streets(), places: world.things.len(), houses: world.houses.len() };
    Ok((build::build(&world).0, summary))
}

fn open(from: &mut dyn feed::Bytes) -> Result<Box<dyn feed::Feed + '_>, String> {
    let mut start = vec![0; from.size().min(64) as usize];
    from.read(0, &mut start)?;
    let other = match &start[..] {
        [] => "this file is empty",
        [0x1F, 0x8B, ..] => "this file is packed with gzip. Unpack it first, or take the one that ends in .osm.pbf",
        [b'B', b'Z', b'h', ..] => "this file is packed with bzip2. Unpack it first, or take the one that ends in .osm.pbf",
        [b'P', b'K', 3, 4, ..] => "this is a zip file. Unpack it first",
        [b'A', b'T', b'L', b'M', b'A', b'P', ..] => "this is a finished map already. Open it as it is",
        _ => "",
    };
    if !other.is_empty() {
        return Err(other.into());
    }
    if pbf::is_pbf(&start) {
        return Ok(Box::new(pbf::Pbf::open(from)?));
    }
    let text = start.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&start);
    if !text.trim_ascii_start().starts_with(b"<") {
        return Err("this isn't an OpenStreetMap file. Use one that ends in .osm or .osm.pbf".into());
    }
    let mut all = vec![0; usize::try_from(from.size()).map_err(|_| "this file is too large to read here")?];
    from.read(0, &mut all)?;
    let text = String::from_utf8(all).map_err(|_| "this file has letters that can't be read. It should be UTF-8")?;
    Ok(Box::new(xml::Xml(text.into())))
}

/// With a capital and a full stop.
fn sentence(s: String) -> String {
    let mut c = s.chars();
    let first = c.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    let end = if s.ends_with(['.', '?', '!']) { "" } else { "." };
    first + c.as_str() + end
}
