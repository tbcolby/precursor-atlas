//! Understands opening hours as they are written in OpenStreetMap, such as
//! `Mo-Fr 08:00-12:00,14:00-18:00; Sa 09:00-13:00; PH off`.
//!
//! Someone may walk a mile because of what comes out here. So either every word of
//! it is understood, or it is kept as it was written and nobody claims to know.

use atlas_core::format::Put;
use atlas_core::hours::{Hours, DAY, DAYS, HOLIDAYS, WEEK, WRITTEN};

/// Longest text that is kept as written.
const LONGEST: usize = 120;

/// What is known. Nothing if there is nothing to know.
pub fn read(text: &str) -> Option<Hours> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return None;
    }
    if let Some(h) = understand(&text) {
        return Some(h);
    }
    let plain: String = text.replace("||", "or").chars().filter(|c| atlas_core::font::knows(*c)).take(LONGEST).collect();
    plain.chars().any(char::is_alphanumeric).then(|| Hours { text: plain, ..Default::default() })
}

pub fn write(h: &Hours, out: &mut Vec<u8>) {
    if !h.text.is_empty() {
        out.push(WRITTEN);
        let t = crate::build::cut(&h.text, 250);
        out.push(t.len() as u8);
        out.extend(t.as_bytes());
        return;
    }
    out.push(if h.holidays { HOLIDAYS } else { 0 });
    out.var(h.spans.len() as u32);
    for (from, long) in &h.spans {
        out.var(*from);
        out.var(*long);
    }
}

/// A rule: the days it is about (public holidays are the eighth) and when it is open on them.
struct Rule {
    days: [bool; 8],
    times: Vec<(u32, u32)>,
    /// It adds to what was said before, where others take its place.
    more: bool,
}

fn understand(text: &str) -> Option<Hours> {
    let mut rules: Vec<Rule> = Vec::new();
    for part in text.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        for (i, one) in split(part)?.into_iter().enumerate() {
            rules.push(rule(&one, i > 0)?);
        }
    }
    if rules.is_empty() {
        return None;
    }
    let mut days: [Vec<(u32, u32)>; 7] = Default::default();
    let mut holidays = false;
    for r in &rules {
        holidays |= r.days[7];
        for (_, times) in days.iter_mut().enumerate().filter(|d| r.days[d.0]) {
            if !r.more {
                times.clear();
            }
            times.extend(&r.times);
        }
    }
    let mut all: Vec<(u32, u32)> = days.iter().enumerate().flat_map(|(d, t)| t.iter().map(move |&(a, b)| (d as u32 * DAY + a, d as u32 * DAY + b))).collect();
    all.sort_unstable();
    // Spans that touch are one.
    let mut spans: Vec<(u32, u32)> = Vec::new();
    for (a, b) in all {
        match spans.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => spans.push((a, b)),
        }
    }
    // Sunday night may run into Monday, and a whole week round.
    while spans.len() > 1 && spans[spans.len() - 1].1 >= spans[0].0 + WEEK {
        let first = spans.remove(0);
        let last = spans.len() - 1;
        spans[last].1 = spans[last].1.max(first.1 + WEEK);
    }
    if spans.iter().any(|s| s.1 - s.0 >= WEEK) {
        spans = vec![(0, WEEK)];
    }
    Some(Hours { spans: spans.into_iter().map(|(a, b)| (a, b - a)).collect(), holidays, text: String::new() })
}

/// `Mo-Fr 08:00-12:00, We 14:00-18:00` is two rules, `Mo,We 08:00-12:00,14:00-18:00` is one:
/// a comma between times and the next days begins another.
fn split(part: &str) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    let mut timed = false;
    for piece in part.split(',').map(str::trim) {
        if piece.is_empty() {
            return None;
        }
        let days_first = piece.starts_with(|c: char| c.is_alphabetic());
        match out.last_mut() {
            Some(l) if !(timed && days_first) => {
                l.push(',');
                l.push_str(piece);
            }
            _ => {
                out.push(piece.into());
                timed = false;
            }
        }
        timed |= piece.contains(|c: char| c.is_ascii_digit()) || piece.ends_with("off") || piece.ends_with("closed");
    }
    Some(out)
}

