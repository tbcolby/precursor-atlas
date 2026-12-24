//! Timetables: when the next bus leaves a stop, and how to get somewhere with one,
//! two or three of them. `bake` puts them at the end of a map, from what a transit
//! agency publishes.
//!
//! All times are minutes. A trip belongs to the day it began, so 25:10 is ten past one
//! the next night, and three days are looked at for each question: yesterday's trips
//! may still be under way.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::canvas::{distance, P};
use crate::format::{Mode, Take, TIMES};
use crate::map::Map;
use crate::route::{self, Spot};
use crate::stream::Stream;

pub const HEAD: usize = 44;
pub const STOP: usize = 26;
pub const LINE: usize = 12;
/// Where it is, how long, and its line.
pub const PATTERN: usize = 10;
/// More stops than this don't fit in the memory of a search.
pub const MOST_STOPS: usize = 5000;
/// Of one way of a line.
pub const LONGEST: usize = 250;
/// Minutes in a day.
const DAY: i32 = 1440;
/// Minutes that a change takes, beside the walk.
const CHANGE: u16 = 2;
/// Rides one after another, at most.
pub const RIDES: usize = 3;
/// A longer journey isn't looked for.
const WINDOW: u16 = 1440;
const NEVER: u16 = u16::MAX;

/// One may not get on, or off, at this stop of this trip.
pub const NO_ON: u8 = 1;
pub const NO_OFF: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Times {
    /// Days since 1970 of the first day, and how many there are. 0: the same every week.
    pub from: u32,
    pub days: u32,
    pub services: u16,
    pub stops: u16,
    pub lines: u16,
    pub patterns: u16,
    days_at: u32,
    stops_at: u32,
    lines_at: u32,
    patterns_at: u32,
    texts_at: u32,
    credit: u32,
}

impl Times {
    /// Where things are, as `bake` writes it: days, stops, lines, patterns, texts, credit.
    pub fn new(days: (u32, u32), counts: [u16; 4], at: [u32; 6]) -> Self {
        let [services, stops, lines, patterns] = counts;
        let [days_at, stops_at, lines_at, patterns_at, texts_at, credit] = at;
        Self { from: days.0, days: days.1, services, stops, lines, patterns, days_at, stops_at, lines_at, patterns_at, texts_at, credit }
    }

