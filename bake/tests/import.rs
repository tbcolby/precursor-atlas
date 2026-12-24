//! Files from strangers: packed ones, parts of them, and broken ones.

use atlas_bake::{import, inflate, osm, pbf::Pbf, world::World, xml::Xml, Cut};
use atlas_core::canvas::{distance, P};
use atlas_core::format::{part, Mode};
use atlas_core::map::Map;
use atlas_core::route::{nearest, way};

const FENNEL: &str = include_str!("../fixtures/fennel.osm");
const PACKED: &[u8] = include_bytes!("../fixtures/fennel.osm.pbf");

fn world(text: &str, cut: Option<Cut>) -> World { osm::read_from(&mut Xml::from(text), "x", cut).unwrap() }

#[test]
fn packed_and_plain_are_the_same_map() {
    let (a, s) = import(FENNEL.as_bytes(), "Little Fennel", None).unwrap();
    let (b, t) = import(PACKED, "Little Fennel", None).unwrap();
    assert!(a == b && s == t);
    assert_eq!((s.streets, s.houses), (9, 2));
    let part = Some(Cut { lat: 50.005, lon: -29.994, km: 0.3 });
    assert!(import(FENNEL.as_bytes(), "x", part).unwrap() == import(PACKED, "x", part).unwrap());
    assert!(import(&[b"\xEF\xBB\xBF", FENNEL.as_bytes()].concat(), "Little Fennel", None).unwrap().0 == a);
}

/// Is this point covered by `part`? Rings in rings are holes.
fn covered(w: &World, what: u8, p: P) -> bool {
    w.areas.iter().filter(|a| a.part == what).any(|a| {
        a.rings.iter().flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()]))).fold(false, |odd, (a, b)| {
            odd ^ ((a.1 > p.1) != (b.1 > p.1) && (p.0 as f64) < a.0 as f64 + (p.1 - a.1) as f64 * (b.0 - a.0) as f64 / (b.1 - a.1) as f64)
        })
    })
}

#[test]
fn a_part_has_the_same_ground_as_the_whole() {
    let whole = world(FENNEL, None);
    // Over the coast, an island, the pond with its island, and houses.
    for (lat, lon, km) in [(50.0015, -29.995, 0.2), (50.0005, -29.985, 0.05), (50.0005, -29.986, 0.12), (50.0088, -29.997, 0.1), (50.0088, -29.9962, 0.1), (50.0054, -29.995, 0.1), (50.0005, -29.985, 5.0)] {
        let part_ = world(FENNEL, Some(Cut { lat, lon, km: f64::max(km, 0.1) }));
        // Where its corner is on the whole map.
        let km = f64::max(km, 0.1);
        let left = (lon - km / (111.32 * f64::to_radians(lat).cos())).max(-30.0);
        let north = |lat: f64| (std::f64::consts::FRAC_PI_4 + f64::to_radians(lat) / 2.0).tan().ln().to_degrees();
        let top = f64::min(lat + km / 111.2, 50.01);
        let off = (((left + 30.0) * 222_638.98) as i32, ((north(50.01) - north(top)) * 222_638.98) as i32);
        let mut looked = 0;
        for i in 0..40 {
            for j in 0..40 {
                let p = (part_.max.0 * i / 40 + 3, part_.max.1 * j / 40 + 3);
                let q = (p.0 + off.0, p.1 + off.1);
                for what in [part::WATER, part::WOOD, part::PARK, part::BUILDING] {
                    // On a line the two may round differently.
                    let sure = [(-4, 0), (4, 0), (0, -4), (0, 4)].iter().all(|d| covered(&whole, what, (q.0 + d.0, q.1 + d.1)) == covered(&whole, what, q));
                    if sure {
                        assert_eq!(covered(&part_, what, p), covered(&whole, what, q), "{lat} {lon} {km}: {p:?} {what}");
                        looked += 1;
                    }
                }
            }
        }
        assert!(looked > 5000, "{looked}");
    }
}

#[test]
fn streets_go_on_to_the_edge() {
    let cut = Cut { lat: 50.005, lon: -29.996, km: 0.1 };
    let (bytes, _) = import(PACKED, "x", Some(cut)).unwrap();
    let mut m = Map::whole(bytes).unwrap();
    let (w, h) = m.header.max;
    // Mill Road comes in at the west and goes out in the east, Church Lane at the south.
    let middle = (w / 2, h / 2);
    for (edge, far) in [((0, h / 2), 1000), ((w - 1, h / 2), 1000), ((w / 2, h - 1), 1000)] {
        let a = nearest(&mut m, edge, 20, |e| e.open_to(Mode::Foot, false)).unwrap_or_else(|| panic!("nothing at {edge:?}"));
        assert!(distance(a.at, edge) <= 3, "{:?} {edge:?}", a.at);
        let b = nearest(&mut m, middle, 20, |e| e.open_to(Mode::Foot, false)).unwrap();
        let r = way(&mut m, &a, &b, Mode::Foot).unwrap();
        let long: u32 = r.steps.iter().map(|s| s.length).sum();
        assert!(long.abs_diff(far) < 15, "{long}");
    }
}

