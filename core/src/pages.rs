//! What each page looks like. Every dot is drawn here, with the app's own letters.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::atlas::{about, capital, Aim, Atlas, Corner, Do, Item, Page, MENU, STARTS, strip};
use crate::canvas::{clip_line, distance, isqrt, Canvas, Rect, P};
use crate::font::{self, room as big, Style, BOLD, HUGE, PLAIN_TEXT, SLANT, TITLE, WIDE};
use crate::format::{Kind, Mode, Road};
use crate::keepup;
use crate::look::Look;
use crate::route::{self, wind, Route, Turn, WINDS};
use crate::saved::Journey;
use crate::say;
use crate::search::name_of;
use crate::signs;
use crate::view::View;

pub(crate) const EDGE: i32 = 12;
/// Height of a row in a list, of one line and of two.
const ROW: i32 = 26;
pub(crate) fn tall() -> i32 { font::room(38, 44) }

pub(crate) const HELP: [(&str, &[(&str, &str)]); 9] = [
    ("On the map", &[
        ("Arrows", "move the map"),
        ("+ and -", "nearer and further"),
        ("Space", "small steps, and back to large ones"),
        ("Enter", "what is under the cross, and what to do with it"),
        ("Letters", "find a name"),
        ("Backspace", "back to where you were looking"),
        ("F1", "the menu"),
        ("F2", "find"),
        ("F3", "find a way, or see the one you have"),
        ("F4", "leave"),
    ]),
    ("How the map looks", &[
        ("F1", "How the map looks: up and down to try one on, Enter to keep it, Backspace to leave it as it was."),
        ("Engraved", "all there is: ruled water, towns, houses"),
        ("Bold", "thick black streets and little else, for bright sun"),
        ("Night", "white on black on every page"),
        ("Hiking", "paths in thick dashes, seen from further away. Tops with their height, springs and taps, camp sites."),
        ("", "Heights, and paths from far away, need a map made by Atlas 0.7 or later."),
    ]),
    ("Finding", &[
        ("lib", "the first letters are enough, nearest first"),
        ("lantren", "one wrong letter is forgiven"),
        ("cafe harbor", "two words, in any order"),
        ("14 mill lane", "a house. If the number isn't on the map, the place between its neighbors."),
        ("pharmacy", "what a place is works too"),
    ]),
    ("What's near", &[
        ("F1", "What's near: water, restrooms, food and more. The list begins at the cross."),
        ("Enter", "the nearest of a kind, then one of them on the map"),
        ("O", "only what is open, and back to all"),
        ("Left Right", "an hour earlier or later, to see what is open then"),
        ("N", "now again"),
        ("", "Hours not known means that nobody has told the map. It never guesses."),
    ]),
    ("Buses and trains", &[
        ("F1, Buses", "the stops around the cross. Enter on one: what leaves next. Enter again: where it goes, and when."),
        ("F3, then B", "the way you have, by bus and train, with up to two changes and the walks between"),
        ("Left Right", "at a stop, an hour earlier or later. On a ride, the one before and the one after."),
        ("N", "now again"),
        ("Enter", "on a walk, the way to the stop. On a ride, its stops."),
        ("", "Only maps with a timetable have this. It is a plan: Atlas can't know what is late, and tells you when the plan has run out."),
    ]),
    ("On the way", &[
        ("Enter", "at each corner, for the next turn"),
        ("Left", "the corner before"),
        ("T", "all the turns"),
        ("F3", "lost: say which streets cross where you are"),
        ("M", "on foot, by bike or by car"),
        ("X", "the way back"),
        ("N", "a way to somewhere else"),
        ("S", "keep the way and give it a name"),
        ("G", "give it to your computer as a GPX file"),
        ("", "The map can't tell where you are. It knows only what you say."),
    ]),
    ("Keeping up with you", &[
        ("", "Say Enter when you start to walk. On foot, the motion sensor feels your steps, and Atlas counts down to the next corner."),
        ("Enter", "at a corner. It puts everything right, and Atlas learns how long your steps are."),
        ("Up Down", "a little further along, or not so far"),
        ("Left", "not past that corner yet. It waits there for your Enter."),
        ("F3", "off the way: say where you are, and it starts again from there"),
        ("", "Steps say how far, not where. Counting takes power: clear the way when you're done (F3, C), or turn it off in Settings."),
    ]),
    ("Trips", &[
        ("F1, Trips", "several stops, a loop walk, and the trips you kept"),
        ("A", "one more stop. On the map, Enter on a place offers it too."),
        ("O", "in the best order, or in the order of the list"),
        ("H", "back to the start at the end, or not"),
        ("Left Right", "on the list, move a stop up and down. On the page of a loop walk, make it shorter or longer."),
        ("N", "with a loop walk on the map, another one of the same length"),
        ("", "Walks from other maps come as GPX files. On your computer: atlas-send walk.gpx --lan. Here: Trips, Get a walk."),
    ]),
    ("Other maps", &[
        ("F1, Maps", "the maps you have. Enter opens one."),
        ("D", "deletes a map, after asking"),
        ("Get a map", "from your computer, on the same network. There, start atlas-send --lan. It shows an address and a code to type here."),
        ("Zip code", "type one, or up to four that lie together, and some miles. Your computer looks them up, fetches the streets and sends one map."),
        ("", "If the line breaks, nothing is lost: get the same map again and it goes on. A map that is here needs no network."),
    ]),
];

impl Atlas {
    pub(crate) fn paint(&mut self) {
        let open = core::mem::replace(&mut self.open, Page::Map);
        match &open {
            Page::Map | Page::Card { .. } | Page::Route | Page::Measure | Page::Note { .. } | Page::Looks { .. } => self.paint_map(&open),
            Page::Walk => self.paint_walk(),
            _ => {
                self.page.clear();
                self.paint_page(&open);
            }
        }
        self.open = open;
    }

    // The map.

