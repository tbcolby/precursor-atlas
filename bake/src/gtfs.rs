//! Reads the timetables that transit agencies publish: GTFS, a zip file or a folder of
//! tables. Only what a map needs of it.

use std::collections::HashMap;

use atlas_core::format::Header;
use atlas_core::times::{NO_OFF, NO_ON};

use crate::inflate;
use crate::times::{Call, Line, Stop, Timetable, Trip};

/// Days that are kept, up to the last. Nobody publishes more.
const MOST_DAYS: u32 = 800;
/// A table larger than this isn't read. The largest cities have some hundred MB.
const LARGEST: usize = 1 << 30;

/// The tables of a feed by name.
pub trait Tables {
    fn table(&mut self, name: &str) -> Result<Option<Vec<u8>>, String>;
}

/// A folder of them.
pub struct Folder(pub std::path::PathBuf);

impl Tables for Folder {
    fn table(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        match std::fs::read(self.0.join(name)) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{name}: {e}")),
        }
    }
}

/// A zip file in memory.
pub struct Zip<'a>(pub &'a [u8]);

fn le(b: &[u8], at: usize, n: usize) -> Option<usize> { b.get(at..at + n).map(|b| b.iter().rev().fold(0, |v, x| v << 8 | *x as usize)) }

impl Tables for Zip<'_> {
    fn table(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        const ODD: &str = "this zip file is damaged";
        let b = self.0;
        // The list of files stands at the end, behind it only a remark.
        let end = (0..b.len().saturating_sub(21)).rev().take(1 << 16).find(|&i| b[i..i + 4] == *b"PK\x05\x06").ok_or("this isn't a zip file")?;
        let (n, mut at) = (le(b, end + 10, 2).ok_or(ODD)?, le(b, end + 16, 4).ok_or(ODD)?);
        for _ in 0..n {
            if b.get(at..at + 4) != Some(b"PK\x01\x02") {
                return Err(ODD.into());
            }
            let get = |off, n| le(b, at + off, n).ok_or(ODD);
            let (how, sum, packed, size) = (get(10, 2)?, get(16, 4)?, get(20, 4)?, get(24, 4)?);
            let (long, extra, remark, from) = (get(28, 2)?, get(30, 2)?, get(32, 2)?, get(42, 4)?);
            let called = b.get(at + 46..at + 46 + long).ok_or(ODD)?;
            // Some put them all in a folder.
            if called == name.as_bytes() || called.ends_with(format!("/{name}").as_bytes()) {
                if size > LARGEST {
                    return Err(format!("{name} is too large"));
                }
                let start = from + 30 + le(b, from + 26, 2).ok_or(ODD)? + le(b, from + 28, 2).ok_or(ODD)?;
                let body = b.get(start..start + packed).ok_or(ODD)?;
                let out = match how {
                    0 => body.to_vec(),
                    8 => inflate::raw(body, size)?,
                    _ => return Err(format!("{name} is packed in a way that can't be read here")),
                };
                if atlas_core::format::crc32(&out) as usize != sum || out.len() != size {
                    return Err(ODD.into());
                }
                return Ok(Some(out));
            }
            at += 46 + long + extra + remark;
        }
        Ok(None)
    }
}

/// Rows of a table with commas, and quotes where a text has commas itself.
struct Rows<'a> {
    text: &'a str,
    columns: HashMap<String, usize>,
}

fn row<'a>(text: &mut &'a str, out: &mut Vec<std::borrow::Cow<'a, str>>) -> bool {
    out.clear();
    loop {
        if text.is_empty() {
            return !out.is_empty();
        }
        let s = *text;
        let trimmed = s.trim_start_matches(' ');
        if let Some(rest) = trimmed.strip_prefix('"') {
            // Two quotes are one quote.
            let mut field = String::new();
            let mut left = rest;
            loop {
                let Some(q) = left.find('"') else {
                    field.push_str(left);
                    left = "";
                    break;
                };
                field.push_str(&left[..q]);
                left = &left[q + 1..];
                match left.strip_prefix('"') {
                    Some(r) => {
                        field.push('"');
                        left = r;
                    }
                    None => break,
                }
            }
            let end = left.find([',', '\n']).unwrap_or(left.len());
            out.push(field.trim().to_string().into());
            *text = &left[end..];
        } else {
            let end = s.find([',', '\n']).unwrap_or(s.len());
            out.push(s[..end].trim().into());
            *text = &s[end..];
        }
        let more = text.starts_with(',');
        *text = text.get(1..).unwrap_or("");
        if !more {
            return true;
        }
        if text.is_empty() {
            out.push("".into());
        }
    }
}

