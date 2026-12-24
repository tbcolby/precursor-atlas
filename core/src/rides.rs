//! The pages of buses and trains: stops around the cross, what leaves next, where it
//! goes, and a way with a ride in it.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use precursor_appkit_core::keys::Key;

use crate::atlas::{Atlas, Page};
use crate::canvas::{distance, Rect, P};
use crate::font::{self, BOLD, PLAIN_TEXT, TITLE, WIDE};
use crate::format::{Mode, TIMES};
use crate::hours::{clock, DAYS};
use crate::pages::{chosen, first, foot, head, more, EDGE, tall};
use crate::route;
use crate::saved::{Journey, Place};
use crate::say;
use crate::times::{self, Fits, Times, Trip};
use crate::trip;

/// How far one walks to a stop, in metres, and how many are tried.
const REACH: u32 = 1300;
const MOST: usize = 16;
/// Stops with one name this near to each other, in metres, are one: the two sides of a street.
const SAME: u32 = 250;
/// Rows on a board.
const ROWS: usize = 40;
const DAY: u32 = 1440;
const OLD: &str = "This map has no timetable. On your computer, bake adds one from the file your transit agency publishes.";

/// A stop, or some that have the same name.
pub(crate) struct Halt {
    place: Place,
    stops: Vec<u16>,
    /// "Bus 2, Bus 4".
    lines: String,
    far: i64,
}

pub(crate) struct Leaving {
    row: times::Row,
    /// "Bus 4 to Harrowmere".
    text: String,
}

/// A part of a journey.
#[derive(Clone)]
pub(crate) enum Part {
    Walk { from: Place, to: Place, min: i32 },
    Ride { text: String, off: String, stops: u8, arrives: i32, of: (u16, u16, i8, u8) },
    There { to: Place },
}

/// A way with a ride in it, and what is asked.
#[derive(Clone)]
pub(crate) struct Going {
    from: Place,
    to: Place,
    parts: Vec<(i32, Part)>,
    leaves: i32,
    /// Minutes, straight there on foot.
    on_foot: Option<u32>,
    /// The minutes that were asked for before this one.
    past: Vec<u64>,
    /// The minute this one was asked for, if not now.
    asked: Option<u64>,
}

pub(crate) enum Buses {
    Halts { list: Vec<Halt>, sel: usize },
    Board { name: String, stops: Vec<u16>, list: Vec<Leaving>, sel: usize },
    Trail { title: String, list: Vec<(i32, Place)>, sel: usize, back: Box<Buses> },
    Going { going: Going, sel: usize },
}

/// When it is for a question: the day and the minute, and if there are no times for that
/// day, a word about the one that stands in for it.
struct When {
    day: u32,
    minute: i32,
    /// Is it now?
    now: bool,
    note: String,
}

impl Atlas {
    pub(crate) fn has_times(&self) -> bool { self.map.section_len(TIMES) > 0 }

    /// The minute that is asked about, counted from 1970.
    fn asked(&self, t: &Times) -> u64 {
        // Without a clock: a Monday at nine.
        self.asked.or(self.now).unwrap_or(((t.from + (11 - t.from % 7) % 7) * DAY + 540) as u64)
    }

    fn when(&self, t: &Times) -> When {
        let at = self.asked(t);
        let day = (at / DAY as u64) as u32;
        let date = |d: u32| say::date(d as u64 * 86_400);
        let note = match t.fits(day) {
            _ if self.asked.is_none() && self.now.is_none() => "The clock isn't set, so this is for a Monday at 9.".into(),
            Fits::Yes => String::new(),
            Fits::Early => format!("These times begin on {}. Until then it may be different.", date(t.from)),
            Fits::Late => format!("These times ended on {}. Look at the stop for new ones.", date(t.last())),
        };
        When { day: t.stand_in(day), minute: (at % DAY as u64) as i32, now: self.asked.is_none() && self.now.is_some(), note }
    }

