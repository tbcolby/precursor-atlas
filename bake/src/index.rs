//! The search index: a record for every name, and a sorted list of words.

use std::collections::BTreeMap;

use atlas_core::canvas::P;
use atlas_core::format::{Kind, Put, WORD_KEY, WORD_PAGE};
use atlas_core::search::words;

use crate::build::cut;
use crate::world::World;

#[derive(Default)]
pub struct Index {
    pub root: Vec<u8>,
    pub pages: Vec<u8>,
    pub records: Vec<u8>,
    /// For each way, where its street's record is, plus one. 0: no name.
    pub of_way: Vec<u32>,
    /// The same for each thing.
    pub of_thing: Vec<u32>,
}

struct Entry {
    record: u32,
    kind: Kind,
    at: P,
}

pub fn build(world: &World) -> Index {
    let mut out = Index { of_way: vec![0; world.ways.len()], ..Default::default() };
    let mut list: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
    let mut place = vec![0u32; world.things.len()];
    // Towns first: the others point to theirs.
    let mut order: Vec<usize> = (0..world.things.len()).filter(|&i| !world.things[i].name.is_empty()).collect();
    order.sort_by_key(|&i| !world.things[i].kind.is_settled());
    let settled: Vec<usize> = order.iter().copied().filter(|&i| world.things[i].kind.is_settled()).collect();
    let nearest = |at: P| {
        settled.iter().copied().min_by_key(|&i| (world.things[i].at.0 as i64 - at.0 as i64).pow(2) + (world.things[i].at.1 as i64 - at.1 as i64).pow(2))
    };
    let mut enter = |record: u32, kind: Kind, at: P, name: &str| {
        let mut all = words(name);
        if kind != Kind::Street && !kind.is_settled() {
            all.extend(words(kind.word()));
        }
        all.sort();
        all.dedup();
        for w in all {
            list.entry(w).or_default().push(Entry { record, kind, at });
        }
    };
    // Kind, rank, bits, place, town, name.
    let head = |b: &mut Vec<u8>, kind: Kind, rank: u8, at: P, town: Option<u32>, near: bool, name: &str| {
        b.extend([kind as u8, rank, near as u8]);
        b.extend(at.0.to_le_bytes());
        b.extend(at.1.to_le_bytes());
        b.var(town.map_or(0, |t| t + 1));
        let name = cut(name, 60);
        b.push(name.len() as u8);
        b.extend(name.as_bytes());
    };
    for i in order {
        let t = &world.things[i];
        let at = out.records.len() as u32;
        place[i] = at + 1;
        let (town, near) = if t.kind.is_settled() { (None, false) } else { (t.town.or_else(|| nearest(t.at)), t.town.is_none()) };
        head(&mut out.records, t.kind, t.rank, t.at, town.map(|t| place[t] - 1), near, &t.name);
        enter(at, t.kind, t.at, &t.name);
    }
    // One record for all pieces of a street in a town.
    let mut streets: BTreeMap<(&str, Option<usize>), Vec<usize>> = BTreeMap::new();
    for (i, w) in world.ways.iter().enumerate().filter(|(_, w)| !w.name.is_empty()) {
        streets.entry((&w.name, w.town)).or_default().push(i);
    }
    let mut houses: Vec<Vec<usize>> = vec![Vec::new(); world.ways.len()];
    world.houses.iter().enumerate().for_each(|(i, h)| houses[h.way].push(i));
    for ((name, town), ways) in streets {
        let at = out.records.len() as u32;
        let longest = ways.iter().copied().max_by_key(|&w| (world.ways[w].beside.is_none(), world.ways[w].nodes.len())).unwrap_or(ways[0]);
        let nodes = &world.ways[longest].nodes;
        let mid = world.nodes[nodes[nodes.len() / 2] as usize];
        let rank = 255 - ways.iter().map(|&w| world.ways[w].road as u8).min().unwrap_or(7);
        head(&mut out.records, Kind::Street, rank, mid, town.or_else(|| nearest(mid)).map(|t| place[t] - 1), town.is_none(), name);
        let mut list: Vec<(u32, P)> = ways.iter().flat_map(|&w| &houses[w]).map(|&h| (world.houses[h].number, world.houses[h].at)).collect();
        list.sort_unstable();
        list.dedup_by_key(|h| h.0);
        let b = &mut out.records;
        b.var(list.len() as u32);
        let mut last = (0, mid);
        for (n, p) in list {
            b.var(n - last.0);
            b.zig((p.0 - last.1 .0) >> 2);
            b.zig((p.1 - last.1 .1) >> 2);
            // What the reader will have, so that rounding doesn't add up.
            last = (n, (last.1 .0 + (((p.0 - last.1 .0) >> 2) << 2), last.1 .1 + (((p.1 - last.1 .1) >> 2) << 2)));
        }
        enter(at, Kind::Street, mid, name);
        ways.iter().for_each(|&w| out.of_way[w] = at + 1);
    }
    pages(world, list, &mut out);
    out.of_thing = place;
    out
}

fn pages(world: &World, list: BTreeMap<String, Vec<Entry>>, out: &mut Index) {
    let cell = |v: i32, lo: i32, hi: i32| ((v as i64 - lo as i64) * 255 / (hi as i64 - lo as i64)).clamp(0, 255) as u8;
    let mut page: Vec<u8> = Vec::new();
    let mut before: Vec<u8> = Vec::new();
    let close = |page: &mut Vec<u8>, out: &mut Index| {
        if !page.is_empty() {
            let n = page.len() as u16;
            out.pages.extend(n.to_le_bytes());
            page.resize(WORD_PAGE - 2, 0);
            out.pages.append(page);
        }
    };
    for (word, entries) in list {
        let word = word.as_bytes();
        let mut left = &entries[..];
        while !left.is_empty() {
            // Worth beginning only if a few fit.
            if page.len() + word.len() + 40 > WORD_PAGE - 2 {
                close(&mut page, out);
            }
            if page.is_empty() {
                before.clear();
                let mut key = word[..word.len().min(WORD_KEY)].to_vec();
                key.resize(WORD_KEY, 0);
                out.root.extend(key);
            }
            let room = WORD_PAGE - 2 - page.len() - word.len() - 6;
            let mut b = Vec::new();
            let (mut n, mut last) = (0, 0);
            for e in left {
                let start = b.len();
                b.var(e.record - last);
                b.extend([e.kind as u8, cell(e.at.0, world.min.0, world.max.0), cell(e.at.1, world.min.1, world.max.1)]);
                if b.len() > room {
                    b.truncate(start);
                    break;
                }
                last = e.record;
                n += 1;
            }
            let same = word.iter().zip(&before).take_while(|(a, b)| a == b).count();
            page.extend([same as u8, (word.len() - same) as u8]);
            page.extend(&word[same..]);
            page.var(n as u32);
            page.extend(b);
            before = word.to_vec();
            left = &left[n..];
        }
    }
    close(&mut page, out);
}
