//! The pages of what is near: nine things people look for, the nearest of each, and
//! when a place is open.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use precursor_appkit_core::keys::Key;

use crate::atlas::{about, capital, Atlas, Page};
use crate::canvas::{Rect, P};
use crate::font::{self, BOLD, PLAIN_TEXT, TITLE, WIDE};
use crate::format::Kind;
use crate::hours::{self, brief, moment, Hours, State, DAY, DAYS, WEEK};
use crate::near::{self, Near, GROUPS};
use crate::pages::{chosen, first, foot, head, more, EDGE, tall};
use crate::route::{wind, WINDS};
use crate::saved::Place;
use crate::say;
use crate::search::record;
use crate::signs;

/// How many of a kind are listed, and how far one would go: 25 km on the island.
const MOST: usize = 40;
const REACH: i64 = 50_000;

/// One line of the list.
pub(crate) struct Row {
    pub near: Near,
    name: String,
    /// "cafe, open until 18:00".
    line: String,
}

impl Atlas {
    /// The clock of the device, in seconds of local time since 1970. `None`: it isn't set.
    pub fn clock(&mut self, now: Option<u64>) { (self.clock, self.now) = (now.map(hours::minute), now.map(|s| s / 60)); }

    /// The minute of the week that is asked about: now, or another one.
    fn moment(&self) -> Option<u32> { self.when.or(self.clock) }

    pub(crate) fn open_kinds(&mut self) {
        self.when = None;
        if !near::known(&self.map) {
            self.word = "This map was made before Atlas could look for that. Get it again from your computer.".into();
            return;
        }
        self.artist.forget();
        self.map.forget_tiles();
        let at = self.centre;
        let nearest = (0..GROUPS.len()).map(|g| near::nearest(&mut self.map, g, at, REACH, 1, |_, _| true).first().map(|n| n.at)).collect();
        self.open = Page::Kinds { nearest, sel: 0 };
    }

    pub(crate) fn on_kinds(&mut self, key: Key, nearest: Vec<Option<P>>, mut sel: usize) {
        match key {
            Key::Up => sel = sel.saturating_sub(1),
            Key::Down => sel = (sel + 1).min(GROUPS.len() - 1),
            Key::Backspace => return,
            Key::Enter => return self.list_near(sel, false),
            _ => {}
        }
        self.open = Page::Kinds { nearest, sel };
    }

    fn list_near(&mut self, group: usize, only_open: bool) {
        self.artist.forget();
        self.map.forget_tiles();
        let (at, now, twelve) = (self.centre, self.moment(), self.twelve);
        let found = near::nearest(&mut self.map, group, at, REACH, MOST, |map, n| {
            !only_open || now.zip(n.hours).and_then(|(now, h)| Some(hours::read(map, h)?.state(now))).is_some_and(|s| matches!(s, State::Open(_)))
        });
        let mut list = Vec::with_capacity(found.len());
        for n in found {
            let name = n.record.and_then(|r| record(&mut self.map, r)).map(|r| r.name).unwrap_or_default();
            let mut line = if name.is_empty() { String::new() } else { capital(n.kind.name()) };
            let when = self.when_open(n.kind, n.hours, now, twelve);
            if !when.is_empty() {
                line = if line.is_empty() { capital(&when) } else { format!("{line}, {when}") };
            }
            list.push(Row { near: n, name: if name.is_empty() { capital(n.kind.name()) } else { name }, line });
        }
        self.open = Page::Near { group, only_open, list, sel: 0 };
    }

    fn when_open(&mut self, kind: Kind, id: Option<u32>, now: Option<u32>, twelve: bool) -> String {
        match (id.and_then(|h| hours::read(&mut self.map, h)), now) {
            (Some(h), _) if h.always() => "open day and night".into(),
            (Some(h), Some(now)) => Some(brief(h.state(now), now, twelve)).filter(|b| !b.is_empty()).unwrap_or_else(|| "see its hours".into()),
            (Some(_), None) => "see its hours".into(),
            (None, _) if near::keeps_hours(kind) => "hours not known".into(),
            _ => String::new(),
        }
    }

