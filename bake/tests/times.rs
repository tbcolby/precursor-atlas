//! Timetables against a search that is slow and simple: every trip of every day.

mod common;

use common::feed::{feed, Feed};

use std::collections::{BTreeSet, HashMap};

use atlas_bake::gtfs::{self, Zip};
use atlas_bake::names::Dice;
use atlas_bake::times::{add, Timetable, Trip};
use atlas_bake::{build, island, island_times, osm};
use atlas_core::canvas::distance;
use atlas_core::format::{crc32, Header, Mode, HEADER, TIMES};
use atlas_core::map::Map;
use atlas_core::route;
use atlas_core::times::{self, Fits, Times, NO_OFF, NO_ON, RIDES};

/// A Wednesday.
const FIRST: u32 = 20_810;

fn town() -> Vec<u8> { build::build(&osm::read(&common::city::osm(14), "Dunmarrow").unwrap()).0 }

/// All trips with their real stops, by the numbers they have in the map.
fn plain(t: &Timetable, map: &mut Map, of: &Times) -> (Vec<Trip>, HashMap<u16, usize>) {
    let number: HashMap<usize, u16> = (0..of.stops).map(|i| (t.stops.iter().position(|s| s.at == of.stop(map, i).unwrap().at).unwrap(), i)).collect();
    let trips = t.trips.iter().map(|x| Trip { calls: x.calls.iter().filter_map(|c| Some(atlas_bake::times::Call { stop: *number.get(&c.stop)? as usize, ..*c })).collect(), ..x.clone() }).filter(|x| x.calls.len() > 1).collect();
    (trips, number.into_iter().map(|(a, b)| (b, a)).collect())
}

fn runs(t: &Timetable, x: &Trip, day: i64) -> bool {
    let row = if t.days == 0 { (day + 3).rem_euclid(7) } else { day - t.from as i64 };
    usize::try_from(row).ok().and_then(|r| t.services[x.service].get(r)).copied().unwrap_or(false)
}

/// The earliest one can be there, by trying every trip over and over.
fn slow(t: &Timetable, trips: &[Trip], walks: &[Vec<(u16, u8)>], from: &[(u16, u16)], to: &[(u16, u16)], day: u32, minute: i32) -> Option<i32> {
    let n = walks.len();
    let mut ready = vec![i32::MAX; n];
    from.iter().for_each(|f| ready[f.0 as usize] = ready[f.0 as usize].min(minute + f.1 as i32));
    let mut best = i32::MAX;
    for _ in 0..RIDES {
        let mut off = vec![i32::MAX; n];
        for x in trips {
            for d in [-1i64, 0, 1].into_iter().filter(|d| runs(t, x, day as i64 + d)) {
                let shift = d as i32 * 1440;
                let mut on = false;
                for (k, c) in x.calls.iter().enumerate() {
                    if on && c.flags & NO_OFF == 0 {
                        off[c.stop] = off[c.stop].min(c.arrives as i32 + shift);
                    }
                    on |= k + 1 < x.calls.len() && c.flags & NO_ON == 0 && ready[c.stop] <= c.leaves as i32 + shift;
                }
            }
        }
        to.iter().filter(|w| off[w.0 as usize] < i32::MAX).for_each(|w| best = best.min(off[w.0 as usize] + w.1 as i32));
        for s in (0..n).filter(|&s| off[s] < i32::MAX) {
            ready[s] = ready[s].min(off[s] + 2);
            walks[s].iter().for_each(|w| ready[w.0 as usize] = ready[w.0 as usize].min(off[s] + 2 + w.1 as i32));
        }
    }
    (best < minute + 1440).then_some(best)
}