    /// The map with the way and the names on it, drawn again only if it moved.
    fn paint_land(&mut self, view: &View) {
        if self.drawn == Some((*view, self.version)) {
            return;
        }
        let mut c = core::mem::replace(&mut self.land, Canvas::new(1, 1));
        (self.artist.look, self.artist.miles, self.artist.way, self.artist.cross) = (self.look, self.miles, self.trip.is_some(), true);
        self.artist.land(&mut self.map, view, &mut c);
        let mut clear: Vec<Rect> = Vec::new();
        let around = |p: P| Rect::new(p.0 - 9, p.1 - 9, p.0 + 9, p.1 + 9);
        if let Some(t) = &self.trip {
            way_line(&mut c, view, &t.route, t.journey.step as usize);
            clear.push(around(view.dot(t.route.line[0])));
            clear.push(around(view.dot(t.route.line[t.route.line.len() - 1])));
            let stops = t.journey.stops.iter().zip(&t.ends).filter(|s| !s.0.name.is_empty());
            clear.extend(stops.filter_map(|s| t.route.line.get(*s.1 as usize)).map(|p| around(view.dot(*p))));
        }
        let pins = self.my_pins();
        clear.extend(pins.iter().map(|&i| view.dot(self.pins[i].at)).map(|p| Rect::new(p.0 - 7, p.1 - 17, p.0 + 7, p.1 + 1)));
        clear.extend(self.here.map(|h| around(view.dot(h))));
        clear.retain(|r| r.meets(&view.area()));
        self.placed.clear();
        self.artist.labels(&mut self.map, view, &mut c, &clear, Some(&mut self.placed));
        if let Some(t) = &self.trip {
            let line = &t.route.line;
            ring(&mut c, view.dot(line[0]));
            if line[0] != line[line.len() - 1] {
                flag(&mut c, view.dot(line[line.len() - 1]));
            }
            crate::trips::numbers(&mut c, t, |p| view.dot(p), &view.area());
        }
        for &i in pins.iter().rev() {
            pin(&mut c, view.dot(self.pins[i].at));
        }
        if let Some(h) = self.here {
            you(&mut c, view.dot(h));
        }
        self.land = c;
        self.drawn = Some((*view, self.version));
    }

    fn paint_map(&mut self, open: &Page) {
        let view = self.view();
        self.paint_land(&view);
        let texts = self.page.texts.take().map(|_| Vec::new());
        self.page.clone_from(&self.land);
        self.page.texts = texts;
        let mid = (view.w / 2, view.h / 2);
        if let Page::Measure = open {
            let c = &mut self.page;
            let mut last: Option<P> = None;
            for p in self.line.iter().chain([&self.centre]) {
                let d = view.dot(*p);
                if let Some((a, b)) = last.and_then(|l| clip_line(l, d, &view.area())) {
                    c.stroke(a, b, 5, false);
                    c.stroke(a, b, 2, true);
                }
                last = Some(d);
            }
            for p in &self.line {
                let d = view.dot(*p);
                if view.area().has(d) {
                    c.disc(d, 9, true);
                    c.disc(d, 5, false);
                }
            }
        }
        cross(&mut self.page, mid, self.small, self.artist.signed);
        self.scale_bar(&view);
        let top = match open {
            Page::Card { place, line, list, sel } => self.paint_card(&place.name, line, list, *sel, place.at),
            Page::Route => self.paint_route(),
            Page::Measure => self.paint_measure(),
            Page::Looks { .. } => self.paint_looks(),
            Page::Note { text, .. } => {
                let top = self.panel(96);
                let c = &mut self.page;
                BOLD.text(c, EDGE, top + 10, "A note for the pin");
                field(c, top + 28, text);
                PLAIN_TEXT.text(c, EDGE, top + 76, "Enter keeps it. A note isn't needed.");
                top
            }
            _ => self.paint_strip(),
        };
        if !self.greeted {
            self.greet();
        } else {
            self.say_word_above(top);
        }
    }

    /// On pages without a panel: over the last line.
    pub(crate) fn say_word(&mut self) { self.say_word_above(self.page.h - 20); }

    pub(crate) fn say_word_above(&mut self, top: i32) {
        let word = if self.word.is_empty() { &self.trouble } else { &self.word };
        if word.is_empty() {
            return;
        }
        let w = self.page.w;
        let lines = BOLD.lines(word, w - 48, 3);
        let pitch = big(14, 17);
        let high = lines.len() as i32 * pitch + 10;
        let r = Rect::new(12, top - high - 8, w - 13, top - 8);
        boxed(&mut self.page, r);
        for (i, l) in lines.iter().enumerate() {
            BOLD.text_centre(&mut self.page, w / 2, r.y0 + 6 + i as i32 * pitch, l);
        }
    }

    /// An empty panel at the foot of the page, `high` dots of it. Returns its top.
    fn panel(&mut self, high: i32) -> i32 {
        let (w, h) = (self.page.w, self.page.h);
        self.page.fill(Rect::new(0, h - high, w - 1, h - 1), false);
        self.page.fill(Rect::new(0, h - high, w - 1, h - high + 1), true);
        self.page.fill(Rect::new(0, h - high + 4, w - 1, h - high + 4), true);
        h - high
    }

    fn paint_strip(&mut self) -> i32 {
        let top = self.panel(strip());
        let ask = match &self.aim {
            Aim::Look => None,
            Aim::Start { .. } | Aim::Here { .. } => Some("Point to the start, then Enter"),
            Aim::End { .. } => Some("Point to where to go, then Enter"),
            Aim::Stop => Some("Point to a stop, then Enter"),
        };
        let (place, line) = self.under();
        let w = self.page.w;
        let c = &mut self.page;
        let title = ask.unwrap_or(&place.name);
        let used = TITLE.width(&TITLE.fit(title, w - 2 * EDGE));
        TITLE.text(c, EDGE, top + 7, &TITLE.fit(title, w - 2 * EDGE));
        let room = w - 2 * EDGE - used - 10;
        if ask.is_none() && room > 40 {
            PLAIN_TEXT.text(c, EDGE + used + 10, top + big(10, 7), &PLAIN_TEXT.fit(&line, room));
        }
        let keys = if self.trip.is_some() { ["F1 menu", "F2 find", "F3 your way", "Enter more"] } else { ["F1 menu", "F2 find", "F3 way", "Enter more"] };
        foot(c, &keys);
        top
    }

    fn paint_card(&mut self, name: &str, line: &str, list: &[Do], sel: usize, at: P) -> i32 {
        let pitch = big(22, 24);
        let rows = list.len() as i32 * pitch;
        let top = self.panel(52 + rows + 6);
        let c = &mut self.page;
        let room = c.w - 2 * EDGE;
        TITLE.text(c, EDGE, top + 11, &TITLE.fit(name, room));
        PLAIN_TEXT.text(c, EDGE, top + 31, &PLAIN_TEXT.fit(line, room));
        let pinned = self.pinned(at).is_some();
        let c = &mut self.page;
        for (i, d) in list.iter().enumerate() {
            let text = match d {
                Do::WayThere => "The way there",
                Do::WayFrom => "A way from here",
                Do::Pin if pinned => "Change the note",
                Do::Pin => "Put a pin here",
                Do::Unpin => "Take the pin away",
                Do::IAmHere => "I am here",
                Do::Measure => "Measure from here",
                Do::AddStop => "Add it to a trip",
                Do::Board => "What leaves next",
                Do::Buses => "Buses and trains near it",
                Do::Hours(_) => "When it is open",
            };
            let y = top + 50 + i as i32 * pitch;
            chosen(c, Rect::new(4, y, c.w - 5, y + pitch - 2), i == sel);
            BOLD.text(c, EDGE + 14, y + big(6, 4), text);
        }
        top
    }

