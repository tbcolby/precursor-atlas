//! Round walks and trips on the islands.

use atlas_bake::build::build;
use atlas_bake::island::{make, Plan};
use atlas_core::format::Mode;
use atlas_core::map::Map;
use atlas_core::route::{self, Turn};
use atlas_core::trip::{self, End};

fn orlock() -> (atlas_bake::world::World, Map) {
    let w = make(&Plan::small());
    let m = Map::whole(build(&w).0).unwrap();
    (w, m)
}

/// From many places and of many lengths: what it says is what it is.
#[test]
fn round_walks_are_round() {
    let (w, mut m) = orlock();
    let (mut others, mut alike) = (0, 0);
    let (mut found, mut asked, mut long, mut most, mut reuse) = (0, 0, 0u64, 0u64, Vec::new());
    for (i, t) in w.things.iter().filter(|t| !t.name.is_empty() && !t.kind.is_nature()).step_by(9).take(24).enumerate() {
        for want in [15_000, 30_000, 60_000, 120_000] {
            asked += 1;
            m.for_ways();
            let before = m.reads;
            let Some((turn, r)) = trip::round(&mut m, t.at, Mode::Foot, want, i % 3, 0) else { continue };
            let reads = (m.reads.bytes - before.bytes) as u64;
            (long, most) = (long + reads, most.max(reads));
            found += 1;
            let l = &r.route.line;
            assert_eq!(l[0], l[l.len() - 1], "it comes back");
            assert!(r.twice < 700 && r.route.steps.iter().all(|s| s.road != atlas_core::format::Road::Ferry), "no boat, and not the same way back");
            let real: u64 = l.windows(2).map(|w| m.header.decimetres(w[0], w[1]) as u64).sum();
            assert!(real.abs_diff(r.route.length as u64) * 50 < real, "{real} {}", r.route.length);
            assert!(r.route.length.abs_diff(want) * 2 <= want);
            assert_eq!(r.route.steps.iter().map(|s| s.length).sum::<u32>(), r.route.length);
            assert!(matches!(r.route.steps[0].turn, Turn::Start(_)) && r.route.steps.last().unwrap().turn == Turn::End);
            assert!(r.route.steps[1..r.route.steps.len() - 1].iter().all(|s| !matches!(s.turn, Turn::Start(_) | Turn::End | Turn::Stop(_))));
            assert_eq!(*r.ends.last().unwrap() as usize, l.len() - 1);
            reuse.push((r.twice, r.route.length.abs_diff(want) * 100 / want));
            // The same again from what is remembered of it.
            let start = trip::spot(&mut m, t.at, Mode::Foot).unwrap();
            let mut spots = vec![(start, false)];
            spots.extend(r.by.iter().map(|p| (trip::spot(&mut m, *p, Mode::Foot).unwrap(), false)));
            spots.push((start, false));
            let again = trip::through(&mut m, &spots, Mode::Foot).unwrap().0;
            assert!(again.length.abs_diff(r.route.length) * 20 <= r.route.length, "{} {}", again.length, r.route.length);
            // Another one is another one.
            if let Some((next, o)) = trip::round(&mut m, t.at, Mode::Foot, want, turn + 1, r.route.length) {
                assert!(next > turn);
                others += 1;
                alike += (o.route.line == r.route.line) as u32;
            }
        }
    }
    reuse.sort_unstable();
    let off: u32 = reuse.iter().map(|r| r.1).sum::<u32>() / reuse.len() as u32;
    println!("round walks: {found} of {asked}, walked twice in thousandths, middle {} worst {}, length off by {off}% on average, {} KB read, {} KB at most", reuse[reuse.len() / 2].0, reuse.last().unwrap().0, long / found / 1000, most / 1000);
    println!("another one was the same one {alike} times of {others}");
    assert!(alike * 10 <= others);
    assert!(found * 10 >= asked * 8, "{found} of {asked}");
    assert!(reuse[reuse.len() / 2].0 < 200);
}