/// One row, by the names of the columns.
struct Fields<'b, 'a> {
    columns: &'b HashMap<String, usize>,
    fields: &'b [std::borrow::Cow<'a, str>],
}

impl Fields<'_, '_> {
    /// Nothing there is "".
    fn of(&self, name: &str) -> &str { self.columns.get(name).and_then(|&i| self.fields.get(i)).map_or("", |s| s) }
}

impl<'a> Rows<'a> {
    fn new(bytes: &'a [u8], name: &str) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| format!("{name} has letters that can't be read. It should be UTF-8"))?;
        let mut text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let mut head = Vec::new();
        row(&mut text, &mut head);
        Ok(Self { text, columns: head.iter().enumerate().map(|(i, h)| (h.to_lowercase(), i)).collect() })
    }

    fn each(&self, mut f: impl FnMut(&Fields) -> Result<(), String>) -> Result<(), String> {
        let mut text = self.text;
        let mut fields = Vec::new();
        while row(&mut text, &mut fields) {
            if fields.len() == 1 && fields[0].is_empty() {
                continue;
            }
            f(&Fields { columns: &self.columns, fields: &fields })?;
        }
        Ok(())
    }
}

/// Days since 1970 of "20261223".
pub fn day(s: &str) -> Option<u32> {
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (y, m, d): (u32, u32, u32) = (s[..4].parse().ok()?, s[4..6].parse().ok()?, s[6..].parse().ok()?);
    if !(1970..2200).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Years that begin in March, so that the odd day comes last.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    Some(y * 365 + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 1 - 719_468)
}

/// Seconds of "25:10:00": ten past one, the night after.
fn seconds(s: &str) -> Option<u32> {
    let mut p = s.split(':').map(|p| p.trim().parse::<u32>().ok());
    let (h, m, s) = (p.next()??, p.next()??, p.next().flatten().unwrap_or(0));
    (h < 72 && m < 60 && s < 60).then_some(h * 3600 + m * 60 + s)
}