fn check(t: &Timetable, map: &mut Map, seed: u64, asks: usize) {
    let of = times::open(map).unwrap();
    let (trips, _) = plain(t, map, &of);
    let walks: Vec<Vec<(u16, u8)>> = (0..of.stops).map(|s| of.stop(map, s).map(|s| of.walks(map, &s)).unwrap()).collect();
    // What stands there about walks is true, and the same both ways.
    for (a, all) in walks.iter().enumerate() {
        for (b, min) in all {
            assert!(walks[*b as usize].contains(&(a as u16, *min)));
            let (x, y) = (of.stop(map, a as u16).unwrap().spot, of.stop(map, *b).unwrap().spot);
            let cost = route::cost(map, &x, &y, Mode::Foot).unwrap();
            assert!(cost.div_ceil(600).abs_diff(*min as u32) <= 1, "{cost} {min}");
        }
    }
    let mut d = Dice::new(seed);
    let (mut found, mut changes) = (0, 0);
    for i in 0..asks {
        let day = FIRST + d.upto(9) as u32;
        let minute = d.upto(1440) as i32;
        // What leaves next.
        let stops: BTreeSet<u16> = (0..1 + d.upto(3)).map(|_| d.upto(of.stops as usize) as u16).collect();
        let stops: Vec<u16> = stops.into_iter().collect();
        let mut all: Vec<(i32, u16)> = Vec::new();
        for x in &trips {
            for k in [-1i64, 0, 1].into_iter().filter(|k| runs(t, x, day as i64 + k)) {
                let boards = x.calls[..x.calls.len() - 1].iter().filter(|c| c.flags & NO_ON == 0 && stops.contains(&(c.stop as u16)));
                all.extend(boards.map(|c| (c.leaves as i32 + k as i32 * 1440, c.stop as u16)).filter(|a| (minute..minute + 1440).contains(&a.0)));
            }
        }
        all.sort_unstable();
        let rows = of.next(map, &stops, day, minute, 12);
        assert_eq!(rows.iter().map(|r| r.at).collect::<Vec<_>>(), all.iter().take(12).map(|a| a.0).collect::<Vec<_>>(), "ask {i}");
        for r in rows.iter().take(2) {
            let on = of.onward(map, r.pattern, r.trip, r.day, r.pos);
            assert!(on[0] == (r.at, r.stop) && on.len() > 1 && on.windows(2).all(|w| w[0].0 <= w[1].0));
        }
        // How to get there.
        let some = |d: &mut Dice| (0..1 + d.upto(3)).map(|_| (d.upto(of.stops as usize) as u16, d.upto(9) as u16)).collect::<Vec<_>>();
        let (from, to) = (some(&mut d), some(&mut d));
        let real = slow(t, &trips, &walks, &from, &to, day, minute);
        let got = of.journey(map, &from, &to, day, minute);
        assert_eq!(got.as_ref().map(|g| g.arrives), real, "ask {i}: {from:?} {to:?} {day} {minute}");
        let Some(g) = got else { continue };
        found += 1;
        changes += g.rides.len() - 1;
        // Each ride is a real one, and there is time for every change.
        for r in &g.rides {
            let real = trips.iter().any(|x| {
                let shift = r.day as i32 * 1440;
                let on = x.calls.iter().position(|c| c.stop == r.from as usize && c.leaves as i32 + shift == r.leaves && c.flags & NO_ON == 0);
                runs(t, x, day as i64 + r.day as i64) && on.is_some_and(|on| x.calls[on + 1..].iter().any(|c| c.stop == r.to as usize && c.arrives as i32 + shift == r.arrives && c.flags & NO_OFF == 0))
            });
            assert!(real, "no such ride: {r:?}");
        }
        for w in g.rides.windows(2) {
            let walk = if w[0].to == w[1].from { 0 } else { walks[w[0].to as usize].iter().find(|x| x.0 == w[1].from).expect("too far to walk").1 };
            assert!(w[0].arrives + 2 + walk as i32 <= w[1].leaves, "{g:?}");
        }
        let (first, last) = (&g.rides[0], &g.rides[g.rides.len() - 1]);
        let walk = from.iter().filter(|f| f.0 == first.from).map(|f| f.1).min().unwrap() as i32;
        assert!(g.leaves >= minute && g.leaves == first.leaves - walk);
        assert_eq!(g.arrives, last.arrives + to.iter().filter(|f| f.0 == last.to).map(|f| f.1).min().unwrap() as i32);
    }
    println!("{found} of {asks} found, {changes} changes");
    assert!(found > asks / 3 && changes > found / 4);
}

