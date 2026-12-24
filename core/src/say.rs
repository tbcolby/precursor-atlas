//! Distances, times and turns in words.

use alloc::format;
use alloc::string::{String, ToString};

use crate::format::{Mode, Road};
use crate::route::{Turn, WINDS};

/// A distance given in decimetres, as one would say it.
pub fn distance(dm: u64, miles: bool) -> String {
    if miles {
        // A mile is 16,093 decimeters, a foot 3.048.
        let feet = (dm * 1000 + 1524) / 3048;
        if feet < 995 {
            return format!("{} ft", if feet < 100 { feet } else { (feet + 5) / 10 * 10 });
        }
        let tenths = (dm * 10 + 8046) / 16_093;
        return if tenths < 100 { format!("{}.{} mi", tenths / 10, tenths % 10) } else { format!("{} mi", (tenths + 5) / 10) };
    }
    let m = (dm + 5) / 10;
    if m < 1000 {
        return format!("{} m", if m < 100 { m } else { (m + 5) / 10 * 10 }).replace("1000 m", "1.0 km");
    }
    let tenths = (m + 50) / 100;
    if tenths < 100 { format!("{}.{} km", tenths / 10, tenths % 10) } else { format!("{} km", (tenths + 5) / 10) }
}

/// The same for something that is only known roughly.
pub fn roughly(dm: u64, miles: bool) -> String {
    let unit = match (miles, dm) {
        (true, 0..914) => 30.48,
        (true, _) => 152.4,
        (false, 0..1000) => 100.0,
        (false, _) => 500.0,
    };
    let n = (dm as f64 / unit + 0.5) as u64;
    distance((n.max(1) as f64 * unit) as u64, miles)
}

/// How long a step is, given in millimeters.
pub fn step(mm: u32, miles: bool) -> String {
    if miles {
        let inches = (mm * 10 + 127) / 254;
        format!("{} ft {} in", inches / 12, inches % 12)
    } else {
        format!("{} cm", (mm + 5) / 10)
    }
}

/// How high a top is.
pub fn height(m: i32, miles: bool) -> String {
    if miles { format!("{} ft", (m as i64 * 10_000 + if m < 0 { -1524 } else { 1524 }) / 3048) } else { format!("{m} m") }
}

/// A time given in tenths of a second. Never less than a minute.
pub fn time(tenths: u32) -> String {
    let min = (tenths + 300) / 600;
    if min < 60 { format!("{} min", min.max(1)) } else { format!("{} h {:02} min", min / 60, min % 60) }
}

/// An area given in square metres.
pub fn area(m2: u64, miles: bool) -> String {
    let (n, unit) = if miles { (m2 * 100 / 40_469, "acres") } else { (m2 / 1000, "hectares") };
    if !miles && m2 < 10_000 {
        return format!("{m2} square m");
    }
    if n < 1000 { format!("{}.{} {unit}", n / 10, n % 10) } else if !miles && m2 >= 10_000_000 { format!("{}.{} square km", m2 / 1_000_000, m2 / 100_000 % 10) } else { format!("{} {unit}", n / 10) }
}

pub fn mode(m: Mode) -> &'static str {
    match m {
        Mode::Foot => "On foot",
        Mode::Bike => "By bike",
        Mode::Car => "By car",
    }
}

/// A road without a name.
pub fn unnamed(road: Road) -> &'static str {
    match road {
        Road::Motorway => "the freeway",
        Road::Path => "the path",
        Road::Steps => "the steps",
        Road::Ferry => "the ferry",
        Road::Service => "the lane",
        _ => "the road",
    }
}

fn nth(n: u8) -> String {
    match n {
        1 => "first".into(),
        2 => "second".into(),
        3 => "third".into(),
        4 => "fourth".into(),
        n => n.to_string(),
    }
}

