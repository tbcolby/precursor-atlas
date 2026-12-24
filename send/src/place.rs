//! From a zip code, several of them, or a place on the globe, to a finished map.

use atlas_bake::{import, Cut, Summary};

use crate::web::{Web, NOT_THERE};

const KM: f64 = 1.609_344;
/// Past this many miles buildings and house numbers are left out: too much to ask for.
const DETAIL: f64 = 3.0;
/// As many as the line on the device holds.
const MOST_ZIPS: usize = 4;
const MOST_MILES: f64 = 10.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// One, or a few that belong on one map.
    Zips(Vec<String>),
    At(f64, f64),
}

impl Place {
    pub fn parse(s: &str) -> Result<Self, String> {
        let s = s.trim();
        let mut zips: Vec<String> = Vec::new();
        for z in s.split([' ', ',']).filter(|z| !z.is_empty()) {
            if !zips.iter().any(|o| o == z) {
                zips.push(z.into());
            }
        }
        if !zips.is_empty() && zips.iter().all(|z| z.len() == 5 && z.bytes().all(|b| b.is_ascii_digit())) {
            return if zips.len() <= MOST_ZIPS { Ok(Self::Zips(zips)) } else { Err(format!("{MOST_ZIPS} zip codes at most fit on one map.")) };
        }
        let at = s.split_once(',').and_then(|(a, b)| Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?)));
        match at {
            Some((lat, lon)) if lat.abs() <= 85.0 && lon.abs() <= 180.0 => Ok(Self::At(lat, lon)),
            _ => Err("A place is a zip code of five digits, or a latitude and longitude like 51.5,-0.12.".into()),
        }
    }
}

/// Miles, from 0.25 to 10.
pub fn miles(n: f64) -> Result<f64, String> {
    if (0.25..=MOST_MILES).contains(&n) { Ok(n) } else { Err("Miles go from 0.25 to 10.".into()) }
}

/// Where a zip code is, and what the place is called.
fn look_up(web: &Web, zip: &str) -> Result<(f64, f64, String), String> {
    const WHO: &str = "zippopotam.us, which knows where zip codes are,";
    let got = web.ask(&format!("https://api.zippopotam.us/us/{zip}"), None, 30, 1 << 20, WHO).map_err(|e| if e == NOT_THERE { format!("There is no zip code {zip}.") } else { e })?;
    let odd = || format!("{WHO} answered oddly.");
    let v: serde_json::Value = serde_json::from_slice(&got).map_err(|_| odd())?;
    // For no such code it may also answer with nothing in it.
    let p = v.get("places").and_then(|p| p.get(0)).ok_or_else(|| format!("There is no zip code {zip}."))?;
    let number = |k: &str| p.get(k).and_then(|n| n.as_str().and_then(|s| s.trim().parse::<f64>().ok()).or(n.as_f64()));
    let (Some(lat), Some(lon)) = (number("latitude"), number("longitude")) else { return Err(odd()) };
    if lat.abs() > 85.0 || lon.abs() > 180.0 {
        return Err(odd());
    }
    let name: String = p.get("place name").and_then(|n| n.as_str()).unwrap_or("").chars().filter(|c| !c.is_control()).take(40).collect();
    Ok((lat, lon, name))
}

/// The smallest square with so many miles around each of these. Its middle, and the miles
/// from there to each side.
fn around(all: &[(f64, f64)], miles: f64) -> (f64, f64, f64) {
    let span = |of: fn(&(f64, f64)) -> f64| {
        let (low, high) = all.iter().map(of).fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
        ((low + high) / 2.0, (high - low) / 2.0)
    };
    let ((lat, up), (lon, side)) = (span(|p| p.0), span(|p| p.1));
    let km = f64::max(up * 111.2, side * 111.32 * lat.to_radians().cos());
    (lat, lon, miles + km / KM)
}