    /// "Wed 2:20 pm", and "now" if it is.
    fn moment_of(&self, t: &Times) -> String {
        let at = self.asked(t);
        let day = DAYS[((at / DAY as u64 + 3) % 7) as usize];
        let text = format!("{} {}", &day[..3], clock((at % DAY as u64) as u32, self.twelve));
        if self.asked.is_none() && self.now.is_some() { format!("Now, {text}") } else { text }
    }

    /// Room for a search in the timetable.
    fn times(&mut self) -> Option<Times> {
        self.artist.forget();
        self.map.for_rides();
        let t = times::open(&mut self.map);
        if t.is_none() {
            self.word = if self.has_times() { "The timetable can't be read" } else { OLD }.into();
        }
        t
    }

    fn place_of(&mut self, t: &Times, stop: u16) -> Place { Place { at: t.stop(&mut self.map, stop).map_or((0, 0), |s| s.at), name: t.stop_name(&mut self.map, stop) } }

    /// Stops within `most` metres of a place, those with the same name as one.
    fn halts(&mut self, t: &Times, at: P, reach: u32) -> Vec<Halt> {
        let units = |m: u32, map: &crate::map::Map| map.header.units(m, at.1) as i64;
        let (reach, same) = (units(reach, &self.map), units(SAME, &self.map));
        let mut out: Vec<Halt> = Vec::new();
        for (far, id) in t.nearest(&mut self.map, at, reach, 40) {
            let place = self.place_of(t, id);
            match out.iter().position(|h| h.place.name == place.name && distance(h.place.at, place.at) < same) {
                Some(i) => out[i].stops.push(id),
                None if out.len() < 24 => out.push(Halt { place, stops: alloc::vec![id], lines: String::new(), far }),
                None => {}
            }
        }
        for h in &mut out {
            let lines: Vec<String> = t.lines_at(&mut self.map, &h.stops).into_iter().take(8).map(|l| t.line_name(&mut self.map, l)).collect();
            h.lines = lines.join(", ");
        }
        out
    }

    pub(crate) fn open_buses(&mut self) {
        self.asked = None;
        let at = self.centre;
        let Some(t) = self.times() else { return };
        let list = self.halts(&t, at, 40_000);
        if list.is_empty() && self.going.is_none() {
            self.word = "There is no stop near here".into();
            return;
        }
        self.open = Page::Buses(Buses::Halts { list, sel: 0 });
    }

    pub(crate) fn board_at(&mut self, at: P) {
        self.asked = None;
        let Some(t) = self.times() else { return };
        // The nearest, and all that have its name.
        match self.halts(&t, at, SAME).into_iter().next() {
            Some(h) => self.board(h.place.name, h.stops),
            None => self.word = "There is no stop near here".into(),
        }
    }

    fn board(&mut self, name: String, stops: Vec<u16>) {
        let Some(t) = self.times() else { return };
        let when = self.when(&t);
        let rows = t.next(&mut self.map, &stops, when.day, when.minute, ROWS);
        let list = rows.into_iter().map(|row| Leaving { text: self.line_to(&t, row.line, row.head), row }).collect();
        self.open = Page::Buses(Buses::Board { name, stops, list, sel: 0 });
    }

    fn line_to(&mut self, t: &Times, line: u16, head: u32) -> String {
        let (line, head) = (t.line_name(&mut self.map, line), t.text(&mut self.map, head));
        if head.is_empty() { line } else { format!("{line} to {head}") }
    }

    fn trail(&mut self, (pattern, trip, day, from): (u16, u16, i8, u8), title: String, back: Buses) {
        let Some(t) = self.times() else { return };
        let list = t.onward(&mut self.map, pattern, trip, day, from).into_iter().map(|(at, s)| (at, self.place_of(&t, s))).collect();
        self.open = Page::Buses(Buses::Trail { title, list, sel: 0, back: Box::new(back) });
    }