/// A street that crosses a corner without a point inside, a wood round everything.
const ROUND: &str = r#"<osm version="0.6">
 <node id="1" lat="49.0" lon="-31.0"/><node id="2" lat="49.0" lon="-29.0"/><node id="3" lat="51.0" lon="-29.0"/><node id="4" lat="51.0" lon="-31.0"/>
 <node id="5" lat="50.0" lon="-30.02"/><node id="6" lat="50.02" lon="-30.0"/><node id="7" lat="50.1" lon="-30.1"/><node id="8" lat="50.1" lon="-30.2"/>
 <node id="-3" lat="50.0" lon="-30.0"><tag k="amenity" v="bench"/><tag k="tourism" v="viewpoint"/></node>
 <way id="1"><nd ref="1"/><nd ref="2"/></way><way id="2"><nd ref="3"/><nd ref="2"/></way><way id="3"><nd ref="3"/><nd ref="4"/></way><way id="4"><nd ref="1"/><nd ref="4"/></way>
 <way id="5"><nd ref="5"/><nd ref="6"/><tag k="highway" v="residential"/><tag k="name" v="Across"/></way>
 <way id="6"><nd ref="7"/><nd ref="8"/><tag k="highway" v="residential"/><tag k="name" v="Elsewhere"/></way>
 <relation id="1"><member type="way" ref="1" role="outer"/><member type="way" ref="2" role="outer"/><member type="way" ref="3" role="outer"/><member type="way" ref="4" role="outer"/><tag k="type" v="multipolygon"/><tag k="natural" v="wood"/><tag k="name" v="Wide Wood"/></relation>
</osm>"#;

#[test]
fn what_only_passes_through_is_there() {
    let w = world(ROUND, Some(Cut { lat: 50.0, lon: -30.0, km: 1.3 }));
    assert_eq!(w.ways.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), ["Across"]);
    assert_eq!(w.nodes.len(), 2);
    assert!(w.nodes.iter().all(|n| n.0 == 0 || n.1 == 0), "{:?}", w.nodes);
    for i in 1..20 {
        assert!(covered(&w, part::WOOD, (w.max.0 * i / 20, w.max.1 * (20 - i) / 20 + 1)));
    }
    let names: Vec<_> = w.things.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["", "Wide Wood"]);
    assert!(w.things.iter().all(|t| t.at.0 < w.max.0 && t.at.1 < w.max.1 && t.at.0 >= 0 && t.at.1 >= 0));
    let e = osm::read_from(&mut Xml::from(ROUND), "x", Some(Cut { lat: 10.0, lon: 10.0, km: 5.0 })).err().unwrap();
    assert!(e.contains("nothing around there") && e.contains("49.000,-31.000 to 51.000,-29.000"), "{e}");
}

#[test]
fn a_cut_that_makes_no_sense_says_so() {
    for (lat, lon, km) in [(f64::NAN, 0.0, 1.0), (91.0, 0.0, 1.0), (0.0, 181.0, 1.0), (0.0, 0.0, f64::INFINITY), (0.0, 0.0, 0.0), (0.0, 0.0, -4.0)] {
        assert!(import(PACKED, "x", Some(Cut { lat, lon, km })).is_err());
    }
}

// Just enough of the format to write bad files with.
fn var(mut v: u64) -> Vec<u8> {
    let mut b = Vec::new();
    while v > 127 {
        b.push(v as u8 | 128);
        v >>= 7;
    }
    b.push(v as u8);
    b
}
fn data(k: u64, b: &[u8]) -> Vec<u8> { [var(k << 3 | 2), var(b.len() as u64), b.to_vec()].concat() }
fn num(k: u64, n: u64) -> Vec<u8> { [var(k << 3), var(n)].concat() }
fn blob(kind: &str, body: &[u8]) -> Vec<u8> {
    let head = [data(1, kind.as_bytes()), num(3, body.len() as u64)].concat();
    [&(head.len() as u32).to_be_bytes()[..], &head, body].concat()
}
fn header(needs: &str) -> Vec<u8> { blob("OSMHeader", &data(1, &data(4, needs.as_bytes()))) }

