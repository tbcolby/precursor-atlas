//! The pages of trips: putting stops together, a round walk, the ones that were
//! kept, and walks that come from a file or go into one.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use precursor_appkit_core::keys::Key;

use crate::atlas::{Aim, Atlas, Page, Trip};
use crate::canvas::{clip_line, distance, Canvas, Rect, P};
use crate::font::{self, BOLD, HUGE, PLAIN_TEXT, TITLE};
use crate::format::{Mode, Road};
use crate::gpx::{self, Track};
use crate::map::Map;
use crate::maps::Want;
use crate::pages::{chosen, field, first, foot, head, more, EDGE, tall};
use crate::route::{wind, Route, Step, Turn};
use crate::saved::{clip, Journey, KeptTrip, Place, LONGEST_NOTE, MOST_TRIPS};
use crate::say;
use crate::trip::{self, End, MOST_STOPS};

/// Half a kilometre, or half a mile, in decimetres. Round walks grow by these.
const fn half(miles: bool) -> u32 { if miles { 8047 } else { 5000 } }
const MOST_HALVES: u32 = 40;
/// A line from a file is kept with no more points than this.
const MOST_POINTS: usize = 200;
/// A walk is given away with no more points than this.
const MOST_GIVEN: usize = 600;
/// Units a place may be beside a walk to belong to it.
const BESIDE: i64 = 300;
/// Decimetres one walks in ten seconds.
const PACE: u32 = 133;

/// The trip being put together.
#[derive(Default)]
pub(crate) struct Plan {
    pub places: Vec<Place>,
    /// Back to the first at the end.
    pub home: bool,
    /// In the order they stand here, not in the best one.
    pub own_order: bool,
}

/// What a row on the page of trips is.
enum Shelf {
    Plan,
    Round,
    /// Which of those that were kept.
    Kept(usize),
    Take,
}

impl Atlas {
    fn shelf_of_trips(&self) -> Vec<Shelf> {
        let id = self.map_id();
        let mine = (0..self.trips.len()).filter(|&i| self.trips[i].map == id).map(Shelf::Kept);
        [Shelf::Plan, Shelf::Round].into_iter().chain(mine).chain([Shelf::Take]).collect()
    }

    pub(crate) fn on_trips(&mut self, key: Key, mut sel: usize) {
        let mut rows = self.shelf_of_trips();
        match key {
            Key::Up => sel = sel.saturating_sub(1),
            Key::Down => sel = (sel + 1).min(rows.len() - 1),
            Key::Backspace => return,
            Key::Enter => match rows.swap_remove(sel.min(rows.len() - 1)) {
                Shelf::Plan => return self.open_plan(),
                Shelf::Round => {
                    self.open = Page::Round;
                    return;
                }
                Shelf::Kept(i) => {
                    let k = self.trips[i].clone();
                    self.mode = crate::saved::mode(k.mode);
                    return self.go(k.journey, false);
                }
                Shelf::Take => {
                    self.want = Want::TakeWalk;
                    return self.open_form();
                }
            },
            Key::Char('d' | 'D') => {
                if let Some(Shelf::Kept(i)) = rows.get(sel) {
                    self.trips.remove(*i);
                    self.word = "That trip is gone".into();
                }
            }
            _ => {}
        }
        self.open = Page::Trips { sel };
    }

    // Stops.

    pub(crate) fn open_plan(&mut self) { self.open = Page::Plan { sel: self.plan.places.len().saturating_sub(1) }; }

    /// One more place for the trip.
    pub(crate) fn add_stop(&mut self, place: Place) {
        if let Some(h) = self.here.filter(|h| self.plan.places.is_empty() && distance(*h, place.at) > 20) {
            self.plan.places.push(Place { at: h, name: "Where I am".into() });
        }
        if self.plan.places.iter().any(|p| p.at == place.at) {
            self.word = "That is a stop already".into();
        } else if self.plan.places.len() >= MOST_STOPS {
            self.word = format!("{MOST_STOPS} stops is all there is room for");
        } else {
            self.plan.places.push(place);
        }
        self.open_plan();
    }

