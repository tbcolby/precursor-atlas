//! Buses, a train and ferries for the invented islands. They go every week alike, so
//! that the island never needs a new timetable.

use std::collections::HashMap;

use atlas_core::canvas::{distance, P};
use atlas_core::format::{Header, Kind, Mode, Road};
use atlas_core::map::Map;
use atlas_core::search::name_of;
use atlas_core::{route, trip};

use crate::times::{Call, Line, Stop, Timetable, Trip};
use crate::world::{Thing, World};

/// Services: workdays, Saturday, Sunday, Friday and Saturday late.
fn services() -> Vec<Vec<bool>> { [[1, 1, 1, 1, 1, 0, 0], [0, 0, 0, 0, 0, 1, 0], [0, 0, 0, 0, 0, 0, 1], [0, 0, 0, 0, 1, 1, 0]].map(|s| s.map(|d| d == 1).to_vec()).to_vec() }

/// Starts in minutes, by service.
fn bus(phase: u16) -> Vec<(usize, u16)> {
    let work = (0..28).map(|i| (0, 360 + i * 30)).chain((0..4).map(|i| (0, 1200 + i * 60)));
    let saturday = (0..16).map(|i| (1, 420 + i * 60));
    let sunday = (0..7).map(|i| (2, 540 + i * 120));
    let night = [(3, 1410), (3, 1470)];
    work.chain(saturday).chain(sunday).chain(night).map(|(s, m)| (s, m + phase)).collect()
}

/// `stops` with minutes from the first, there and back, at these times.
fn both_ways(t: &mut Timetable, line: usize, stops: &[(usize, u16)], starts: &[(usize, u16)]) {
    let long = stops[stops.len() - 1].1;
    let back: Vec<(usize, u16)> = stops.iter().rev().map(|&(s, m)| (s, long - m)).collect();
    for (way, late) in [(stops.to_vec(), 0), (back, 12)] {
        let head = t.stops[way[way.len() - 1].0].name.clone();
        for &(service, start) in starts {
            let calls = way.iter().map(|&(stop, m)| Call { stop, arrives: start + late + m, leaves: start + late + m, flags: 0 }).collect();
            t.trips.push(Trip { line, head: head.clone(), service, calls });
        }
    }
}

/// A bus line before it has stops in the timetable: the towns at its ends, and each stop
/// with its name and the minutes to there.
type Bus = (String, Vec<(String, P, u16)>);

/// Buses from the largest town to the others, those furthest first; one that has a line
/// through it already needs no other. They stop where another street begins.
fn buses(world: &World, map: &mut Map) -> Vec<Bus> {
    let mut towns: Vec<&Thing> = world.things.iter().filter(|x| matches!(x.kind, Kind::City | Kind::Town | Kind::Village)).collect();
    towns.sort_by_key(|x| (x.kind, core::cmp::Reverse(x.rank)));
    let Some((hub, rest)) = towns.split_first() else { return Vec::new() };
    let mut rest = rest.to_vec();
    rest.sort_by_key(|x| core::cmp::Reverse(distance(x.at, hub.at)));
    let mut served: Vec<P> = Vec::new();
    let mut names: HashMap<P, String> = HashMap::new();
    let mut out = Vec::new();
    for to in rest {
        if served.iter().any(|s| distance(*s, to.at) < 1200) {
            continue;
        }
        let (Some(a), Some(b)) = (trip::spot(map, hub.at, Mode::Car), trip::spot(map, to.at, Mode::Car)) else { continue };
        let Some(way) = route::way(map, &a, &b, Mode::Car) else { continue };
        let all: i64 = way.line.windows(2).map(|w| distance(w[0], w[1])).sum();
        let mut stops: Vec<(String, P, u16)> = Vec::new();
        let (mut gone, mut last, mut edges) = (0, -5000, way.edges.iter().peekable());
        for w in way.line.windows(2) {
            gone += distance(w[0], w[1]);
            let Some(e) = edges.peek().and_then(|e| route::edge(map, **e)) else { break };
            let Some(corner) = e.ends.into_iter().filter_map(|j| route::junction(map, j)).find(|j| j.at == w[1]) else { continue };
            edges.next();
            // Often in towns, seldom between them.
            let town = towns.iter().any(|t| distance(t.at, w[1]) < 1500);
            if gone - last < if town { 700 } else { 3200 } || all - gone < 300 {
                continue;
            }
            let name = names.get(&w[1]).cloned().or_else(|| corner.arms.iter().filter_map(|a| route::edge(map, a.edge)?.name.filter(|n| Some(*n) != e.name).map(|n| name_of(map, n))).find(|n| !names.values().any(|o| o == n)));
            if let Some(name) = name {
                names.insert(w[1], name.clone());
                let min = way.cost as i64 * gone / all.max(1) * 5 / 4 / 600 + stops.len() as i64 / 2;
                stops.push((name, w[1], min as u16));
                last = gone;
            }
        }
        // And in the middle of the town it goes to.
        let min = way.cost as i64 * 5 / 4 / 600 + stops.len() as i64 / 2 + 1;
        stops.push((format!("{} Cross", to.name), b.at, min as u16));
        if stops.len() > 2 {
            served.extend(way.line.iter().step_by(4));
            out.push((format!("{} to {}", hub.name, to.name), stops));
        }
    }
    out
}

