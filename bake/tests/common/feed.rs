//! A timetable as an agency would publish it, all invented.

use std::collections::HashMap;

use atlas_bake::gtfs::Tables;
use atlas_bake::names::Dice;
use atlas_core::format::Header;

pub struct Feed(pub HashMap<&'static str, String>);

impl Tables for Feed {
    fn table(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> { Ok(self.0.get(name).map(|s| s.clone().into_bytes())) }
}

fn clock(min: u32) -> String { format!("{:02}:{:02}:30", min / 60, min % 60) }

/// A feed as an agency would write it, for a town, with everything that is awkward: trips
/// past midnight, some that overtake others, stops where one may only get on, days off,
/// a stop without a time, a stop off the map.
pub fn feed(map: &[u8], seed: u64, n: usize, lines: usize) -> Feed {
    let mut d = Dice::new(seed);
    let head = Header::read(map).unwrap();
    let corner = head.corner.unwrap();
    let mut f = HashMap::new();
    let mut stops = "stop_id,stop_name,stop_lat,stop_lon,location_type\n".to_string();
    let wide = (head.max.0 - head.min.0, head.max.1 - head.min.1);
    for i in 0..n {
        let at = (head.min.0 + (wide.0 as f64 * d.range(0.05, 0.95)) as i32, head.min.1 + (wide.1 as f64 * d.range(0.05, 0.95)) as i32);
        let (lat, lon) = corner.globe(at);
        stops += &format!("s{i},\"Stop {i}, \"\"{}\"\" side\",{},{},0\n", ["north", "south"][i % 2], lat as f64 / 1e6, lon as f64 / 1e6);
    }
    stops += "far,Elsewhere,1.5,1.5,\nhall,The station,1,1,1\n";
    f.insert("stops.txt", stops);
    f.insert("agency.txt", "agency_name,agency_url\nDunmarrow Transit,x\n".into());
    f.insert("calendar.txt", "service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\nwork,1,1,1,1,1,0,0,20261223,20270120\nend,0,0,0,0,0,1,1,20261223,20270120\n".into());
    // Christmas is a Friday, and goes like a Sunday; one day has a bus of its own.
    f.insert("calendar_dates.txt", "service_id,date,exception_type\nwork,20261225,2\nend,20261225,1\nonce,20261228,1\n".into());
    let (mut routes, mut trips, mut times) = ("route_id,route_short_name,route_long_name,route_type\n".to_string(), "route_id,service_id,trip_id,trip_headsign\n".to_string(), "trip_id,arrival_time,departure_time,stop_id,stop_sequence,pickup_type,drop_off_type\n".to_string());
    let mut id = 0;
    for r in 0..lines {
        routes += &format!("r{r},{},Line of {r},{}\n", if r == 3 { String::new() } else { r.to_string() }, [3, 3, 700, 0, 2][r % 5]);
        let long = (4 + d.upto(9)) * if n > 500 { 4 } else { 1 };
        let mut way: Vec<usize> = Vec::new();
        while way.len() < long {
            let s = d.upto(n);
            if !way.contains(&s) {
                way.push(s);
            }
        }
        for back in [false, true] {
            if back {
                way.reverse();
            }
            for (service, gap) in [("work", 35), ("end", 80), ("once", 300)] {
                let mut at = 300 + d.upto(60) as u32;
                while at < 1530 {
                    trips += &format!("r{r},{service},t{id},{}\n", if d.chance(0.3) { "" } else { "Somewhere" });
                    let mut now = at;
                    let quick = d.chance(0.2);
                    for (k, s) in way.iter().enumerate() {
                        let stand = if d.chance(0.1) { 3 } else { 0 };
                        let empty = k > 0 && k + 1 < way.len() && d.chance(0.05);
                        let (a, b) = if empty { (String::new(), String::new()) } else { (clock(now), clock(now + stand)) };
                        times += &format!("t{id},{a},{b},s{s},{},{},{}\n", k * 10, (k == 2 && r == 5) as u8, (k == 1 && r == 6) as u8);
                        now += stand + if quick { 2 } else { 3 + d.upto(6) as u32 };
                        if k == 1 && r == 2 {
                            times += &format!("t{id},{},{},far,15,,\n", clock(now), clock(now));
                        }
                    }
                    id += 1;
                    at += gap + d.upto(15) as u32;
                }
            }
        }
    }
    f.insert("routes.txt", routes);
    f.insert("trips.txt", trips);
    f.insert("stop_times.txt", times);
    Feed(f)
}