    pub fn write(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(HEAD);
        b.extend([1, 0, 0, 0]);
        [self.from, self.days].iter().for_each(|v| b.extend(v.to_le_bytes()));
        [self.services, self.stops, self.lines, self.patterns].iter().for_each(|v| b.extend(v.to_le_bytes()));
        [self.days_at, self.stops_at, self.lines_at, self.patterns_at, self.texts_at, self.credit].iter().for_each(|v| b.extend(v.to_le_bytes()));
        b
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    pub id: u16,
    pub at: P,
    /// Where on the street it is.
    pub spot: Spot,
    name: u32,
    visits: u32,
    walks: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Minutes from the midnight that was asked about.
    pub at: i32,
    pub line: u16,
    /// Where it goes, a text.
    pub head: u32,
    pub stop: u16,
    pub pattern: u16,
    pub pos: u8,
    pub trip: u16,
    /// Which day it began: -1, 0 or 1.
    pub day: i8,
}

/// One bus, from one stop to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ride {
    pub pattern: u16,
    pub trip: u16,
    pub day: i8,
    pub on: u8,
    pub off: u8,
    pub from: u16,
    pub to: u16,
    /// Minutes from the midnight that was asked about.
    pub leaves: i32,
    pub arrives: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trip {
    pub rides: Vec<Ride>,
    /// When to set out, and when one is there.
    pub leaves: i32,
    pub arrives: i32,
}

/// All trips that stop at the same places in the same order. None overtakes another:
/// `bake` puts one that would into a pattern of its own.
struct Pattern {
    line: u16,
    head: u32,
    n: usize,
    groups: usize,
    /// The number of the first trip of each group, and the end.
    firsts: Vec<u16>,
    bytes: Vec<u8>,
}

impl Pattern {
    fn u16(&self, at: usize) -> u16 { self.bytes.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]])) }

    fn stop(&self, pos: usize) -> u16 { self.u16(12 + pos * 2) }

    fn flags(&self, pos: usize) -> u8 { self.bytes.get(12 + self.n * 2 + pos).copied().unwrap_or(NO_ON | NO_OFF) }

    fn may_on(&self, pos: usize) -> bool { pos + 1 < self.n && self.flags(pos) & NO_ON == 0 }

    fn may_off(&self, pos: usize) -> bool { pos > 0 && self.flags(pos) & NO_OFF == 0 }

    /// Minutes after its start that a group leaves here, and how long it stood.
    fn after(&self, group: usize, pos: usize) -> (i32, i32) {
        let at = 12 + self.n * 3 + self.groups * 2 + (pos * self.groups + group) * 3;
        (self.u16(at) as i32, self.bytes.get(at + 2).copied().unwrap_or(0) as i32)
    }

    /// When a trip starts, and its service.
    fn trip(&self, i: u16) -> (i32, u16) {
        let at = 12 + self.n * 3 + self.groups * 2 + self.n * self.groups * 3 + i as usize * 4;
        (self.u16(at) as i32, self.u16(at + 2))
    }

    fn group_of(&self, trip: u16) -> usize { self.firsts.partition_point(|f| *f <= trip).saturating_sub(1).min(self.groups - 1) }

    /// All trips that run on one of the three days: group, trip, day.
    fn running<'a>(&'a self, on: &'a On) -> impl Iterator<Item = (usize, u16, i8)> + 'a {
        (0..self.groups).flat_map(move |g| {
            (self.firsts[g]..self.firsts[g + 1]).flat_map(move |t| {
                let service = self.trip(t).1;
                (-1..2).filter(move |&d| on.runs(d, service)).map(move |d| (g, t, d))
            })
        })
    }

    /// The first to leave from `pos` at `from` or later: when, and which.
    fn first(&self, on: &On, pos: usize, from: i32) -> Option<(i32, u16, i8)> {
        let last = self.n - 1;
        let all = self.running(on).map(|(g, t, d)| {
            let start = self.trip(t).0 + d as i32 * DAY;
            (start + self.after(g, pos).0, start + self.after(g, last).0, t, d)
        });
        all.filter(|a| a.0 >= from).min().map(|a| (a.0, a.2, a.3))
    }

    fn leaves(&self, trip: u16, day: i8, pos: usize) -> i32 { self.trip(trip).0 + day as i32 * DAY + self.after(self.group_of(trip), pos).0 }

    fn arrives(&self, trip: u16, day: i8, pos: usize) -> i32 { self.leaves(trip, day, pos) - self.after(self.group_of(trip), pos).1 }
}

/// Which services run yesterday, today and tomorrow, a bit each.
struct On([Vec<u8>; 3]);

impl On {
    fn runs(&self, day: i8, service: u16) -> bool { self.0[(day + 1) as usize].get(service as usize / 8).is_some_and(|b| b >> (service % 8) & 1 == 1) }
}

/// Is the day before the first one, among them, or after the last?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fits {
    Early,
    Yes,
    Late,
}

/// The timetable of a map, if it has one.
pub fn open(map: &mut Map) -> Option<Times> {
    if map.section_len(TIMES) < HEAD as u32 {
        return None;
    }
    let b = map.get::<HEAD>(TIMES, 0)?;
    let mut t = Take::new(&b);
    if t.u8()? != 1 {
        return None;
    }
    t.bytes(3)?;
    let days = (t.u32()?, t.u32()?);
    let counts = [t.u16()?, t.u16()?, t.u16()?, t.u16()?];
    let at = [t.u32()?, t.u32()?, t.u32()?, t.u32()?, t.u32()?, t.u32()?];
    let sound = days.0 < 1 << 20 && days.1 < 1 << 16 && counts[1] as usize <= MOST_STOPS;
    sound.then(|| Times::new(days, counts, at))
}