    pub(crate) fn on_near(&mut self, key: Key, group: usize, mut only_open: bool, mut list: Vec<Row>, mut sel: usize) {
        match key {
            Key::Up => sel = sel.saturating_sub(1),
            Key::Down => sel = (sel + 1).min(list.len().saturating_sub(1)),
            Key::Left | Key::Right => {
                // To the next full hour, or the one before. Without a clock from Saturday noon.
                let now = self.moment().unwrap_or(5 * DAY + 11 * 60);
                let hour = now / 60;
                let to = if key == Key::Right { hour + 1 } else if now % 60 > 0 { hour } else { hour + WEEK / 60 - 1 };
                self.when = Some(to % (WEEK / 60) * 60);
                return self.list_near(group, only_open);
            }
            Key::Char('n' | 'N') => {
                self.when = None;
                return self.list_near(group, only_open);
            }
            Key::Char('o' | 'O') => {
                if self.moment().is_none() {
                    self.word = "The clock isn't set. Left and Right choose a day and an hour.".into();
                } else {
                    only_open = !only_open;
                    return self.list_near(group, only_open);
                }
            }
            Key::Backspace => {
                self.open_kinds();
                if let Page::Kinds { sel, .. } = &mut self.open {
                    *sel = group;
                }
                return;
            }
            Key::Enter if sel < list.len() => {
                let row = list.swap_remove(sel);
                self.jump(row.near.at, self.shift.min(1));
                let line = self.town_line(&row.near);
                let line = self.with_hours(line, Some(&row.near));
                self.card_of(Place { at: row.near.at, name: row.name }, line, Some(row.near));
                return;
            }
            _ => {}
        }
        self.open = Page::Near { group, only_open, list, sel };
    }

    pub(crate) fn open_hours(&mut self, name: String, id: u32) {
        match hours::read(&mut self.map, id) {
            Some(hours) => self.open = Page::Hours { name, hours },
            None => self.word = "The hours can't be read".into(),
        }
    }

    pub(crate) fn paint_kinds(&mut self, nearest: &[Option<P>], sel: usize) {
        head(&mut self.page, "What's near");
        let (centre, miles) = (self.centre, self.miles);
        let mut far = Vec::new();
        for n in nearest {
            far.push(match n {
                Some(p) => (say::distance(self.map.header.decimetres(centre, *p) as u64, miles), WINDS[wind((p.0 - centre.0, p.1 - centre.1)) as usize]),
                None => ("none".into(), ""),
            });
        }
        let c = &mut self.page;
        for (i, (name, _)) in GROUPS.iter().enumerate() {
            let y = 38 + i as i32 * tall();
            chosen(c, Rect::new(4, y, c.w - 5, y + tall() - 3), i == sel);
            for (k, &row) in near::sign(i).iter().enumerate() {
                c.put_bits(EDGE + 2, y + 13 + k as i32, row as u32, true);
            }
            TITLE.text(c, 34, y + 11, name);
            let (d, w) = &far[i];
            BOLD.text_right(c, c.w - EDGE, y + 5, d);
            PLAIN_TEXT.text_right(c, c.w - EDGE, y + 20, w);
        }
        if !font::is_big() {
            PLAIN_TEXT.wrap(c, EDGE, 38 + GROUPS.len() as i32 * tall() + 10, c.w - 2 * EDGE, 3, "Counted in a straight line from the cross on the map. Shown is the nearest of each.");
        }
        foot(c, &["Enter list them", "Backspace the map"]);
    }

