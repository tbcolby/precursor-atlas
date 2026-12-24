//! The app: which page is open, what a key does there, what is remembered.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use precursor_appkit_core::keys::Key;

use crate::canvas::{changes, distance, Canvas, Rect, P};
use crate::country::ways;
use crate::draw::Artist;
use crate::font;
use crate::format::{each_height, each_spot, name, part, tile_part, Kind, Mode};
use crate::label::Placed;
use crate::keepup::{leg, Tally};
use crate::look::Look;
use crate::map::Map;
use crate::hours::Hours;
use crate::maps::{Form, Line, Order, Want};
use crate::near::Near;
use crate::nearby::Row;
use crate::rides::{Buses, Going};
use crate::route::{self, Edge, Route, Spot};
use crate::saved::{clip, mode, sound, Journey, KeptTrip, Left, LoadError, Pin, Place, Saved, LONGEST_NOTE, MOST_LEFT, MOST_PINS, MOST_TRIPS, VERSION};
use crate::say;
use crate::search::{self, Found};
use crate::shelf::Kept;
use crate::trip::{self, MOST_STOPS};
use crate::trips::{drawn, Plan};
use crate::view::View;

/// The island that comes with the app, so that it works when first opened.
pub static ORLOCK: &[u8] = include_bytes!("../maps/orlock.map");

fn orlock() -> Map { Map::open(Box::new(ORLOCK)).expect("the map in the app is tested") }

/// Dots the map moves for an arrow key, and with small steps.
const STEP: i32 = 64;
const SMALL_STEP: i32 = 6;
/// Height of the strip under the map.
pub(crate) fn strip() -> i32 { font::room(42, 48) }
/// A street belongs to the cross when it is this many dots away or less.
const NEAR: i32 = 22;
const LONGEST_SEARCH: usize = 40;
const HITS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Stay,
    Leave,
}