    fn paint_route(&mut self) -> i32 {
        let ride = self.has_times();
        let columns = big(4, 3) as usize;
        let rows = 8usize.div_ceil(columns) as i32 + ride as i32;
        let pitch = big(16, 18);
        let top = self.panel(60 + big(0, 6) + rows * pitch);
        let miles = self.miles;
        let Some(t) = &self.trip else { return top };
        let c = &mut self.page;
        let room = c.w - 2 * EDGE;
        let (from, title) = crate::trips::heading(&t.journey);
        PLAIN_TEXT.text(c, EDGE, top + big(10, 7), &PLAIN_TEXT.fit(&from, room));
        TITLE.text(c, EDGE, top + big(23, 24), &TITLE.fit(&title, room));
        let line = format!("{}, {}, about {}", say::mode(t.route.mode), say::distance(t.route.length as u64, miles), say::time(t.route.cost));
        BOLD.text(c, EDGE, top + 43, &BOLD.fit(&line, room));
        let next = match t.route.mode {
            Mode::Foot => "M by bike",
            Mode::Bike => "M by car",
            Mode::Car => "M on foot",
        };
        let new = if t.journey.round > 0 { "N another" } else if t.journey.stops.iter().any(|s| !s.name.is_empty()) { "N the stops" } else { "N new way" };
        let first = top + big(62, 64);
        for (i, k) in ["Enter start", "T turns", next, "X back", new, "C clear", "S keep it", "G send it"].iter().enumerate() {
            PLAIN_TEXT.text(c, EDGE + (i % columns) as i32 * (room / columns as i32 + 2), first + (i / columns) as i32 * pitch, k);
        }
        if ride {
            PLAIN_TEXT.text(c, EDGE, first + (rows - 1) * pitch, "B by bus and train");
        }
        top
    }

    fn paint_looks(&mut self) -> i32 {
        let top = self.panel(38 + Look::ALL.len() as i32 * big(36, 40));
        let c = &mut self.page;
        for (i, l) in Look::ALL.iter().enumerate() {
            let y = top + 11 + i as i32 * big(36, 40);
            chosen(c, Rect::new(4, y, c.w - 5, y + big(33, 37)), *l == self.look);
            TITLE.text(c, EDGE + 6, y + 4, l.name());
            PLAIN_TEXT.text(c, EDGE + 6, y + 20, l.about());
        }
        foot(c, &["Up Down look", "Enter keep it", "Backspace as it was"]);
        top
    }

    fn paint_settings(&mut self, sel: usize) {
        head(&mut self.page, "Settings");
        let there = |yes, a: &str, b: &str| format!("As people do there: {}", if yes { a } else { b });
        let rows = [
            ("Distances", match self.units[0] {
                0 => there(self.miles, "miles and feet", "kilometers"),
                1 => "Miles and feet, everywhere".into(),
                _ => "Kilometers, everywhere".into(),
            }),
            ("Hours", match self.units[1] {
                0 => there(self.twelve, "6 pm", "18:00"),
                1 => "6 pm, everywhere".into(),
                _ => "18:00, everywhere".into(),
            }),
            ("Count my steps on the way", match (self.sensor, self.count) {
                (false, _) => "There is no motion sensor here".into(),
                (_, false) => "No".into(),
                _ => format!("Yes. One is about {}", say::step(self.step_length(), self.miles)),
            }),
            ("Large letters", if self.big { "Yes" } else { "No" }.into()),
        ];
        let c = &mut self.page;
        let mut y = 40;
        for (i, (name, now)) in rows.iter().enumerate() {
            chosen(c, Rect::new(4, y, c.w - 5, y + 40), i == sel);
            TITLE.text(c, EDGE + 6, y + 5, name);
            PLAIN_TEXT.text(c, EDGE + 6, y + 23, now);
            y += 44;
        }
        PLAIN_TEXT.wrap(c, EDGE, y + 8, c.w - 2 * EDGE, 6, if sel < 2 { "\"There\" is the place of the map that is open. Each map can be another country." } else if sel == 3 { "On every page and on the map. Pages show a little less at once." } else { "While you walk a way on foot, the motion sensor feels your steps and Atlas moves you along. How long a step is, it learns each time you say that you are at a corner. That is all it keeps of them." });
        foot(c, &["Left Right change", "Up Down line", "Backspace the map"]);
    }

    fn paint_measure(&mut self) -> i32 {
        let top = self.panel(64);
        let (long, area) = self.measured();
        let miles = self.miles;
        let c = &mut self.page;
        let mut x = WIDE.text(c, EDGE, top + 9, &say::distance(long, miles));
        if let Some(a) = area {
            x = x.max(EDGE + 90) + 12;
            PLAIN_TEXT.text(c, x, top + 13, &format!("{} inside", say::area(a, miles)));
        }
        PLAIN_TEXT.text(c, EDGE, top + 31, "Straight lines, hills not counted");
        foot(c, &["Enter add a point", "Backspace undo", "Space small steps"]);
        top
    }

    /// A length that is round in the units used, about a fifth of the screen.
    fn scale_bar(&mut self, view: &View) {
        let h = &self.map.header;
        // Millimetres in 1024 dots.
        let mm = (h.scale_at(self.centre.1) as u64) << view.shift << 2;
        let (steps, text): (&[u64], fn(u64) -> String) = if self.miles {
            (&[50, 100, 200, 500, 1320, 2640, 5280, 10_560, 26_400, 52_800, 105_600, 264_000, 528_000], |f| match f {
                1320 => "1/4 mile".into(),
                2640 => "1/2 mile".into(),
                5280 => "1 mile".into(),
                f if f > 5280 => format!("{} miles", f / 5280),
                f => format!("{f} feet"),
            })
        } else {
            (&[20, 50, 100, 200, 500, 1000, 2000, 5000, 10_000, 20_000, 50_000, 100_000, 200_000], |m| if m < 1000 { format!("{m} m") } else { format!("{} km", m / 1000) })
        };
        let one = if self.miles { 305 } else { 1000 };
        let dots = |n: u64| (n * one * 1024 / mm.max(1)) as i32;
        let n = steps.iter().copied().take_while(|&n| dots(n) <= 96).last().unwrap_or(steps[0]);
        let (long, text) = (dots(n), text(n));
        let c = &mut self.page;
        let wide = long.max(PLAIN_TEXT.width(&text)) + 12;
        let r = Rect::new(6, 6, 6 + wide, 28);
        c.fill(r, false);
        c.frame(r, true);
        PLAIN_TEXT.text(c, 12, 8, &text);
        // Two halves, the first one black.
        c.fill(Rect::new(12, 21, 12 + long, 24), true);
        c.fill(Rect::new(12 + long / 2, 22, 11 + long, 23), false);
    }

