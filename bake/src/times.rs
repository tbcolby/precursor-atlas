//! Puts a timetable at the end of a finished map: stops on their streets, what is close
//! by on foot, and every trip in a form that a small device can search.

use std::collections::{BTreeMap, HashMap};

use atlas_core::canvas::{distance, P};
use atlas_core::format::{crc32, Header, Mode, Put, HEADER, TIMES};
use atlas_core::map::Map;
use atlas_core::times::{Times, HEAD, LONGEST, MOST_STOPS, PATTERN, NO_OFF, NO_ON, STOP};
use atlas_core::{route, trip};

use crate::build::cut;

#[derive(Debug, Clone, PartialEq)]
pub struct Stop {
    pub name: String,
    pub at: P,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Line {
    /// By the numbers of `core::times::KINDS`.
    pub kind: u8,
    pub short: String,
    pub long: String,
}

/// A trip at a stop. Minutes after the midnight its day begins with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Call {
    pub stop: usize,
    pub arrives: u16,
    pub leaves: u16,
    /// `NO_ON` and `NO_OFF`.
    pub flags: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trip {
    pub line: usize,
    pub head: String,
    pub service: usize,
    pub calls: Vec<Call>,
}

#[derive(Debug, Clone, Default)]
pub struct Timetable {
    pub credit: String,
    /// Days since 1970 of the first day.
    pub from: u32,
    /// How many days. 0: every week the same, from Monday on.
    pub days: u32,
    /// For each service, whether it runs on each of the days, or of the seven.
    pub services: Vec<Vec<bool>>,
    pub stops: Vec<Stop>,
    pub lines: Vec<Line>,
    pub trips: Vec<Trip>,
}

/// What was put on the map.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Added {
    pub stops: usize,
    pub lines: usize,
    pub trips: usize,
    pub bytes: usize,
}

/// How far one walks from one stop to another, in decimetres and tenths of a second.
const CHANGE: u32 = 400;
const LONGEST_CHANGE: u32 = 8 * 600;
const MOST_CHANGES: usize = 12;

#[derive(Default)]
struct Texts {
    all: Vec<u8>,
    at: HashMap<String, u32>,
}

impl Texts {
    fn add(&mut self, s: &str) -> u32 {
        let s = cut(s.trim(), 60);
        if let Some(&at) = self.at.get(s) {
            return at;
        }
        let at = self.all.len() as u32;
        self.all.push(s.len() as u8);
        self.all.extend(s.as_bytes());
        self.at.insert(s.into(), at);
        at
    }
}

/// Trips with the same stops, none of which overtakes another on any stretch.
struct Pattern {
    trips: Vec<usize>,
}

fn overtakes(a: &Trip, b: &Trip) -> bool {
    let first = |t: &Trip| t.calls[0].leaves;
    let (a, b) = if first(a) <= first(b) { (a, b) } else { (b, a) };
    // `a` sets out first, or both do. It must never be behind.
    let ahead = a.calls.iter().zip(&b.calls).all(|(x, y)| x.leaves <= y.leaves && x.arrives <= y.arrives);
    let behind = first(a) == first(b) && a.calls.iter().zip(&b.calls).all(|(x, y)| x.leaves >= y.leaves && x.arrives >= y.arrives);
    !(ahead || behind)
}

/// `map` with this timetable in place of the one it had, if any.
pub fn add(mut map: Vec<u8>, t: &Timetable) -> Result<(Vec<u8>, Added), String> {
    let mut head = Header::read(&map)?;
    if head.sections[TIMES].1 > 0 {
        map.truncate(head.sections[TIMES].0 as usize);
    } else {
        map.truncate(head.length as usize);
    }
    let (section, done) = section(&map, &head, t)?;
    head.sections[TIMES] = (map.len() as u32, section.len() as u32);
    map.extend(section);
    map.resize(map.len().next_multiple_of(4), 0);
    head.length = map.len() as u32;
    head.id = crc32(&map[HEADER..]);
    map[..HEADER].copy_from_slice(&head.write());
    Ok((map, done))
}

