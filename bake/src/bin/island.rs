//! Writes the invented islands: `island small core/maps/orlock.map`, `island big /tmp/quern.map`.

use atlas_bake::{island, island_times};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(which), Some(path)) = (args.first(), args.get(1)) else {
        eprintln!("island small|big FILE");
        std::process::exit(2);
    };
    let plan = if which == "small" { island::Plan::small() } else { island::Plan::big() };
    let started = std::time::Instant::now();
    let world = island::make(&plan);
    println!("{}: {} streets, {} ways, {} areas, {} things, {:?}", world.title, world.streets(), world.ways.len(), world.areas.len(), world.things.len(), started.elapsed());
    let (_, times, file, sizes) = island_times::finished(world).expect("no timetable");
    println!("{} stops, {} lines, {} trips", times.stops.len(), times.lines.len(), times.trips.len());
    times.lines.iter().for_each(|l| println!("  {} {}", l.short, l.long));
    std::fs::write(path, &file).expect("couldn't write the map");
    println!("{path}: {} bytes, {:?}", file.len(), started.elapsed());
    for (name, n) in sizes.0 {
        println!("  {name:10} {n}");
    }
}