/// The order is the best there is: against each one, walked.
#[test]
fn stops_in_the_best_order() {
    let (w, mut m) = orlock();
    let places: Vec<_> = w.things.iter().filter(|t| !t.name.is_empty() && !t.kind.is_nature() && t.kind.name() != "island").map(|t| t.at).collect();
    for round in 0..12 {
        let some: Vec<_> = (0..5).map(|k| places[(round * 31 + k * 57) % places.len()]).collect();
        for end in [End::Anywhere, End::Home] {
            let Ok(order) = trip::order(&mut m, &some, Mode::Foot, end) else { continue };
            let spots: Vec<_> = some.iter().map(|p| trip::spot(&mut m, *p, Mode::Foot).unwrap()).collect();
            let mut walk = |o: &[usize]| {
                let mut s: Vec<_> = o.iter().map(|&i| (spots[i], true)).collect();
                if end == End::Home {
                    s.push((spots[0], true));
                }
                trip::through(&mut m, &s, Mode::Foot).unwrap().0
            };
            let best = walk(&order);
            let stops: Vec<_> = best.steps.iter().filter_map(|s| if let Turn::Stop(n) = s.turn { Some(n) } else { None }).collect();
            assert_eq!(stops, (0..if end == End::Home { 4 } else { 3 }).collect::<Vec<u8>>());
            for s in best.steps.iter().filter(|s| matches!(s.turn, Turn::Stop(_))) {
                assert_eq!(best.line[s.mark as usize], s.at);
                assert!(order.iter().any(|&i| atlas_core::canvas::distance(spots[i].at, s.at) <= 4), "{:?}", s.at);
            }
            assert_eq!(best.steps.iter().map(|s| s.length).sum::<u32>(), best.length);
            for a in 1..5 {
                for b in 1..5 {
                    for c in 1..5 {
                        let d = 10usize.wrapping_sub(a + b + c);
                        if a != b && b != c && a != c && (1..5).contains(&d) && d != a && d != b && d != c {
                            assert!(walk(&[0, a, b, c, d]).cost + 40 >= best.cost, "{:?}", [0, a, b, c, d]);
                        }
                    }
                }
            }
        }
    }
}

/// All at once is the same as one by one, for every way to travel.
#[test]
fn costs_at_once_and_one_by_one() {
    let (w, mut m) = orlock();
    for mode in Mode::ALL {
        for round in 0..8 {
            let spots: Vec<_> = w.houses.iter().skip(round * 3).step_by(w.houses.len() / 9).filter_map(|h| trip::spot(&mut m, h.at, mode)).take(9).collect();
            let all = route::costs(&mut m, &spots, mode).unwrap();
            for (i, a) in spots.iter().enumerate() {
                for (k, b) in spots.iter().enumerate().filter(|b| b.0 != i) {
                    assert_eq!(all[i][k], route::cost(&mut m, a, b, mode).unwrap_or(u32::MAX), "{mode:?} {a:?} {b:?}");
                }
            }
        }
    }
}

/// A way written down as a line and read again is the same way.
#[test]
fn a_line_is_followed_by_the_streets() {
    let (w, mut m) = orlock();
    let places: Vec<_> = w.things.iter().filter(|t| !t.name.is_empty() && !t.kind.is_nature()).map(|t| t.at).collect();
    let (mut same, mut all) = (0, 0);
    for i in 0..40 {
        let (a, b) = (places[i * 17 % places.len()], places[i * 43 % places.len()]);
        let (Some(a), Some(b)) = (trip::spot(&mut m, a, Mode::Foot), trip::spot(&mut m, b, Mode::Foot)) else { continue };
        let Some(r) = route::way(&mut m, &a, &b, Mode::Foot).filter(|r| r.length > 5_000) else { continue };
        all += 1;
        // As it comes out of a file: thinner, and a little beside.
        let mut line = atlas_core::gpx::thinned(&r.line, 6);
        line.iter_mut().enumerate().for_each(|(i, p)| *p = (p.0 + (i as i32 * 7) % 9 - 4, p.1 + (i as i32 * 5) % 9 - 4));
        if let Some((_, got, _)) = trip::follow(&mut m, &line, Mode::Foot) {
            assert!(got.length.abs_diff(r.length) * 10 < r.length, "{} {}", got.length, r.length);
            same += 1;
        }
    }
    println!("lines followed: {same} of {all}");
    assert!(same * 10 >= all * 8, "{same} of {all}");
    // Straight over the fields isn't a street.
    let (lo, hi) = (m.header.min, m.header.max);
    assert!(trip::follow(&mut m, &[lo, hi], Mode::Foot).is_none());
}