/// What a chosen place is wanted for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Aim {
    /// Only to look at it.
    Look,
    /// The start of a way to there; to walk on at once, for someone who was lost.
    Start { to: Place, walk: bool },
    /// The end of a way, from there or from where one is.
    End { from: Option<Place> },
    /// To say where one is, and maybe go on from there.
    Here { to: Option<Place>, walk: bool },
    /// One more place for a trip.
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Do {
    WayThere,
    WayFrom,
    Pin,
    Unpin,
    IAmHere,
    Measure,
    AddStop,
    Hours(u32),
    /// What leaves from here, or the stops around it.
    Board,
    Buses,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Item {
    Find,
    Near,
    Buses,
    Way,
    Where,
    Pins,
    Measure,
    Whole,
    Maps,
    Trips,
    Looks,
    Settings,
    Help,
    About,
    Leave,
}

/// New ones go behind the old, for fingers remember the way.
pub(crate) const MENU: [Item; 15] = [Item::Find, Item::Near, Item::Way, Item::Where, Item::Pins, Item::Measure, Item::Whole, Item::Maps, Item::Trips, Item::Looks, Item::Settings, Item::Buses, Item::Help, Item::About, Item::Leave];

/// Ways to say where one starts.
pub(crate) const STARTS: [&str; 3] = ["Two streets that cross", "Find a name", "Point to it on the map"];

pub(crate) enum Page {
    Map,
    /// What is under the cross, and what to do with it.
    Card { place: Place, line: String, list: Vec<Do>, sel: usize },
    Find { sel: usize },
    /// What people look for, and the nearest of each.
    Kinds { nearest: Vec<Option<P>>, sel: usize },
    /// The nearest of one kind.
    Near { group: usize, only_open: bool, list: Vec<Row>, sel: usize },
    /// When a place is open.
    Hours { name: String, hours: Hours },
    /// Stops, and what leaves from them.
    Buses(Buses),
    /// "Where are you?"
    Ask { sel: usize },
    /// Streets that meet the one chosen.
    Cross { street: String, list: Vec<(Place, String)>, sel: usize },
    Menu { sel: usize },
    Route,
    Turns { sel: usize },
    Walk,
    Pins { sel: usize },
    Note { pin: usize, text: String, new: bool },
    Measure,
    /// Round walks, and trips that were kept.
    Trips { sel: usize },
    /// The stops of the trip being put together.
    Plan { sel: usize },
    /// How long a round walk should be.
    Round,
    /// Miles and hours.
    Settings { sel: usize },
    /// Which way to draw the map, seen on the map itself, and which it was before.
    Looks { was: Look },
    /// What to call a trip that is kept.
    Name { text: String },
    /// The maps there are. Which one is chosen: the island, then the others, then getting one.
    Maps { sel: usize },
    /// "Delete it?"
    Remove { sel: usize },
    /// Address, code, zip code, miles.
    Form { at: usize },
    /// A map on its way.
    Getting,
    Help { page: usize },
    About,
}

pub(crate) struct Trip {
    pub journey: Journey,
    pub route: Route,
    /// Where on the line each stop is, and the end.
    pub ends: Vec<u32>,
}

/// The ways round a corner, for its picture.
pub(crate) struct Corner {
    pub step: usize,
    pub streets: Vec<Edge>,
}

pub struct Atlas {
    pub(crate) map: Map,
    pub(crate) artist: Artist,
    /// The street nearest to a point, within a distance, as it was looked up last.
    pub(crate) nearest: Option<(P, i32, Option<Spot>)>,
    /// Being drawn, on the glass, and the map alone.
    pub(crate) page: Canvas,
    shown: Canvas,
    pub(crate) land: Canvas,
    /// What `land` shows.
    pub(crate) drawn: Option<(View, u32)>,
    /// Goes up when something on the map changes.
    pub(crate) version: u32,
    fresh: bool,
    pub(crate) open: Page,
    pub(crate) aim: Aim,
    pub(crate) centre: P,
    pub(crate) shift: u8,
    /// Where one looked before a jump.
    back: Vec<(P, u8)>,
    pub(crate) small: bool,
    pub(crate) look: Look,
    /// Chosen: 0 by the place, 1 miles or 12 hours, 2 kilometers or 24.
    pub(crate) units: [u8; 2],
    /// What that comes to on this map.
    pub(crate) miles: bool,
    pub(crate) twelve: bool,
    /// Millimeters of a step, 0 for the usual. Whether to count them, whether something here
    /// can, and whether they are on the way.
    pub(crate) stride: u32,
    pub(crate) count: bool,
    pub(crate) sensor: bool,
    pub(crate) under_way: bool,
    pub(crate) tally: Tally,
    pub(crate) mode: Mode,
    /// Large letters.
    pub(crate) big: bool,
    pub(crate) here: Option<P>,
    pub(crate) pins: Vec<Pin>,
    elsewhere: Vec<Left>,
    pub(crate) maps: Vec<Kept>,
    /// Storage couldn't say which maps there are.
    pub(crate) shelf_silent: bool,
    pub(crate) order: Option<Order>,
    pub(crate) far: Line,
    /// The map that is open hasn't been read back from storage yet.
    pub(crate) unchecked: bool,
    pub(crate) form: Form,
    /// The map chosen last, open or not, and the computer called last.
    pub(crate) last: String,
    pub(crate) computer: String,
    /// What the computer is called for.
    pub(crate) want: Want,
    pub(crate) trip: Option<Trip>,
    pub(crate) plan: Plan,
    pub(crate) trips: Vec<KeptTrip>,
    /// How long a round walk was last, in halves.
    pub(crate) halves: u32,
    pub(crate) typed: String,
    pub(crate) found: Found,
    pub(crate) line: Vec<P>,
    pub(crate) corner: Option<Corner>,
    pub(crate) greeted: bool,
    /// Minutes since Monday by the device's clock, and the ones asked about instead.
    pub(crate) clock: Option<u32>,
    pub(crate) when: Option<u32>,
    /// The same in minutes since 1970, for timetables.
    pub(crate) now: Option<u64>,
    pub(crate) asked: Option<u64>,
    /// The ride that was looked up last.
    pub(crate) going: Option<Going>,
    /// Said once, at the foot of the page, until the next key.
    pub(crate) word: String,
    /// Something about storage that stays until it is settled.
    pub(crate) trouble: String,
    pub(crate) placed: Vec<Placed>,
}

impl Atlas {
    /// With the island that comes with it, or the map given.
    pub fn new(w: i32, h: i32, map: Option<Map>) -> Self {
        let map = map.unwrap_or_else(orlock);
        let (centre, shift, last) = (map.header.start, map.header.shift, format!("{:08x}", map.header.id));
        let mut new = Self {
            map,
            artist: Artist::new(w, h),
            nearest: None,
            page: Canvas::new(w, h),
            shown: Canvas::new(w, h),
            land: Canvas::new(w, h),
            drawn: None,
            version: 0,
            fresh: true,
            open: Page::Map,
            aim: Aim::Look,
            centre,
            shift,
            back: Vec::new(),
            small: false,
            units: [0; 2],
            miles: false,
            twelve: false,
            look: Look::default(),
            stride: 0,
            count: true,
            sensor: true,
            under_way: false,
            tally: Tally::default(),
            mode: Mode::Foot,
            big: false,
            here: None,
            pins: Vec::new(),
            elsewhere: Vec::new(),
            maps: Vec::new(),
            shelf_silent: false,
            order: None,
            far: Line::Idle,
            unchecked: false,
            form: Form::default(),
            last,
            computer: String::new(),
            want: Want::Map,
            trip: None,
            plan: Plan::default(),
            trips: Vec::new(),
            halves: 6,
            typed: String::new(),
            found: Found::default(),
            line: Vec::new(),
            corner: None,
            greeted: false,
            clock: None,
            when: None,
            now: None,
            asked: None,
            going: None,
            word: String::new(),
            trouble: String::new(),
            placed: Vec::new(),
        };
        new.settle_units();
        new
    }

    /// The canvas may have another size after a change of focus.
    pub fn resize(&mut self, w: i32, h: i32) {
        if (self.page.w, self.page.h) != (w, h) {
            self.artist = Artist::new(w, h);
            (self.page, self.shown, self.land) = (Canvas::new(w, h), Canvas::new(w, h), Canvas::new(w, h));
            self.drawn = None;
        }
        self.fresh = true;
    }

    /// Something else has been on the glass: paint all of it next time.
    pub fn repaint(&mut self) { self.fresh = true; }

    /// For tests: every text on the page, with the box around it.
    pub fn texts(&mut self) -> Vec<(Rect, String)> {
        self.page.texts = Some(Vec::new());
        self.paint();
        self.page.texts.take().unwrap_or_default()
    }

    pub fn trouble(&mut self, text: &str) { self.trouble = text.into(); }

    pub(crate) fn map_id(&self) -> String { format!("{:08x}", self.map.header.id) }

    pub(crate) fn view(&self) -> View { View { centre: self.centre, shift: self.shift, w: self.page.w, h: self.page.h - strip() } }

    pub(crate) fn my_pins(&self) -> Vec<usize> {
        let id = self.map_id();
        let mut all: Vec<usize> = (0..self.pins.len()).filter(|&i| self.pins[i].map == id).collect();
        all.sort_by_key(|&i| distance(self.pins[i].at, self.centre));
        all
    }

    /// Miles or kilometers, 12 hours or 24, by choice or by where the map is.
    pub(crate) fn settle_units(&mut self) {
        font::set_big(self.big);
        let h = &self.map.header;
        let there = h.corner.map(|c| ways(c.globe((h.min.0 / 2 + h.max.0 / 2, h.centre_row())))).unwrap_or_default();
        let choose = |n: u8, there: bool| if n == 0 { there } else { n == 1 };
        (self.miles, self.twelve) = (choose(self.units[0], there.miles), choose(self.units[1], there.twelve));
        self.version += 1;
    }

    fn on_settings(&mut self, key: Key, mut sel: usize) {
        match key {
            Key::Up => sel = sel.saturating_sub(1),
            Key::Down => sel = (sel + 1).min(self.units.len() + 1),
            Key::Right | Key::Enter | Key::Left if sel == self.units.len() => self.count ^= true,
            Key::Right | Key::Enter | Key::Left if sel > self.units.len() => self.big ^= true,
            Key::Right | Key::Enter => self.units[sel] = (self.units[sel] + 1) % 3,
            Key::Left => self.units[sel] = (self.units[sel] + 2) % 3,
            Key::Backspace => return,
            _ => {}
        }
        self.settle_units();
        self.open = Page::Settings { sel };
    }

    fn set_look(&mut self, look: Look) {
        if self.look != look {
            self.look = look;
            self.version += 1;
        }
    }

    // Saving.

    pub fn to_saved(&self) -> Saved {
        Saved {
            version: VERSION,
            map: self.map_id(),
            centre: Some(self.centre),
            shift: self.shift,
            miles: self.units[0] == 1,
            units: self.units[0],
            clock: self.units[1],
            stride: self.stride,
            no_steps: !self.count,
            big: self.big,
            look: self.look as u8,
            mode: self.mode as u8,
            here: self.here,
            journey: self.trip.as_ref().map(|t| t.journey.clone()),
            plan: self.plan.places.clone(),
            home: self.plan.home,
            pins: self.pins.clone(),
            trips: self.trips.clone(),
            elsewhere: self.elsewhere.clone(),
            last: self.last.clone(),
            computer: self.computer.clone(),
            greeted: self.greeted,
        }
    }

    pub fn load(&mut self, mut s: Saved) -> Result<(), LoadError> {
        if s.version > VERSION {
            return Err(LoadError::NewerVersion(s.version));
        }
        let now = crate::maps::island_id();
        let names = [&mut s.map, &mut s.last].into_iter().chain(s.pins.iter_mut().map(|p| &mut p.map)).chain(s.elsewhere.iter_mut().map(|l| &mut l.map)).chain(s.trips.iter_mut().map(|t| &mut t.map));
        names.filter(|n| crate::maps::OLD_ISLANDS.contains(&n.as_str())).for_each(|n| n.clone_from(&now));
        self.big = s.big;
        self.units = [if s.units == 0 && s.miles { 1 } else { s.units }, s.clock].map(|u| if u > 2 { 0 } else { u });
        self.settle_units();
        self.count = !s.no_steps;
        self.stride = if (350..=1_500).contains(&s.stride) { s.stride } else { 0 };
        self.look = Look::from(s.look);
        self.mode = mode(s.mode);
        self.greeted = s.greeted;
        self.pins = s.pins;
        self.trips = s.trips.into_iter().filter_map(|t| sound(Some(t.journey)).map(|journey| KeptTrip { journey, ..t })).take(MOST_TRIPS).collect();
        self.version += 1;
        self.elsewhere = s.elsewhere;
        self.last = [s.last, s.map.clone(), core::mem::take(&mut self.last)].into_iter().find(|l| !l.is_empty()).unwrap_or_default();
        self.computer = s.computer;
        // The rest means something only on the map it was made with.
        self.put_away(Left { map: s.map, centre: s.centre, shift: s.shift, here: s.here, journey: s.journey, plan: s.plan, home: s.home });
        self.take_out();
        Ok(())
    }

    fn put_away(&mut self, left: Left) {
        if !left.map.is_empty() {
            self.elsewhere.retain(|l| l.map != left.map);
            self.elsewhere.insert(0, left);
            self.elsewhere.truncate(MOST_LEFT);
        }
    }

    /// Go where one was on the map that is open now.
    fn take_out(&mut self) {
        let id = self.map_id();
        let Some(i) = self.elsewhere.iter().position(|l| l.map == id) else { return };
        let l = self.elsewhere.remove(i);
        self.shift = l.shift.min(self.map.widest());
        if let Some(c) = l.centre {
            self.centre = c;
        }
        self.keep_inside();
        self.here = l.here;
        self.plan = Plan { places: l.plan.into_iter().take(MOST_STOPS).collect(), home: l.home, own_order: false };
        if let Some(j) = sound(l.journey) {
            let (step, along) = (j.step, j.along);
            if self.travel(j).is_ok() {
                if let Some(t) = &mut self.trip {
                    t.journey.step = step.min(t.route.steps.len() as u32 - 1);
                    t.journey.along = along.min(leg(&t.route, t.journey.step));
                }
            }
        }
    }

    /// Open another map, or the island. Where one was on this one is kept.
    pub fn open_map(&mut self, map: Option<Map>) {
        self.unchecked = false;
        let left = Left { map: self.map_id(), centre: Some(self.centre), shift: self.shift, here: self.here, journey: self.trip.take().map(|t| t.journey), plan: core::mem::take(&mut self.plan.places), home: self.plan.home };
        self.put_away(left);
        self.map = map.unwrap_or_else(orlock);
        (self.centre, self.shift) = (self.map.header.start, self.map.header.shift);
        (self.here, self.corner, self.drawn, self.nearest) = (None, None, None, None);
        self.artist.forget();
        (self.open, self.aim) = (Page::Map, Aim::Look);
        self.back.clear();
        self.line.clear();
        self.typed.clear();
        self.word.clear();
        self.found = Found::default();
        (self.going, self.asked) = (None, None);
        self.settle_units();
        self.take_out();
    }

    /// The map that is open was stored, but nobody has made sure of it.
    pub fn not_checked(&mut self) { self.unchecked = true; }

    /// Its id, if somebody should.
    pub fn to_check(&self) -> Option<String> { (self.unchecked && !matches!(self.far, Line::Checking { .. })).then(|| self.map_id()) }

    // Keys.

    pub fn on_key(&mut self, key: Key) -> Action {
        self.word.clear();
        if key == Key::F(4) {
            return Action::Leave;
        }
        if !self.greeted {
            self.greeted = true;
            if matches!(key, Key::Enter | Key::Backspace) {
                return Action::Stay;
            }
        }
        let page = core::mem::replace(&mut self.open, Page::Map);
        // From anywhere but where letters are written.
        let writing = matches!(page, Page::Find { .. } | Page::Note { .. } | Page::Form { .. } | Page::Name { .. });
        match key {
            Key::F(1) if !writing => {
                self.open = if matches!(page, Page::Menu { .. }) { Page::Map } else { Page::Menu { sel: 0 } };
                return Action::Stay;
            }
            Key::F(2) if !matches!(page, Page::Note { .. } | Page::Form { .. } | Page::Name { .. }) => {
                if !matches!(page, Page::Find { .. }) {
                    self.aim = Aim::Look;
                }
                self.find("");
                return Action::Stay;
            }
            Key::F(3) if matches!(page, Page::Walk) => {
                self.lost();
                return Action::Stay;
            }
            Key::F(3) if !writing => {
                self.way_key();
                return Action::Stay;
            }
            _ => {}
        }
        match page {
            Page::Map => self.on_map(key),
            Page::Card { place, line, list, sel } => self.on_card(key, place, line, list, sel),
            Page::Find { sel } => self.on_find(key, sel),
            Page::Kinds { nearest, sel } => self.on_kinds(key, nearest, sel),
            Page::Near { group, only_open, list, sel } => self.on_near(key, group, only_open, list, sel),
            Page::Buses(b) => self.on_buses(key, b),
            Page::Ask { sel } => self.on_ask(key, sel),
            Page::Cross { street, list, sel } => self.on_cross(key, street, list, sel),
            Page::Menu { sel } => return self.on_menu(key, sel),
            Page::Route => self.on_route(key),
            Page::Turns { sel } => self.on_turns(key, sel),
            Page::Walk => self.on_walk(key),
            Page::Pins { sel } => self.on_pins(key, sel),
            Page::Note { pin, text, new } => self.on_note(key, pin, text, new),
            Page::Measure => self.on_measure(key),
            Page::Trips { sel } => self.on_trips(key, sel),
            Page::Plan { sel } => self.on_plan(key, sel),
            Page::Round => self.on_round(key),
            Page::Settings { sel } => self.on_settings(key, sel),
            Page::Looks { was } => {
                let n = self.look as u8;
                match key {
                    Key::Up | Key::Left => self.set_look(Look::from(n.saturating_sub(1))),
                    Key::Down | Key::Right => self.set_look(Look::from((n + 1).min(Look::ALL.len() as u8 - 1))),
                    Key::Enter => return Action::Stay,
                    Key::Backspace => {
                        self.set_look(was);
                        return Action::Stay;
                    }
                    _ => {}
                }
                self.open = Page::Looks { was };
            }
            Page::Name { text } => self.on_name(key, text),
            Page::Maps { sel } => self.on_maps(key, sel),
            Page::Remove { sel } => self.on_remove(key, sel),
            Page::Form { at } => self.on_form(key, at),
            Page::Getting => self.on_getting(key),
            Page::Help { page } => match key {
                Key::Down | Key::Right | Key::Enter if page + 1 < crate::pages::HELP.len() => self.open = Page::Help { page: page + 1 },
                Key::Up | Key::Left => self.open = Page::Help { page: page.saturating_sub(1) },
                Key::Backspace | Key::Enter => {}
                _ => self.open = Page::Help { page },
            },
            Page::About | Page::Hours { .. } => {}
        }
        Action::Stay
    }

    /// Arrows and zoom. False if the key is something else.
    fn move_map(&mut self, key: Key) -> bool {
        let step = if self.small { SMALL_STEP } else { STEP } << self.shift;
        match key {
            Key::Left => self.centre.0 -= step,
            Key::Right => self.centre.0 += step,
            Key::Up => self.centre.1 -= step,
            Key::Down => self.centre.1 += step,
            Key::Char('+' | '=') => {
                if self.shift == 0 {
                    self.word = "This is as near as it gets".into();
                }
                self.shift = self.shift.saturating_sub(1);
            }
            Key::Char('-') => {
                if self.shift == self.widest() {
                    self.word = "This is the whole map".into();
                }
                self.shift = (self.shift + 1).min(self.widest());
            }
            Key::Char(' ') => self.small = !self.small,
            _ => return false,
        }
        self.keep_inside();
        true
    }

    /// The zoom at which all of the map is on the screen.
    fn widest(&self) -> u8 {
        let (h, w) = (&self.map.header, self.view());
        let fits = |s: u8| (h.max.0 - h.min.0) >> s <= w.w && (h.max.1 - h.min.1) >> s <= w.h;
        (0..self.map.widest()).find(|&s| fits(s)).unwrap_or(self.map.widest())
    }

    fn keep_inside(&mut self) {
        let h = &self.map.header;
        let (lo, hi) = (h.min, h.max);
        self.centre = (self.centre.0.clamp(lo.0, hi.0), self.centre.1.clamp(lo.1, hi.1));
    }

    pub(crate) fn jump(&mut self, to: P, shift: u8) {
        if self.back.len() > 20 {
            self.back.remove(0);
        }
        self.back.push((self.centre, self.shift));
        (self.centre, self.shift) = (to, shift.min(self.widest()));
        self.keep_inside();
    }

    fn on_map(&mut self, key: Key) {
        if self.move_map(key) {
            return;
        }
        match key {
            Key::Enter if self.aim != Aim::Look => {
                let (place, _) = self.under();
                self.choose(place);
            }
            Key::Enter => self.card(),
            Key::Backspace if self.aim != Aim::Look => {
                if core::mem::replace(&mut self.aim, Aim::Look) == Aim::Stop {
                    return self.open_plan();
                }
                self.word = "Never mind, then".into();
            }
            Key::Backspace => match self.back.pop() {
                Some((c, s)) => (self.centre, self.shift) = (c, s),
                None => self.word = "F4 leaves the map".into(),
            },
            Key::Char(c) => self.find(c.encode_utf8(&mut [0; 4])),
            _ => {}
        }
    }

    /// What is under the cross, and a line about it.
    pub(crate) fn under(&mut self) -> (Place, String) {
        let (place, line, _) = self.under_cross();
        (place, line)
    }

    /// The same, with what kind of thing it is, if it is one.
    fn under_cross(&mut self) -> (Place, String, Option<Kind>) {
        let at = self.centre;
        let dots = |n: i32, s: u8| n << s;
        if let Some(&i) = self.my_pins().first().filter(|&&i| distance(self.pins[i].at, at) < dots(10, self.shift) as i64) {
            let p = &self.pins[i];
            return (Place { at: p.at, name: self.pin_name(i) }, "a pin of yours".into(), None);
        }
        let mut best: Option<(i64, Kind, P, String)> = None;
        let mut height = None;
        let (l, level) = self.map.level_for(self.shift);
        let min = self.map.header.min;
        let reach = dots(12, self.shift);
        let (col, row) = (|x: i32| (x >> level.tile) - (min.0 >> level.tile), |y: i32| (y >> level.tile) - (min.1 >> level.tile));
        for r in row(at.1 - reach)..=row(at.1 + reach) {
            for c in col(at.0 - reach)..=col(at.0 + reach) {
                let Some(tile) = self.map.tile(l, c, r) else { continue };
                each_spot(tile_part(&tile.bytes, part::POINT), tile.origin, level.q, |s| {
                    let far = distance(s.at, at);
                    if far < reach as i64 && best.as_ref().is_none_or(|b| far < b.0) {
                        let name = name(tile_part(&tile.bytes, part::NAMES), s.name).unwrap_or("");
                        best = Some((far, s.kind, s.at, name.into()));
                        height = None;
                    }
                });
                each_height(tile_part(&tile.bytes, part::HEIGHT), tile.origin, level.q, |p, m| {
                    if best.as_ref().is_some_and(|b| b.1 == Kind::Hill && b.2 == p) {
                        height = Some(m);
                    }
                });
            }
        }
        let reach = dots(NEAR, self.shift);
        let street = match self.nearest {
            Some((a, r, s)) if (a, r) == (at, reach) => s,
            _ => route::nearest(&mut self.map, at, reach, |_| true),
        };
        self.nearest = Some((at, reach, street));
        let edge = street.and_then(|s| route::edge(&mut self.map, s.edge));
        let record = edge.as_ref().and_then(|e| e.name).and_then(|n| search::record(&mut self.map, n));
        let town = record.as_ref().and_then(|r| r.town).map(|t| search::name_of(&mut self.map, t)).unwrap_or_default();
        let near = record.as_ref().is_some_and(|r| r.near);
        if let Some((_, kind, p, name)) = best {
            let title = if name.is_empty() { capital(kind.name()) } else { name.clone() };
            let line = if name.is_empty() { String::new() } else { kind.name().into() };
            let line = match height {
                Some(m) if line.is_empty() => say::height(m, self.miles),
                Some(m) => format!("{line}, {}", say::height(m, self.miles)),
                None => line,
            };
            let town = if kind.is_settled() || height.is_some() { "" } else { &town };
            return (Place { at: p, name: title }, about(&line, town, near), Some(kind));
        }
        if let (Some(s), Some(e)) = (street, edge) {
            let name = record.map_or_else(|| capital(say::unnamed(e.road).trim_start_matches("the ")), |r| r.name);
            return (Place { at: s.at, name }, about("", &town, near), None);
        }
        (Place { at, name: "This spot".into() }, "no street near it".into(), None)
    }

    pub(crate) fn pin_name(&self, i: usize) -> String {
        let n = &self.pins[i].note;
        if n.is_empty() { "Pin".into() } else { n.clone() }
    }

    fn card(&mut self) {
        let (place, line, kind) = self.under_cross();
        let near = kind.and_then(|k| {
            let q = self.map.level_for(self.shift).1.q;
            crate::near::exactly(&mut self.map, k, place.at, 1 << q)
        });
        let line = self.with_hours(line, near.as_ref());
        self.card_of(place, line, near);
    }

    /// What there is to do with a place, known or found.
    pub(crate) fn card_of(&mut self, place: Place, mut line: String, near: Option<Near>) {
        let from = self.here.filter(|h| distance(*h, place.at) > 20);
        if let Some(h) = from {
            let far = say::distance(self.map.header.decimetres(h, place.at) as u64, self.miles);
            line = if line.is_empty() { format!("{far} from you") } else { format!("{line}, {far} from you") };
        }
        let pinned = self.pinned(place.at).is_some();
        let mut list = alloc::vec![Do::WayThere, Do::WayFrom, Do::Pin, Do::IAmHere, Do::Measure];
        if pinned {
            list.insert(3, Do::Unpin);
        }
        list.push(Do::AddStop);
        if let Some(h) = near.as_ref().and_then(|n| n.hours) {
            list.push(Do::Hours(h));
        }
        if self.has_times() {
            // At a stop that is what one wants to know.
            if near.is_some_and(|n| matches!(n.kind, Kind::Station | Kind::BusStop | Kind::FerryPort)) {
                list.insert(0, Do::Board);
            } else {
                list.push(Do::Buses);
            }
        }
        self.open = Page::Card { place, line, list, sel: 0 };
    }

    pub(crate) fn pinned(&self, at: P) -> Option<usize> {
        let id = self.map_id();
        self.pins.iter().position(|p| p.map == id && p.at == at)
    }

    fn on_card(&mut self, key: Key, place: Place, line: String, list: Vec<Do>, mut sel: usize) {
        match key {
            Key::Up => sel = sel.saturating_sub(1),
            Key::Down => sel = (sel + 1).min(list.len() - 1),
            Key::Backspace => return,
            Key::Enter => {
                return match list[sel] {
                    Do::WayThere => self.start(place),
                    Do::WayFrom => {
                        self.aim = Aim::End { from: Some(place) };
                        self.find("");
                    }
                    Do::Pin => self.pin(place),
                    Do::Unpin => {
                        if let Some(i) = self.pinned(place.at) {
                            self.pins.remove(i);
                            self.version += 1;
                            self.word = "The pin is gone".into();
                        }
                    }
                    Do::IAmHere => self.i_am_at(&place),
                    Do::AddStop => self.add_stop(place),
                    Do::Board => self.board_at(place.at),
                    Do::Buses => {
                        self.centre = place.at;
                        self.open_buses();
                    }
                    Do::Hours(id) => self.open_hours(place.name, id),
                    Do::Measure => {
                        self.line = alloc::vec![place.at];
                        self.open = Page::Measure;
                    }
                };
            }
            // Moving on closes it.
            k => return self.on_map(k),
        }
        self.open = Page::Card { place, line, list, sel };
    }

    fn i_am_at(&mut self, place: &Place) {
        self.here = Some(place.at);
        self.version += 1;
        self.word = format!("You are at {}", place.name);
    }

    // Finding.

    pub(crate) fn find(&mut self, text: &str) {
        self.typed = text.into();
        self.look();
        self.open = Page::Find { sel: 0 };
    }

    /// Only streets, when saying where one is.
    pub(crate) fn streets_only(&self) -> bool { matches!(self.aim, Aim::Here { .. }) }

    fn look(&mut self) {
        // The search needs the room more.
        self.artist.forget();
        self.map.forget_tiles();
        let streets = self.streets_only();
        self.found = search::find(&mut self.map, &self.typed, self.centre, HITS, |k| !streets || k == Kind::Street);
    }

    fn on_find(&mut self, key: Key, mut sel: usize) {
        let n = self.found.hits.len();
        match key {
            Key::Up => sel = sel.saturating_sub(1),
            Key::Down => sel = (sel + 1).min(n.saturating_sub(1)),
            Key::Left | Key::Right => {}
            Key::Char(c) if self.typed.chars().count() < LONGEST_SEARCH => {
                self.typed.push(c);
                self.look();
                sel = 0;
            }
            Key::Backspace => {
                if self.typed.pop().is_none() {
                    match core::mem::replace(&mut self.aim, Aim::Look) {
                        Aim::Look => {}
                        Aim::Stop => self.open_plan(),
                        _ => self.word = "Never mind, then".into(),
                    }
                    return;
                }
                self.look();
                sel = 0;
            }
            Key::Enter if n > 0 => {
                let hit = self.found.hits.swap_remove(sel.min(n - 1));
                let mut name = hit.record.name.clone();
                if let Some((number, _)) = hit.number {
                    name = format!("{number} {name}");
                }
                if self.streets_only() {
                    return self.crossings(hit.record.id, hit.record.at, name);
                }
                let near = if hit.record.kind == Kind::Street && hit.number.is_none() { 1 } else if hit.record.kind.is_settled() { 4 } else if hit.record.kind.is_nature() { 3 } else { 1 };
                self.jump(hit.record.at, near);
                let place = Place { at: hit.record.at, name };
                if self.aim == Aim::Look {
                    let line = about(if hit.record.kind == Kind::Street { "" } else { hit.record.kind.name() }, &hit.town, hit.record.near);
                    // A top says how high it is.
                    let line = match hit.record.kind {
                        Kind::Hill => Some(self.under()).filter(|u| u.0.name == place.name).map_or(line, |u| u.1),
                        _ => line,
                    };
                    // The one that was looked for, whatever else is close by.
                    let near = crate::near::exactly(&mut self.map, hit.record.kind, hit.record.at, 1);
                    let line = self.with_hours(line, near.as_ref());
                    return self.card_of(place, line, near);
                }
                return self.choose(place);
            }
            _ => {}
        }
        self.open = Page::Find { sel };
    }

    fn crossings(&mut self, id: u32, near: P, street: String) {
        let all = route::crossings(&mut self.map, id, near);
        let list: Vec<(Place, String)> = all.into_iter().map(|c| {
            let other = search::name_of(&mut self.map, c.name);
            (Place { at: c.at, name: format!("{street} and {other}") }, other)
        }).collect();
        if list.is_empty() {
            self.word = "No street with a name crosses that one. Try another.".into();
            self.open = Page::Find { sel: 0 };
            self.look();
            return;
        }
        self.open = Page::Cross { street, list, sel: 0 };
    }

    fn on_cross(&mut self, key: Key, street: String, mut list: Vec<(Place, String)>, mut sel: usize) {
        match key {
            Key::Up => sel = sel.saturating_sub(1),
            Key::Down => sel = (sel + 1).min(list.len() - 1),
            // To the next one with that letter.
            Key::Char(c) => {
                let has = |i: &usize| list[*i].1.to_lowercase().starts_with(c.to_ascii_lowercase());
                sel = (sel + 1..list.len()).chain(0..=sel).find(has).unwrap_or(sel);
            }
            Key::Backspace => {
                self.look();
                self.open = Page::Find { sel: 0 };
                return;
            }
            Key::Enter => {
                let place = list.swap_remove(sel).0;
                self.jump(place.at, 1);
                return self.choose(place);
            }
            _ => {}
        }
        self.open = Page::Cross { street, list, sel };
    }

    /// A place was chosen: what was it for?
    fn choose(&mut self, place: Place) {
        match core::mem::replace(&mut self.aim, Aim::Look) {
            Aim::Look => {}
            Aim::Stop => self.add_stop(place),
            Aim::Here { to, walk } => {
                self.i_am_at(&place);
                if let Some(to) = to {
                    self.go(if walk { self.rest_from(place, to) } else { Journey::between(place, to) }, walk);
                }
            }
            Aim::Start { to, walk } => {
                if walk {
                    self.i_am_at(&place);
                }
                self.go(if walk { self.rest_from(place, to) } else { Journey::between(place, to) }, walk);
            }
            Aim::End { from: Some(from) } => self.go(Journey::between(from, place), false),
            Aim::End { from: None } => self.start(place),
        }
    }

    // Ways.

    /// A way to `to`, from where one is, or else ask where that is.
    fn start(&mut self, to: Place) {
        match self.here {
            Some(at) => self.go(Journey::between(Place { at, name: "where you are".into() }, to), false),
            None => {
                self.aim = Aim::Start { to, walk: false };
                self.open = Page::Ask { sel: 0 };
            }
        }
    }

    fn on_ask(&mut self, key: Key, mut sel: usize) {
        match key {
            Key::Up => sel = sel.saturating_sub(1),
            Key::Down => sel = (sel + 1).min(STARTS.len() - 1),
            Key::Backspace => {
                let walk = matches!(self.aim, Aim::Start { walk: true, .. });
                self.aim = Aim::Look;
                if walk {
                    self.open = Page::Walk;
                }
                return;
            }
            Key::Enter => {
                match sel {
                    0 => {
                        if let Aim::Start { to, walk } = core::mem::replace(&mut self.aim, Aim::Look) {
                            self.aim = Aim::Here { to: Some(to), walk };
                        }
                        self.find("");
                    }
                    1 => self.find(""),
                    _ => {}
                }
                return;
            }
            _ => {}
        }
        self.open = Page::Ask { sel };
    }

    /// Work out a way and show it.
    pub(crate) fn go(&mut self, journey: Journey, walk: bool) {
        match self.travel(journey) {
            Ok(()) if walk => {
                self.under_way = true;
                self.open = Page::Walk;
            }
            Ok(()) => {
                self.fit();
                self.open = Page::Route;
            }
            Err(why) => self.word = why,
        }
    }

    /// The new way takes the place of the old one, which stays if there is none.
    fn travel(&mut self, journey: Journey) -> Result<(), String> {
        // Both at once would be much to hold: the old one is worked out again if need be.
        let old = self.trip.take().map(|t| (t.journey, t.route.mode));
        let done = self.set_out(journey);
        if let (Err(_), Some((j, m))) = (&done, old) {
            let (now, step, along) = (self.mode, j.step, j.along);
            self.mode = m;
            if self.set_out(j).is_ok() {
                if let Some(t) = &mut self.trip {
                    t.journey.step = step.min(t.route.steps.len() as u32 - 1);
                    t.journey.along = along.min(leg(&t.route, t.journey.step));
                }
            }
            self.mode = now;
        }
        done
    }

    fn set_out(&mut self, journey: Journey) -> Result<(), String> {
        // Pictures of the map can be read again; a search needs the room.
        self.artist.forget();
        self.map.for_ways();
        let m = self.mode;
        let (route, ends) = if journey.line.is_empty() {
            let mut spots = Vec::with_capacity(journey.stops.len() + 2);
            for (p, usual) in [(&journey.from, "the start")].into_iter().chain(journey.stops.iter().map(|s| (s, "a stop"))).chain([(&journey.to, "the end")]) {
                let name = if usual == "a stop" && !p.name.is_empty() { &p.name } else { usual };
                spots.push((trip::spot(&mut self.map, p.at, m).ok_or_else(|| format!("There is no street near {name}"))?, !p.name.is_empty()));
            }
            trip::through(&mut self.map, &spots, m).map_err(|part| match journey.stops.get(part).filter(|s| !s.name.is_empty()) {
                Some(s) => format!("There is no way to {} {}", s.name, say::mode(m).to_lowercase()),
                None => format!("There is no way there {}", say::mode(m).to_lowercase()),
            })?
        } else {
            drawn(&self.map, &journey)
        };
        self.trip = Some(Trip { journey: Journey { step: 0, along: 0, ..journey }, route, ends });
        self.tally = Tally::default();
        self.under_way = false;
        self.corner = None;
        self.version += 1;
        Ok(())
    }

    /// Look at all of the way.
    pub(crate) fn fit(&mut self) {
        let Some(t) = &self.trip else { return };
        let (mut lo, mut hi) = (t.route.line[0], t.route.line[0]);
        for p in &t.route.line {
            lo = (lo.0.min(p.0), lo.1.min(p.1));
            hi = (hi.0.max(p.0), hi.1.max(p.1));
        }
        let v = self.view();
        let shift = (1..self.widest()).find(|&s| (hi.0 - lo.0) >> s < v.w - 50 && (hi.1 - lo.1) >> s < v.h - 70).unwrap_or(self.widest());
        self.jump((lo.0 / 2 + hi.0 / 2, lo.1 / 2 + hi.1 / 2), shift);
    }

    fn way_key(&mut self) {
        if self.trip.is_some() {
            self.aim = Aim::Look;
            self.fit();
            self.open = Page::Route;
        } else {
            self.aim = Aim::End { from: None };
            self.find("");
        }
    }

    fn on_route(&mut self, key: Key) {
        self.open = Page::Route;
        match key {
            Key::Enter => {
                self.under_way = true;
                self.open = Page::Walk;
            }
            Key::Backspace => self.open = Page::Map,
            Key::Char('t' | 'T') => {
                let step = self.trip.as_ref().map_or(0, |t| t.journey.step as usize);
                self.open = Page::Turns { sel: step };
            }
            Key::Char('m' | 'M') => {
                let Some(j) = self.trip.as_ref().map(|t| t.journey.clone()) else { return };
                if !j.line.is_empty() {
                    self.word = "This walk is a line from a file, not a way by streets. It stays as it is.".into();
                    return;
                }
                let mut word = String::new();
                // On to the next that gets there. The one it was always does.
                for _ in 0..3 {
                    self.mode = mode((self.mode as u8 + 1) % 3);
                    match self.travel(j.clone()) {
                        Ok(()) => break,
                        Err(why) => word = why,
                    }
                }
                self.word = word;
                self.fit();
            }
            Key::Char('x' | 'X') => {
                if let Some(mut j) = self.trip.as_ref().map(|t| t.journey.clone()) {
                    // One way streets may make the way back another.
                    core::mem::swap(&mut j.from, &mut j.to);
                    j.stops.reverse();
                    j.line.reverse();
                    j.step = 0;
                    self.go(j, false);
                }
            }
            Key::Char('b' | 'B') if self.has_times() => self.ride(),
            Key::Char('n' | 'N') => self.another(),
            Key::Char('s' | 'S') => self.keep_trip(),
            Key::Char('g' | 'G') => self.give(),
            Key::Char('c' | 'C') => {
                self.end_trip();
                self.word = "The way is gone from the map".into();
            }
            k => drop(self.move_map(k)),
        }
    }

    fn end_trip(&mut self) {
        self.under_way = false;
        self.trip = None;
        self.corner = None;
        self.version += 1;
        self.open = Page::Map;
    }

    fn on_turns(&mut self, key: Key, mut sel: usize) {
        let Some(t) = &mut self.trip else { return };
        let last = t.route.steps.len() - 1;
        match key {
            Key::Up => sel = sel.saturating_sub(1),
            Key::Down => sel = (sel + 1).min(last),
            Key::Left => sel = sel.saturating_sub(8),
            Key::Right => sel = (sel + 8).min(last),
            Key::Enter => {
                if t.journey.step != sel as u32 {
                    t.journey.step = sel as u32;
                    self.tally = Tally::default();
                    self.back_to_corner();
                }
                self.open = Page::Walk;
                self.under_way = true;
                return;
            }
            Key::Backspace => {
                self.open = Page::Route;
                return;
            }
            _ => {}
        }
        self.open = Page::Turns { sel };
    }

    fn on_walk(&mut self, key: Key) {
        if matches!(key, Key::Enter | Key::Right) {
            self.at_corner();
        }
        let Some(t) = &mut self.trip else { return };
        self.open = Page::Walk;
        let last = t.route.steps.len() as u32 - 1;
        let step = t.journey.step.min(last);
        match key {
            Key::Up => self.nudge(true),
            Key::Down => self.nudge(false),
            Key::Enter | Key::Right => {
                let at = t.route.steps[step as usize].at;
                self.version += 1;
                self.here = Some(at);
                if step == last {
                    let name = core::mem::take(&mut t.journey.to.name);
                    self.end_trip();
                    self.jump(at, 1);
                    self.word = format!("You are at {name}");
                } else {
                    (t.journey.step, t.journey.along) = (step + 1, 0);
                }
            }
            Key::Left => {
                t.journey.step = step.saturating_sub(1);
                self.back_to_corner();
                self.version += 1;
            }
            Key::Backspace => {
                self.fit();
                self.open = Page::Route;
            }
            Key::Char('t' | 'T') => self.open = Page::Turns { sel: step as usize },
            _ => {}
        }
    }

    /// "Lost?" Say where you are, and the way starts from there.
    fn lost(&mut self) {
        let Some(t) = &self.trip else { return };
        self.aim = Aim::Start { to: t.journey.to.clone(), walk: true };
        // Names near the last corner come first.
        self.centre = t.route.steps[(t.journey.step as usize).min(t.route.steps.len() - 1)].at;
        self.open = Page::Ask { sel: 0 };
    }

    // Pins.

    fn pin(&mut self, place: Place) {
        if let Some(i) = self.pinned(place.at) {
            self.open = Page::Note { pin: i, text: self.pins[i].note.clone(), new: false };
            return;
        }
        if self.pins.len() >= MOST_PINS {
            self.word = format!("{MOST_PINS} pins is all there is room for");
            return;
        }
        self.pins.push(Pin { map: self.map_id(), at: place.at, note: String::new() });
        self.version += 1;
        self.open = Page::Note { pin: self.pins.len() - 1, text: String::new(), new: true };
    }

    fn on_note(&mut self, key: Key, pin: usize, mut text: String, new: bool) {
        match key {
            Key::Char(c) if text.chars().count() < LONGEST_NOTE => text.push(c),
            Key::Backspace if !text.is_empty() => drop(text.pop()),
            // Nothing written, and one more: it wasn't meant.
            Key::Backspace => {
                if new && pin < self.pins.len() {
                    self.pins.remove(pin);
                    self.version += 1;
                }
                return;
            }
            Key::Enter => {
                clip(&mut text, LONGEST_NOTE);
                if let Some(p) = self.pins.get_mut(pin) {
                    p.note = text.trim().into();
                }
                self.version += 1;
                self.word = "The pin is on the map".into();
                return;
            }
            _ => {}
        }
        self.open = Page::Note { pin, text, new };
    }

    fn on_pins(&mut self, key: Key, mut sel: usize) {
        let mine = self.my_pins();
        match key {
            Key::Up => sel = sel.saturating_sub(1),
            Key::Down => sel = (sel + 1).min(mine.len().saturating_sub(1)),
            Key::Enter if sel < mine.len() => {
                let at = self.pins[mine[sel]].at;
                self.jump(at, self.shift.min(2));
                self.card();
                return;
            }
            Key::Backspace | Key::Enter => return,
            _ => {}
        }
        self.open = Page::Pins { sel };
    }

    // Measuring.

    fn on_measure(&mut self, key: Key) {
        self.open = Page::Measure;
        match key {
            Key::Enter if self.line.last() == Some(&self.centre) => self.word = "Move the cross, then press Enter".into(),
            Key::Enter if self.line.len() < 100 => self.line.push(self.centre),
            Key::Enter => self.word = "100 points is all there is room for".into(),
            Key::Backspace if self.line.len() > 1 => drop(self.line.pop()),
            Key::Backspace => {
                self.line.clear();
                self.open = Page::Map;
            }
            k => drop(self.move_map(k)),
        }
    }

    /// Length in decimetres and, of three points or more, the area in square metres.
    pub(crate) fn measured(&self) -> (u64, Option<u64>) {
        let mut all = self.line.clone();
        if all.last() != Some(&self.centre) {
            all.push(self.centre);
        }
        let long = all.windows(2).map(|w| self.map.header.decimetres(w[0], w[1]) as u64).sum();
        if all.len() < 3 {
            return (long, None);
        }
        let first = all[0];
        let from = |p: P| ((p.0 - first.0) as i64, (p.1 - first.1) as i64);
        let twice: i64 = (0..all.len()).map(|i| (from(all[i]), from(all[(i + 1) % all.len()]))).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum();
        // Units are `scale` / 256 millimetres.
        let mm = self.map.header.scale_at(self.centre.1) as u128;
        (long, Some((twice.unsigned_abs() as u128 * mm * mm / 131_072 / 1_000_000) as u64))
    }

    fn on_menu(&mut self, key: Key, mut sel: usize) -> Action {
        match key {
            Key::Up => sel = sel.saturating_sub(1),
            Key::Down => sel = (sel + 1).min(MENU.len() - 1),
            Key::Backspace => return Action::Stay,
            Key::Enter => {
                match MENU[sel] {
                    Item::Find => {
                        self.aim = Aim::Look;
                        self.find("");
                    }
                    Item::Near => self.open_kinds(),
                    Item::Buses => self.open_buses(),
                    Item::Way => self.way_key(),
                    Item::Where => {
                        self.aim = Aim::Here { to: None, walk: false };
                        self.find("");
                    }
                    Item::Pins => self.open = Page::Pins { sel: 0 },
                    Item::Measure => {
                        self.line = alloc::vec![self.centre];
                        self.open = Page::Measure;
                    }
                    Item::Whole => {
                        let h = &self.map.header;
                        self.jump((h.min.0 / 2 + h.max.0 / 2, h.min.1 / 2 + h.max.1 / 2), self.widest());
                    }
                    Item::Maps => self.open_maps(),
                    Item::Trips => self.open = Page::Trips { sel: 0 },
                    Item::Looks => self.open = Page::Looks { was: self.look },
                    Item::Settings => self.open = Page::Settings { sel: 0 },
                    Item::Help => self.open = Page::Help { page: 0 },
                    Item::About => self.open = Page::About,
                    Item::Leave => return Action::Leave,
                }
                return Action::Stay;
            }
            _ => {}
        }
        self.open = Page::Menu { sel };
        Action::Stay
    }

    /// Draw, and hand out what changed since the last time: a rectangle, dark or
    /// light. Later ones go over earlier ones.
    pub fn draw(&mut self, out: impl FnMut(Rect, bool)) {
        self.paint();
        if self.look == Look::Night {
            self.page.flip();
        }
        changes(&self.page, &mut self.shown, core::mem::take(&mut self.fresh), out);
    }

    /// What is on the page, for tests and pictures.
    pub fn picture(&self) -> &Canvas { &self.shown }

    /// Names on the map as last drawn, with their boxes.
    pub fn names_shown(&self) -> &[Placed] { &self.placed }

    pub fn reads(&self) -> crate::map::Reads { self.map.reads }

    /// Decimetres of the way that is on the map.
    pub fn route_length(&self) -> Option<u32> { self.trip.as_ref().map(|t| t.route.length) }
}

/// "library in Harrowmere", "library, near Orlock".
pub(crate) fn about(what: &str, town: &str, near: bool) -> String {
    match (what.is_empty(), town.is_empty(), near) {
        (_, true, _) => what.to_string(),
        (true, _, false) => format!("in {town}"),
        (true, _, true) => format!("near {town}"),
        (_, _, false) => format!("{what} in {town}"),
        (_, _, true) => format!("{what} near {town}"),
    }
}

pub(crate) fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}