impl Times {
    pub fn fits(&self, day: u32) -> Fits {
        match day {
            _ if self.days == 0 => Fits::Yes,
            d if d < self.from => Fits::Early,
            d if d - self.from >= self.days => Fits::Late,
            _ => Fits::Yes,
        }
    }

    /// The last day there are times for.
    pub fn last(&self) -> u32 { self.from + self.days.saturating_sub(1) }

    /// The day itself, or if there are no times for it, the same day of the first or the last week.
    pub fn stand_in(&self, day: u32) -> u32 {
        match self.fits(day) {
            Fits::Yes => day,
            Fits::Early => self.from + (day + 7 - self.from % 7) % 7,
            Fits::Late => self.last().saturating_sub((self.last() % 7 + 7 - day % 7) % 7),
        }
    }

    fn on(&self, map: &mut Map, day: u32) -> On {
        let wide = (self.services as usize).div_ceil(8);
        On([-1i64, 0, 1].map(|d| {
            let day = day as i64 + d;
            let row = if self.days == 0 {
                // 1970 began on a Thursday; the rows begin with Monday.
                (day + 3).rem_euclid(7)
            } else {
                day - self.from as i64
            };
            let rows = if self.days == 0 { 7 } else { self.days as i64 };
            let mut b = alloc::vec![0; wide];
            if !(0..rows).contains(&row) || map.read(TIMES, self.days_at.saturating_add(row as u32 * wide as u32), &mut b) != wide {
                b.clear();
            }
            b
        }))
    }

    pub fn text(&self, map: &mut Map, at: u32) -> String { Stream::new(map, TIMES, self.texts_at.saturating_add(at)).text().unwrap_or_default() }

    /// Whose times these are.
    pub fn credit(&self, map: &mut Map) -> String { self.text(map, self.credit) }

    pub fn stop(&self, map: &mut Map, id: u16) -> Option<Stop> {
        if id >= self.stops {
            return None;
        }
        let b = map.get::<STOP>(TIMES, self.stops_at.checked_add(id as u32 * STOP as u32)?)?;
        let mut t = Take::new(&b);
        let at = (t.i32()?, t.i32()?);
        let (edge, along) = (t.u32()?, t.u16()? as u32);
        Some(Stop { id, at, spot: Spot { edge, along, at, off: 0 }, name: t.u32()?, visits: t.u32()?, walks: t.u32()? })
    }

    pub fn stop_name(&self, map: &mut Map, id: u16) -> String {
        let Some(s) = self.stop(map, id) else { return String::new() };
        self.text(map, s.name)
    }

    /// "Bus 4", "Red Line".
    pub fn line_name(&self, map: &mut Map, id: u16) -> String {
        if id >= self.lines {
            return String::new();
        }
        let Some(b) = map.get::<LINE>(TIMES, self.lines_at.saturating_add(id as u32 * LINE as u32)) else { return String::new() };
        let mut t = Take::new(&b);
        let (Some(kind), _, Some(short), Some(long)) = (t.u8(), t.bytes(3), t.u32(), t.u32()) else { return String::new() };
        let (short, long) = (self.text(map, short), self.text(map, long));
        let word = KINDS.get(kind as usize).copied().unwrap_or("Bus");
        let said = |s: &str| s.to_lowercase().contains(&word.to_lowercase()) || s.to_lowercase().contains("line");
        match (short.is_empty(), long.is_empty()) {
            (true, true) => word.into(),
            (true, false) => if said(&long) || long.contains(' ') { long } else { format!("{word} {long}") },
            _ => if said(&short) { short } else { format!("{word} {short}") },
        }
    }

