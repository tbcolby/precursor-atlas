//! From a zip code, or a place on the globe, to a finished map.

use atlas_bake::{import, Cut, Summary};

use crate::web::{Web, NOT_THERE};

const KM: f64 = 1.609_344;
/// Past this many miles buildings and house numbers are left out: too much to ask for.
const DETAIL: f64 = 3.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    Zip(String),
    At(f64, f64),
}

impl Place {
    pub fn parse(s: &str) -> Result<Self, String> {
        let s = s.trim();
        if s.len() == 5 && s.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(Self::Zip(s.into()));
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
    if (0.25..=10.0).contains(&n) { Ok(n) } else { Err("Miles go from 0.25 to 10.".into()) }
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
    Ok((lat, lon, if name.is_empty() { zip.into() } else { format!("{name} {zip}") }))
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
    let miles_ = miles(miles_)?;
    let (lat, lon, name) = match place {
        Place::At(lat, lon) => (*lat, *lon, format!("Around {lat:.3}, {lon:.3}")),
        Place::Zip(z) => {
            tell(format!("Asking zippopotam.us where {z} is."));
            look_up(web, z)?
        }
    };
    let cut = Cut { lat, lon, km: miles_ * KM };
    let each = if miles_ == 1.0 { "1 mile".to_string() } else { format!("{miles_} miles") };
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
