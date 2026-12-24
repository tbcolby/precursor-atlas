//! GPX, the way other maps and watches write down a walk.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::canvas::distance;

/// Latitude and longitude in millionths of a degree.
pub type Globe = (i32, i32);

/// A line that someone walked or drew, and places with a name along it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Track {
    pub name: String,
    pub line: Vec<Globe>,
    pub stops: Vec<(Globe, String)>,
}

/// What a long name is cut to.
const LONGEST: usize = 60;
/// Points beyond which a file is refused rather than read: a week of walking, second by second.
const MOST: usize = 600_000;

pub fn write(t: &Track) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<gpx version=\"1.1\" creator=\"Atlas\" xmlns=\"http://www.topografix.com/GPX/1/1\">\n");
    let text = |s: &str| -> String {
        let mut out = String::new();
        for c in s.chars().filter(|c| !c.is_control()) {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                c => out.push(c),
            }
        }
        out
    };
    let at = |g: &Globe| {
        let n = |v: i32| format!("{}{}.{:06}", if v < 0 { "-" } else { "" }, v.unsigned_abs() / 1_000_000, v.unsigned_abs() % 1_000_000);
        format!("lat=\"{}\" lon=\"{}\"", n(g.0), n(g.1))
    };
    s += &format!("<metadata><name>{}</name></metadata>\n", text(&t.name));
    for (g, name) in &t.stops {
        s += &format!("<wpt {}><name>{}</name></wpt>\n", at(g), text(name));
    }
    s += &format!("<trk><name>{}</name><trkseg>\n", text(&t.name));
    for g in &t.line {
        s += &format!("<trkpt {}/>\n", at(g));
    }
    s += "</trkseg></trk>\n</gpx>\n";
    s
}