    pub(crate) fn on_plan(&mut self, key: Key, mut sel: usize) {
        let n = self.plan.places.len();
        match key {
            Key::Up => sel = sel.saturating_sub(1),
            Key::Down => sel = (sel + 1).min(n.saturating_sub(1)),
            Key::Backspace => return,
            Key::Char('a' | 'A') => {
                self.aim = Aim::Stop;
                return self.find("");
            }
            Key::Char('d' | 'D') if sel < n => {
                self.plan.places.remove(sel);
                sel = sel.min(n.saturating_sub(2));
            }
            Key::Char('h' | 'H') => self.plan.home = !self.plan.home,
            Key::Char('o' | 'O') => self.plan.own_order = !self.plan.own_order,
            Key::Left if sel > 0 && sel < n => {
                self.plan.places.swap(sel, sel - 1);
                self.plan.own_order = true;
                sel -= 1;
            }
            Key::Right if sel + 1 < n => {
                self.plan.places.swap(sel, sel + 1);
                self.plan.own_order = true;
                sel += 1;
            }
            Key::Enter if n < 2 => self.word = "A trip needs two places. A adds one.".into(),
            Key::Enter => return self.walk_plan(sel),
            _ => {}
        }
        self.open = Page::Plan { sel };
    }

    fn walk_plan(&mut self, sel: usize) {
        let end = if self.plan.home { End::Home } else { End::Anywhere };
        self.artist.forget();
        self.map.for_ways();
        if !self.plan.own_order {
            let all: Vec<P> = self.plan.places.iter().map(|p| p.at).collect();
            match trip::order(&mut self.map, &all, self.mode, end) {
                Ok(order) => self.plan.places = order.iter().map(|&i| self.plan.places[i].clone()).collect(),
                Err(i) => {
                    self.word = format!("There is no way {} that takes in {}", say::mode(self.mode).to_lowercase(), self.plan.places[i].name);
                    self.open = Page::Plan { sel: i };
                    return;
                }
            }
        }
        let mut stops = self.plan.places.clone();
        let from = stops.remove(0);
        let to = if self.plan.home { from.clone() } else { stops.pop().unwrap_or_default() };
        self.go(Journey { from, to, stops, ..Default::default() }, false);
        if !matches!(self.open, Page::Route) {
            self.open = Page::Plan { sel };
        }
    }

    // Round walks.

    pub(crate) fn on_round(&mut self, key: Key) {
        self.open = Page::Round;
        match key {
            Key::Left | Key::Down => self.halves = self.halves.saturating_sub(1).max(1),
            Key::Right | Key::Up => self.halves = (self.halves + 1).min(MOST_HALVES),
            Key::Backspace => self.open = Page::Trips { sel: 1 },
            Key::Char('m' | 'M') => self.mode = if self.mode == Mode::Bike { Mode::Foot } else { Mode::Bike },
            Key::Enter => {
                let at = self.here.unwrap_or(self.centre);
                if self.mode == Mode::Car {
                    self.mode = Mode::Foot;
                }
                self.find_round(at, self.halves * half(self.miles), 0, 0);
            }
            _ => {}
        }
    }

    fn find_round(&mut self, at: P, want: u32, turn: usize, not: u32) {
        self.artist.forget();
        self.map.for_loops();
        let found = trip::round(&mut self.map, at, self.mode, want, turn, not);
        self.map.found();
        let Some((turn, r)) = found else {
            self.word = if not > 0 { "There is no other loop walk of that length from here" } else { "There is no loop walk of that length from here. Try another length, or begin elsewhere." }.into();
            return;
        };
        let place = Place { at, name: if self.here == Some(at) { "where you are".into() } else { "where you began".into() } };
        let stops = r.by.into_iter().map(|at| Place { at, name: String::new() }).collect();
        let journey = Journey { from: place.clone(), to: place, stops, round: want, turn: turn as u32, ..Default::default() };
        self.trip = Some(Trip { journey, route: r.route, ends: r.ends });
        self.corner = None;
        self.version += 1;
        self.fit();
        self.open = Page::Route;
    }

    /// N on the page of the way: something else of the same kind.
    pub(crate) fn another(&mut self) {
        let Some(j) = self.trip.as_ref().map(|t| t.journey.clone()) else { return };
        if j.round > 0 {
            return self.find_round(j.from.at, j.round, j.turn as usize + 1, self.route_length().unwrap_or(0));
        }
        if j.stops.iter().any(|s| !s.name.is_empty()) {
            self.plan.home = j.from.at == j.to.at;
            self.plan.places = [j.from].into_iter().chain(j.stops.into_iter().filter(|s| !s.name.is_empty())).collect();
            if !self.plan.home {
                self.plan.places.push(j.to);
            }
            self.plan.places.truncate(MOST_STOPS);
            return self.open_plan();
        }
        self.aim = Aim::End { from: None };
        self.find("");
    }