/// The timetable of a feed, for the map with this head.
pub fn read(from: &mut dyn Tables, head: &Header) -> Result<Timetable, String> {
    let corner = head.corner.ok_or("this map doesn't say where on the globe it is. Make it again with this Atlas")?;
    let mut need = |name: &str| from.table(name)?.ok_or_else(|| format!("there is no {name} in it, so it isn't a GTFS timetable"));
    let (stops, routes, trips, times) = (need("stops.txt")?, need("routes.txt")?, need("trips.txt")?, need("stop_times.txt")?);
    let mut t = Timetable::default();

    let mut stop_of: HashMap<String, usize> = HashMap::new();
    Rows::new(&stops, "stops.txt")?.each(|get| {
        // Entrances and whole stations aren't where one gets on.
        if !matches!(get.of("location_type"), "" | "0") {
            return Ok(());
        }
        if let Some((lat, lon)) = get.of("stop_lat").parse::<f64>().ok().zip(get.of("stop_lon").parse::<f64>().ok()).filter(|p| p.0.abs() < 85.0 && p.1.abs() <= 180.0) {
            let at = corner.place(((lat * 1e6) as i32, (lon * 1e6) as i32));
            stop_of.insert(get.of("stop_id").into(), t.stops.len());
            t.stops.push(Stop { name: get.of("stop_name").into(), at });
        }
        Ok(())
    })?;

    let mut line_of: HashMap<String, usize> = HashMap::new();
    Rows::new(&routes, "routes.txt")?.each(|get| {
        let kind = match get.of("route_type").parse::<u16>().unwrap_or(3) {
            k @ 0..=12 => k as u8,
            100..=199 => 2,
            400..=499 | 600..=699 => 1,
            900..=999 => 0,
            1000..=1099 | 1200..=1299 => 4,
            1300..=1399 => 6,
            1400..=1499 => 7,
            _ => 3,
        };
        line_of.insert(get.of("route_id").into(), t.lines.len());
        t.lines.push(Line { kind, short: get.of("route_short_name").into(), long: get.of("route_long_name").into() });
        Ok(())
    })?;

    // Which days there are, and who runs on them.
    let (calendar, dates) = (from.table("calendar.txt")?, from.table("calendar_dates.txt")?);
    let mut weekly: Vec<(String, u32, u32, [bool; 7])> = Vec::new();
    let mut odd: Vec<(String, u32, bool)> = Vec::new();
    if let Some(c) = &calendar {
        Rows::new(c, "calendar.txt")?.each(|get| {
            let days = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"].map(|d| get.of(d) == "1");
            if let (Some(a), Some(b)) = (day(get.of("start_date")), day(get.of("end_date"))) {
                weekly.push((get.of("service_id").into(), a, b, days));
            }
            Ok(())
        })?;
    }
    if let Some(c) = &dates {
        Rows::new(c, "calendar_dates.txt")?.each(|get| {
            if let Some(d) = day(get.of("date")) {
                odd.push((get.of("service_id").into(), d, get.of("exception_type") == "1"));
            }
            Ok(())
        })?;
    }
    let runs = weekly.iter().filter(|w| w.1 <= w.2 && w.3.contains(&true));
    let first = runs.clone().map(|w| w.1).chain(odd.iter().filter(|o| o.2).map(|o| o.1)).min();
    let last = runs.map(|w| w.2).chain(odd.iter().filter(|o| o.2).map(|o| o.1)).max();
    let (Some(first), Some(last)) = (first, last) else { return Err("it doesn't say on which days anything runs".into()) };
    // Of a very long one the end, for the rest is over.
    let first = first.max((last + 1).saturating_sub(MOST_DAYS));
    (t.from, t.days) = (first, last - first + 1);
    let mut service_of: HashMap<String, usize> = HashMap::new();
    let mut services: Vec<Vec<bool>> = Vec::new();
    let mut service = |id: &str, services: &mut Vec<Vec<bool>>| *service_of.entry(id.into()).or_insert_with(|| {
        services.push(vec![false; t.days as usize]);
        services.len() - 1
    });
    for (id, a, b, days) in &weekly {
        let s = service(id, &mut services);
        // 1970 began on a Thursday.
        (*a..=*b).filter(|d| days[(d + 3) as usize % 7]).for_each(|d| {
            if let Some(x) = d.checked_sub(first).and_then(|d| services[s].get_mut(d as usize)) {
                *x = true;
            }
        });
    }
    for (id, d, yes) in &odd {
        let s = service(id, &mut services);
        if let Some(x) = d.checked_sub(first).and_then(|d| services[s].get_mut(d as usize)) {
            *x = *yes;
        }
    }

    let mut trip_of: HashMap<String, usize> = HashMap::new();
    Rows::new(&trips, "trips.txt")?.each(|get| {
        if let (Some(&line), Some(&service)) = (line_of.get(get.of("route_id")), service_of.get(get.of("service_id"))) {
            trip_of.insert(get.of("trip_id").into(), t.trips.len());
            t.trips.push(Trip { line, head: get.of("trip_headsign").into(), service, calls: Vec::new() });
        }
        Ok(())
    })?;
    t.services = services;

    /// A row of stop_times: its place in the trip, where, when if it says so.
    struct Row {
        order: u32,
        stop: usize,
        when: Option<(u32, u32)>,
        flags: u8,
    }
    let mut calls: Vec<Vec<Row>> = Vec::new();
    calls.resize_with(t.trips.len(), Vec::new);
    Rows::new(&times, "stop_times.txt")?.each(|get| {
        let (Some(&trip), Some(&stop)) = (trip_of.get(get.of("trip_id")), stop_of.get(get.of("stop_id"))) else { return Ok(()) };
        let (a, b) = (seconds(get.of("arrival_time")), seconds(get.of("departure_time")));
        let flags = if get.of("pickup_type") == "1" { NO_ON } else { 0 } | if get.of("drop_off_type") == "1" { NO_OFF } else { 0 };
        let order = get.of("stop_sequence").parse().map_err(|_| "stop_times.txt has a stop without a number")?;
        calls[trip].push(Row { order, stop, when: a.or(b).zip(b.or(a)), flags });
        Ok(())
    })?;

    // Every so many minutes, in place of a time for each.
    let mut every: HashMap<usize, Vec<(u32, u32, u32)>> = HashMap::new();
    if let Some(f) = &from.table("frequencies.txt")? {
        Rows::new(f, "frequencies.txt")?.each(|get| {
            let gap = get.of("headway_secs").parse::<u32>().ok().filter(|g| *g >= 30);
            if let (Some(&trip), Some(a), Some(b), Some(gap)) = (trip_of.get(get.of("trip_id")), seconds(get.of("start_time")), seconds(get.of("end_time")), gap) {
                every.entry(trip).or_default().push((a, b, gap));
            }
            Ok(())
        })?;
    }

    let mut out = Vec::new();
    for (i, mut rows) in calls.into_iter().enumerate() {
        rows.sort_by_key(|r| r.order);
        // The first and the last have times; those between, if not, by even parts.
        let Some(a) = rows.iter().position(|r| r.when.is_some()) else { continue };
        let Some(b) = rows.iter().rposition(|r| r.when.is_some()) else { continue };
        let mut rows: Vec<Row> = rows.drain(a..=b).collect();
        let mut k = 0;
        while k + 1 < rows.len() {
            let Some(next) = (k + 1..rows.len()).find(|&n| rows[n].when.is_some()) else { break };
            let (from, to) = (rows[k].when.map_or(0, |w| w.1), rows[next].when.map_or(0, |w| w.0));
            for (n, r) in rows[k..next].iter_mut().enumerate().skip(1) {
                let at = from + to.saturating_sub(from) * n as u32 / (next - k) as u32;
                r.when = Some((at, at));
            }
            k = next;
        }
        let trip = &t.trips[i];
        let mut add = |shift: i64| {
            // Down to the minute: rather too early at the stop than too late.
            let min = |s: u32| ((s as i64 + shift) / 60).clamp(0, 60_000) as u16;
            let calls: Vec<Call> = rows.iter().filter_map(|r| r.when.map(|(a, b)| Call { stop: r.stop, arrives: min(a), leaves: min(b).max(min(a)), flags: r.flags })).collect();
            if calls.len() > 1 {
                let head = if trip.head.is_empty() { t.stops[calls[calls.len() - 1].stop].name.clone() } else { trip.head.clone() };
                out.push(Trip { calls, head, ..trip.clone() });
            }
        };
        match every.get(&i) {
            None => add(0),
            Some(all) => {
                let start = rows.first().and_then(|r| r.when).map_or(0, |w| w.1) as i64;
                for &(a, b, gap) in all {
                    (a..b).step_by(gap as usize).for_each(|s| add(s as i64 - start));
                }
            }
        }
    }
    t.trips = out;

    if let Some(a) = &from.table("agency.txt")? {
        let mut names = Vec::new();
        Rows::new(a, "agency.txt")?.each(|get| {
            names.push(get.of("agency_name").to_string());
            Ok(())
        })?;
        t.credit = names.into_iter().filter(|n| !n.is_empty()).take(3).collect::<Vec<_>>().join(", ");
    }
    Ok(t)
}