fn section(map: &[u8], head: &Header, t: &Timetable) -> Result<(Vec<u8>, Added), String> {
    let mut bare = map.to_vec();
    // As a map without times, to look up streets in.
    let mut plain = head.clone();
    plain.sections[TIMES] = (0, 0);
    plain.length = bare.len() as u32;
    bare[..HEADER].copy_from_slice(&plain.write());
    let mut map = Map::open(Box::new(bare))?;
    let inside = |p: P| p.0 >= head.min.0 && p.0 <= head.max.0 && p.1 >= head.min.1 && p.1 <= head.max.1;
    let spots: Vec<Option<route::Spot>> = t.stops.iter().map(|s| inside(s.at).then(|| trip::spot(&mut map, s.at, Mode::Foot)).flatten().filter(|s| s.along < 1 << 16)).collect();

    // Trips as far as the map goes, in pieces that aren't too long.
    let mut trips: Vec<Trip> = Vec::new();
    for x in &t.trips {
        let calls: Vec<Call> = x.calls.iter().copied().filter(|c| spots[c.stop].is_some()).collect();
        let mut from = 0;
        while calls.len() - from.min(calls.len()) > 1 {
            let to = (from + LONGEST).min(calls.len());
            trips.push(Trip { calls: calls[from..to].to_vec(), ..x.clone() });
            from = if to == calls.len() { to } else { to - 1 };
        }
    }
    trips.retain(|x| t.services[x.service].iter().any(|d| *d) && x.calls.windows(2).all(|w| w[0].arrives <= w[0].leaves && w[0].leaves <= w[1].arrives) && x.calls[x.calls.len() - 1].leaves < 4000);
    if trips.is_empty() {
        return Err("None of these buses and trains stops on this map.".into());
    }

    // Only what is used gets a number. Stops that are neighbours are neighbours in the file.
    let mut stops: Vec<usize> = trips.iter().flat_map(|x| x.calls.iter().map(|c| c.stop)).collect();
    stops.sort_by_key(|&s| (t.stops[s].at.1 >> 11, t.stops[s].at.0, s));
    stops.dedup();
    if stops.len() > MOST_STOPS {
        return Err(format!("This map has {} stops, and {MOST_STOPS} is all a search has room for. Make a smaller map.", stops.len()));
    }
    let number: HashMap<usize, u16> = stops.iter().enumerate().map(|(i, &s)| (s, i as u16)).collect();
    let mut services: BTreeMap<&Vec<bool>, u16> = BTreeMap::new();
    trips.iter().for_each(|x| _ = services.entry(&t.services[x.service]).or_insert(0));
    services.values_mut().enumerate().for_each(|(i, s)| *s = i as u16);
    let mut lines: Vec<usize> = trips.iter().map(|x| x.line).collect();
    lines.sort_unstable();
    lines.dedup();
    if services.len() > 60_000 || lines.len() > 60_000 {
        return Err("This timetable is too large for one map.".into());
    }

    // The line, the sign on the front, and the stops with what one may do there.
    type Same<'a> = (usize, &'a str, Vec<(usize, u8)>);
    let mut same: BTreeMap<Same, Vec<usize>> = BTreeMap::new();
    for (i, x) in trips.iter().enumerate() {
        same.entry((x.line, &x.head, x.calls.iter().map(|c| (c.stop, c.flags)).collect())).or_default().push(i);
    }
    let mut patterns: Vec<Pattern> = Vec::new();
    for mut all in same.into_values() {
        all.sort_by_key(|&i| (trips[i].calls.iter().map(|c| (c.leaves, c.arrives)).collect::<Vec<_>>(), i));
        let first = patterns.len();
        for i in all {
            // A block has room for so many.
            let fits = |p: &Pattern| p.trips.len() < 1500 && !p.trips.iter().any(|&o| overtakes(&trips[o], &trips[i]));
            match patterns[first..].iter_mut().find(|p| fits(p)) {
                Some(p) => p.trips.push(i),
                None => patterns.push(Pattern { trips: vec![i] }),
            }
        }
    }
    let count = trips.len();

    // The blocks, and who stops where.
    let mut texts = Texts::default();
    let mut visits: Vec<Vec<(u16, u8)>> = vec![Vec::new(); stops.len()];
    let mut blocks: Vec<Vec<u8>> = Vec::new();
    for p in &patterns {
        let one = &trips[p.trips[0]];
        // Trips that take as long as each other at every stop share their minutes.
        type Minutes = Vec<(u16, u8)>;
        let mut groups: BTreeMap<Minutes, Vec<(u16, u16)>> = BTreeMap::new();
        for &i in &p.trips {
            let x = &trips[i];
            let start = x.calls[0].leaves;
            // At the first stop nobody gets off.
            let shape = x.calls.iter().enumerate().map(|(k, c)| (c.leaves - start, if k == 0 { 0 } else { (c.leaves - c.arrives).min(255) as u8 })).collect();
            groups.entry(shape).or_default().push((start, services[&t.services[x.service]]));
        }
        // Too many ways to be late: the rest goes into another block.
        let mut groups: Vec<_> = groups.into_iter().collect();
        while !groups.is_empty() {
            let id = u16::try_from(blocks.len()).map_err(|_| "This timetable is too large for one map.")?;
            let n = one.calls.len();
            let mut most = 0;
            let mut size = 12 + n * 3;
            while most < groups.len() && size + 2 + n * 3 + groups[most].1.len() * 4 < 60 << 10 {
                size += 2 + n * 3 + groups[most].1.len() * 4;
                most += 1;
            }
            let rest = groups.split_off(most.max(1));
            let mut b = Vec::with_capacity(size);
            b.extend((lines.binary_search(&one.line).unwrap_or(0) as u16).to_le_bytes());
            b.extend(texts.add(&one.head).to_le_bytes());
            b.extend([n as u8, 0]);
            b.extend((groups.len() as u16).to_le_bytes());
            b.extend((groups.iter().map(|g| g.1.len()).sum::<usize>() as u16).to_le_bytes());
            for (pos, c) in one.calls.iter().enumerate() {
                let s = number[&c.stop];
                b.extend(s.to_le_bytes());
                visits[s as usize].push((id, pos as u8));
            }
            b.extend(one.calls.iter().map(|c| c.flags & (NO_ON | NO_OFF)));
            let mut first = 0u16;
            for g in &groups {
                b.extend(first.to_le_bytes());
                first += g.1.len() as u16;
            }
            for pos in 0..n {
                for g in &groups {
                    b.extend(g.0[pos].0.to_le_bytes());
                    b.push(g.0[pos].1);
                }
            }
            for g in groups.iter_mut() {
                g.1.sort_unstable();
                g.1.iter().for_each(|x| {
                    b.extend(x.0.to_le_bytes());
                    b.extend(x.1.to_le_bytes());
                });
            }
            blocks.push(b);
            groups = rest;
        }
    }

    // From stop to stop on foot, both ways if one way.
    let at: Vec<P> = stops.iter().map(|&s| t.stops[s].at).collect();
    let mut walks: Vec<BTreeMap<u16, u8>> = vec![BTreeMap::new(); stops.len()];
    for i in 0..stops.len() {
        let reach = head.units(CHANGE, at[i].1) as i64;
        let mut near: Vec<(i64, usize)> = (0..stops.len()).filter(|&k| k != i && (at[k].0 - at[i].0).abs() as i64 <= reach).map(|k| (distance(at[i], at[k]), k)).filter(|n| n.0 <= reach).collect();
        near.sort_unstable();
        for (_, k) in near.into_iter().take(MOST_CHANGES).filter(|n| n.1 > i || !walks[i].contains_key(&(n.1 as u16))).collect::<Vec<_>>() {
            let (Some(a), Some(b)) = (spots[stops[i]], spots[stops[k]]) else { continue };
            let Some(cost) = route::cost(&mut map, &a, &b, Mode::Foot).filter(|c| *c <= LONGEST_CHANGE) else { continue };
            let min = cost.div_ceil(600) as u8;
            walks[i].insert(k as u16, min);
            walks[k].insert(i as u16, min);
        }
    }

    // One after another: head, days, stops, lines, table of patterns, their blocks,
    // visits, walks, texts.
    let wide = services.len().div_ceil(8);
    let rows = if t.days == 0 { 7 } else { t.days as usize };
    let mut days = vec![0u8; wide * rows];
    for (s, i) in &services {
        for d in (0..rows).filter(|&d| s.get(d) == Some(&true)) {
            days[d * wide + *i as usize / 8] |= 1 << (i % 8);
        }
    }
    let days_at = HEAD;
    let stops_at = days_at + days.len();
    let lines_at = stops_at + stops.len() * STOP;
    let patterns_at = lines_at + lines.len() * 12;
    let mut at_ = patterns_at + blocks.len() * PATTERN;
    let mut table = Vec::new();
    for b in &blocks {
        [at_, b.len()].iter().for_each(|v| table.extend((*v as u32).to_le_bytes()));
        // Its line, that is what the block begins with too.
        table.extend(&b[..2]);
        at_ += b.len();
    }
    let mut pairs = Vec::new();
    let mut put = |all: &mut dyn ExactSizeIterator<Item = (u16, u8)>| {
        let at = at_ + pairs.len();
        pairs.var(all.len() as u32);
        all.for_each(|(a, b)| {
            pairs.extend(a.to_le_bytes());
            pairs.push(b);
        });
        at as u32
    };
    let mut stop_rows = Vec::new();
    for (i, &s) in stops.iter().enumerate() {
        let spot = spots[s].ok_or("a stop without a street")?;
        [at[i].0, at[i].1].iter().for_each(|v| stop_rows.extend(v.to_le_bytes()));
        stop_rows.extend(spot.edge.to_le_bytes());
        stop_rows.extend((spot.along as u16).to_le_bytes());
        stop_rows.extend(texts.add(&t.stops[s].name).to_le_bytes());
        stop_rows.extend(put(&mut visits[i].iter().copied()).to_le_bytes());
        stop_rows.extend(put(&mut walks[i].iter().map(|w| (*w.0, *w.1))).to_le_bytes());
    }
    let mut line_rows = Vec::new();
    for &l in &lines {
        let l = &t.lines[l];
        line_rows.extend([l.kind, 0, 0, 0]);
        line_rows.extend(texts.add(&l.short).to_le_bytes());
        line_rows.extend(texts.add(&l.long).to_le_bytes());
    }
    let credit = texts.add(&t.credit);
    let texts_at = at_ + pairs.len();
    let head = Times::new((t.from, t.days), [services.len() as u16, stops.len() as u16, lines.len() as u16, blocks.len() as u16], [days_at, stops_at, lines_at, patterns_at, texts_at, credit as usize].map(|v| v as u32));
    let mut out = head.write();
    for part in [&days, &stop_rows, &line_rows, &table].into_iter().chain(&blocks).chain([&pairs, &texts.all]) {
        out.extend(part);
    }
    let bytes = out.len();
    Ok((out, Added { stops: stops.len(), lines: lines.len(), trips: count, bytes }))
}
