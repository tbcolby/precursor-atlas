//! Makes a map for Atlas from OpenStreetMap data:
//! `bake region.osm.pbf town.map "Name of the map" --around 51.5,-0.12 --km 15`.

use std::io::{Read, Seek, SeekFrom};

use atlas_bake::{feed::Bytes, gtfs, join, smaller, Cut, LARGE};

const USE: &str = "\
Use it like this:
  bake town.osm town.map \"Name of the map\"
  bake region.osm.pbf town.map \"Name of the map\" --around LATITUDE,LONGITUDE --km 15
  bake north.osm.pbf both.map \"Name of the map\" --and south.osm.pbf
  bake town.osm town.map \"Name of the map\" --times gtfs.zip
  bake town.map with-buses.map --times gtfs.zip

--and joins as many files as you like into one map: ways go on from one to the next.
The timetable is a GTFS file, a zip or a folder, as transit agencies publish them.";

struct File(u64, std::fs::File);

impl Bytes for File {
    fn size(&self) -> u64 { self.0 }

    fn read(&mut self, at: u64, out: &mut [u8]) -> Result<(), String> {
        self.1.seek(SeekFrom::Start(at)).and_then(|_| self.1.read_exact(out)).map_err(|e| format!("the file can't be read: {e}"))
    }
}

type Args = (Vec<String>, Vec<String>, Option<Cut>, Option<String>);

fn args() -> Option<Args> {
    let (mut more, mut plain, mut around, mut km, mut times) = (Vec::new(), Vec::new(), None, None, None);
    let mut a = std::env::args().skip(1);
    while let Some(x) = a.next() {
        match x.as_str() {
            "--around" => {
                let v = a.next()?;
                let (lat, lon) = v.split_once(',')?;
                around = Some((lat.trim().parse().ok()?, lon.trim().parse().ok()?));
            }
            "--and" => more.push(a.next()?),
            "--times" => times = Some(a.next()?),
            "--km" => km = Some(a.next()?.parse().ok()?),
            _ if x.starts_with("--") => return None,
            _ => plain.push(x),
        }
    }
    let cut = match (around, km) {
        (None, None) => None,
        (Some((lat, lon)), km) => Some(Cut { lat, lon, km: km.unwrap_or(15.0) }),
        _ => return None,
    };
    matches!(plain.len(), 2 | 3).then_some((plain, more, cut, times))
}

fn main() {
    let Some((plain, more, cut, times)) = args() else {
        eprintln!("{USE}");
        std::process::exit(2);
    };
    let (from, to) = (&plain[0], &plain[1]);
    let fail = |name: &str, why: String| -> ! {
        eprintln!("{name}: {why}");
        std::process::exit(1);
    };
    let open = |name: &str| {
        let file = std::fs::File::open(name).and_then(|f| Ok(File(f.metadata()?.len(), f)));
        file.unwrap_or_else(|e| fail(name, e.to_string()))
    };
    let stem = std::path::Path::new(from).file_name().map_or("Map".into(), |s| s.to_string_lossy().split('.').next().unwrap_or("Map").to_string());
    let begin = std::time::Instant::now();
    let mut file = open(from);
    let size = file.0;
    let mut start = [0; 6];
    let finished = size > 6 && file.read(0, &mut start).is_ok() && start == atlas_core::format::MAGIC;
    let (mut map, s) = if finished && times.is_some() {
        // A map that is there already gets a timetable.
        if !more.is_empty() {
            fail(from, "finished maps can't be joined. Join the OpenStreetMap files they were made from".into());
        }
        let mut all = vec![0; size as usize];
        file.read(0, &mut all).unwrap_or_else(|e| fail(from, e));
        (all, None)
    } else {
        let mut others: Vec<File> = more.iter().map(|m| open(m)).collect();
        let mut files: Vec<(&str, &mut dyn Bytes)> = vec![(from, &mut file)];
        files.extend(more.iter().zip(&mut others).map(|(m, f)| (m.as_str(), f as &mut dyn Bytes)));
        let (map, s) = join(&mut files, plain.get(2).unwrap_or(&stem), cut).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(1)
        });
        (map, Some(s))
    };
    if let Some(t) = &times {
        let (with, added, table) = gtfs::add(map, t).unwrap_or_else(|e| fail("The timetable", e));
        map = with;
        println!("{} stops, {} lines, {} trips, {:.1} MB. {}", added.stops, added.lines, added.trips, added.bytes as f64 / 1e6, gtfs::until(&table));
    }
    std::fs::write(to, &map).unwrap_or_else(|e| fail(to, e.to_string()));
    if let Some(s) = s {
        println!("{to}: {} streets, {} places, {} house numbers", s.streets, s.places, s.houses);
    }
    println!("{:.1} MB, made in {:.1} s", map.len() as f64 / 1e6, begin.elapsed().as_secs_f64());
    if map.len() > LARGE {
        match cut.and_then(|c| smaller(map.len(), c.km)) {
            Some(km) => println!("That is more than the {} MB we advise for the device. Try --km {km}.", LARGE >> 20),
            None => println!("That is more than the {} MB we advise for the device. Keep a part of it: --around LATITUDE,LONGITUDE --km 15.", LARGE >> 20),
        }
    }
}