/// What the map of these zip codes is called: each town once.
fn title(zips: &[String], towns: &[String]) -> String {
    let mut out: Vec<&str> = Vec::new();
    for t in towns.iter().map(|t| t.as_str()).filter(|t| !t.is_empty()) {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    match &out[..] {
        [] => zips.join(" "),
        [one] => format!("{one} {}", zips.join(" ")),
        [some @ .., last] => format!("{} and {last}", some.join(", ")),
    }
}

/// What to ask OpenStreetMap for: everything in the square that a map shows, and no more.
pub fn question(cut: &Cut, detail: bool) -> String {
    let [w, s, e, n] = cut.square().unwrap_or([0.0; 4]);
    let (building, number) = if detail { ("way[building];", "|addr:housenumber") } else { ("", "") };
    format!(
        "[out:xml][timeout:120][maxsize:536870912][bbox:{s:.5},{w:.5},{n:.5},{e:.5}];\n\
        (way[highway];{building}way[natural];way[landuse];way[leisure];way[waterway];way[railway];way[amenity];way[tourism];way[shop];way[route=ferry];way[man_made=pier];)->.w;\n\
        rel[type=multipolygon][~\"^(natural|landuse|leisure|water|waterway)$\"~\".\"]->.m;rel[type=restriction]->.t;way(r.m)(if:count_members()<2000)->.x;\n\
        node[~\"^(name|amenity|shop|tourism{number}|place|public_transport)$\"~\".\"]->.p1;\n\
        (node.p1;node[natural~\"^(spring|peak|hill)$\"];node[man_made=water_tap];node[highway=bus_stop];)->.p;\n\
        (.w;.x;)->.a;node(w.a)->.n;(.p;.n;);out body qt;.a out body qt;(.m;.t;);out body qt;"
    )
}

/// Look the place up, fetch its streets, make the map. `tell` hears what it is at.
pub fn make(web: &Web, place: &Place, miles_: f64, tell: &mut dyn FnMut(String)) -> Result<(Vec<u8>, Summary), String> {
    let mut miles_ = miles(miles_)?;
    let (lat, lon, name) = match place {
        Place::At(lat, lon) => (*lat, *lon, format!("Around {lat:.3}, {lon:.3}")),
        Place::Zips(zips) => {
            let (mut at, mut towns) = (Vec::new(), Vec::new());
            for z in zips {
                tell(format!("Asking zippopotam.us where {z} is."));
                let (lat, lon, town) = look_up(web, z)?;
                at.push((lat, lon));
                towns.push(town);
            }
            let (lat, lon, whole) = around(&at, miles_);
            if whole > MOST_MILES {
                let why = if zips.len() > 1 && whole - miles_ < MOST_MILES - 0.25 { "Ask for fewer miles, or for a map each." } else { "Ask for a map each." };
                return Err(format!("These zip codes are too far apart for one map of {MOST_MILES} miles each way. {why}"));
            }
            miles_ = whole;
            (lat, lon, title(zips, &towns))
        }
    };
    let cut = Cut { lat, lon, km: miles_ * KM };
    let each = if miles_ == 1.0 { "1 mile".to_string() } else { format!("{} miles", (miles_ * 100.0).round() / 100.0) };
    tell(format!("Asking OpenStreetMap for the streets around {name}, {each} each way. This can take a minute."));
    let who = "OpenStreetMap's server";
    let got = web.ask("https://overpass-api.de/api/interpreter", Some(&question(&cut, miles_ <= DETAIL)), 180, 300 << 20, who)?;
    // It may give up in the middle and say so at the end, with a 200 all the same.
    let tail = String::from_utf8_lossy(&got[got.len().saturating_sub(2000)..]).into_owned();
    if tail.contains("<remark>") && tail.contains("error") {
        return Err(format!("{who} gave up on this one. Ask for fewer miles, or wait a few minutes."));
    }
    tell(format!("Making the map of {name}."));
    let made = import(&got, &name, Some(cut))?;
    if made.1.streets == 0 && made.1.places == 0 {
        return Err("There is nothing on the map around there.".into());
    }
    Ok(made)
}
