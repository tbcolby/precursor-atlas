//! When a place is open. The map holds plain spans of a week, worked out when it
//! was made; what couldn't be worked out is there as it was written.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::format::HOURS;
use crate::map::Map;
use crate::stream::Stream;

pub const DAY: u32 = 1440;
/// Minutes in a week, which begins on Monday at midnight.
pub const WEEK: u32 = 7 * DAY;
pub const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// Bits of the first byte.
pub const HOLIDAYS: u8 = 1;
pub const WRITTEN: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hours {
    /// Beginning and length, in minutes, in order and apart. The last may run into the next week.
    pub spans: Vec<(u32, u32)>,
    /// Something else holds on public holidays.
    pub holidays: bool,
    /// As it was written, if that is all there is.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Until this minute of the week, if it ever closes.
    Open(Option<u32>),
    /// Until this minute of the week, if it ever opens.
    Closed(Option<u32>),
    Unknown,
}

pub fn read(map: &mut Map, id: u32) -> Option<Hours> {
    let mut s = Stream::new(map, HOURS, id);
    let bits = s.u8()?;
    let mut h = Hours { holidays: bits & HOLIDAYS != 0, ..Default::default() };
    if bits & WRITTEN != 0 {
        h.text = s.text()?;
        return Some(h);
    }
    for _ in 0..s.var()?.min(100) {
        let (from, long) = (s.var()?, s.var()?);
        // Damage: rather no hours than wrong ones.
        if from >= WEEK || long > WEEK {
            return None;
        }
        h.spans.push((from, long));
    }
    Some(h)
}

impl Hours {
    pub fn state(&self, now: u32) -> State {
        if !self.text.is_empty() {
            return State::Unknown;
        }
        let since = |from: u32| (now + WEEK - from) % WEEK;
        let Some(mut end) = self.spans.iter().find(|s| since(s.0) < s.1).map(|s| s.0 + s.1) else {
            return State::Closed(self.spans.iter().map(|s| s.0).min_by_key(|s| (s + WEEK - now) % WEEK));
        };
        // Sunday night may go on on Monday.
        for _ in 0..self.spans.len() + 1 {
            match self.spans.iter().find(|s| s.0 == end % WEEK) {
                Some(s) => end = s.0 + s.1,
                None => return State::Open(Some(end % WEEK)),
            }
        }
        State::Open(None)
    }

    /// Beginnings and ends on a day, in minutes from its midnight.
    pub fn day(&self, day: u32) -> Vec<(u32, u32)> { self.spans.iter().filter(|s| s.0 / DAY == day).map(|s| (s.0 % DAY, s.0 % DAY + s.1)).collect() }

    /// Open day and night?
    pub fn always(&self) -> bool { self.text.is_empty() && self.spans.first().is_some_and(|s| s.1 >= WEEK) }
}

/// The minute of the week, of seconds on a clock that shows local time.
pub fn minute(seconds: u64) -> u32 {
    // 1970 began on a Thursday.
    ((seconds / 60 + 3 * DAY as u64) % WEEK as u64) as u32
}

/// A time of day: "18:00", or "6 pm" for those whose clocks go to 12.
pub fn clock(minute: u32, twelve: bool) -> String {
    let (h, m) = (minute % DAY / 60, minute % 60);
    if !twelve {
        return format!("{h}:{m:02}");
    }
    match (h, m) {
        (0, 0) => "midnight".into(),
        (12, 0) => "noon".into(),
        _ => {
            let half = if h < 12 { "am" } else { "pm" };
            let h = (h + 11) % 12 + 1;
            if m == 0 { format!("{h} {half}") } else { format!("{h}:{m:02} {half}") }
        }
    }
}

/// "Wed 14:20".
pub fn moment(minute: u32, twelve: bool) -> String { format!("{} {}", &DAYS[(minute / DAY % 7) as usize][..3], clock(minute, twelve)) }

/// A few words for a list: "open until 18:00". Nothing if nobody knows.
pub fn brief(state: State, now: u32, twelve: bool) -> String {
    let when = |m: u32| {
        // Tonight, even if that is past midnight, needs no day.
        let ahead = (m + WEEK - now) % WEEK;
        let same = now / DAY == m / DAY && ahead < DAY || ahead < 12 * 60 && m % DAY < 6 * 60;
        if same { clock(m, twelve) } else { moment(m, twelve) }
    };
    match state {
        State::Open(None) => "open day and night".into(),
        State::Open(Some(m)) => format!("open until {}", when(m)),
        State::Closed(Some(m)) => format!("closed, opens {}", when(m)),
        State::Closed(None) => "closed for good".into(),
        State::Unknown => String::new(),
    }
}