#[test]
fn as_good_as_trying_everything() {
    let map = town();
    for seed in 0..3 {
        let t = gtfs::read(&mut feed(&map, seed, 90, 14), &Header::read(&map).unwrap()).unwrap();
        assert_eq!((t.from, t.days, t.credit.as_str()), (FIRST, 29, "Dunmarrow Transit"));
        let (with, added) = add(map.clone(), &t).unwrap();
        println!("{added:?}");
        // All else is as it was, and once more is the same.
        let (old, new) = (Header::read(&map).unwrap(), Header::read(&with).unwrap());
        assert_eq!(old.sections[..TIMES], new.sections[..TIMES]);
        assert_eq!(map[HEADER..], with[HEADER..map.len()]);
        assert_ne!(old.id, new.id);
        assert!(add(with.clone(), &t).unwrap().0 == with);
        let mut m = Map::whole(with).unwrap();
        check(&t, &mut m, seed + 50, 150);
        let of = times::open(&mut m).unwrap();
        assert_eq!(of.credit(&mut m), "Dunmarrow Transit");
        let lines: BTreeSet<String> = (0..of.lines).map(|l| of.line_name(&mut m, l)).collect();
        assert!(lines.contains("Bus 0") && lines.contains("Line of 3") && lines.contains("Train 4"), "{lines:?}");
    }
}

#[test]
fn the_island_too() {
    let (_, t, map, _) = island_times::finished(island::make(&island::Plan::small())).unwrap();
    assert!(map == atlas_core::atlas::ORLOCK, "the island in the app isn't the one that is made now");
    check(&t, &mut Map::whole(map).unwrap(), 9, 200);
}

#[test]
fn days_before_and_after() {
    let map = town();
    let t = gtfs::read(&mut feed(&map, 1, 90, 14), &Header::read(&map).unwrap()).unwrap();
    let mut m = Map::whole(add(map, &t).unwrap().0).unwrap();
    let of = times::open(&mut m).unwrap();
    assert_eq!([of.fits(FIRST - 1), of.fits(FIRST), of.fits(FIRST + 28), of.fits(FIRST + 29)], [Fits::Early, Fits::Yes, Fits::Yes, Fits::Late]);
    for d in FIRST - 30..FIRST + 90 {
        let s = of.stand_in(d);
        assert!(s % 7 == d % 7 && of.fits(s) == Fits::Yes && (of.fits(d) != Fits::Yes || s == d));
    }
    // A stop by its place.
    let s = of.stop(&mut m, 7).unwrap();
    assert_eq!(of.nearest(&mut m, s.at, 100, 3)[0], (0, 7));
    let all = of.nearest(&mut m, s.at, i64::MAX, 20);
    assert!(all.len() == 20 && all.windows(2).all(|w| w[0].0 <= w[1].0));
    let mut plain: Vec<i64> = (0..of.stops).map(|i| distance(of.stop(&mut m, i).unwrap().at, s.at)).collect();
    plain.sort_unstable();
    assert_eq!(all.iter().map(|a| a.0).collect::<Vec<_>>(), plain[..20]);
}

