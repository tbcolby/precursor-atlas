//! Makes a map for Atlas from OpenStreetMap XML: `bake town.osm town.map "Name of the map"`.

use atlas_bake::{build, osm};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, to, rest @ ..] = &args[..] else {
        eprintln!("Use it like this: bake town.osm town.map \"Name of the map\"");
        std::process::exit(2);
    };
    let fail = |why: String| -> ! {
        eprintln!("{from}: {why}");
        std::process::exit(1);
    };
    let text = std::fs::read_to_string(from).unwrap_or_else(|e| fail(e.to_string()));
    let stem = std::path::Path::new(from).file_stem().map_or("Map".into(), |s| s.to_string_lossy().into_owned());
    let world = osm::read(&text, rest.first().unwrap_or(&stem)).unwrap_or_else(|e| fail(e));
    let (file, sizes) = build::build(&world);
    std::fs::write(to, &file).unwrap_or_else(|e| fail(e.to_string()));
    println!("{}: {} streets, {} places, {} house numbers, {} forbidden turns", world.title, world.streets(), world.things.len(), world.houses.len(), world.bans.len());
    println!("{to}: {} bytes", file.len());
    for (name, n) in sizes.0 {
        println!("  {name:10} {n}");
    }
}