    fn visits(&self, map: &mut Map, s: &Stop) -> Vec<(u16, u8)> { self.pairs(map, s.visits) }

    /// Other stops close by, and the minutes on foot.
    pub fn walks(&self, map: &mut Map, s: &Stop) -> Vec<(u16, u8)> { self.pairs(map, s.walks) }

    fn pairs(&self, map: &mut Map, at: u32) -> Vec<(u16, u8)> {
        let mut s = Stream::new(map, TIMES, at);
        let n = s.var().unwrap_or(0).min(5000);
        (0..n).map_while(|_| Some((s.fixed(2)? as u16, s.u8()?))).collect()
    }

    fn pattern(&self, map: &mut Map, id: u16, bytes: Vec<u8>) -> Option<Pattern> {
        if id >= self.patterns {
            return None;
        }
        let b = map.get::<PATTERN>(TIMES, self.patterns_at.checked_add(id as u32 * PATTERN as u32)?)?;
        let mut t = Take::new(&b);
        let (at, len) = (t.u32()?, t.u32()? as usize);
        let mut bytes = bytes;
        // As much memory as a search has for one.
        if !(12..=64 << 10).contains(&len) {
            return None;
        }
        bytes.clear();
        bytes.resize(len, 0);
        if map.read(TIMES, at, &mut bytes) != len {
            return None;
        }
        let mut t = Take::new(&bytes);
        let (line, head, n, _, groups, trips) = (t.u16()?, t.u32()?, t.u8()? as usize, t.u8()?, t.u16()? as usize, t.u16()?);
        if n < 2 || groups == 0 || 12 + n * 3 + groups * 2 + n * groups * 3 + trips as usize * 4 != len {
            return None;
        }
        let mut p = Pattern { line, head, n, groups, firsts: Vec::new(), bytes };
        p.firsts = (0..groups).map(|g| p.u16(12 + n * 3 + g * 2)).chain([trips]).collect();
        let sound = p.firsts[0] == 0 && p.firsts.windows(2).all(|w| w[0] <= w[1]) && (0..n).all(|i| p.stop(i) < self.stops);
        sound.then_some(p)
    }

    /// The stops nearest to a place, nearest first.
    pub fn nearest(&self, map: &mut Map, at: P, reach: i64, most: usize) -> Vec<(i64, u16)> {
        let mut out: Vec<(i64, u16)> = Vec::with_capacity(most + 1);
        let mut row = [0u8; STOP * 16];
        for from in (0..self.stops as u32).step_by(16) {
            let n = (self.stops as u32 - from).min(16) as usize;
            if map.read(TIMES, self.stops_at.saturating_add(from * STOP as u32), &mut row[..n * STOP]) != n * STOP {
                break;
            }
            for i in 0..n {
                let mut t = Take::new(&row[i * STOP..]);
                let (Some(x), Some(y)) = (t.i32(), t.i32()) else { break };
                let far = distance((x, y), at);
                if far <= reach && (out.len() < most || out.last().is_some_and(|l| far < l.0)) {
                    let k = out.partition_point(|o| o.0 <= far);
                    out.insert(k, (far, from as u16 + i as u16));
                    out.truncate(most);
                }
            }
        }
        out
    }

    /// The lines that stop here.
    pub fn lines_at(&self, map: &mut Map, stops: &[u16]) -> Vec<u16> {
        let mut out = BTreeSet::new();
        for &s in stops {
            let Some(s) = self.stop(map, s) else { continue };
            for (p, _) in self.visits(map, &s) {
                out.extend(map.get::<2>(TIMES, self.patterns_at.saturating_add(p as u32 * PATTERN as u32 + 8)).map(u16::from_le_bytes));
            }
        }
        out.into_iter().collect()
    }