    // Keeping.

    pub(crate) fn keep_trip(&mut self) {
        let Some(t) = &self.trip else { return };
        let j = &t.journey;
        let mut text = if !j.name.is_empty() {
            j.name.clone()
        } else if j.round > 0 {
            format!("Loop walk, {}", say::distance(t.route.length as u64, self.miles))
        } else {
            j.to.name.clone()
        };
        clip(&mut text, LONGEST_NOTE);
        self.open = Page::Name { text };
    }

    pub(crate) fn on_name(&mut self, key: Key, mut text: String) {
        match key {
            Key::Char(c) if text.chars().count() < LONGEST_NOTE => text.push(c),
            Key::Backspace if !text.is_empty() => drop(text.pop()),
            Key::Backspace => {
                self.open = Page::Route;
                return;
            }
            Key::Enter if text.trim().is_empty() => self.word = "It needs a name".into(),
            Key::Enter => {
                let (map, mode) = (self.map_id(), self.mode as u8);
                let Some(t) = &mut self.trip else { return };
                t.journey.name = text.trim().into();
                let journey = Journey { step: 0, ..t.journey.clone() };
                let same = self.trips.iter().position(|k| k.map == map && k.journey.name == journey.name);
                self.open = Page::Route;
                if let Some(i) = same {
                    self.trips.remove(i);
                } else if self.trips.len() >= MOST_TRIPS {
                    self.word = format!("{MOST_TRIPS} trips is all there is room for. Delete one first.");
                    return;
                }
                self.trips.insert(0, KeptTrip { map, mode, journey });
                self.word = "Kept. F1, Trips has it.".into();
                return;
            }
            _ => {}
        }
        self.open = Page::Name { text };
    }

    // GPX.

    /// The way on the map as a GPX file: its name and the text. `Err` says why not.
    pub fn trip_gpx(&self) -> Result<(String, String), String> {
        let t = self.trip.as_ref().ok_or("There is no way on the map to give")?;
        let c = self.map.header.corner.ok_or("This map was made before Atlas 0.6 and doesn't say where on the globe it is. Get it again from your computer.")?;
        let j = &t.journey;
        let name = if j.name.is_empty() { if j.round > 0 { "Loop walk".to_string() } else { format!("Way to {}", j.to.name) } } else { j.name.clone() };
        let ends = [&j.from, &j.to].into_iter().take(if j.from.at == j.to.at { 1 } else { 2 });
        // The ends stand where the line ends, so that no neighbour is taken for them.
        let line = &t.route.line;
        let ends = ends.zip([line[0], line[line.len() - 1]]).map(|(s, at)| (at, &s.name));
        let stops = ends.chain(j.stops.iter().map(|s| (s.at, &s.name))).filter(|s| !s.1.is_empty()).map(|(at, name)| (c.globe(at), name.clone())).collect();
        let mut track = Track { name: name.clone(), line: t.route.line.iter().map(|p| c.globe(*p)).collect(), stops };
        track.thin(MOST_GIVEN, 40);
        Ok((name, gpx::write(&track)))
    }