/// One day in words: "9:00 to 12:30, 14:00 to 18:00".
pub fn day(h: &Hours, day: u32, twelve: bool) -> String {
    let all: Vec<String> = h.day(day).iter().map(|&(a, b)| if a == 0 && b >= DAY { "all day".to_string() } else { format!("{} to {}", clock(a, twelve), clock(b, twelve)) }).collect();
    if all.is_empty() { "closed".into() } else { all.join(", ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: u32, h: u32, m: u32) -> u32 { day * DAY + h * 60 + m }

    #[test]
    fn open_and_closed_to_the_minute() {
        let h = Hours { spans: alloc::vec![(at(0, 9, 0), 9 * 60), (at(5, 20, 0), 6 * 60)], ..Default::default() };
        assert_eq!(h.state(at(0, 8, 59)), State::Closed(Some(at(0, 9, 0))));
        assert_eq!(h.state(at(0, 9, 0)), State::Open(Some(at(0, 18, 0))));
        assert_eq!(h.state(at(0, 17, 59)), State::Open(Some(at(0, 18, 0))));
        assert_eq!(h.state(at(0, 18, 0)), State::Closed(Some(at(5, 20, 0))));
        assert_eq!(h.state(at(6, 1, 59)), State::Open(Some(at(6, 2, 0))));
        assert_eq!(h.state(at(6, 2, 0)), State::Closed(Some(at(0, 9, 0))));
    }

    #[test]
    fn over_the_end_of_the_week() {
        let h = Hours { spans: alloc::vec![(0, 60), (at(6, 22, 0), 2 * 60)], ..Default::default() };
        assert_eq!(h.state(at(6, 23, 0)), State::Open(Some(60)));
        assert_eq!(h.state(30), State::Open(Some(60)));
        let night = Hours { spans: alloc::vec![(at(6, 22, 0), 4 * 60)], ..Default::default() };
        assert_eq!(night.state(at(0, 1, 0)), State::Open(Some(at(0, 2, 0))));
        assert_eq!(night.state(at(0, 2, 0)), State::Closed(Some(at(6, 22, 0))));
        let always = Hours { spans: alloc::vec![(0, WEEK)], ..Default::default() };
        assert_eq!([always.state(0), always.state(WEEK - 1)], [State::Open(None); 2]);
        assert_eq!(Hours { text: "by appointment".into(), ..Default::default() }.state(5), State::Unknown);
        assert_eq!(Hours::default().state(5), State::Closed(None));
    }

    #[test]
    fn in_words() {
        // 23 December 2026 was a Wednesday.
        assert_eq!(minute(1_797_984_000 + 14 * 3600 + 20 * 60 + 59), at(2, 14, 20));
        assert_eq!([moment(at(2, 14, 20), false), moment(at(2, 14, 20), true), moment(at(6, 0, 5), true)], ["Wed 14:20", "Wed 2:20 pm", "Sun 12:05 am"]);
        let say = |s, now| brief(s, now, false);
        assert_eq!(say(State::Open(Some(at(2, 18, 0))), at(2, 14, 0)), "open until 18:00");
        assert_eq!(say(State::Open(Some(at(3, 2, 0))), at(2, 22, 0)), "open until 2:00");
        assert_eq!(say(State::Closed(Some(at(3, 8, 0))), at(2, 22, 0)), "closed, opens Thu 8:00");
        // The same day of next week isn't today.
        assert_eq!(say(State::Closed(Some(at(2, 8, 0))), at(2, 22, 0)), "closed, opens Wed 8:00");
        let h = Hours { spans: alloc::vec![(0, DAY), (at(1, 9, 0), 210), (at(1, 14, 0), 240), (at(4, 18, 0), 480)], ..Default::default() };
        assert_eq!([day(&h, 0, false), day(&h, 1, false), day(&h, 2, false), day(&h, 4, true)], ["all day", "9:00 to 12:30, 14:00 to 18:00", "closed", "6 pm to 2 am"]);
    }
}