    /// The next to leave from any of these stops, at `minute` of `day` or after.
    pub fn next(&self, map: &mut Map, stops: &[u16], day: u32, minute: i32, most: usize) -> Vec<Row> {
        let on = self.on(map, day);
        let mut out: Vec<Row> = Vec::new();
        let mut room = Vec::new();
        for &id in stops {
            let Some(s) = self.stop(map, id) else { continue };
            for (pattern, pos) in self.visits(map, &s) {
                let Some(p) = self.pattern(map, pattern, core::mem::take(&mut room)) else { continue };
                if p.may_on(pos as usize) {
                    for (g, trip, day) in p.running(&on) {
                        let at = p.trip(trip).0 + day as i32 * DAY + p.after(g, pos as usize).0;
                        if at < minute || at >= minute + DAY || out.len() == most && out.last().is_some_and(|l| at >= l.at) {
                            continue;
                        }
                        let k = out.partition_point(|o| o.at <= at);
                        out.insert(k, Row { at, line: p.line, head: p.head, stop: id, pattern, pos, trip, day });
                        out.truncate(most);
                    }
                }
                room = p.bytes;
            }
        }
        out
    }

    /// Where a trip goes from here on, and when.
    pub fn onward(&self, map: &mut Map, pattern: u16, trip: u16, day: i8, from: u8) -> Vec<(i32, u16)> {
        let Some(p) = self.pattern(map, pattern, Vec::new()).filter(|p| trip < p.firsts[p.groups]) else { return Vec::new() };
        (from as usize..p.n).map(|i| (if i == from as usize { p.leaves(trip, day, i) } else { p.arrives(trip, day, i) }, p.stop(i))).collect()
    }

    /// Line and direction of a pattern.
    pub fn about(&self, map: &mut Map, pattern: u16) -> (u16, u32) {
        let at = map.get::<4>(TIMES, self.patterns_at.saturating_add(pattern as u32 * PATTERN as u32)).map_or(0, u32::from_le_bytes);
        map.get::<6>(TIMES, at).map_or((0, 0), |b| (u16::from_le_bytes([b[0], b[1]]), u32::from_le_bytes([b[2], b[3], b[4], b[5]])))
    }

    /// The minutes on foot from a place to the stops around it.
    pub fn on_foot(&self, map: &mut Map, from: P, reach: u32, most: usize) -> Vec<(u16, u16)> {
        let units = map.header.units(reach, from.1) as i64;
        let near = self.nearest(map, from, units, most);
        let Some(start) = crate::trip::spot(map, from, Mode::Foot) else { return Vec::new() };
        let stops: Vec<Stop> = near.iter().filter_map(|n| self.stop(map, n.1)).collect();
        let spots: Vec<Spot> = stops.iter().map(|s| s.spot).collect();
        let costs = route::costs_from(map, &start, &spots, Mode::Foot);
        stops.iter().zip(costs).filter(|c| c.1 < 60 * 600).map(|(s, c)| (s.id, c.div_ceil(600) as u16)).collect()
    }

