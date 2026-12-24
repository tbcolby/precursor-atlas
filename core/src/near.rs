//! What there is around a place: water, toilets, something to eat, and whether it
//! is open.
//!
//! The map has these things a second time, by what they are good for. Each group
//! is in blocks of neighbours, and a table says which ground a block covers, so
//! that the nearest are found by reading a few blocks and not the whole town.

use alloc::vec::Vec;

use crate::canvas::{distance, P};
use crate::format::{Kind, Take, PLACES};
use crate::map::Map;
use crate::signs;

/// Things in a block, and bytes for each.
pub const BLOCK: usize = 64;
pub const ENTRY: usize = 16;
/// Bytes of the table: where a group's blocks begin and how many things it has.
pub const GROUP: usize = 8;
pub const BOX: usize = 16;

/// What people look for. The number is that in the file, so new ones go to the end.
pub const GROUPS: [(&str, Kind); 9] = [
    ("Something to eat", Kind::Restaurant),
    ("Water to drink", Kind::Drinking),
    ("Restrooms", Kind::Toilets),
    ("Groceries", Kind::Grocer),
    ("Pharmacies", Kind::Pharmacy),
    ("Doctors and hospitals", Kind::Hospital),
    ("Stations and stops", Kind::Station),
    ("ATMs and banks", Kind::Cash),
    ("Benches", Kind::Bench),
];
/// Not to be looked for here, but they have opening hours.
pub const REST: usize = GROUPS.len();

pub fn group(kind: Kind) -> usize {
    use Kind::*;
    match kind {
        Restaurant | Cafe | Pub | Bakery => 0,
        Drinking => 1,
        Toilets => 2,
        Grocer | Market => 3,
        Pharmacy => 4,
        Doctor | Hospital => 5,
        Station | BusStop | FerryPort => 6,
        Bank | Cash => 7,
        Bench => 8,
        _ => REST,
    }
}

/// Does it matter when it is open?
pub fn keeps_hours(kind: Kind) -> bool { !matches!(kind, Kind::Drinking | Kind::Bench | Kind::Station | Kind::BusStop | Kind::FerryPort | Kind::Cash | Kind::Hospital) }

pub fn sign(i: usize) -> &'static signs::Sign { signs::for_kind(GROUPS[i].1) }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Near {
    pub kind: Kind,
    pub at: P,
    /// Units from the place that was asked about.
    pub far: i64,
    /// Its record, if it has a name.
    pub record: Option<u32>,
    pub hours: Option<u32>,
}

/// Was this map made with them?
pub fn known(map: &Map) -> bool { map.section_len(PLACES) > 0 }

fn table(map: &mut Map, group: usize) -> Option<(u32, u32)> {
    if group >= map.get::<1>(PLACES, 0)?[0] as usize {
        return None;
    }
    let b = map.get::<GROUP>(PLACES, 4 + (group * GROUP) as u32)?;
    let mut t = Take::new(&b);
    Some((t.u32()?, t.u32()?))
}

fn off(p: P, lo: P, hi: P) -> i64 { distance(p, (p.0.clamp(lo.0, hi.0.max(lo.0)), p.1.clamp(lo.1, hi.1.max(lo.1)))) }

/// The nearest of a group that `keep` agrees to, nearest first, at most `most`,
/// within `reach` units.
pub fn nearest(map: &mut Map, group: usize, at: P, reach: i64, most: usize, mut keep: impl FnMut(&mut Map, &Near) -> bool) -> Vec<Near> {
    let mut out: Vec<Near> = Vec::new();
    let Some((start, n)) = table(map, group) else { return out };
    let blocks = n.div_ceil(BLOCK as u32);
    // The things come after the boxes.
    if most == 0 || blocks as u64 * BOX as u64 + n as u64 * ENTRY as u64 > map.section_len(PLACES) as u64 {
        return out;
    }
    let mut order: Vec<(i64, u32)> = Vec::with_capacity(blocks as usize);
    for i in 0..blocks {
        let Some(b) = start.checked_add(i * BOX as u32).and_then(|p| map.get::<BOX>(PLACES, p)) else { return out };
        let mut t = Take::new(&b);
        if let (Some(a), Some(b), Some(c), Some(d)) = (t.i32(), t.i32(), t.i32(), t.i32()) {
            let far = off(at, (a, b), (c, d));
            if far <= reach {
                order.push((far, i));
            }
        }
    }
    order.sort_unstable();
    let mut bytes = alloc::vec![0; BLOCK * ENTRY];
    for (far, i) in order {
        if out.len() == most && far > out[most - 1].far {
            break;
        }
        let have = map.read(PLACES, start + blocks * BOX as u32 + i * (BLOCK * ENTRY) as u32, &mut bytes);
        let left = (n - i * BLOCK as u32) as usize * ENTRY;
        for b in bytes[..have.min(left)].chunks_exact(ENTRY) {
            let mut t = Take::new(b);
            let (Some(x), Some(y), Some(record), Some(rest)) = (t.i32(), t.i32(), t.u32(), t.u32()) else { continue };
            let it = Near { kind: Kind::from(rest as u8), at: (x, y), far: distance(at, (x, y)), record: record.checked_sub(1), hours: (rest >> 8).checked_sub(1) };
            let place = out.partition_point(|o| (o.far, o.at) <= (it.far, it.at));
            if it.far <= reach && place < most && keep(map, &it) {
                out.insert(place, it);
                out.truncate(most);
            }
        }
    }
    out
}

/// The very thing that is at `at`.
pub fn exactly(map: &mut Map, kind: Kind, at: P, reach: i64) -> Option<Near> { nearest(map, group(kind), at, reach, 1, |_, n| n.kind == kind).pop() }