    fn greet(&mut self) {
        let (w, h) = (self.page.w, self.page.h);
        let r = Rect::new(18, h - strip() - 164, w - 19, h - strip() - 14);
        boxed(&mut self.page, r);
        let (title, credit) = (self.map.header.title.clone(), self.map.header.credit.clone());
        let c = &mut self.page;
        WIDE.text_centre(c, w / 2, r.y0 + 12, &title);
        let y = PLAIN_TEXT.wrap(c, r.x0 + 16, r.y0 + 38, r.x1 - r.x0 - 32, 3, &credit);
        let y = BOLD.wrap(c, r.x0 + 16, y + 8, r.x1 - r.x0 - 32, 4, "The arrows move the map, + and - go nearer and further. Type a few letters to find a name, such as lib for a library.");
        PLAIN_TEXT.text(c, r.x0 + 16, y + 8, "Enter begins.");
    }

    // On the way.

    fn paint_walk(&mut self) {
        self.page.clear();
        let Some(t) = &self.trip else { return };
        let i = (t.journey.step as usize).min(t.route.steps.len() - 1);
        if self.corner.as_ref().is_none_or(|k| k.step != i) {
            let at = t.route.steps[i].at;
            let radius = 170; // units: 85 m on the island
            let streets = route::close_by(&mut self.map, at, radius * 2);
            self.corner = Some(Corner { step: i, streets });
        }
        let Some(t) = &self.trip else { return };
        let s = &t.route.steps[i];
        let last = i + 1 == t.route.steps.len();
        let name = s.name.map(|n| name_of(&mut self.map, n)).unwrap_or_default();
        let (what, onto) = words(&t.journey, s, &name);
        let left: u64 = t.route.steps[i..].iter().map(|s| s.length as u64).sum();
        let left = left + (keepup::leg(&t.route, i as u32) as u64).saturating_sub(t.journey.along as u64) * (i > 0) as u64;
        let time = (t.route.cost as u64 * left / t.route.length.max(1) as u64) as u32;
        let miles = self.miles;
        let then = t.route.steps.get(i + 1).map(|n| {
            let name = n.name.map(|n| name_of(&mut self.map, n)).unwrap_or_default();
            (n.turn, words(&t.journey, n, &name))
        });
        let (far, done) = self.how_far(&t.route, &t.journey);
        let me = (t.journey.along > 0 && i > 0).then(|| keepup::point(&t.route, i as u32, t.journey.along));
        let c = &mut self.page;
        let (w, h) = (c.w, c.h);
        if let Some(k) = &self.corner {
            corner_picture(c, Rect::new(0, 24, w - 1, 206), k, s.at, s.came, &t.route, s.mark as usize, me);
        }
        // Roads run out of the picture: cut them off above and below.
        c.fill(Rect::new(0, 0, w - 1, 23), false);
        c.fill(Rect::new(0, 207, w - 1, h - 1), false);
        BOLD.text(c, EDGE, 7, &format!("{} of {}", i + 1, t.route.steps.len()));
        let rest = if last { String::new() } else { format!("{} left, about {}", say::distance(left, miles), say::time(time)) };
        PLAIN_TEXT.text_right(c, w - EDGE, 7, &rest);
        c.fill(Rect::new(0, 22, w - 1, 23), true);
        c.fill(Rect::new(0, 207, w - 1, 208), true);
        if !far.is_empty() {
            // How far it is, and a bar that grows until one is there.
            let r = Rect::new(-1, 184, BOLD.width(&far) + 2 * EDGE, 207);
            c.fill(r, false);
            c.fill(Rect::new(0, r.y0, r.x1, r.y0), true);
            c.fill(Rect::new(r.x1, r.y0, r.x1, r.y1), true);
            BOLD.text(c, EDGE, r.y0 + 7, &far);
            c.fill(Rect::new(0, 207, (w * done as i32 / 1000).max(1) - 1, 213), true);
        }
        // The turn in large letters.
        let mut y = 222;
        arrow(c, (34, y + 24), 22, s.turn);
        if last {
            HUGE.text(c, 70, y + 2, "There!");
            y += 44;
            y = TITLE.wrap(c, EDGE, y + 14, w - 2 * EDGE, 3, &t.journey.to.name);
            PLAIN_TEXT.wrap(c, EDGE, y + 8, w - 2 * EDGE, 2, "Enter ends the way.");
        } else {
            WIDE.wrap(c, 70, y + 8, w - 70 - EDGE, 2, &what);
            y += 54;
            for l in HUGE.lines(&onto, w - 2 * EDGE, 3) {
                HUGE.text(c, EDGE, y, &l);
                y += 34;
            }
            let base = h - 92;
            if y + 12 < base && s.length > 0 {
                WIDE.text(c, EDGE, y + 10, &format!("Go {}", say::distance(s.length as u64, miles)));
            }
            c.fill(Rect::new(EDGE, base, w - 1 - EDGE, base), true);
            if let Some((turn, (what, onto))) = then {
                arrow(c, (30, base + 30), 11, turn);
                let to = if onto.is_empty() { t.journey.to.name.clone() } else { onto };
                PLAIN_TEXT.text(c, 56, base + big(14, 9), &format!("Then: {}", what.to_lowercase()));
                TITLE.text(c, 56, base + 28, &TITLE.fit(&to, w - 56 - EDGE));
            }
        }
        foot(c, &["Enter I'm at the corner", "F3 lost", "Up Down more or less far"]);
        // Over the picture: the words below are needed.
        self.say_word_above(76);
    }

    // Pages of text.