/// What to do, and the road it leads to: "Turn left onto", "Mill Road".
pub fn turn(t: Turn, road: Road, name: &str) -> (String, String) {
    let onto = if name.is_empty() { unnamed(road).to_string() } else { name.to_string() };
    if road == Road::Ferry && t != Turn::End {
        return ("Take the ferry".into(), if name.is_empty() { String::new() } else { onto });
    }
    let word = "onto";
    let what = match t {
        Turn::Start(w) => format!("Go {} along", WINDS[w as usize & 7]),
        Turn::Straight => if name.is_empty() { "Go straight along".into() } else { "Go straight onto".into() },
        Turn::SlightLeft => format!("Bear left {word}"),
        Turn::Left => format!("Turn left {word}"),
        Turn::SharpLeft => format!("Turn sharp left {word}"),
        Turn::SlightRight => format!("Bear right {word}"),
        Turn::Right => format!("Turn right {word}"),
        Turn::SharpRight => format!("Turn sharp right {word}"),
        Turn::Back => "Turn around, along".into(),
        Turn::Ring(n) => format!("Roundabout: {} exit {word}", nth(n)),
        Turn::Stop(_) => return ("A stop".into(), String::new()),
        Turn::End => return ("You are there".into(), String::new()),
    };
    (what, onto)
}

/// Bytes, as people say them.
pub fn size(bytes: u32) -> String {
    match bytes {
        0..=999_499 => format!("{} KB", bytes.div_ceil(1000)),
        b => format!("{}.{} MB", (b + 50_000) / 1_000_000, (b + 50_000) / 100_000 % 10),
    }
}

/// The day, of seconds since 1970. Nothing if they aren't known.
pub fn date(seconds: u64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    if seconds == 0 || seconds >> 38 > 0 {
        return String::new();
    }
    // Years that begin in March, so that the odd day comes last.
    let days = seconds / 86_400 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let left = day - (365 * year + year / 4 - year / 100);
    let month = (5 * left + 2) / 153;
    let (d, m) = (left - (153 * month + 2) / 5 + 1, (month + 2) % 12);
    format!("{} {d}, {}", MONTHS[m as usize], era * 400 + year + (m < 2) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_said() {
        let km = |dm| distance(dm, false);
        assert_eq!([km(0), km(94), km(995), km(4_440), km(9_940), km(9_950), km(12_345), km(99_400), km(123_400)], ["0 m", "9 m", "100 m", "440 m", "990 m", "1.0 km", "1.2 km", "9.9 km", "12 km"]);
        let mi = |dm| distance(dm, true);
        assert_eq!([mi(914), mi(3_000), mi(16_093), mi(160_930)], ["300 ft", "980 ft", "1.0 mi", "10 mi"]);
        assert_eq!([time(10), time(600 * 59), time(600 * 61)], ["1 min", "59 min", "1 h 01 min"]);
        assert_eq!([area(400, false), area(12_000, false), area(12_300_000, false), area(4_047, true)], ["400 square m", "1.2 hectares", "12.3 square km", "1.0 acres"]);
    }

    #[test]
    fn sizes_and_days() {
        assert_eq!([size(334_000), size(1), size(999_499), size(999_501), size(5_849_000), size(5_850_000)], ["334 KB", "1 KB", "1000 KB", "1.0 MB", "5.8 MB", "5.9 MB"]);
        assert_eq!([date(1), date(951_782_400), date(951_868_800), date(1_798_022_400), date(1_798_761_599), date(1_798_761_600), date(4_107_542_400)], ["Jan 1, 1970", "Feb 29, 2000", "Mar 1, 2000", "Dec 23, 2026", "Dec 31, 2026", "Jan 1, 2027", "Mar 1, 2100"]);
        assert_eq!([date(0), date(u64::MAX)], ["", ""]);
    }

    #[test]
    fn turns_as_said() {
        assert_eq!(turn(Turn::Left, Road::Street, "Mill Road"), ("Turn left onto".into(), "Mill Road".into()));
        assert_eq!(turn(Turn::Ring(2), Road::Path, ""), ("Roundabout: second exit onto".into(), "the path".into()));
        assert_eq!(turn(Turn::Start(3), Road::Ferry, "").0, "Take the ferry");
    }
}
