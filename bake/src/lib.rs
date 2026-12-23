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