    fn paint_page(&mut self, open: &Page) {
        match open {
            Page::Find { sel } => self.paint_find(*sel),
            Page::Kinds { nearest, sel } => self.paint_kinds(nearest, *sel),
            Page::Near { group, only_open, list, sel } => self.paint_near(*group, *only_open, list, *sel),
            Page::Hours { name, hours } => self.paint_hours(name, hours),
            Page::Menu { sel } => {
                head(&mut self.page, "Atlas");
                let miles = self.miles;
                let trip = self.trip.is_some();
                for (i, item) in MENU.iter().enumerate() {
                    let (text, key) = match item {
                        Item::Find => ("Find a name", "F2"),
                        Item::Near => ("What's near, and open", ""),
                        Item::Buses => ("Buses and trains", ""),
                        Item::Way if trip => ("The way you have", "F3"),
                        Item::Way => ("Find a way", "F3"),
                        Item::Where => ("Say where I am", ""),
                        Item::Pins => ("Pins", ""),
                        Item::Measure => ("Measure", ""),
                        Item::Whole => ("See the whole map", ""),
                        Item::Maps => ("Maps: open another, or get one", ""),
                        Item::Trips => ("Trips: stops, loop walks", ""),
                        Item::Looks => ("How the map looks", self.look.name()),
                        Item::Settings => ("Settings", if miles { "Miles" } else { "Kilometers" }),
                        Item::Help => ("Keys", ""),
                        Item::About => ("About this map", ""),
                        Item::Leave => ("Leave", "F4"),
                    };
                    let c = &mut self.page;
                    let y = 32 + i as i32 * 30;
                    chosen(c, Rect::new(4, y, c.w - 5, y + 27), i == *sel);
                    TITLE.text(c, EDGE + 14, y + 7, text);
                    PLAIN_TEXT.text_right(c, c.w - EDGE - 10, y + big(10, 7), key);
                }
                foot(&mut self.page, &["Enter open", "Backspace the map"]);
            }
            Page::Buses(b) => self.paint_buses(b),
            Page::Ask { sel } => {
                head(&mut self.page, "Where are you?");
                let c = &mut self.page;
                let y = PLAIN_TEXT.wrap(c, EDGE, 42, c.w - 2 * EDGE, 3, "The map can't tell. The easiest is to read the names of two streets at a corner.");
                for (i, text) in STARTS.iter().enumerate() {
                    let y = y + 10 + i as i32 * 34;
                    chosen(c, Rect::new(4, y, c.w - 5, y + 30), i == *sel);
                    TITLE.text(c, EDGE + 14, y + 8, text);
                }
                foot(c, &["Enter choose", "Backspace never mind"]);
            }
            Page::Cross { street, list, sel } => {
                head(&mut self.page, &format!("{street} and"));
                let c = &mut self.page;
                let rows = ((c.h - 40 - 20) / ROW) as usize;
                let from = first(*sel, list.len(), rows);
                for (i, (_, name)) in list.iter().enumerate().skip(from).take(rows) {
                    let y = 36 + (i - from) as i32 * ROW;
                    chosen(c, Rect::new(4, y, c.w - 5, y + ROW - 2), i == *sel);
                    TITLE.text(c, EDGE + 14, y + 5, &TITLE.fit(name, c.w - 2 * EDGE - 30));
                }
                more(c, from, rows, list.len(), 36, 36 + rows as i32 * ROW);
                foot(c, &["Enter this one", "a letter jumps", "Backspace other street"]);
            }
            Page::Settings { sel } => self.paint_settings(*sel),
            Page::Trips { sel } => self.paint_trips(*sel),
            Page::Plan { sel } => self.paint_plan(*sel),
            Page::Round => self.paint_round(),
            Page::Name { text } => self.paint_name(text),
            Page::Maps { sel } => self.paint_maps(*sel),
            Page::Remove { sel } => self.paint_remove(*sel),
            Page::Form { at } => self.paint_form(*at),
            Page::Getting => self.paint_getting(),
            Page::Turns { sel } => self.paint_turns(*sel),
            Page::Pins { sel } => self.paint_pins(*sel),
            Page::Help { page } => {
                let (title, lines) = HELP[*page];
                head(&mut self.page, title);
                let c = &mut self.page;
                let mut y = 42;
                for (key, what) in lines {
                    if key.is_empty() {
                        y = PLAIN_TEXT.wrap(c, EDGE, y + 6, c.w - 2 * EDGE, big(3, 8) as usize, what) + 8;
                        continue;
                    }
                    BOLD.text(c, EDGE, y, key);
                    y = PLAIN_TEXT.wrap(c, big(108, 120), y, c.w - big(108, 120) - EDGE, big(4, 9) as usize, what) + big(12, 8);
                }
                PLAIN_TEXT.text_right(c, c.w - EDGE, font::room(10, 6), &format!("{} of {}", page + 1, HELP.len()));
                foot(c, &["Down more", "Up back", "Backspace the map"]);
            }
            Page::About => {
                let head_ = self.map.header.clone();
                head(&mut self.page, &head_.title);
                let c = &mut self.page;
                let room = c.w - 2 * EDGE;
                let y = BOLD.wrap(c, EDGE, 44, room, 3, &head_.credit);
                let y = PLAIN_TEXT.wrap(c, EDGE, y + 8, room, 8, &head_.note);
                let wide = head_.decimetres((head_.min.0, head_.centre_row()), (head_.max.0, head_.centre_row())) as u64;
                let high = head_.decimetres((head_.min.0, head_.min.1), (head_.min.0, head_.max.1)) as u64;
                let y = PLAIN_TEXT.wrap(c, EDGE, y + 8, room, 2, &format!("The sheet is {} wide and {} high.", say::distance(wide, self.miles), say::distance(high, self.miles)));
                PLAIN_TEXT.wrap(c, EDGE, y + 8, room, 8, "Maps grow old: a street may be new, or gone. The map can't tell where you are, and times are only a guess from the kind of road.");
                foot(c, &["Any key the map"]);
            }
            _ => {}
        }
    }