    /// From the page of a way: the same by bus and train.
    pub(crate) fn ride(&mut self) {
        let Some((from, to)) = self.trip.as_ref().map(|t| (t.journey.from.clone(), t.journey.to.clone())) else { return };
        self.asked = None;
        let going = Going { from, to, parts: Vec::new(), leaves: 0, on_foot: None, past: Vec::new(), asked: None };
        match self.look_for(going) {
            Ok(going) => self.open = Page::Buses(Buses::Going { going, sel: 0 }),
            Err(why) => {
                self.word = why;
                self.open = Page::Route;
            }
        }
    }

    /// The way that is there first, from the minute that is asked about.
    fn look_for(&mut self, mut g: Going) -> Result<Going, String> {
        let t = self.times().ok_or(OLD)?;
        let when = self.when(&t);
        let map = &mut self.map;
        let start = t.on_foot(map, g.from.at, REACH, MOST);
        if start.is_empty() {
            return Err("No bus or train stops within a walk of the start".into());
        }
        let end = t.on_foot(map, g.to.at, REACH, MOST);
        if end.is_empty() {
            return Err("No bus or train stops within a walk of the end".into());
        }
        if g.on_foot.is_none() {
            let spots = trip::spot(map, g.from.at, Mode::Foot).zip(trip::spot(map, g.to.at, Mode::Foot));
            g.on_foot = spots.and_then(|(a, b)| route::cost(map, &a, &b, Mode::Foot)).map(|c| c.div_ceil(600));
        }
        let found = t.journey(map, &start, &end, when.day, when.minute).ok_or("Nothing goes there within a day, not even with two changes")?;
        // Walking is as quick, and never late.
        if g.past.is_empty() && self.asked.is_none() && g.on_foot.is_some_and(|w| when.minute + w as i32 <= found.arrives) {
            return Err(format!("On foot you are there first: it takes {}", say::time(g.on_foot.unwrap_or(0) * 600)));
        }
        g.leaves = found.leaves;
        g.asked = self.asked;
        g.parts = self.parts(&t, &g, found);
        Ok(g)
    }

    fn parts(&mut self, t: &Times, g: &Going, found: Trip) -> Vec<(i32, Part)> {
        let mut out = Vec::new();
        let (mut at, mut now, mut before) = (g.from.clone(), found.leaves, 0);
        for r in &found.rides {
            let on = self.place_of(t, r.from);
            let off = self.place_of(t, r.to);
            // The walk to the first stop ends when the bus goes; at a change it begins at once.
            let min = if out.is_empty() { r.leaves - now } else { self.minutes(t, before, r.from) };
            if min > 0 {
                out.push((now, Part::Walk { from: at, to: on, min }));
            }
            let (line, head) = t.about(&mut self.map, r.pattern);
            let text = self.line_to(t, line, head);
            out.push((r.leaves, Part::Ride { text, off: off.name.clone(), stops: r.off - r.on, arrives: r.arrives, of: (r.pattern, r.trip, r.day, r.on) }));
            (at, now, before) = (off, r.arrives, r.to);
        }
        if found.arrives > now {
            out.push((now, Part::Walk { from: at, to: g.to.clone(), min: found.arrives - now }));
        }
        out.push((found.arrives, Part::There { to: g.to.clone() }));
        out
    }

    /// On foot from one stop to another at a change.
    fn minutes(&mut self, t: &Times, from: u16, to: u16) -> i32 {
        let Some(s) = t.stop(&mut self.map, from) else { return 0 };
        t.walks(&mut self.map, &s).into_iter().find(|w| w.0 == to).map_or(0, |w| w.1 as i32)
    }