/// Put stops on the island, as signs on the map, and give it a timetable. `map` is made
/// of the same island without them.
pub fn make(world: &mut World, map: &[u8]) -> Result<Timetable, String> {
    let head = Header::read(map)?;
    let mut map = Map::open(Box::new(map.to_vec()))?;
    let mut t = Timetable { credit: format!("{} Transit, as invented as the island", world.title), services: services(), ..Default::default() };
    let stop = |t: &mut Timetable, name: &str, at: P| {
        t.stops.iter().position(|s| s.at == at).unwrap_or_else(|| {
            t.stops.push(Stop { name: name.into(), at });
            t.stops.len() - 1
        })
    };
    // The ones that stood there at random have no bus. Now they are somewhere to sit.
    world.things.iter_mut().filter(|x| x.kind == Kind::BusStop).for_each(|x| (x.kind, x.name) = (Kind::Bench, String::new()));
    for (i, (long, all)) in buses(world, &mut map).into_iter().enumerate() {
        let stops: Vec<(usize, u16)> = all.iter().map(|(name, at, min)| (stop(&mut t, name, *at), *min)).collect();
        t.lines.push(Line { kind: 3, short: (i + 1).to_string(), long });
        both_ways(&mut t, i, &stops, &bus((i as u16 + 1) * 7 % 30));
    }
    for s in &t.stops {
        world.things.push(Thing { kind: Kind::BusStop, rank: 5, name: s.name.clone(), at: s.at, town: None, hours: String::new(), height: None });
    }
    let of = |k: Kind| world.things.iter().filter(move |x| x.kind == k);

    // The train: from one end of the line to the other.
    let mut stations: Vec<(&str, P)> = of(Kind::Station).map(|s| (&s.name[..], s.at)).collect();
    if stations.len() > 1 {
        let far = |s: &(&str, P)| stations.iter().map(|o| distance(o.1, s.1)).max();
        let Some(first) = (0..stations.len()).max_by_key(|&i| far(&stations[i])) else { return Err("no stations".into()) };
        let mut order = vec![stations.swap_remove(first)];
        while !stations.is_empty() {
            let at = order[order.len() - 1].1;
            let next = (0..stations.len()).min_by_key(|&i| distance(at, stations[i].1)).unwrap_or(0);
            order.push(stations.swap_remove(next));
        }
        let mut min = 0;
        let mut stops = Vec::new();
        for (i, (name, at)) in order.iter().enumerate() {
            if i > 0 {
                // A train of 60 km/h, that is 1,000 m a minute, and one minute to stand.
                min += head.decimetres(order[i - 1].1, *at) as u16 / 9000 + 2;
            }
            stops.push((stop(&mut t, name, *at), min));
        }
        let line = t.lines.len();
        t.lines.push(Line { kind: 2, short: String::new(), long: "Island Railway".into() });
        let starts: Vec<(usize, u16)> = (0..3).flat_map(|s| (0..16).step_by(1 + s / 2).map(move |i| (s, 375 + i * 60))).collect();
        both_ways(&mut t, line, &stops, &starts);
    }

    // Ferries, where there is a way over the water.
    let ports: Vec<(&str, P)> = of(Kind::FerryPort).map(|s| (&s.name[..], s.at)).collect();
    for w in world.ways.iter().filter(|w| w.road == Road::Ferry) {
        let at = |i: usize| world.nodes[w.nodes[i] as usize];
        let ends = [at(0), at(w.nodes.len() - 1)];
        let near = |p: P| ports.iter().min_by_key(|o| distance(o.1, p));
        let (Some(a), Some(b)) = (near(ends[0]), near(ends[1])) else { continue };
        let long: u32 = w.nodes.windows(2).map(|n| head.decimetres(world.nodes[n[0] as usize], world.nodes[n[1] as usize])).sum();
        // 400 m a minute, and some for casting off.
        let min = (long / 4000 + 5) as u16;
        let stops = [(stop(&mut t, a.0, a.1), 0), (stop(&mut t, b.0, b.1), min)];
        let line = t.lines.len();
        t.lines.push(Line { kind: 4, short: String::new(), long: String::new() });
        let starts: Vec<(usize, u16)> = (0..3).flat_map(|s| (0..6).map(move |i| (s, 430 + i * 150))).collect();
        both_ways(&mut t, line, &stops, &starts);
    }
    Ok(t)
}

/// An island with its timetable, and how large its parts are.
pub fn finished(mut world: World) -> Result<(World, Timetable, Vec<u8>, crate::build::Sizes), String> {
    let bare = crate::build::build(&world).0;
    let t = make(&mut world, &bare)?;
    let (map, sizes) = crate::build::build(&world);
    let map = crate::times::add(map, &t)?.0;
    Ok((world, t, map, sizes))
}