    pub(crate) fn paint_near(&mut self, group: usize, only_open: bool, list: &[Row], sel: usize) {
        head(&mut self.page, GROUPS[group].0);
        let (centre, miles) = (self.centre, self.miles);
        let when = match (self.when, self.clock) {
            (Some(m), _) => format!("At {}", moment(m, self.twelve)),
            (None, Some(m)) => format!("Now, {}", moment(m, self.twelve)),
            _ => "The clock isn't set".into(),
        };
        let keeps = !matches!(GROUPS[group].1, Kind::Drinking | Kind::Bench);
        let c = &mut self.page;
        let mut y = 38;
        if keeps {
            BOLD.text(c, EDGE, y, &when);
            PLAIN_TEXT.text_right(c, c.w - EDGE, y, if only_open { "Only what is open" } else { "All of them" });
            y = 56;
        }
        if list.is_empty() {
            let (what, tip) = if only_open { ("Nothing here is sure to be open then", "O shows all of them, with what is known. Left and Right choose another hour.") } else { ("There is none on this map", "Not near here, at least. Nobody may have told the map yet.") };
            let y = TITLE.wrap(c, EDGE, y + 12, c.w - 2 * EDGE, 2, what) + 6;
            PLAIN_TEXT.wrap(c, EDGE, y, c.w - 2 * EDGE, 4, tip);
        }
        let rows = ((c.h - y - 22) / tall()) as usize;
        let from = first(sel, list.len(), rows);
        for (i, r) in list.iter().enumerate().skip(from).take(rows) {
            let top = y + (i - from) as i32 * tall();
            let c = &mut self.page;
            chosen(c, Rect::new(4, top, c.w - 5, top + tall() - 3), i == sel);
            for (k, &row) in signs::for_kind(r.near.kind).iter().enumerate() {
                c.put_bits(EDGE, top + 12 + k as i32, row as u32, true);
            }
            let far = say::distance(self.map.header.decimetres(centre, r.near.at) as u64, miles);
            BOLD.text_right(c, c.w - EDGE, top + 5, &far);
            let w = WINDS[wind((r.near.at.0 - centre.0, r.near.at.1 - centre.1)) as usize];
            PLAIN_TEXT.text_right(c, c.w - EDGE, top + 20, w);
            TITLE.text(c, 30, top + if r.line.is_empty() { 11 } else { 3 }, &TITLE.fit(&r.name, c.w - EDGE - 30 - 10 - BOLD.width(&far)));
            PLAIN_TEXT.text(c, 30, top + 20, &PLAIN_TEXT.fit(&r.line, c.w - EDGE - 30 - 10 - PLAIN_TEXT.width(w)));
        }
        let c = &mut self.page;
        more(c, from, rows, list.len(), y, y + rows as i32 * tall());
        if keeps {
            foot(c, &["Enter see it", if only_open { "O show all" } else { "O only open" }, "Left Right hour", "N now"]);
        } else {
            foot(c, &["Enter see it", "Backspace other things"]);
        }
        self.say_word();
    }

    pub(crate) fn paint_hours(&mut self, name: &str, h: &Hours) {
        head(&mut self.page, name);
        let (now, twelve) = (self.clock, self.twelve);
        let c = &mut self.page;
        let w = c.w;
        let mut y = 44;
        if h.text.is_empty() {
            let state = match now {
                Some(now) => capital(&brief(h.state(now), now, twelve)),
                None => "The clock isn't set, so see for yourself".to_string(),
            };
            y = WIDE.wrap(c, EDGE, y, w - 2 * EDGE, 2, &state) + 12;
            for (i, d) in DAYS.iter().enumerate() {
                let today = now.is_some_and(|n| n / DAY == i as u32);
                if today {
                    c.frame(Rect::new(4, y - 6, w - 5, y + 18), true);
                }
                let text = hours::day(h, i as u32, twelve);
                BOLD.text(c, EDGE, y, d);
                y = if today { BOLD } else { PLAIN_TEXT }.wrap(c, 104, y, w - 104 - EDGE, 3, &capital(&text)) + 14;
            }
        } else {
            y = BOLD.wrap(c, EDGE, y, w - 2 * EDGE, 2, "This is how it was written down:") + 8;
            y = TITLE.wrap(c, EDGE, y, w - 2 * EDGE, 8, &h.text) + 12;
            y = PLAIN_TEXT.wrap(c, EDGE, y, w - 2 * EDGE, 3, "Atlas can't work out from that whether it is open now.") + 8;
        }
        if h.holidays {
            y = BOLD.wrap(c, EDGE, y, w - 2 * EDGE, 2, "Public holidays are different.") + 8;
        }
        PLAIN_TEXT.wrap(c, EDGE, y, w - 2 * EDGE, 3, "Hours are as old as the map, and someone told them to it. A look at the door is surer.");
        foot(c, &["Any key the map"]);
    }

    /// "Cafe in Harrowmere" and, if anyone knows, "open until 18:00".
    pub(crate) fn with_hours(&mut self, line: String, near: Option<&Near>) -> String {
        let Some(n) = near.filter(|n| n.hours.is_some()) else { return line };
        let words = self.when_open(n.kind, n.hours, self.clock, self.twelve);
        if line.is_empty() { words } else { format!("{line}, {words}") }
    }

    fn town_line(&mut self, n: &Near) -> String {
        let Some(r) = n.record.and_then(|r| record(&mut self.map, r)) else { return String::new() };
        let town = r.town.and_then(|t| record(&mut self.map, t)).map(|t| t.name).unwrap_or_default();
        about(n.kind.name(), &town, r.near)
    }
}