fn rule(text: &str, more: bool) -> Option<Rule> {
    if text == "24/7" {
        return Some(Rule { days: [true, true, true, true, true, true, true, false], times: vec![(0, DAY)], more });
    }
    // Days come first and have letters; what follows is times, or that it is shut.
    let digit = text.find(|c: char| c.is_ascii_digit()).unwrap_or(text.len());
    let shut = [" off", " closed"].into_iter().find(|w| text.ends_with(w)).map(|w| w.len()).or((text == "off" || text == "closed").then_some(text.len()));
    let (days, times) = match shut {
        Some(n) if digit == text.len() => (&text[..text.len() - n], Vec::new()),
        Some(_) => return None,
        None => (&text[..digit], text[digit..].split(',').map(|t| span(t.trim())).collect::<Option<Vec<_>>>()?),
    };
    // Days alone don't say when.
    if shut.is_none() && times.is_empty() {
        return None;
    }
    let days = days.trim().trim_end_matches(':').trim();
    let mut which = [false; 8];
    if days.is_empty() {
        which[..7].fill(true);
    }
    for d in days.split(',').map(str::trim).filter(|_| !days.is_empty()) {
        if d == "PH" {
            which[7] = true;
            continue;
        }
        let (a, b) = d.split_once('-').unwrap_or((d, d));
        let (a, b) = (day(a.trim())?, day(b.trim())?);
        let mut i = a;
        loop {
            which[i] = true;
            if i == b {
                break;
            }
            i = (i + 1) % 7;
        }
    }
    Some(Rule { days: which, times, more })
}

/// `Mo`, `Mon` or `Monday`.
fn day(d: &str) -> Option<usize> { DAYS.iter().position(|n| d.len() > 1 && d.is_ascii() && n.len() >= d.len() && n[..d.len()].eq_ignore_ascii_case(d)) }

/// `18:00-02:00`: the end may be on the next day.
fn span(t: &str) -> Option<(u32, u32)> {
    let (a, b) = t.split_once(['-', '\u{2013}'])?;
    let (a, b) = (time(a.trim())?, time(b.trim())?);
    if a >= DAY || b > 2 * DAY {
        return None;
    }
    let b = if b <= a { b + DAY } else { b };
    // A whole day and then some makes no sense.
    (b - a <= DAY).then_some((a, b))
}

