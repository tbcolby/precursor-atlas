//! What is near: the things people look for, by what they are good for, in blocks
//! of neighbours. `core/src/near.rs` reads it.

use std::collections::HashMap;

use atlas_core::canvas::P;
use atlas_core::near::{group, BLOCK, GROUP, REST};

use crate::hours;
use crate::world::World;

/// Neighbours on the ground come near each other: the bits of both, in turn.
fn order(p: P) -> u64 {
    let spread = |v: i32| {
        let mut v = v as u32 as u64;
        for (by, mask) in [(16, 0x0000_FFFF_0000_FFFFu64), (8, 0x00FF_00FF_00FF_00FF), (4, 0x0F0F_0F0F_0F0F_0F0F), (2, 0x3333_3333_3333_3333), (1, 0x5555_5555_5555_5555)] {
            v = (v | v << by) & mask;
        }
        v
    };
    spread(p.0) | spread(p.1) << 1
}

/// The places and their hours. `records`: for each thing where its name is, plus one.
pub fn build(world: &World, records: &[u32]) -> (Vec<u8>, Vec<u8>) {
    let mut pool: Vec<u8> = Vec::new();
    let mut known: HashMap<Vec<u8>, u32> = HashMap::new();
    let mut groups: Vec<Vec<(P, [u32; 2])>> = vec![Vec::new(); REST + 1];
    for (i, t) in world.things.iter().enumerate() {
        let when = hours::read(&t.hours).map_or(0, |h| {
            let mut b = Vec::new();
            hours::write(&h, &mut b);
            *known.entry(b).or_insert_with_key(|b| {
                pool.extend(b);
                (pool.len() - b.len()) as u32 + 1
            })
        });
        // Three bytes hold it. More than that nobody has.
        let when = if when < 1 << 24 { when } else { 0 };
        let g = group(t.kind);
        if g < REST || when > 0 {
            groups[g].push((t.at, [records[i], when << 8 | t.kind as u32]));
        }
    }
    let mut out = vec![groups.len() as u8, 0, 0, 0];
    let mut at = out.len() + groups.len() * GROUP;
    let mut body: Vec<u8> = Vec::new();
    for g in &mut groups {
        g.sort_by_key(|e| (order(e.0), e.1));
        out.extend((at as u32).to_le_bytes());
        out.extend((g.len() as u32).to_le_bytes());
        let start = body.len();
        for b in g.chunks(BLOCK) {
            let (x, y) = (b.iter().map(|e| e.0 .0), b.iter().map(|e| e.0 .1));
            for v in [x.clone().min(), y.clone().min(), x.max(), y.max()] {
                body.extend(v.unwrap_or(0).to_le_bytes());
            }
        }
        for (p, rest) in g.iter() {
            [p.0, p.1].iter().for_each(|v| body.extend(v.to_le_bytes()));
            rest.iter().for_each(|v| body.extend(v.to_le_bytes()));
        }
        at += body.len() - start;
    }
    out.extend(body);
    (out, pool)
}
