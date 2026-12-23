//! The search index: a record for every name, and a sorted list of words.
use crate::world::World;
#[derive(Default)]
pub struct Index { pub root: Vec<u8>, pub pages: Vec<u8>, pub records: Vec<u8> }
pub fn build(_w: &World) -> Index { Index::default() }