    /// A GPX file: its walk is put on the map, along the streets if it goes by them,
    /// otherwise as the line it is. `Err` says what is wrong with it.
    pub fn take_gpx(&mut self, text: &str) -> Result<(), String> {
        let c = self.map.header.corner.ok_or("This map was made before Atlas 0.6 and doesn't say where on the globe it is. Get it again from your computer.")?;
        let mut t = gpx::read(text)?;
        t.thin(3000, 40);
        let (lo, hi) = (self.map.header.min, self.map.header.max);
        let inside = |p: &P| p.0 >= lo.0 && p.0 <= hi.0 && p.1 >= lo.1 && p.1 <= hi.1;
        let mut line: Vec<P> = t.line.iter().map(|g| c.place(*g)).collect();
        let whole = line.iter().all(inside);
        // The first stretch of it that is on this map.
        let from = line.iter().position(inside).ok_or("This walk isn't on the map that is open")?;
        let to = line[from..].iter().position(|p| !inside(p)).map_or(line.len(), |n| from + n);
        line = line[from..to].to_vec();
        if line.len() < 2 {
            return Err("This walk isn't on the map that is open".into());
        }
        let named: Vec<Place> = t.stops.into_iter().map(|(g, name)| Place { at: c.place(g), name }).collect();
        let near = |at: P, usual: &str| {
            let n = named.iter().filter(|s| distance(s.at, at) < BESIDE).min_by_key(|s| distance(s.at, at));
            Place { at, name: n.map_or(usual.into(), |n| n.name.clone()) }
        };
        let last = line[line.len() - 1];
        let mut j = Journey { from: near(line[0], "the start"), to: near(last, "the end"), name: t.name, ..Default::default() };
        // Places on the way, where they come on it.
        let along = |p: P| line.iter().enumerate().map(|(i, q)| (distance(p, *q), i)).min().unwrap_or_default();
        let on_the_way: Vec<(usize, Place)> = named.iter().filter(|s| ![&j.from, &j.to].iter().any(|e| e.name == s.name && distance(e.at, s.at) < BESIDE)).map(|s| (along(s.at), s)).filter(|((far, _), _)| *far < 4 * BESIDE).map(|((_, i), s)| (i, s.clone())).take(MOST_STOPS).collect();
        self.artist.forget();
        self.map.for_ways();
        let mode = if self.mode == Mode::Car { Mode::Foot } else { self.mode };
        let mut stops;
        match trip::follow(&mut self.map, &line, mode) {
            Some((by, ..)) => {
                stops = by.into_iter().map(|at| (along(at).1, Place { at, name: String::new() })).collect::<Vec<_>>();
                stops.extend(on_the_way);
            }
            None => {
                stops = on_the_way;
                let mut slack = 4;
                while line.len() > MOST_POINTS {
                    line = gpx::thinned(&line, slack);
                    slack *= 2;
                }
                j.line = line;
            }
        }
        stops.sort_by_key(|s| s.0);
        j.stops = stops.into_iter().map(|s| s.1).collect();
        self.mode = mode;
        self.aim = Aim::Look;
        self.go(j, false);
        if !matches!(self.open, Page::Route) {
            return Err(core::mem::take(&mut self.word));
        }
        if !whole {
            self.word = "Part of this walk is off the map. This is the first stretch on it.".into();
        }
        Ok(())
    }

    /// Hand the way on the map to the computer.
    pub(crate) fn give(&mut self) {
        match self.trip_gpx() {
            Ok((name, text)) => {
                self.want = Want::GiveWalk { name, text };
                self.open_form();
            }
            Err(why) => self.word = why,
        }
    }

    // Lost on a trip.

    /// The rest of the journey from another place.
    pub(crate) fn rest_from(&self, from: Place, to: Place) -> Journey {
        let Some(t) = self.trip.as_ref().filter(|t| t.journey.to == to) else { return Journey { from, to, ..Default::default() } };
        let mark = t.route.steps[(t.journey.step as usize).min(t.route.steps.len() - 1)].mark;
        let left = t.journey.stops.iter().zip(&t.ends).filter(|(_, end)| t.journey.line.is_empty() && **end >= mark).map(|(s, _)| s.clone());
        Journey { from, to, stops: left.collect(), name: t.journey.name.clone(), ..Default::default() }
    }

    // What it looks like.

    pub(crate) fn paint_trips(&mut self, sel: usize) {
        head(&mut self.page, "Trips");
        let rows = self.shelf_of_trips();
        let n = rows.len();
        let c = &mut self.page;
        let fit = ((c.h - 36 - 24) / tall()) as usize;
        let from = first(sel, n, fit);
        for (i, r) in rows.iter().enumerate().skip(from).take(fit) {
            let y = 36 + (i - from) as i32 * tall();
            chosen(c, Rect::new(4, y, c.w - 5, y + tall() - 3), i == sel);
            let (title, line) = match r {
                Shelf::Plan if self.plan.places.is_empty() => ("Several stops".to_string(), "Atlas finds the best order".to_string()),
                Shelf::Plan => ("Several stops".into(), format!("You have put together {}", self.plan.places.len())),
                Shelf::Round => ("A loop walk".into(), "As long as you like, and back".into()),
                Shelf::Kept(k) => (self.trips[*k].journey.name.clone(), describe(&self.trips[*k])),
                Shelf::Take => ("Get a walk from your computer".into(), "A GPX file, by atlas-send".into()),
            };
            TITLE.text(c, EDGE + 6, y + 3, &TITLE.fit(&title, c.w - 2 * EDGE - 12));
            PLAIN_TEXT.text(c, EDGE + 6, y + 20, &PLAIN_TEXT.fit(&line, c.w - 2 * EDGE - 12));
        }
        more(c, from, fit, n, 36, 36 + fit as i32 * tall());
        if matches!(rows.get(sel), Some(Shelf::Kept(_))) { foot(c, &["Enter open", "D delete", "Backspace the map"]) } else { foot(c, &["Enter open", "Backspace the map"]) }
        self.say_word();
    }