/// A zip file made by hand: one table as it is, the others packed in blocks that aren't smaller.
fn zip(f: &Feed) -> Vec<u8> {
    let (mut out, mut list, mut n) = (Vec::new(), Vec::new(), 0u16);
    for (name, text) in &f.0 {
        let plain = *name == "stops.txt";
        let name = format!("feed/{name}");
        let mut body = Vec::new();
        if plain {
            body.extend(text.as_bytes());
        } else {
            let parts: Vec<&[u8]> = text.as_bytes().chunks(60_000).collect();
            for (i, p) in parts.iter().enumerate() {
                body.push((i + 1 == parts.len()) as u8);
                body.extend((p.len() as u16).to_le_bytes());
                body.extend((!(p.len() as u16)).to_le_bytes());
                body.extend(*p);
            }
        }
        let at = out.len() as u32;
        let mut common = Vec::new();
        common.extend([20u16, 0, if plain { 0 } else { 8 }, 0, 0].iter().flat_map(|v| v.to_le_bytes()));
        common.extend([crc32(text.as_bytes()), body.len() as u32, text.len() as u32].iter().flat_map(|v| v.to_le_bytes()));
        common.extend((name.len() as u16).to_le_bytes());
        common.extend(0u16.to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend(name.as_bytes());
        out.extend(body);
        list.extend(b"PK\x01\x02\x14\0");
        list.extend(common);
        list.extend([0; 10]);
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
        n += 1;
    }
    let at = out.len() as u32;
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([n, n].iter().flat_map(|v| v.to_le_bytes()));
    out.extend([list.len() as u32, at].iter().flat_map(|v| v.to_le_bytes()));
    out.extend([0, 0]);
    out
}

#[test]
fn from_a_zip_file_and_from_a_bad_one() {
    let map = town();
    let head = Header::read(&map).unwrap();
    let f = &mut feed(&map, 2, 90, 14);
    let good = zip(f);
    let a = gtfs::read(&mut Zip(&good), &head).unwrap();
    let b = gtfs::read(f, &head).unwrap();
    assert!(a.trips == b.trips && a.stops == b.stops && a.services == b.services);
    let mut d = Dice::new(3);
    for _ in 0..60 {
        let mut bad = good.clone();
        if d.chance(0.5) {
            bad.truncate(d.upto(good.len()));
        } else {
            let i = d.upto(good.len());
            bad[i] ^= 1 << d.upto(8);
        }
        // An error, or a bit that says nothing: no wrong times.
        if let Ok(t) = gtfs::read(&mut Zip(&bad), &head) {
            assert!(t.trips == b.trips);
        }
    }
    f.0.remove("trips.txt");
    assert!(gtfs::read(f, &head).unwrap_err().contains("no trips.txt"));
    assert!(gtfs::read(&mut Zip(b"nothing"), &head).is_err());
    // Another town's timetable.
    let mut far = feed(&map, 2, 90, 14);
    let stops: String = far.0["stops.txt"].lines().enumerate().map(|(i, _)| if i == 0 { "stop_id,stop_name,stop_lat,stop_lon\n".to_string() } else { format!("s{},x,60.5,24.5\n", i - 1) }).collect();
    far.0.insert("stops.txt", stops);
    assert!(add(map, &gtfs::read(&mut far, &head).unwrap()).unwrap_err().contains("None of these"));
}

/// Bytes of a timetable that are wrong, though the map says they are right.
#[test]
fn damage_is_survived() {
    let map = town();
    let head = Header::read(&map).unwrap();
    let good = add(map.clone(), &gtfs::read(&mut feed(&map, 1, 90, 14), &head).unwrap()).unwrap().0;
    let at = Header::read(&good).unwrap().sections[TIMES];
    let mut d = Dice::new(12);
    for i in 0..400 {
        let mut bad = good.clone();
        for _ in 0..1 + d.upto(20) {
            let k = at.0 as usize + d.upto(if i % 2 == 0 { 6000 } else { at.1 as usize });
            bad[k] = d.roll() as u8;
        }
        let mut m = Map::open(Box::new(bad)).unwrap();
        let Some(t) = times::open(&mut m) else { continue };
        let s = d.upto(80) as u16;
        let rows = t.next(&mut m, &[s, s + 1], FIRST + 1, 500, 20);
        rows.iter().take(3).for_each(|r| drop((t.onward(&mut m, r.pattern, r.trip, r.day, r.pos), t.line_name(&mut m, r.line), t.text(&mut m, r.head))));
        t.journey(&mut m, &[(s, 3)], &[(d.upto(80) as u16, 2)], FIRST + 1, 500);
        t.on_foot(&mut m, head.start, 800, 16);
        t.lines_at(&mut m, &[s]);
    }
}