    pub(crate) fn on_buses(&mut self, key: Key, page: Buses) {
        let step = |sel: &mut usize, n: usize| match key {
            Key::Up => *sel = sel.saturating_sub(1),
            Key::Down => *sel = (*sel + 1).min(n.saturating_sub(1)),
            _ => {}
        };
        self.open = Page::Buses(match page {
            Buses::Halts { mut list, mut sel } => {
                let own = self.going.is_some() as usize;
                step(&mut sel, list.len() + own);
                match key {
                    Key::Backspace => return,
                    Key::Enter if sel < own => {
                        if let Some(going) = self.going.take() {
                            self.asked = going.asked;
                            self.open = Page::Buses(Buses::Going { going, sel: 0 });
                        }
                        return;
                    }
                    Key::Enter if sel - own.min(sel) < list.len() => {
                        let h = list.swap_remove(sel - own);
                        return self.board(h.place.name, h.stops);
                    }
                    Key::Char('m' | 'M') if sel >= own && sel - own < list.len() => {
                        let h = list.swap_remove(sel - own);
                        self.jump(h.place.at, self.shift.min(1));
                        return self.card_of(h.place, h.lines, None);
                    }
                    _ => Buses::Halts { list, sel },
                }
            }
            Buses::Board { name, stops, mut list, mut sel } => {
                step(&mut sel, list.len());
                match key {
                    Key::Backspace => return self.open_buses(),
                    Key::Left | Key::Right => {
                        let Some(t) = self.times() else { return };
                        self.asked = Some(hour(self.asked(&t), key == Key::Right));
                        return self.board(name, stops);
                    }
                    Key::Char('n' | 'N') => {
                        self.asked = None;
                        return self.board(name, stops);
                    }
                    Key::Enter if sel < list.len() => {
                        let l = &list[sel];
                        let (of, title) = ((l.row.pattern, l.row.trip, l.row.day, l.row.pos), l.text.clone());
                        return self.trail(of, title, Buses::Board { name, stops, list: core::mem::take(&mut list), sel });
                    }
                    _ => Buses::Board { name, stops, list, sel },
                }
            }
            Buses::Trail { title, mut list, mut sel, back } => {
                step(&mut sel, list.len());
                match key {
                    Key::Backspace => *back,
                    Key::Enter if sel < list.len() => {
                        if let Buses::Going { going, .. } = *back {
                            self.going = Some(going);
                        }
                        let place = list.swap_remove(sel).1;
                        self.jump(place.at, self.shift.min(1));
                        return self.card_of(place, title, None);
                    }
                    _ => Buses::Trail { title, list, sel, back },
                }
            }
            Buses::Going { going, mut sel } => {
                step(&mut sel, going.parts.len());
                match key {
                    Key::Backspace => {
                        self.going = Some(going);
                        if self.trip.is_some() {
                            self.fit();
                            self.open = Page::Route;
                        }
                        return;
                    }
                    Key::Left | Key::Right | Key::Char('n' | 'N') => {
                        let (going, sel) = self.another_time(going, key);
                        Buses::Going { going, sel }
                    }
                    Key::Enter => match going.parts.get(sel).cloned() {
                        Some((_, Part::Walk { from, to, .. })) => {
                            self.going = Some(going);
                            self.mode = Mode::Foot;
                            return self.go(Journey::between(from, to), false);
                        }
                        Some((_, Part::Ride { text, of, .. })) => return self.trail(of, text, Buses::Going { going, sel }),
                        _ => Buses::Going { going, sel },
                    },
                    _ => Buses::Going { going, sel },
                }
            }
        });
    }

    /// The one after this, the one before, or the first from now on.
    fn another_time(&mut self, mut g: Going, key: Key) -> (Going, usize) {
        let Some(t) = self.times() else { return (g, 0) };
        let was = self.asked;
        let asked = self.asked(&t);
        let leaves = (asked / DAY as u64 * DAY as u64).saturating_add_signed(g.leaves as i64);
        let old = g.clone();
        match key {
            Key::Right => {
                g.past.push(asked);
                self.asked = Some(leaves + 1);
            }
            Key::Left => self.asked = Some(g.past.pop().unwrap_or(leaves.saturating_sub(60))),
            _ => {
                g.past.clear();
                self.asked = None;
            }
        }
        match self.look_for(g) {
            Ok(new) if key == Key::Left && new.leaves == old.leaves && self.asked.map(|a| a / DAY as u64) == Some(asked / DAY as u64) => {
                self.word = "Nothing leaves in the hour before that".into();
                self.asked = was;
                (old, 0)
            }
            Ok(new) => (new, 0),
            Err(why) => {
                self.word = why;
                self.asked = was;
                (old, 0)
            }
        }
    }