    pub(crate) fn paint_plan(&mut self, sel: usize) {
        head(&mut self.page, "Several stops");
        let miles = self.miles;
        let far: Vec<String> = self.plan.places.windows(2).map(|w| say::distance(self.map.header.decimetres(w[0].at, w[1].at) as u64, miles)).collect();
        let c = &mut self.page;
        let w = c.w;
        if self.plan.places.is_empty() {
            let y = PLAIN_TEXT.wrap(c, EDGE, 44, w - 2 * EDGE, 4, "Add the places you want to see, first the one where you begin. Atlas puts the others in the best order.");
            PLAIN_TEXT.wrap(c, EDGE, y + 10, w - 2 * EDGE, 4, "On the map, Enter on any place offers to add it too.");
        }
        for (i, p) in self.plan.places.iter().enumerate() {
            let y = 38 + i as i32 * 34;
            chosen(c, Rect::new(4, y, w - 5, y + 31), i == sel);
            let mid = (EDGE + 14, y + 15);
            if i == 0 {
                c.disc(mid, 13, true);
                c.disc(mid, 7, false);
            } else {
                number(c, mid, i);
            }
            let d = i.checked_sub(1).map(|i| far[i].clone()).unwrap_or_else(|| "start".into());
            PLAIN_TEXT.text_right(c, w - EDGE, y + 10, &d);
            TITLE.text(c, 46, y + 8, &TITLE.fit(&p.name, w - 46 - EDGE - 8 - PLAIN_TEXT.width(&d)));
        }
        let base = c.h - 84;
        c.fill(Rect::new(EDGE, base, w - 1 - EDGE, base), true);
        BOLD.text(c, EDGE, base + 8, if self.plan.own_order { "In the order they are here" } else { "Atlas chooses the best order" });
        PLAIN_TEXT.text_right(c, w - EDGE, base + 8, "O change");
        BOLD.text(c, EDGE, base + 24, if self.plan.home { "And back to the start at the end" } else { "Ends at the last one" });
        PLAIN_TEXT.text_right(c, w - EDGE, base + 24, "H change");
        PLAIN_TEXT.text(c, EDGE, base + 46, if font::is_big() { "Left and Right move a stop" } else { "Left and Right move a stop up and down the list." });
        foot(c, &["Enter find the way", "A add", "D take out", "Backspace"]);
        self.say_word_above(base);
    }

    pub(crate) fn paint_round(&mut self) {
        head(&mut self.page, "A loop walk");
        let want = self.halves * half(self.miles);
        let from = if self.here.is_some() { "It begins and ends where you are.".to_string() } else { "It begins and ends at the cross on the map. If you say where you are, it begins there.".into() };
        let c = &mut self.page;
        let w = c.w;
        let mid = c.h / 2 - 60;
        PLAIN_TEXT.wrap(c, EDGE, 44, w - 2 * EDGE, 3, &from);
        BOLD.text_centre(c, w / 2, mid - 26, "How long?");
        let tenths = self.halves * 5;
        let text = format!("{}.{} {}", tenths / 10, tenths % 10, if self.miles { "miles" } else { "km" });
        HUGE.text_centre(c, w / 2, mid, &text);
        for s in [-1, 1] {
            let x = w / 2 + s * 92;
            (0..11).for_each(|i| c.fill(Rect::new((x + s * (10 - i)).min(x), mid + 17 - i, (x + s * (10 - i)).max(x), mid + 17 + i), true));
        }
        let bike = self.mode == Mode::Bike;
        let pace = if bike { PACE * 3 } else { PACE };
        PLAIN_TEXT.text_centre(c, w / 2, mid + 44, &format!("{}, about {}", say::mode(if bike { Mode::Bike } else { Mode::Foot }), say::time(want / pace * 100)));
        PLAIN_TEXT.wrap(c, EDGE, mid + 92, w - 2 * EDGE, 4, "Atlas looks for a loop by streets and paths of about that length, and walks as little as it can twice. N shows another.");
        foot(c, &["Enter find one", "Left Right length", if bike { "M on foot" } else { "M by bike" }]);
        self.say_word();
    }