/// Millionths of a degree. No exponents, no words.
fn degrees(s: &str, most: i64) -> Option<i32> {
    let s = s.trim();
    let (minus, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (whole, part) = s.split_once('.').unwrap_or((s, ""));
    if whole.is_empty() || whole.len() > 3 || !whole.bytes().chain(part.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let part = part.bytes().chain([b'0'; 7]).take(7).fold(0i64, |v, b| v * 10 + (b - b'0') as i64);
    let v = whole.parse::<i64>().ok()? * 1_000_000 + (part + 5) / 10;
    (v <= most).then_some(if minus { -v } else { v } as i32)
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    while let Some(i) = rest.find(name) {
        let before = rest[..i].chars().next_back();
        let after = rest[i + name.len()..].trim_start();
        rest = &rest[i + name.len()..];
        if !before.is_some_and(|c| c.is_whitespace() || c == '"' || c == '\'') {
            continue;
        }
        let Some(v) = after.strip_prefix('=').map(str::trim_start) else { continue };
        let q = v.chars().next().filter(|q| matches!(q, '"' | '\''))?;
        return v[1..].split_once(q).map(|v| v.0);
    }
    None
}

fn plain(s: &str) -> String {
    let s = s.trim().trim_start_matches("<![CDATA[").trim_end_matches("]]>");
    let s = s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(LONGEST).collect()
}

/// Tracks if there are any, else a route, and places with a name.
pub fn read(text: &str) -> Result<Track, &'static str> {
    const NOT: &str = "This isn't a GPX file.";
    const BROKEN: &str = "This GPX file is damaged.";
    let start = text.match_indices("gpx").find(|(i, _)| text[..*i].ends_with(['<', ':']) && !text[..*i].ends_with("</")).map(|(i, _)| i).ok_or(NOT)?;
    let mut t = Track::default();
    let (mut route, mut names): (Vec<Globe>, [String; 3]) = Default::default();
    // What is open: a place, and whether a name is the file's, a track's or a route's.
    let mut place: Option<(Globe, bool)> = None;
    let mut within = 0;
    let mut rest = &text[start..];
    while let Some(i) = rest.find('<') {
        rest = &rest[i..];
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = r.split_once("-->").ok_or(BROKEN)?.1;
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            rest = rest.split_once("]]>").ok_or(BROKEN)?.1;
            continue;
        }
        let (tag, after) = rest[1..].split_once('>').ok_or(BROKEN)?;
        rest = after;
        let word = tag.split(|c: char| c.is_whitespace() || c == '/').find(|w| !w.is_empty()).unwrap_or("");
        let word = word.rsplit(':').next().unwrap_or(word);
        let (closing, alone) = (tag.starts_with('/'), tag.ends_with('/'));
        match (word, closing) {
            ("trkpt" | "rtept" | "wpt", false) => {
                let get = |n, most| attribute(tag, n).and_then(|v| degrees(v, most));
                let at = get("lat", 90_000_000).zip(get("lon", 180_000_000)).ok_or(BROKEN)?;
                match word {
                    "trkpt" => t.line.push(at),
                    "rtept" => route.push(at),
                    _ if alone => {}
                    _ => place = Some((at, false)),
                }
                if t.line.len() + route.len() > MOST {
                    return Err("This GPX file is too long.");
                }
                if word == "rtept" && !alone {
                    place = Some((at, true));
                }
            }
            ("wpt" | "rtept", true) => place = None,
            ("trk", _) => within = if closing { 0 } else { 1 },
            ("rte", _) => within = if closing { 0 } else { 2 },
            ("name", false) if !alone => {
                let end = rest.find("</").ok_or(BROKEN)?;
                let name = plain(&rest[..end]);
                match place {
                    Some((at, _)) if !name.is_empty() && t.stops.len() < 500 => t.stops.push((at, name)),
                    None if names[within].is_empty() => names[within] = name,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if t.line.is_empty() {
        t.line = route;
    }
    t.line.dedup();
    if t.line.len() < 2 {
        return Err("There is no walk in this GPX file.");
    }
    t.name = names.into_iter().rev().find(|n| !n.is_empty()).unwrap_or_default();
    Ok(t)
}

impl Track {
    /// No more than `most` points and `stops` places: those that say least go first.
    pub fn thin(&mut self, most: usize, stops: usize) {
        self.stops.truncate(stops);
        let mut slack = 2i64;
        while self.line.len() > most.max(2) {
            let line = core::mem::take(&mut self.line);
            self.line = thinned(&line, slack);
            slack += slack / 2;
        }
    }
}

/// The points without those that lie within `slack` of the line between their neighbours.
pub fn thinned(line: &[(i32, i32)], slack: i64) -> Vec<(i32, i32)> {
    let mut keep = alloc::vec![false; line.len()];
    let Some(last) = line.len().checked_sub(1) else { return Vec::new() };
    (keep[0], keep[last]) = (true, true);
    let mut todo = alloc::vec![(0, last)];
    while let Some((a, b)) = todo.pop() {
        let (p, q) = (line[a], line[b]);
        let long = distance(p, q).max(1);
        let far = |r: (i32, i32)| {
            let (dx, dy, x, y) = ((q.0 as i64 - p.0 as i64) as i128, (q.1 as i64 - p.1 as i64) as i128, (r.0 as i64 - p.0 as i64) as i128, (r.1 as i64 - p.1 as i64) as i128);
            let along = x * dx + y * dy;
            // Beyond an end, or on a line that comes back to where it began.
            if along <= 0 || p == q {
                return distance(p, r);
            }
            if along >= dx * dx + dy * dy {
                return distance(q, r);
            }
            ((x * dy - y * dx).abs() / long as i128) as i64
        };
        if let Some((i, d)) = (a + 1..b).map(|i| (i, far(line[i]))).max_by_key(|d| d.1) {
            if d > slack {
                keep[i] = true;
                todo.extend([(a, i), (i, b)]);
            }
        }
    }
    line.iter().zip(keep).filter(|k| k.1).map(|k| *k.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_and_read_again() {
        let t = Track { name: "Tea & <cake>, twice".into(), line: alloc::vec![(50_000_001, -30_000_000), (-1, 5), (0, -123_456)], stops: alloc::vec![((1, -2), "The \"Old\" Mill".into())] };
        assert_eq!(read(&write(&t)).unwrap(), t);
    }

    #[test]
    fn as_others_write_it() {
        let t = read("\u{feff}<?xml version='1.0'?><!-- <gpx --><gpx creator='x'><metadata><name>File</name></metadata>\n<wpt lon = '2.5' lat='1.25'><ele>3</ele><name><![CDATA[A  B]]></name></wpt><trk><name>Loop &amp; back</name><trkseg><trkpt lat=\"1\" lon=\"2\"><ele>1</ele><time>2026-01-01T00:00:00Z</time></trkpt><trkpt lat=\"1.0000005\" lon=\"-2.123456789\"></trkpt></trkseg><trkseg><trkpt lat=\"1.1\" lon=\"2\"/></trkseg></trk></gpx>").unwrap();
        assert_eq!((t.name.as_str(), t.line.len(), t.line[1]), ("Loop & back", 3, (1_000_001, -2_123_457)));
        assert_eq!(t.stops, [((1_250_000, 2_500_000), "A B".into())]);
        let r = read("<g:gpx xmlns:g='x'><g:rte><g:rtept lat='1' lon='1'/><g:rtept lat='1' lon='2'/></g:rte></g:gpx>").unwrap();
        assert_eq!((r.name.as_str(), r.line.len()), ("", 2));
        let r = read("<gpx><rte><name>R</name><rtept lat='1' lon='1'><name>One</name></rtept><rtept lat='1' lon='2'/></rte></gpx>").unwrap();
        assert_eq!((r.name.as_str(), r.line.len(), r.stops.len()), ("R", 2, 1));
    }

    #[test]
    fn what_is_wrong_is_said() {
        for (text, why) in [
            ("", "This isn't"), ("<kml/>", "This isn't"), ("<gpx></gpx>", "There is no walk"), ("<gpx><trkpt lat='1' lon='1'/></gpx>", "There is no walk"), ("<gpx><trkpt lat='91' lon='1'/>", "This GPX file is damaged"),
            ("<gpx><trkpt lat='1e5' lon='1'/>", "This GPX file is damaged"), ("<gpx><trkpt lon='1'/>", "This GPX file is damaged"), ("<gpx><trkpt lat='1'", "This GPX file is damaged"), ("<gpx><name>x", "This GPX file is damaged"),
        ] {
            assert!(read(text).unwrap_err().starts_with(why), "{text}");
        }
        // Broken off, or with a byte changed, it never stops the program.
        let good = write(&Track { name: "Walk é".into(), line: (0..20).map(|i| (i * 1000, i * i)).collect(), stops: alloc::vec![((1, 1), "Stop".into())] });
        for i in 0..good.len() {
            for with in ["", "<", ">", "\"", "é"] {
                if good.is_char_boundary(i) && good.is_char_boundary((i + 1).min(good.len())) {
                    let _ = read(&format!("{}{with}{}", &good[..i], &good[(i + 1).min(good.len())..]));
                    let _ = read(&good[..i]);
                }
            }
        }
    }

    #[test]
    fn thinner_but_in_the_same_place() {
        let line: Vec<(i32, i32)> = (0..5000).map(|i| (i * 10, ((i as f64 / 100.0).sin() * 3000.0) as i32)).collect();
        let mut t = Track { line: line.clone(), ..Default::default() };
        t.thin(300, 9);
        assert!(t.line.len() <= 300 && t.line.len() > 50 && t.line[0] == line[0] && t.line.last() == line.last());
        // A round one doesn't fall together.
        let ring: Vec<(i32, i32)> = (0..=360).map(|a| (((a as f64).to_radians().cos() * 5000.0) as i32, ((a as f64).to_radians().sin() * 5000.0) as i32)).collect();
        assert!(thinned(&ring, 100).len() > 12);
        assert!(thinned(&[], 1).is_empty() && thinned(&[(1, 1)], 1).len() == 1);
    }
}