    pub(crate) fn paint_buses(&mut self, page: &Buses) {
        match page {
            Buses::Halts { list, sel } => self.paint_halts(list, *sel),
            Buses::Board { name, list, sel, .. } => self.paint_board(name, list, *sel),
            Buses::Trail { title, list, sel, .. } => {
                head(&mut self.page, title);
                let twelve = self.twelve;
                let c = &mut self.page;
                let rows = ((c.h - 40 - 24) / 26) as usize;
                let from = first(*sel, list.len(), rows);
                for (i, (at, place)) in list.iter().enumerate().skip(from).take(rows) {
                    let y = 38 + (i - from) as i32 * 26;
                    chosen(c, Rect::new(4, y, c.w - 5, y + 24), i == *sel);
                    BOLD.text_right(c, 72, y + 7, &clock(at.rem_euclid(DAY as i32) as u32, twelve));
                    TITLE.text(c, 84, y + 5, &TITLE.fit(&place.name, c.w - 84 - EDGE));
                }
                more(c, from, rows, list.len(), 38, 38 + rows as i32 * 26);
                foot(c, &["Enter the stop on the map", "Backspace back"]);
            }
            Buses::Going { going, sel } => self.paint_going(going, *sel),
        }
        self.say_word();
    }

    fn paint_halts(&mut self, list: &[Halt], sel: usize) {
        head(&mut self.page, "Buses and trains");
        let own = self.going.as_ref().map(|g| format!("To {}", g.to.name));
        let miles = self.miles;
        let centre = self.centre;
        let c = &mut self.page;
        let n = list.len() + own.is_some() as usize;
        let rows = ((c.h - 38 - 24) / tall()) as usize;
        let from = first(sel, n, rows);
        for i in from..n.min(from + rows) {
            let y = 38 + (i - from) as i32 * tall();
            chosen(c, Rect::new(4, y, c.w - 5, y + tall() - 3), i == sel);
            let (name, line, far) = match (&own, i) {
                (Some(o), 0) => (&o[..], "The ride you looked up", String::new()),
                _ => {
                    let h = &list[i - own.is_some() as usize];
                    let far = if h.far < 8 { "here".into() } else { say::distance(self.map.header.decimetres(centre, h.place.at) as u64, miles) };
                    (&h.place.name[..], &h.lines[..], far)
                }
            };
            BOLD.text_right(c, c.w - EDGE, y + 5, &far);
            TITLE.text(c, EDGE, y + 3, &TITLE.fit(name, c.w - 2 * EDGE - 10 - BOLD.width(&far)));
            PLAIN_TEXT.text(c, EDGE, y + 20, &PLAIN_TEXT.fit(line, c.w - 2 * EDGE));
        }
        more(c, from, rows, n, 38, 38 + rows as i32 * tall());
        foot(c, &["Enter what leaves next", "M on the map", "Backspace"]);
    }

    /// Whose times they are and whether they are for this day, at the foot of a page.
    fn note(&mut self, t: &Times, y: i32) {
        let note = self.when(t).note;
        let credit = t.credit(&mut self.map);
        let c = &mut self.page;
        let room = c.w - 2 * EDGE;
        if !note.is_empty() {
            BOLD.wrap(c, EDGE, y, room, 2, &note);
        } else {
            let whose = if credit.is_empty() { "Times as planned. Atlas can't know who is late.".into() } else { format!("Times as planned by {credit}.{}", if font::is_big() { "" } else { " Atlas can't know who is late." }) };
            PLAIN_TEXT.wrap(c, EDGE, y, room, 2, &whose);
        }
    }