    pub(crate) fn paint_name(&mut self, text: &str) {
        head(&mut self.page, "Keep this trip");
        let c = &mut self.page;
        BOLD.text(c, EDGE, 44, "Its name");
        field(c, 60, text);
        PLAIN_TEXT.wrap(c, EDGE, 108, c.w - 2 * EDGE, 3, "One with the same name on this map is replaced.");
        foot(c, &["Enter keep it", "Backspace takes a letter back"]);
        self.say_word();
    }
}

fn describe(k: &KeptTrip) -> String {
    let named = k.journey.stops.iter().filter(|s| !s.name.is_empty()).count();
    let how = say::mode(crate::saved::mode(k.mode));
    if !k.journey.line.is_empty() {
        "A line that isn't made of streets".into()
    } else if k.journey.round > 0 {
        format!("{how}, round")
    } else if named > 0 {
        format!("{how}, {named} stop{} on the way", if named == 1 { "" } else { "s" })
    } else {
        format!("{how}, to {}", k.journey.to.name)
    }
}

/// A black disc with a number in it.
pub(crate) fn number(c: &mut Canvas, p: P, n: usize) {
    c.disc(p, 17, false);
    c.disc(p, 15, true);
    let text = format!("{n}");
    BOLD.text_light(c, p.0 - BOLD.width(&text) / 2 + 1, p.1 - BOLD.rise() + BOLD.capital() / 2, &text);
}

/// The way along a line that isn't made of streets.
pub(crate) fn drawn(map: &Map, j: &Journey) -> (Route, Vec<u32>) {
    let line = &j.line;
    let last = line.len() - 1;
    let mut far = Vec::with_capacity(line.len());
    let mut sum = 0;
    for (i, p) in line.iter().enumerate() {
        sum += if i > 0 { map.header.decimetres(line[i - 1], *p) } else { 0 };
        far.push(sum);
    }
    let mut ends: Vec<u32> = Vec::new();
    let mut from = 0;
    for s in &j.stops {
        from = (from..=last).min_by_key(|&i| distance(line[i], s.at)).unwrap_or(last);
        ends.push(from as u32);
    }
    let came = |i: usize| if i == 0 { (line[1].0 - line[0].0, line[1].1 - line[0].1) } else { (line[i].0 - line[i - 1].0, line[i].1 - line[i - 1].1) };
    let mut steps = alloc::vec![Step { turn: Turn::Start(wind(came(0))), at: line[0], road: Road::Path, name: None, length: 0, mark: 0, came: came(0) }];
    let named = j.stops.iter().zip(&ends).filter(|s| !s.0.name.is_empty()).enumerate().map(|(n, (_, i))| (Turn::Stop(n as u8), *i as usize));
    for (turn, i) in named.chain([(Turn::End, last)]) {
        let before = steps.len() - 1;
        steps[before].length = far[i] - far[steps[before].mark as usize];
        steps.push(Step { turn, at: line[i], road: Road::Path, name: None, length: 0, mark: i as u32, came: came(i) });
    }
    ends.push(last as u32);
    (Route { mode: Mode::Foot, cost: sum / PACE * 100, length: sum, line: line.clone(), steps, edges: Vec::new(), looked: 0 }, ends)
}

/// Numbers at the stops of a trip.
pub(crate) fn numbers(c: &mut Canvas, t: &Trip, dot: impl Fn(P) -> P, area: &Rect) {
    let named = t.journey.stops.iter().zip(&t.ends).filter(|s| !s.0.name.is_empty());
    for (n, (_, end)) in named.enumerate() {
        let p = dot(t.route.line[(*end as usize).min(t.route.line.len() - 1)]);
        if clip_line(p, p, area).is_some() {
            number(c, p, n + 1);
        }
    }
}

/// A smaller heading on the page of the way.
pub(crate) fn heading(j: &Journey) -> (String, String) {
    let named = j.stops.iter().filter(|s| !s.name.is_empty()).count();
    let name = |usual: String| if j.name.is_empty() { usual } else { j.name.clone() };
    if j.round > 0 {
        ("From where you begin and back".into(), name("A loop walk".into()))
    } else if named > 0 {
        let end = if j.from.at == j.to.at { "and back".to_string() } else { format!("to {}", j.to.name) };
        (format!("From {}, {named} stop{}, {end}", j.from.name, if named == 1 { "" } else { "s" }), name(format!("Trip to {}", if j.from.at == j.to.at { &j.stops.iter().rfind(|s| !s.name.is_empty()).unwrap_or(&j.to).name } else { &j.to.name })))
    } else {
        (format!("From {}", j.from.name), name(format!("To {}", j.to.name)))
    }
}
