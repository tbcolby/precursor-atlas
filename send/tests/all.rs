//! The program as it is used, on this computer only, with something that stands in
//! for `curl`: no test here goes near the internet.

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use atlas_bake::Cut;
use atlas_core::map::Map;
use atlas_core::shelf::{whole, Loose, Pieces};
use atlas_link::fetch::{ask, call, connect, fetch};
use atlas_link::wire::{Code, LinkError};
use atlas_link::{Answer, Ask};
use atlas_send::place::{make, question, Place};
use atlas_send::web::Web;

const FENNEL: &str = include_str!("../../bake/fixtures/fennel.osm");
const ZIP: &str = r#"{"post code": "00000", "country": "Nowhere", "places": [{"place name": "Little Fennel", "longitude": "-29.99", "latitude": "50.005"}]}"#;

/// Three kilometers further west.
const SECOND: &str = r#"{"places": [{"place name": "Fennel Parva", "longitude": "-30.032", "latitude": "50.005"}]}"#;

/// A `curl` that answers from files beside it and writes down what it was asked.
fn fake(name: &str, zip: (&str, u32), streets: (&str, u32), exit: i32) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    for (f, text) in [("zip", format!("{}\n{}", zip.0, zip.1)), ("streets", format!("{}\n{}", streets.0, streets.1)), ("asked", String::new()), ("zip2", format!("{SECOND}\n200"))] {
        std::fs::write(dir.join(f), text).unwrap();
    }
    let script = format!(
        "#!/bin/sh\nD=$(dirname \"$0\")\nfor a in \"$@\"; do printf '%s\\n' \"$a\" >> \"$D/asked\"; done\ncase \"$*\" in\n*overpass*) cat >> \"$D/asked\"; cat \"$D/streets\";;\n*/00001) cat \"$D/zip2\";;\n*) cat \"$D/zip\";;\nesac\nexit {exit}\n"
    );
    let curl = dir.join("curl");
    std::fs::write(&curl, script).unwrap();
    std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
    curl
}

fn asked(curl: &std::path::Path) -> String { std::fs::read_to_string(curl.with_file_name("asked")).unwrap() }

#[test]
fn a_zip_code_becomes_a_map() {
    let curl = fake("good", (ZIP, 200), (FENNEL, 200), 0);
    let mut said = Vec::new();
    let (map, s) = make(&Web { curl: curl.clone() }, &Place::parse("00000").unwrap(), 0.25, &mut |w| said.push(w)).unwrap();
    assert!(s.streets >= 5, "{s:?}");
    assert_eq!(Map::whole(map).unwrap().header.title, "Little Fennel 00000");
    assert_eq!(said.len(), 3);
    let a = asked(&curl);
    // The first word keeps the user's own settings out; and only what is needed is told.
    assert!(a.starts_with("-q\n") && a.contains("https://api.zippopotam.us/us/00000\n") && a.contains("\n--proto\n=https\n") && a.contains("--max-time") && a.contains("--max-filesize"));
    assert!(a.contains("[bbox:50.00138,-29.99562,50.00862,-29.98438]"), "{a}");
    let home = std::env::var("USER").unwrap_or("nobody at all".into());
    assert!(!a.contains(&home));
}

#[test]
fn a_few_zip_codes_become_one_map() {
    let curl = fake("few", (ZIP, 200), (FENNEL, 200), 0);
    let web = Web { curl: curl.clone() };
    let mut said = Vec::new();
    let (map, _) = make(&web, &Place::parse("00000 00001, 00000").unwrap(), 0.25, &mut |w| said.push(w)).unwrap();
    assert_eq!(Map::whole(map).unwrap().header.title, "Little Fennel and Fennel Parva");
    assert!(said.len() == 4 && said[2].contains("1.18 miles each way"), "{said:?}");
    // A quarter of a mile past both, west and east.
    let a = asked(&curl);
    let square: Vec<f64> = a.split("[bbox:").nth(1).unwrap().split(']').next().unwrap().split(',').map(|n| n.parse().unwrap()).collect();
    assert!((square[1] + 30.032 + 0.00562).abs() < 1e-4 && (square[3] + 29.99 - 0.00562).abs() < 1e-4, "{square:?}");
    let e = make(&web, &Place::parse("00000,00001").unwrap(), 9.5, &mut |_| {}).unwrap_err();
    assert!(e.contains("too far apart") && e.contains("fewer miles"), "{e}");
    assert!(Place::parse("00000 00001 00002 00003 00004").unwrap_err().contains("4 zip codes"));
    assert!(Place::parse("00000 1").is_err());
}