    fn paint_find(&mut self, sel: usize) {
        let title = match &self.aim {
            Aim::Look => "Find",
            Aim::Start { .. } => "Start from",
            Aim::End { .. } => "Way to",
            Aim::Stop => "Add a stop",
            Aim::Here { .. } => "You are on which street?",
        };
        head(&mut self.page, title);
        let streets = self.streets_only();
        let (centre, miles) = (self.centre, self.miles);
        let c = &mut self.page;
        let w = c.w;
        field(c, 36, &self.typed);
        let mut y = 86;
        if self.typed.trim().is_empty() {
            let tips: &[&str] = if streets { &["Read the name off a sign and type its first letters. Next comes the street that crosses it."] } else { &["The first letters are enough, and what is nearest to where you are looking comes first.", "Try a street, a town, library, cafe, station, or a house like 14 mill lane."] };
            for t in tips {
                y = PLAIN_TEXT.wrap(c, EDGE, y, w - 2 * EDGE, 4, t) + 10;
            }
            foot(c, &["Backspace the map"]);
            return;
        }
        if self.found.hits.is_empty() {
            y = TITLE.wrap(c, EDGE, y, w - 2 * EDGE, 2, "Nothing has that name") + 6;
            PLAIN_TEXT.wrap(c, EDGE, y, w - 2 * EDGE, 3, "Type fewer letters, or only one of the words.");
            foot(c, &["Backspace takes a letter back"]);
            return;
        }
        if self.found.guessed {
            SLANT.text(c, EDGE, y - 4, "Nothing quite like that. Close to it:");
            y += 14;
        }
        let rows = ((c.h - y - 22) / tall()) as usize;
        let from = first(sel, self.found.hits.len(), rows);
        for (i, h) in self.found.hits.iter().enumerate().skip(from).take(rows) {
            let top = y + (i - from) as i32 * tall();
            let r = &h.record;
            chosen(c, Rect::new(4, top, w - 5, top + tall() - 3), i == sel);
            if r.kind != Kind::Street && !r.kind.is_nature() && !r.kind.is_settled() {
                for (k, &row) in signs::for_kind(r.kind).iter().enumerate() {
                    c.put_bits(EDGE, top + 12 + k as i32, row as u32, true);
                }
            }
            let far = say::distance(h.far as u64, miles);
            let d = (r.at.0 - centre.0, r.at.1 - centre.1);
            BOLD.text_right(c, w - EDGE, top + 5, &far);
            if h.far > 100 {
                PLAIN_TEXT.text_right(c, w - EDGE, top + 20, WINDS[wind(d) as usize]);
            }
            let room = w - EDGE - 30 - 10 - BOLD.width(&far) - 8;
            let name = match h.number {
                Some((n, _)) => format!("{n} {}", r.name),
                None => r.name.clone(),
            };
            TITLE.text(c, 30, top + 3, &TITLE.fit(&name, room));
            let what = match (r.kind, h.number) {
                (_, Some((_, false))) => "about there,",
                (Kind::Street, _) => "",
                (k, _) => k.name(),
            };
            PLAIN_TEXT.text(c, 30, top + 20, &PLAIN_TEXT.fit(&capital(&about(what, &h.town, r.near)), w - 30 - 90));
        }
        more(c, from, rows, self.found.hits.len(), y, y + rows as i32 * tall());
        foot(c, &["Up Down choose", "Enter go there"]);
    }

    fn paint_turns(&mut self, sel: usize) {
        head(&mut self.page, "The turns");
        let Some(t) = &self.trip else { return };
        let steps = &t.route.steps;
        let miles = self.miles;
        let line = format!("{}, {}", say::distance(t.route.length as u64, miles), say::time(t.route.cost));
        let w = self.page.w;
        PLAIN_TEXT.text_right(&mut self.page, w - EDGE, font::room(10, 6), &line);
        let rows = ((self.page.h - 36 - 20) / tall()) as usize;
        let from = first(sel, steps.len(), rows);
        for (i, s) in steps.iter().enumerate().skip(from).take(rows) {
            let name = s.name.map(|n| name_of(&mut self.map, n)).unwrap_or_default();
            let (what, mut onto) = words(&t.journey, s, &name);
            if s.turn == Turn::End {
                onto.clone_from(&t.journey.to.name);
            }
            let c = &mut self.page;
            let y = 36 + (i - from) as i32 * tall();
            chosen(c, Rect::new(4, y, c.w - 5, y + tall() - 3), i == sel);
            arrow(c, (25, y + 17), 10, s.turn);
            PLAIN_TEXT.text(c, 48, y + big(4, 2), &what);
            let far = if s.length == 0 { String::new() } else { say::distance(s.length as u64, miles) };
            BOLD.text_right(c, c.w - EDGE, y + 20, &far);
            TITLE.text(c, 48, y + big(16, 20), &TITLE.fit(&onto, c.w - 48 - EDGE - BOLD.width(&far) - 8));
        }
        let c = &mut self.page;
        more(c, from, rows, steps.len(), 36, 36 + rows as i32 * tall());
        foot(c, &["Enter go on from here", "Backspace the map"]);
    }

    fn paint_pins(&mut self, sel: usize) {
        head(&mut self.page, "Pins");
        let mine = self.my_pins();
        if mine.is_empty() {
            let c = &mut self.page;
            PLAIN_TEXT.wrap(c, EDGE, 44, c.w - 2 * EDGE, 4, "There are none yet. On the map, press Enter where one should go, then choose Put a pin here.");
            foot(c, &["Backspace the map"]);
            return;
        }
        let rows = ((self.page.h - 36 - 20) / ROW) as usize;
        let from = first(sel, mine.len(), rows);
        for (i, &p) in mine.iter().enumerate().skip(from).take(rows) {
            let name = self.pin_name(p);
            let far = say::distance(self.map.header.decimetres(self.centre, self.pins[p].at) as u64, self.miles);
            let c = &mut self.page;
            let y = 36 + (i - from) as i32 * ROW;
            chosen(c, Rect::new(4, y, c.w - 5, y + ROW - 2), i == sel);
            BOLD.text_right(c, c.w - EDGE, y + 7, &far);
            TITLE.text(c, EDGE + 6, y + 5, &TITLE.fit(&name, c.w - 2 * EDGE - 20 - BOLD.width(&far)));
        }
        let c = &mut self.page;
        more(c, from, rows, mine.len(), 36, 36 + rows as i32 * ROW);
        foot(c, &["Enter see it", "Backspace the map"]);
    }
}

/// What to do at a step, and the road or the place it leads to.
fn words(j: &Journey, s: &route::Step, name: &str) -> (String, String) {
    match s.turn {
        Turn::Stop(n) => ("You are at a stop".into(), j.stops.iter().filter(|s| !s.name.is_empty()).nth(n as usize).map(|s| s.name.clone()).unwrap_or_default()),
        Turn::Start(w) if !j.line.is_empty() => (format!("Go {} along", WINDS[w as usize & 7]), "the line on the map".into()),
        _ => say::turn(s.turn, s.road, name),
    }
}

// Pieces of a page.

