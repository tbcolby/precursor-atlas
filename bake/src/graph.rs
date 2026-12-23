//! Roads as something to find a way through.
use crate::world::World;
use crate::index::Index;
#[derive(Default)]
pub struct Graph { pub edges: Vec<u8>, pub junctions: Vec<u8>, pub grid: Vec<u8>, pub modes: [Vec<u8>;3] }
pub fn build(_w: &World, _i: &Index) -> Graph { Graph::default() }