    fn paint_board(&mut self, name: &str, list: &[Leaving], sel: usize) {
        head(&mut self.page, name);
        let Some(t) = times::open(&mut self.map) else { return };
        let (when, moment, twelve) = (self.when(&t), self.moment_of(&t), self.twelve);
        let c = &mut self.page;
        BOLD.text(c, EDGE, 38, &moment);
        let y = 58;
        let rows = ((c.h - y - 24 - 36) / 26) as usize;
        if list.is_empty() {
            TITLE.wrap(c, EDGE, y + 12, c.w - 2 * EDGE, 3, "Nothing leaves from here in the next 24 hours");
        }
        let from = first(sel, list.len(), rows);
        for (i, l) in list.iter().enumerate().skip(from).take(rows) {
            let top = y + (i - from) as i32 * 26;
            chosen(c, Rect::new(4, top, c.w - 5, top + 24), i == sel);
            BOLD.text_right(c, 72, top + 7, &clock(l.row.at.rem_euclid(DAY as i32) as u32, twelve));
            let wait = l.row.at - when.minute;
            let soon = if when.now && wait < 60 { if wait == 0 { "now".into() } else { format!("{wait} min") } } else { String::new() };
            PLAIN_TEXT.text_right(c, c.w - EDGE, top + 7, &soon);
            TITLE.text(c, 84, top + 5, &TITLE.fit(&l.text, c.w - 84 - EDGE - 8 - PLAIN_TEXT.width(&soon)));
        }
        more(c, from, rows, list.len(), y, y + rows as i32 * 26);
        let h = c.h;
        self.note(&t, h - 54);
        foot(&mut self.page, &["Enter its stops", "Left Right hour", "N now", "Backspace"]);
    }

    fn paint_going(&mut self, g: &Going, sel: usize) {
        head(&mut self.page, &format!("To {}", g.to.name));
        let Some(t) = times::open(&mut self.map) else { return };
        let twelve = self.twelve;
        let day = self.moment_of(&t).replace("Now, ", "");
        let end = g.parts.last().map_or(0, |p| p.0);
        let c = &mut self.page;
        let room = c.w - 2 * EDGE;
        let hour = |m: i32| clock(m.rem_euclid(DAY as i32) as u32, twelve);
        WIDE.text(c, EDGE, 38, &WIDE.fit(&format!("{} to {}", hour(g.leaves), hour(end)), room));
        let long = say::time((end - g.leaves).max(0) as u32 * 600);
        let line = match g.on_foot {
            Some(w) => format!("{long}. On foot {}. Asked for {day}", say::time(w * 600)),
            None => format!("{long}. Asked for {day}"),
        };
        PLAIN_TEXT.text(c, EDGE, 60, &PLAIN_TEXT.fit(&line, room));
        let y = 80;
        let rows = ((c.h - y - 24 - 36) / tall()) as usize;
        let from = first(sel, g.parts.len(), rows);
        for (i, (at, part)) in g.parts.iter().enumerate().skip(from).take(rows) {
            let top = y + (i - from) as i32 * tall();
            chosen(c, Rect::new(4, top, c.w - 5, top + tall() - 3), i == sel);
            let (what, more) = match part {
                Part::Walk { to, min, .. } => (format!("Walk to {}", to.name), format!("{min} min")),
                Part::Ride { text, off, stops, arrives, .. } => (text.clone(), format!("Off at {off}, {}, {} {}", hour(*arrives), stops, if *stops == 1 { "stop" } else { "stops" })),
                Part::There { to } => (format!("There: {}", to.name), String::new()),
            };
            let low = if more.is_empty() { 8 } else { 0 };
            BOLD.text_right(c, 72, top + 5 + low, &hour(*at));
            TITLE.text(c, 84, top + 3 + low, &TITLE.fit(&what, c.w - 84 - EDGE));
            PLAIN_TEXT.text(c, 84, top + 20, &PLAIN_TEXT.fit(&more, c.w - 84 - EDGE));
        }
        more(c, from, rows, g.parts.len(), y, y + rows as i32 * tall());
        let h = c.h;
        self.note(&t, h - 54);
        foot(&mut self.page, &["Enter more", "Left Right other times", "N now", "Backspace"]);
    }
}

/// To the next full hour, or the one before.
fn hour(at: u64, on: bool) -> u64 {
    let hour = at / 60;
    (if on { hour + 1 } else if at % 60 > 0 { hour } else { hour.saturating_sub(1) }) * 60
}