pub(crate) fn head(c: &mut Canvas, title: &str) {
    WIDE.text(c, EDGE, 6, &WIDE.fit(title, c.w - 2 * EDGE));
    c.fill(Rect::new(0, 27, c.w - 1, 28), true);
    c.fill(Rect::new(0, 31, c.w - 1, 31), true);
}

/// Keys and what they do, spread over the last line.
pub(crate) fn foot(c: &mut Canvas, keys: &[&str]) {
    let y = c.h - PLAIN_TEXT.height() - 3;
    // As many as there is room for, the last ones first to go.
    let wide = |n: usize| keys[..n].iter().map(|k| PLAIN_TEXT.width(k) + 8).sum::<i32>() - 8;
    let keys = &keys[..(1..=keys.len()).rev().find(|&n| wide(n) <= c.w - 2 * EDGE).unwrap_or(1)];
    let total: i32 = keys.iter().map(|k| PLAIN_TEXT.width(k)).sum();
    let gap = if keys.len() > 1 { ((c.w - 2 * EDGE - total) / (keys.len() as i32 - 1)).min(28) } else { 0 };
    let mut x = EDGE;
    for k in keys {
        x = PLAIN_TEXT.text(c, x, y, k) + gap - 1;
    }
}

pub(crate) fn chosen(c: &mut Canvas, r: Rect, yes: bool) {
    if yes {
        c.frame(r, true);
        c.frame(r.grow(-1), true);
    }
}

fn boxed(c: &mut Canvas, r: Rect) {
    c.fill(r.grow(3), false);
    c.frame(r.grow(2), true);
    c.frame(r.grow(1), true);
    c.frame(r.grow(-1), true);
}

/// Where one writes.
pub(crate) fn field(c: &mut Canvas, y: i32, text: &str) {
    let r = Rect::new(EDGE - 4, y, c.w - 1 - EDGE + 4, y + 36);
    c.frame(r, true);
    c.frame(r.grow(-1), true);
    let room = c.w - 2 * EDGE - 16;
    let (style, down) = if HUGE.width(text) > room { (TITLE, 10) } else { (HUGE, 1) };
    // The end of it, if it is long.
    let mut from = 0;
    while style.width(&text[from..]) > room {
        from += text[from..].chars().next().map_or(1, char::len_utf8);
    }
    let x = if text.is_empty() { EDGE + 4 } else { style.text(c, EDGE + 4, y + down, &text[from..]) };
    c.fill(Rect::new(x + 1, y + 6, x + 2, y + 30), true);
}

/// The first row to show so that the chosen one is seen.
pub(crate) fn first(sel: usize, n: usize, rows: usize) -> usize { sel.saturating_sub(rows / 2).min(n.saturating_sub(rows)) }

/// Which part of a list is seen.
pub(crate) fn more(c: &mut Canvas, from: usize, rows: usize, n: usize, top: i32, bottom: i32) {
    if n > rows {
        let high = bottom - top - 4;
        let (a, b) = (from as i32 * high / n as i32, (from + rows).min(n) as i32 * high / n as i32);
        c.fill(Rect::new(c.w - 3, top + a, c.w - 2, top + b), true);
    }
}

fn cross(c: &mut Canvas, (x, y): P, small: bool, round_sign: bool) {
    let from = if round_sign { 7 } else { 5 };
    for (wide, on) in [(1, false), (0, true)] {
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (a, b) = ((x + dx * from, y + dy * from), (x + dx * 13, y + dy * 13));
            c.fill(Rect::new(a.0.min(b.0) - wide, a.1.min(b.1) - wide, a.0.max(b.0) + wide, a.1.max(b.1) + wide), on);
        }
    }
    if !round_sign {
        c.fill(Rect::new(x - 1, y - 1, x + 1, y + 1), false);
        c.dot(x, y, true);
    }
    if small {
        // A frame at the size of a small step.
        c.frame(Rect::new(x - 17, y - 17, x + 17, y + 17), false);
        c.frame(Rect::new(x - 16, y - 16, x + 16, y + 16), true);
    }
}

/// Where a way starts.
fn ring(c: &mut Canvas, p: P) {
    c.disc(p, 15, false);
    c.disc(p, 13, true);
    c.disc(p, 7, false);
}

fn flag(c: &mut Canvas, (x, y): P) {
    c.disc((x, y), 9, false);
    c.fill(Rect::new(x - 2, y - 21, x + 14, y - 8), false);
    c.fill(Rect::new(x - 2, y - 21, x + 2, y), false);
    c.fill(Rect::new(x - 1, y - 20, x, y), true);
    for i in 0..6 {
        c.fill(Rect::new(x + 1, y - 19 + i, x + 13 - i, y - 19 + i), true);
        c.fill(Rect::new(x + 1, y - 9 - i, x + 13 - i, y - 9 - i), true);
    }
    c.disc((x, y), 5, true);
}

fn pin(c: &mut Canvas, (x, y): P) {
    c.disc((x, y - 10), 15, false);
    (0..8).for_each(|i| c.fill(Rect::new(x - 2 - i / 2, y - i, x + 2 + i / 2, y - i), false));
    c.disc((x, y - 10), 11, true);
    (0..8).for_each(|i| c.fill(Rect::new(x - i / 2, y - i, x + i / 2, y - i), true));
    c.disc((x, y - 10), 5, false);
}

/// Where one said one is.
fn you(c: &mut Canvas, p: P) {
    c.disc(p, 17, false);
    c.disc(p, 15, true);
    c.disc(p, 11, false);
    c.disc(p, 7, true);
}

/// The way: a wide dark line with a light one in it, thin where one has been.
fn way_line(c: &mut Canvas, view: &View, r: &Route, step: usize) {
    let done = r.steps.get(step).filter(|_| step > 0).map_or(0, |s| s.mark as usize);
    let area = view.area().grow(12);
    let mut last: Option<P> = None;
    let mut line: Vec<(P, P, bool)> = Vec::new();
    for (i, p) in r.line.iter().enumerate() {
        let d = view.dot(*p);
        let Some(l) = last else {
            last = Some(d);
            continue;
        };
        // Points on one another add nothing.
        if (d.0 - l.0).abs().max((d.1 - l.1).abs()) < 3 && i + 1 < r.line.len() && i != done {
            continue;
        }
        if let Some((a, b)) = clip_line(l, d, &area) {
            line.push((a, b, i > done));
        }
        last = Some(d);
    }
    for (width, on) in [(9, false), (7, true), (3, false)] {
        for &(a, b, ahead) in &line {
            let width = if ahead { width } else { width - 3 };
            if width > 0 {
                c.stroke(a, b, width, on);
            }
        }
    }
}