/// Which days a timetable is for, in words.
pub fn until(t: &Timetable) -> String {
    let date = |d: u32| atlas_core::say::date(d as u64 * 86_400);
    format!("It is for {} to {}.", date(t.from), date(t.from + t.days.max(1) - 1))
}

/// A finished map with the timetable of a zip file or a folder at `path`.
pub fn add(map: Vec<u8>, path: &str) -> Result<(Vec<u8>, crate::times::Added, Timetable), String> {
    let head = Header::read(&map)?;
    let t = if std::path::Path::new(path).is_dir() {
        read(&mut Folder(path.into()), &head)
    } else {
        std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| read(&mut Zip(&b), &head))
    };
    let t = t.map_err(|e| format!("{path}: {e}"))?;
    let (map, added) = crate::times::add(map, &t).map_err(|e| format!("{path}: {e}"))?;
    Ok((map, added, t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_and_quotes() {
        let r = Rows::new("\u{FEFF}a, b,c\r\n1,\"x, \"\"y\"\"\",3\r\n\r\n4,,\n".as_bytes(), "t").unwrap();
        let mut all = Vec::new();
        r.each(|get| {
            all.push(format!("{}|{}|{}|{}", get.of("a"), get.of("b"), get.of("c"), get.of("d")));
            Ok(())
        }).unwrap();
        assert_eq!(all, ["1|x, \"y\"|3|", "4|||"]);
    }

    #[test]
    fn days_and_times() {
        assert_eq!([day("19700101"), day("20261223"), day("20000229"), day("20261301"), day("2026")], [Some(0), Some(20_810), Some(11_016), None, None]);
        assert_eq!([seconds("25:10:00"), seconds(" 7:05:30"), seconds(""), seconds("7:65:00")], [Some(90_600), Some(25_530), None, None]);
    }
}