#[test]
fn far_out_it_asks_for_less() {
    let cut = Cut { lat: 51.5, lon: -0.12, km: 8.0 };
    let (near, far) = (question(&cut, true), question(&cut, false));
    assert!(near.contains("way[building]") && near.contains("addr:housenumber"));
    assert!(!far.contains("building") && !far.contains("housenumber") && far.contains("way[highway]"));
}

#[test]
fn what_goes_wrong_is_said_in_words() {
    let zip = Place::parse("00000").unwrap();
    for (n, zip_answer, streets, exit, why) in [
        ("e1", ("{}", 404), ("", 200), 0, "There is no zip code 00000."),
        ("e2", (r#"{"places":[]}"#, 200), ("", 200), 0, "There is no zip code 00000."),
        ("e3", ("<html>", 200), ("", 200), 0, "answered oddly"),
        ("e4", (r#"{"places":[{"latitude":"999","longitude":"1"}]}"#, 200), ("", 200), 0, "answered oddly"),
        ("e5", (ZIP, 200), ("busy", 429), 0, "is busy. Wait a few minutes"),
        ("e6", (ZIP, 200), ("busy", 504), 0, "is busy. Wait a few minutes"),
        ("e7", (ZIP, 200), ("<osm><remark> runtime error: Query timed out </remark></osm>", 200), 0, "gave up on this one"),
        ("e8", (ZIP, 200), ("<osm version='0.6'><node id='1'", 200), 0, "."),
        ("e9", (ZIP, 200), ("", 200), 6, "Is this computer online?"),
        ("e10", (ZIP, 200), ("", 200), 28, "took too long"),
        ("e11", (ZIP, 200), ("", 200), 60, "isn't safe"),
        ("e12", (ZIP, 200), ("no", 400), 0, "with the number 400"),
    ] {
        let web = Web { curl: fake(n, zip_answer, streets, exit) };
        let e = make(&web, &zip, 1.0, &mut |_| {}).unwrap_err();
        assert!(e.contains(why) && e.ends_with(['.', '?']), "{n}: {e}");
    }
    let e = make(&Web { curl: "/no/such/curl".into() }, &zip, 1.0, &mut |_| {}).unwrap_err();
    assert!(e.contains("needs the program curl"), "{e}");
    assert!(make(&Web::default(), &zip, 11.0, &mut |_| {}).is_err());
    for no in ["", "1234", "123456", "12345; rm", "$(id)", "a,b", "91,0", "nan,nan", "--help"] {
        assert!(Place::parse(no).is_err(), "{no}");
    }
}

#[test]
fn too_much_is_cut_off() {
    let web = Web { curl: fake("large", (&"x".repeat(5000), 200), ("", 200), 0) };
    assert!(web.ask("https://example.invalid/", None, 5, 4000, "It").unwrap_err().contains("more than"));
    assert_eq!(web.ask("https://example.invalid/", None, 5, 5000, "It").unwrap().len(), 5000);
}

struct Program(Child, String, Code);
impl Drop for Program {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

/// Start the program and read address and code off its screen, as a person does.
fn start(args: &[&str]) -> Program { start_in(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")), args) }

fn start_in(folder: &std::path::Path, args: &[&str]) -> Program {
    let mut p = Command::new(env!("CARGO_BIN_EXE_atlas-send")).current_dir(folder).args(args).args(["--port", "0"]).stdout(Stdio::piped()).spawn().unwrap();
    let (mut address, mut code) = (String::new(), None);
    for l in BufReader::new(p.stdout.take().unwrap()).lines().map(Result::unwrap) {
        if let Some(a) = l.trim().strip_prefix("Address") {
            address = a.trim().into();
        }
        if let Some(c) = l.trim().strip_prefix("Code ") {
            code = Code::parse(c.trim());
        }
        if l.contains("Ctrl-C") {
            break;
        }
    }
    assert!(address.starts_with("127.0.0.1:"), "only this computer, unless told: {address}");
    Program(p, address, code.unwrap())
}

#[test]
fn the_precursor_asks_and_gets() {
    let curl = fake("asks", (ZIP, 200), (FENNEL, 200), 0);
    let p = start(&["--curl", curl.to_str().unwrap()]);
    let mut talk = call(connect(&p.1).unwrap(), &p.2, [1; 32]).unwrap();
    assert_eq!(ask(&mut talk, &Ask::Look).unwrap(), Answer::Nothing);
    assert!(matches!(ask(&mut talk, &Ask::Make { place: "nowhere".into(), quarter_miles: 4 }).unwrap(), Answer::No(_)));
    assert_eq!(asked(&curl), "", "nothing was asked of the internet yet");
    let mut answer = ask(&mut talk, &Ask::Make { place: "00000".into(), quarter_miles: 1 }).unwrap();
    for _ in 0..200 {
        let Answer::Working(_) = answer else { break };
        std::thread::sleep(std::time::Duration::from_millis(100));
        answer = ask(&mut talk, &Ask::Look).unwrap();
    }
    let Answer::Ready(c) = answer else { panic!("{answer:?}") };
    let mut shelf = Loose::default();
    fetch(&mut talk, &c, &mut shelf, &mut |_| true).unwrap();
    assert!(whole(&mut shelf, &c.id).unwrap().made > 1_700_000_000);
    let m = Map::open(Box::new(Pieces::open(shelf, &c.id).unwrap())).unwrap();
    assert_eq!(m.header.title, "Little Fennel 00000");
    drop(talk);
    // Another code gets nothing.
    assert_eq!(call(connect(&p.1).unwrap(), &Code::new([3; 15]), [1; 32]).err(), Some(LinkError::Code));
}

/// Buses go onto the map on its way, and a timetable of another town stops nobody.
#[test]
fn with_buses_and_without() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("feed");
    std::fs::create_dir_all(&dir).unwrap();
    let put = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    put("routes.txt", "route_id,route_short_name,route_type\nr,7,3\n");
    put("trips.txt", "route_id,service_id,trip_id,trip_headsign\nr,all,t,The green\n");
    put("stop_times.txt", "trip_id,arrival_time,departure_time,stop_id,stop_sequence\nt,09:00:00,09:00:00,a,1\nt,09:06:00,09:06:00,b,2\n");
    put("calendar.txt", "service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\nall,1,1,1,1,1,1,1,20261223,20270120\n");
    let curl = fake("buses", (ZIP, 200), (FENNEL, 200), 0);
    for (stops, lines) in [("a,Mill,50.005,-29.996\nb,Green,50.005,-29.9905\n", 1), ("a,Mill,10.0,10.0\nb,Green,10.0,10.01\n", 0)] {
        put("stops.txt", &format!("stop_id,stop_name,stop_lat,stop_lon\n{stops}"));
        let p = start(&["--curl", curl.to_str().unwrap(), "--zip", "00000", "--miles", "1", "--times", dir.to_str().unwrap()]);
        let mut talk = call(connect(&p.1).unwrap(), &p.2, [1; 32]).unwrap();
        let mut answer = ask(&mut talk, &Ask::Look).unwrap();
        for _ in 0..200 {
            let (Answer::Working(_) | Answer::Nothing) = answer else { break };
            std::thread::sleep(std::time::Duration::from_millis(100));
            answer = ask(&mut talk, &Ask::Look).unwrap();
        }
        let Answer::Ready(c) = answer else { panic!("{answer:?}") };
        let mut shelf = Loose::default();
        fetch(&mut talk, &c, &mut shelf, &mut |_| true).unwrap();
        let m = Map::open(Box::new(Pieces::open(shelf, &c.id).unwrap())).unwrap();
        assert_eq!((m.header.sections[atlas_core::format::TIMES].1 > 0) as i32, lines);
    }
    let out = Command::new(env!("CARGO_BIN_EXE_atlas-send")).args(["--zip", "00000", "--times", "/no/such/feed"]).output().unwrap();
    assert!(!out.status.success() && !out.stderr.is_empty());
}

#[test]
fn a_file_is_offered_and_wrong_ones_are_not() {
    let map = concat!(env!("CARGO_MANIFEST_DIR"), "/../core/maps/orlock.map");
    let p = start(&[map]);
    let mut talk = call(connect(&p.1).unwrap(), &p.2, [1; 32]).unwrap();
    let Answer::Ready(c) = ask(&mut talk, &Ask::Look).unwrap() else { panic!() };
    fetch(&mut talk, &c, &mut Loose::default(), &mut |_| true).unwrap();
    for (args, why) in [
        (&[concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")][..], "not a map file"),
        (&["--zip", "1"], "five digits"),
        (&["--zip", "00000", "--miles", "99"], "0.25 to 10"),
        (&["--miles", "2"], "belong to a place"),
        (&["--nope"], "atlas-send --zip"),
        (&["a", "--zip", "00000"], "not both"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_atlas-send")).args(args).output().unwrap();
        assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains(why), "{args:?}: {out:?}");
    }
}

#[test]
fn walks_come_and_go() {
    use atlas_core::gpx::{read, write, Track};
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("walks");
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    // As long as a watch writes them.
    let long = Track { name: "Long & winding".into(), line: (0..30_000).map(|i| {
        let t = i as f64 / 300.0;
        ((t.sin() * 900.0 + (t * 7.3).sin() * 60.0) as i32 + i, (t.cos() * 700.0) as i32 + i / 2)
    }).collect(), stops: vec![((5, 5), "Tea".into())] };
    let file = dir.join("in.gpx");
    std::fs::write(&file, write(&long)).unwrap();
    let p = start_in(&dir, &[file.to_str().unwrap()]);
    let mut talk = call(connect(&p.1).unwrap(), &p.2, [1; 32]).unwrap();
    assert_eq!(ask(&mut talk, &Ask::Look).unwrap(), Answer::Nothing);
    let Answer::Walk(text) = ask(&mut talk, &Ask::Walk).unwrap() else { panic!() };
    let got = read(&text).unwrap();
    assert!(text.len() <= atlas_link::LONGEST_WALK && got.line.len() > 100 && got.name == long.name && got.stops == long.stops);
    assert_eq!((got.line[0], got.line.last()), (long.line[0], long.line.last()));
    // Names that would lead elsewhere don't, and nothing is written over.
    let mine = write(&Track { name: "x".into(), line: vec![(1, 1), (2, 2)], stops: vec![] });
    for (name, kept) in [("Round, by the mill", "Round by the mill.gpx"), ("Round, by the mill", "Round by the mill 2.gpx"), ("../../etc/passwd", "etc passwd.gpx"), ("/", "walk.gpx"), ("", "walk 2.gpx")] {
        assert_eq!(ask(&mut talk, &Ask::Keep { name: name.into(), gpx: mine.clone() }).unwrap(), Answer::Kept(kept.into()));
        assert_eq!(std::fs::read_to_string(dir.join(kept)).unwrap(), mine);
    }
    assert!(matches!(ask(&mut talk, &Ask::Keep { name: "a".into(), gpx: "#!/bin/sh".into() }).unwrap(), Answer::No(_)));
    assert!(matches!(ask(&mut talk, &Ask::Keep { name: "a".into(), gpx: mine + &" ".repeat(33_000) }).unwrap(), Answer::No(_)));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 6);
}
