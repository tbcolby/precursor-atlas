use atlas_bake::{build, island, names::Dice, world::World};
use atlas_core::map::Map;

#[allow(dead_code)]
pub struct Big {
    pub world: World,
    pub bytes: &'static [u8],
}

/// The island of more than ten thousand streets, made anew for each test file.
#[allow(dead_code)]
pub fn big() -> Big {
    let world = island::make(&island::Plan::big());
    let bytes: &'static [u8] = Box::leak(build::build(&world).0.into_boxed_slice());
    Big { world, bytes }
}

pub fn open(bytes: &'static [u8]) -> Map { Map::open(Box::new(bytes)).expect("a good map") }

#[allow(dead_code)]
pub fn dice(seed: u64) -> Dice { Dice::new(seed) }

#[allow(dead_code)]
pub mod city;

/// A dense town of 28 by 28 blocks, 3.5 km across.
#[allow(dead_code)]
pub fn city() -> Map { open(Box::leak(city_bytes().into_boxed_slice())) }

#[allow(dead_code)]
pub fn city_bytes() -> Vec<u8> { build::build(&atlas_bake::osm::read(&city::osm(28), "Great Dunmarrow").unwrap()).0 }

#[allow(dead_code)]
pub mod feed;