#[test]
fn files_that_are_wrong_say_what_to_do() {
    let zero = [vec![0x78, 0x9C, 0x03, 0, 0, 0, 0, 1]].concat();
    for (file, why) in [
        (vec![], "This file is empty."),
        (b"\x1F\x8B\x08\0\0".to_vec(), "gzip"),
        (b"BZh91AY".to_vec(), "bzip2"),
        (b"PK\x03\x04....".to_vec(), "zip file"),
        (b"ATLMAP\x01\0".to_vec(), "finished map already"),
        (b"\xFF\xE0\x04o5m2".to_vec(), "Use one that ends in .osm or .osm.pbf"),
        (b"hello there".to_vec(), "Use one that ends in .osm or .osm.pbf"),
        (b"<osm>\xFF\xFE</osm>".to_vec(), "UTF-8"),
        (header("HistoricalInformation"), "whole history"),
        (header("Sort.By_Moon"), "Sort.By_Moon"),
        (header("DenseNodes"), "nothing in this file"),
        ([header("DenseNodes"), blob("OSMData", &data(7, b"zst"))].concat(), "osmium cat"),
        ([header("DenseNodes"), blob("OSMData", &[num(2, 1 << 40), data(3, &zero)].concat())].concat(), "damaged"),
        ([header("DenseNodes"), blob("OSMData", &[num(2, 32 << 20), data(3, &zero)].concat())].concat(), "damaged"),
        (PACKED[..PACKED.len() - 40].to_vec(), "download finished"),
    ] {
        let e = import(&file, "x", None).err().unwrap_or_default();
        assert!(e.contains(why), "{why}: {e}");
        assert!(e.starts_with(char::is_uppercase) && e.ends_with(['.', '?']), "{e}");
    }
}

/// A small file that unpacks to noughts, again and again.
#[test]
fn a_bomb_is_refused() {
    // One fixed block: a nought and then "the same 258 again" as often as fits.
    let mut bits: Vec<bool> = vec![true, true, false];
    let mut put = |code: u32, n: u32| (0..n).rev().for_each(|i| bits.push(code >> i & 1 == 1));
    put(0x30, 8);
    let times = 100_000;
    for _ in 0..times {
        put(0xC5, 8);
        put(0, 5);
    }
    put(0, 7);
    let mut packed = vec![0x78, 0x9C];
    packed.extend(bits.chunks(8).map(|c| c.iter().enumerate().fold(0, |b, (i, &x)| b | (x as u8) << i)));
    let size = 1 + 258 * times;
    packed.extend(((size as u32 % 65521) << 16 | 1).to_be_bytes());
    assert_eq!(inflate::zlib(&packed, size).unwrap(), vec![0; size]);
    assert!(inflate::zlib(&packed, size - 1).is_err() && inflate::zlib(&packed, size + 1).is_err());
    let one = blob("OSMData", &[num(2, size as u64), data(3, &packed)].concat());
    let mut file = header("DenseNodes");
    (0..6).for_each(|_| file.extend(&one));
    let e = import(&file, "x", None).err().unwrap();
    assert!(e.contains("damaged") || e.contains("unpacks to far more"), "{e}");
}

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[test]
fn broken_files_never_stop_the_program() {
    let mut d = Dice(0x5EED);
    for n in 0..PACKED.len() {
        import(&PACKED[..n], "x", None).ok();
        let mut b = PACKED.to_vec();
        b[n] ^= 1 << d.roll(8);
        import(&b, "x", None).ok();
        b[d.roll(PACKED.len())] = d.roll(256) as u8;
        import(&b, "x", Some(Cut { lat: 50.005, lon: -29.99, km: 0.4 })).ok();
    }
    // The same one level down, where no checksum helps: the parts stored as they are.
    let mut raw = Vec::new();
    let mut from = PACKED;
    let mut pbf = Pbf::open(&mut from).unwrap();
    assert_eq!(pbf.len(), 5);
    for i in 0..5 {
        raw.push(pbf.block(i).unwrap());
    }
    for _ in 0..6000 {
        let mut file = header("DenseNodes");
        for r in &raw {
            let mut r = r.clone();
            for _ in 0..d.roll(3) {
                let i = d.roll(r.len());
                r[i] = if d.roll(2) == 0 { d.roll(256) as u8 } else { r[i] ^ 1 << d.roll(8) };
            }
            file.extend(blob("OSMData", &data(1, &r)));
        }
        let cut = (d.roll(2) == 0).then_some(Cut { lat: 50.005, lon: -29.99, km: 0.4 });
        if let Ok((map, _)) = import(&file, "x", cut) {
            Map::whole(map).unwrap();
        }
    }
    // And letters changed in the plain one.
    for _ in 0..3000 {
        let mut t = FENNEL.as_bytes().to_vec();
        for _ in 0..1 + d.roll(3) {
            let i = d.roll(t.len());
            t[i] = b"0123456789-.\"<>/ abc"[d.roll(20)];
        }
        import(&t, "x", None).ok();
    }
}