    /// The way that is there first, leaving at `minute` of `day` or after. `from` and `to`
    /// are stops with the minutes on foot to them and from them. Of two that are there
    /// together, the one with fewer changes.
    pub fn journey(&self, map: &mut Map, from: &[(u16, u16)], to: &[(u16, u16)], day: u32, minute: i32) -> Option<Trip> {
        let n = self.stops as usize;
        let on = self.on(map, day);
        // By round: when one gets off at each stop, and from when on one can leave it, in
        // minutes after `minute`. The second never gets later from round to round.
        let mut rides: Vec<Vec<u16>> = Vec::with_capacity(RIDES);
        let mut ready: Vec<Vec<u16>> = alloc::vec![alloc::vec![NEVER; n]];
        let mut fresh = alloc::vec![false; n];
        for &(s, w) in from.iter().filter(|f| (f.0 as usize) < n) {
            if w < ready[0][s as usize] {
                ready[0][s as usize] = w;
                fresh[s as usize] = true;
            }
        }
        let mut best = NEVER;
        let mut room = Vec::new();
        for round in 0..RIDES {
            // Every pattern that stops where one can be, from there on.
            let mut starts = alloc::vec![u8::MAX; self.patterns as usize];
            for s in (0..n as u16).filter(|&s| fresh[s as usize]) {
                let Some(stop) = self.stop(map, s) else { continue };
                for (p, pos) in self.visits(map, &stop) {
                    if let Some(x) = starts.get_mut(p as usize) {
                        *x = (*x).min(pos);
                    }
                }
            }
            let mut off = alloc::vec![NEVER; n];
            for (id, &start) in starts.iter().enumerate().filter(|s| *s.1 < u8::MAX) {
                let Some(p) = self.pattern(map, id as u16, core::mem::take(&mut room)) else { continue };
                let mut aboard: Option<(u16, i8)> = None;
                for pos in start as usize..p.n {
                    let s = p.stop(pos) as usize;
                    if let Some((t, d)) = aboard.filter(|_| p.may_off(pos)) {
                        let at = p.arrives(t, d, pos) - minute;
                        if (0..best.min(WINDOW) as i32).contains(&at) && (at as u16) < off[s] {
                            off[s] = at as u16;
                        }
                    }
                    let r = ready[round][s];
                    if r < NEVER && p.may_on(pos) && aboard.is_none_or(|(t, d)| r as i32 + minute <= p.leaves(t, d, pos)) {
                        let first = p.first(&on, pos, r as i32 + minute).map(|f| (f.1, f.2));
                        aboard = first.or(aboard);
                    }
                }
                room = p.bytes;
            }
            for &(s, w) in to {
                best = best.min(off.get(s as usize).copied().unwrap_or(NEVER).saturating_add(w));
            }
            // On foot to stops close by, for the next one.
            let mut next = ready[round].clone();
            fresh = alloc::vec![false; n];
            if round + 1 < RIDES {
                for s in (0..n).filter(|&s| off[s] < best) {
                    let mut reach = |to: usize, at: u16| {
                        if at < next[to] {
                            next[to] = at;
                            fresh[to] = true;
                        }
                    };
                    reach(s, off[s] + CHANGE);
                    let Some(stop) = self.stop(map, s as u16) else { continue };
                    for (o, w) in self.walks(map, &stop) {
                        if (o as usize) < n {
                            reach(o as usize, off[s] + CHANGE + w as u16);
                        }
                    }
                }
            }
            rides.push(off);
            ready.push(next);
        }
        let end = |r: &Vec<u16>| to.iter().filter(|t| (t.0 as usize) < n).map(|&(s, w)| (r[s as usize].saturating_add(w), w, s)).min();
        let (round, (all, _, stop)) = rides.iter().enumerate().filter_map(|(i, r)| Some((i, end(r)?))).min_by_key(|(i, e)| (e.0, *i)).filter(|b| b.1 .0 < NEVER)?;
        let rides = self.back(map, &on, &rides, &ready, (round, stop), minute)?;
        let walk = from.iter().filter(|f| f.0 == rides[0].from).map(|f| f.1).min()? as i32;
        Some(Trip { leaves: rides[0].leaves - walk, arrives: all as i32 + minute, rides })
    }