/// An arrow for a turn, in a square of `2 * r` around `at`.
fn arrow(c: &mut Canvas, at: P, r: i32, turn: Turn) {
    let wide = (r / 4).max(3) | 1;
    let line = |c: &mut Canvas, a: P, b: P| c.stroke((at.0 + a.0, at.1 + a.1), (at.0 + b.0, at.1 + b.1), wide, true);
    let k = r * 7 / 10;
    let tip = |c: &mut Canvas, from: P, to: P| {
        line(c, from, to);
        // Two barbs, the shaft turned by a quarter and shortened.
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let long = distance((0, 0), (dx, dy)).max(1) as i32;
        let (ux, uy) = (dx * r * 6 / 10 / long, dy * r * 6 / 10 / long);
        line(c, to, (to.0 - ux - uy, to.1 - uy + ux));
        line(c, to, (to.0 - ux + uy, to.1 - uy - ux));
    };
    let mut bend = |to: P| {
        line(c, (0, r), (0, 0));
        tip(c, (0, 0), to);
    };
    match turn {
        Turn::Start(w) => {
            let d = [(0, -r), (k, -k), (r, 0), (k, k), (0, r), (-k, k), (-r, 0), (-k, -k)][w as usize & 7];
            tip(c, (-d.0 / 2, -d.1 / 2), d);
            c.disc((at.0 - d.0 / 2, at.1 - d.1 / 2), wide + 4, true);
        }
        Turn::Straight => tip(c, (0, r), (0, -r)),
        Turn::SlightLeft => bend((-k, -k)),
        Turn::Left => bend((-r, 0)),
        Turn::SharpLeft => bend((-k, k)),
        Turn::SlightRight => bend((k, -k)),
        Turn::Right => bend((r, 0)),
        Turn::SharpRight => bend((k, k)),
        Turn::Back => {
            line(c, (r / 2, r), (r / 2, -r / 2));
            line(c, (r / 2, -r / 2), (-r / 2, -r / 2));
            tip(c, (-r / 2, -r / 2), (-r / 2, r));
        }
        Turn::Ring(n) => {
            c.disc(at, 2 * r + 1, true);
            c.disc(at, 2 * r + 1 - 2 * wide, false);
            let style: Style = if r > 14 { WIDE } else { BOLD };
            let text = format!("{n}");
            style.text_centre(c, at.0 + 1, at.1 - style.rise() + style.capital() / 2, &text);
        }
        Turn::Stop(n) => {
            c.disc(at, 2 * r + 1, true);
            let style: Style = if r > 14 { WIDE } else { BOLD };
            let text = format!("{}", n + 1);
            style.text_light(c, at.0 - style.width(&text) / 2 + 1, at.1 - style.rise() + style.capital() / 2, &text);
        }
        Turn::End => {
            c.disc(at, 2 * r + 1, true);
            c.disc(at, 2 * r + 1 - 2 * wide, false);
            c.disc(at, r, true);
        }
    }
}

/// The streets at a corner as one sees them coming, straight ahead at the top.
#[allow(clippy::too_many_arguments)]
fn corner_picture(c: &mut Canvas, r: Rect, k: &Corner, at: P, came: P, way: &Route, mark: usize, me: Option<P>) {
    let long = isqrt((came.0 as i64 * came.0 as i64 + came.1 as i64 * came.1 as i64) as u64).max(1) as i64;
    let mid = ((r.x0 + r.x1) / 2, r.y0 + (r.y1 - r.y0) * 6 / 10);
    // `came` turned to point up. Units become dots at four to three.
    let to = |p: P| -> P {
        let (x, y) = (p.0 as i64 - at.0 as i64, p.1 as i64 - at.1 as i64);
        let (cx, cy) = (came.0 as i64, came.1 as i64);
        let (u, v) = ((-x * cy + y * cx) / long, (x * cx + y * cy) / long);
        (mid.0 + (u * 3 / 4) as i32, mid.1 - (v * 3 / 4) as i32)
    };
    let inner = r.grow(-1);
    let mut draw = |points: &[P], width: i32, on: bool| {
        for w in points.windows(2) {
            // Cut a little outside, so that no round end shows.
            if let Some((a, b)) = clip_line(to(w[0]), to(w[1]), &inner.grow(20)) {
                c.stroke(a, b, width, on);
            }
        }
    };
    let width = |road: Road| match road {
        Road::Motorway | Road::Main => 26,
        Road::Second => 22,
        Road::Street => 18,
        Road::Service => 13,
        Road::Path | Road::Steps => 7,
        Road::Ferry => 5,
    };
    for on in [true, false] {
        for e in &k.streets {
            draw(&e.points, width(e.road) + if on { 4 } else { 0 }, on);
        }
    }
    // The way through, from a little before to a little after.
    let limit = 230i64;
    let near = |p: &P| distance(*p, at) < limit;
    let mut part: Vec<P> = Vec::new();
    let mark = mark.min(way.line.len() - 1);
    let mut i = mark;
    let mut before: Vec<P> = Vec::new();
    while i > 0 && near(&way.line[i]) {
        i -= 1;
        before.push(way.line[i]);
    }
    part.extend(before.into_iter().rev());
    part.push(at);
    let mut far = 0;
    for w in way.line[mark..].windows(2) {
        let long = distance(w[0], w[1]);
        let left = 100 - far;
        if left <= 0 {
            break;
        }
        if long > left {
            let f = |a: i32, b: i32| a + ((b as i64 - a as i64) * left / long.max(1)) as i32;
            part.push((f(w[0].0, w[1].0), f(w[0].1, w[1].1)));
            break;
        }
        far += long;
        part.push(w[1]);
    }
    part.dedup();
    draw(&part, 8, true);
    if let [.., a, b] = part[..] {
        if mark + 1 < way.line.len() {
            let (a, b) = (to(a), to(b));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let long = distance((0, 0), (dx, dy)).max(1) as i32;
            // A solid head: strokes from the tip back to both sides.
            for s in -12..=12 {
                let base = (b.0 - dy * s / long, b.1 + dx * s / long);
                let tip = (b.0 + dx * 18 / long, b.1 + dy * 18 / long);
                if let Some((p, q)) = clip_line(base, tip, &inner) {
                    c.stroke(p, q, 2, true);
                }
            }
        } else {
            flag(c, to(at));
        }
    }
    if let Some(p) = me.map(to).filter(|p| r.grow(-18).has(*p)) {
        you(c, p);
    }
}