fn time(t: &str) -> Option<u32> {
    let (h, m) = t.split_once(':')?;
    let two = |s: &str| (matches!(s.len(), 1 | 2) && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u32>().ok()).flatten();
    let (h, m) = (two(h)?, two(m).filter(|_| m.len() == 2)?);
    (m < 60 && h <= 48).then_some(h * 60 + m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::hours::{day as say, State};

    fn week(text: &str) -> Vec<String> {
        let h = read(text).unwrap();
        assert_eq!(h.text, "", "{text} wasn't understood");
        (0..7).map(|d| say(&h, d, false)).collect()
    }

    #[test]
    fn what_shops_write() {
        let c = "closed";
        assert_eq!(week("Mo-Fr 08:00-12:00,14:00-18:00; Sa 09:00-13:00"), [["8:00 to 12:00, 14:00 to 18:00"; 5].as_slice(), &["9:00 to 13:00", c]].concat());
        assert_eq!(week("Mo-Fr 08:00-12:00, We 14:00-18:00"), ["8:00 to 12:00", "8:00 to 12:00", "8:00 to 12:00, 14:00 to 18:00", "8:00 to 12:00", "8:00 to 12:00", c, c]);
        // What comes later holds.
        assert_eq!(week("Mo-Su 09:00-17:00; Tu off; We 10:00-11:00"), ["9:00 to 17:00", c, "10:00 to 11:00", "9:00 to 17:00", "9:00 to 17:00", "9:00 to 17:00", "9:00 to 17:00"]);
        assert_eq!(week("Sa-Mo 10:00-12:00"), ["10:00 to 12:00", c, c, c, c, "10:00 to 12:00", "10:00 to 12:00"]);
        assert_eq!(week("Mo,We,Fr 7:30-9:00"), ["7:30 to 9:00", c, "7:30 to 9:00", c, "7:30 to 9:00", c, c]);
        assert_eq!(week("Mon-Fri: 09:00 - 17:00; Saturday closed")[4..], ["9:00 to 17:00", c, c]);
        assert_eq!(week("10:00-20:00")[6], "10:00 to 20:00");
        assert_eq!(week("Fr,Sa 18:00-26:00")[4], "18:00 to 2:00");
        // Two that overlap are one.
        assert_eq!(week("Mo 08:00-12:00,11:00-15:00")[0], "8:00 to 15:00");
    }

    #[test]
    fn nights_and_whole_days() {
        let h = read("Fr-Su 18:00-02:00").unwrap();
        assert_eq!(h.state(60), State::Open(Some(120)), "Monday at one it is still Sunday's night");
        assert_eq!(h.state(120), State::Closed(Some(4 * DAY + 18 * 60)));
        assert!(read("24/7").unwrap().always() && read("Mo-Su 00:00-24:00").unwrap().always() && read("00:00-24:00").unwrap().always());
        assert_eq!(read("Mo-Su 00:00-24:00").unwrap().state(777), State::Open(None));
        // Never shut in the night from Sunday to Monday.
        let h = read("Su 20:00-24:00; Mo 00:00-06:00").unwrap();
        assert_eq!(h.state(6 * DAY + 21 * 60), State::Open(Some(360)));
        assert_eq!(h.state(10), State::Open(Some(360)));
        assert_eq!(read("off").unwrap().state(5), State::Closed(None));
    }

    #[test]
    fn holidays_are_said_not_reckoned() {
        let h = read("Mo-Sa 08:00-20:00; PH off").unwrap();
        assert!(h.holidays && h.spans.len() == 6);
        assert!(read("Mo-Fr 08:00-20:00; Sa,PH 10:00-12:00").unwrap().holidays);
        assert!(!read("Mo-Sa 08:00-20:00").unwrap().holidays);
    }

    #[test]
    fn what_isnt_understood_is_kept_as_written() {
        for t in [
            "Apr-Oct: Mo-Su 08:00-20:00", "Mo-Fr 08:00-18:00; SH off", "sunrise-sunset", "Mo-Fr 10:00+", "Mo[1] 10:00-12:00", "Mo-Fr 08:00-18:00 \"by appointment\"", "Mo-Fr", "by appointment",
            "Mo-Fr 08:00-18:00 || Sa 10:00-12:00", "week 1-20 Mo 08:00-10:00", "Dec 25 off", "Mo-Fr 08:60-18:00", "Mo-Fr 08.00-18.00", "8am-5pm", "Mo-Fr 9-17", "Mo-Xx 08:00-10:00", "Mo 08:00", "Mo 30:00-31:00",
            "2026 Mo 08:00-10:00", "Mo-Fr 08:00-12:00 off", "Mo 08:00-10:00/30", "easter off", "Mo-Fr 08:00-12:00,,13:00-14:00", "24/7 open", "M 08:00-10:00",
        ] {
            let h = read(t).unwrap();
            assert_eq!((h.text.as_str(), h.state(600)), (t.replace("||", "or").as_str(), State::Unknown), "{t}");
        }
        assert!([" ", "", "...", "\u{4e2d}\u{6587}"].into_iter().all(|t| read(t).is_none()));
    }

    /// Every minute of the week, against the plainest way to say what a rule means.
    #[test]
    fn minute_by_minute() {
        let mut seed = 7u64;
        let mut roll = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..200 {
            let mut open: Vec<Vec<(u32, u32)>> = vec![Vec::new(); 7];
            let mut text = Vec::new();
            for _ in 0..1 + roll(4) {
                let (a, b) = (roll(7) as usize, roll(7) as usize);
                let from = roll(48) as u32 * 30;
                let to = (from + 30 * (1 + roll(40) as u32)).min(from + DAY);
                let off = roll(6) == 0;
                let clock = |m: u32| format!("{:02}:{:02}", m / 60, m % 60);
                let short = |d: usize| &DAYS[d][..2];
                text.push(if off { format!("{}-{} off", short(a), short(b)) } else { format!("{}-{} {}-{}", short(a), short(b), clock(from), clock(if to > DAY { to - DAY } else { to })) });
                let mut d = a;
                loop {
                    open[d] = if off { vec![] } else { vec![(from, to)] };
                    if d == b {
                        break;
                    }
                    d = (d + 1) % 7;
                }
            }
            let text = text.join("; ");
            let h = read(&text).unwrap();
            let truth = |m: u32| (0..7).any(|d| open[d].iter().any(|&(a, b)| { let since = (m + WEEK - (d as u32 * DAY + a)) % WEEK; since < b - a }));
            let mut change = None;
            for m in (0..2 * WEEK).rev() {
                let m = m % WEEK;
                if truth(m) != truth((m + 1) % WEEK) {
                    change = Some((m + 1) % WEEK);
                }
                if change.is_some() {
                    assert_eq!(h.state(m), if truth(m) { State::Open(change) } else { State::Closed(change) }, "{text} at {m}");
                }
            }
            let mut b = Vec::new();
            write(&h, &mut b);
            assert!(b.len() < 60);
        }
    }
}