    /// Which rides led there. Nothing but the times was kept, for there is little
    /// memory, so it is found again from the end.
    fn back(&self, map: &mut Map, on: &On, off: &[Vec<u16>], ready: &[Vec<u16>], (mut round, mut stop): (usize, u16), minute: i32) -> Option<Vec<Ride>> {
        let mut out: Vec<Ride> = Vec::new();
        loop {
            let arrives = off[round][stop as usize] as i32 + minute;
            let here = self.stop(map, stop)?;
            // Of all rides that arrive then, the one with the least walking before it.
            let mut best: Option<(u16, core::cmp::Reverse<i32>, Ride)> = None;
            let mut room = Vec::new();
            for (id, pos) in self.visits(map, &here) {
                let Some(p) = self.pattern(map, id, core::mem::take(&mut room)) else { continue };
                if p.may_off(pos as usize) {
                    for (_, trip, day) in p.running(on).filter(|r| p.arrives(r.1, r.2, pos as usize) == arrives) {
                        for b in (0..pos).filter(|&b| p.may_on(b as usize)) {
                            let (s, leaves) = (p.stop(b as usize), p.leaves(trip, day, b as usize));
                            let r = ready[round][s as usize];
                            if r == NEVER || r as i32 + minute > leaves {
                                continue;
                            }
                            // To the very first one it is the walk from the start.
                            let walk = if self.first_round(ready, round, s) { r } else { r - self.came(map, off, ready, round, s)?.1 };
                            let key = (walk, core::cmp::Reverse(leaves));
                            if best.as_ref().is_none_or(|x| key < (x.0, x.1)) {
                                best = Some((key.0, key.1, Ride { pattern: id, trip, day, on: b, off: pos, from: s, to: stop, leaves, arrives }));
                            }
                        }
                    }
                }
                room = p.bytes;
            }
            let mut ride = best?.2;
            // Rather wait at home than at the change: the last one that still gets there.
            if let Some(next) = out.last().filter(|_| round == 0 || self.first_round(ready, round, ride.from)) {
                let walk: u8 = if next.from == ride.to { 0 } else { self.walks(map, &here).into_iter().find(|w| w.0 == next.from)?.1 };
                let until = next.leaves - walk as i32 - CHANGE as i32;
                let p = self.pattern(map, ride.pattern, core::mem::take(&mut room))?;
                let late = p.running(on).map(|r| (p.arrives(r.1, r.2, ride.off as usize), p.leaves(r.1, r.2, ride.on as usize), r.1, r.2)).filter(|r| r.0 <= until && r.1 >= ride.leaves).max_by_key(|r| (r.1, core::cmp::Reverse(r.0)));
                if let Some((arrives, leaves, trip, day)) = late {
                    ride = Ride { trip, day, leaves, arrives, ..ride };
                }
            }
            let from = ride.from;
            out.push(ride);
            if round == 0 || self.first_round(ready, round, from) || out.len() > RIDES {
                break;
            }
            (round, (stop, _)) = self.came(map, off, ready, round, from).map(|c| (c.2, (c.0, c.1)))?;
        }
        out.reverse();
        Some(out)
    }

    /// Was one there on foot from the start, without a ride before?
    fn first_round(&self, ready: &[Vec<u16>], round: usize, stop: u16) -> bool { ready[round][stop as usize] == ready[0][stop as usize] }

    /// How one came to be at a stop in time for a round: got off where, when, in which round.
    fn came(&self, map: &mut Map, off: &[Vec<u16>], ready: &[Vec<u16>], round: usize, stop: u16) -> Option<(u16, u16, usize)> {
        let at = ready[round][stop as usize];
        if at == ready[0][stop as usize] {
            return Some((stop, at, 0));
        }
        let first = (0..round).find(|&r| ready[r + 1][stop as usize] == at)?;
        if off[first][stop as usize].checked_add(CHANGE) == Some(at) {
            return Some((stop, at - CHANGE, first));
        }
        let s = self.stop(map, stop)?;
        self.walks(map, &s).into_iter().find(|w| off[first].get(w.0 as usize).and_then(|o| o.checked_add(CHANGE + w.1 as u16)) == Some(at)).map(|w| (w.0, at - CHANGE - w.1 as u16, first))
    }
}

/// By the numbers of GTFS.
pub const KINDS: [&str; 13] = ["Streetcar", "Subway", "Train", "Bus", "Ferry", "Cable car", "Gondola", "Funicular", "", "", "", "Bus", "Monorail"];
