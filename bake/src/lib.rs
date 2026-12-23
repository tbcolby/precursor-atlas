//! Turns a described piece of the world into a map file for Atlas.

pub mod build;
pub mod graph;
pub mod index;
#[allow(clippy::type_complexity, clippy::needless_range_loop, clippy::approx_constant)]
pub mod island;
pub mod names;
pub mod osm;
pub mod shapes;
pub mod world;

/// A square to keep, `km` kilometres each way from its middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cut {
    pub lat: f64,
    pub lon: f64,
    pub km: f64,
}

/// What is on a map that was made.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    pub streets: usize,
    pub places: usize,
    pub houses: usize,
}

/// Make a map file of OpenStreetMap data, XML or PBF, whichever `bytes` are.
pub fn import(bytes: &[u8], title: &str, cut: Option<Cut>) -> Result<(Vec<u8>, Summary), String> {
    if cut.is_some() {
        return Err("Cutting isn't built yet.".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "This isn't an OpenStreetMap file. Use one that ends in .osm or .osm.pbf.")?;
    let world = osm::read(text, title)?;
    let summary = Summary { streets: world.streets(), places: world.things.len(), houses: world.houses.len() };
    Ok((build::build(&world).0, summary))
}
