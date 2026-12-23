//! Distances, times and turns in words.

use alloc::format;
use alloc::string::{String, ToString};

use crate::format::{Mode, Road};
use crate::route::{Turn, WINDS};

/// A distance given in decimetres, as one would say it.
pub fn distance(dm: u64, miles: bool) -> String {
    if miles {
        // A mile is 16,093 decimetres, a yard 9.144.
        let yards = dm * 1000 / 9144;
        if yards < 400 {
            return format!("{} yd", if yards < 100 { yards } else { (yards + 5) / 10 * 10 });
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
        Road::Motorway => "the motorway",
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

/// What to do, and the road it leads to: "Turn left into", "Mill Road".
pub fn turn(t: Turn, road: Road, name: &str) -> (String, String) {
    let onto = if name.is_empty() { unnamed(road).to_string() } else { name.to_string() };
    if road == Road::Ferry && t != Turn::End {
        return ("Take the ferry".into(), if name.is_empty() { String::new() } else { onto });
    }
    let word = if name.is_empty() { "onto" } else { "into" };
    let what = match t {
        Turn::Start(w) => format!("Go {} along", WINDS[w as usize & 7]),
        Turn::Straight => if name.is_empty() { "Straight on along".into() } else { "Straight on into".into() },
        Turn::SlightLeft => format!("Bear left {word}"),
        Turn::Left => format!("Turn left {word}"),
        Turn::SharpLeft => format!("Turn sharp left {word}"),
        Turn::SlightRight => format!("Bear right {word}"),
        Turn::Right => format!("Turn right {word}"),
        Turn::SharpRight => format!("Turn sharp right {word}"),
        Turn::Back => "Turn round, along".into(),
        Turn::Ring(n) => format!("Roundabout: {} exit {word}", nth(n)),
        Turn::End => return ("You are there".into(), String::new()),
    };
    (what, onto)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_said() {
        let km = |dm| distance(dm, false);
        assert_eq!([km(0), km(94), km(995), km(4_440), km(9_940), km(9_950), km(12_345), km(99_400), km(123_400)], ["0 m", "9 m", "100 m", "440 m", "990 m", "1.0 km", "1.2 km", "9.9 km", "12 km"]);
        let mi = |dm| distance(dm, true);
        assert_eq!([mi(914), mi(3_000), mi(16_093), mi(160_930)], ["99 yd", "330 yd", "1.0 mi", "10 mi"]);
        assert_eq!([time(10), time(600 * 59), time(600 * 61)], ["1 min", "59 min", "1 h 01 min"]);
        assert_eq!([area(400, false), area(12_000, false), area(12_300_000, false), area(4_047, true)], ["400 square m", "1.2 hectares", "12.3 square km", "1.0 acres"]);
    }

    #[test]
    fn turns_as_said() {
        assert_eq!(turn(Turn::Left, Road::Street, "Mill Road"), ("Turn left into".into(), "Mill Road".into()));
        assert_eq!(turn(Turn::Ring(2), Road::Path, ""), ("Roundabout: second exit onto".into(), "the path".into()));
        assert_eq!(turn(Turn::Start(3), Road::Ferry, "").0, "Take the ferry");
    }
}
