//! The maps on the device, and getting one from a computer. Storage and network
//! are the app's: it is told what to do with an `Order` and says how it went.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use precursor_appkit_core::keys::Key;

use crate::atlas::{Atlas, Page, ORLOCK};
use crate::canvas::{Canvas, Rect};
use crate::font::{self, BOLD, HUGE, PLAIN_TEXT, TITLE};
use crate::format::Header;
use crate::pace;
use crate::pages::{chosen, field, first, foot, head, more, EDGE, tall};
use crate::say;
use crate::shelf::Kept;

/// Something only the app can do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Order {
    /// Say with `shelf` which maps there are.
    List,
    /// Open this one. `None`: the island.
    Open(Option<String>),
    Remove(String),
    /// Call the computer and take the map it has, or have it make one first.
    Get(Wish),
    Stop,
}

/// What the computer is called for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Want {
    #[default]
    Map,
    /// The walk it offers, a GPX file.
    TakeWalk,
    /// To keep the walk on the map, as a GPX file.
    GiveWalk { name: String, text: String },
}

/// What was filled in to get a map.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wish {
    pub address: String,
    pub code: String,
    /// Up to four zip codes, or a latitude and longitude. Empty: what the computer offers.
    pub place: String,
    pub quarter_miles: u32,
    pub want: Want,
}

/// How the call to the computer is going.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Line {
    #[default]
    Idle,
    Calling,
    /// The computer is making the map, and what it is at.
    Working(String),
    /// Bytes, and the seconds that are left if they can be told.
    Getting { done: u32, of: u32, left: Option<u32> },
    /// All of this map is here and can be used. It is read once more, to be sure of it.
    Checking { id: String, done: u32, of: u32, left: Option<u32> },
    /// It is on the shelf: its id and name.
    Done(String, String),
    /// The GPX file that was asked for.
    Walk(String),
    /// The computer has the walk, and calls the file so.
    Given(String),
    /// Why not.
    Failed(String),
}

impl Line {
    fn busy(&self) -> bool { matches!(self, Self::Calling | Self::Working(_) | Self::Getting { .. } | Self::Checking { .. }) }
}

/// Lines of the form: what stands before them, and the longest text they take.
const FIELDS: [(&str, usize); 4] = [("Address", 40), ("Code", 19), ("Zip code", 24), ("Miles", 5)];

/// What was typed into the form. The code isn't saved.
#[derive(Clone, Default)]
pub(crate) struct Form {
    pub text: [String; 4],
}

fn quarters(miles: &str) -> Option<u32> {
    let (whole, part) = miles.split_once('.').unwrap_or((miles, ""));
    let part = match part {
        "" | "0" | "00" => 0,
        "25" => 1,
        "5" | "50" => 2,
        "75" => 3,
        _ => return None,
    };
    let whole: u32 = if whole.is_empty() { 0 } else { whole.parse().ok()? };
    whole.checked_mul(4)?.checked_add(part).filter(|q| (1..=40).contains(q))
}

pub(crate) fn island() -> Header { Header::read(ORLOCK).expect("the map in the app is tested") }

/// The island as it was in 0.1 to 0.4. Its streets haven't moved since, so what was
/// kept of it belongs to the one there is now.
pub(crate) const OLD_ISLANDS: [&str; 3] = ["f09f5d54", "ee9c9230", "ff8bc597"];

pub(crate) fn island_id() -> String { format!("{:08x}", island().id) }

impl Atlas {
    /// What the app should do now. Ask after every key.
    pub fn order(&mut self) -> Option<Order> { self.order.take() }

    /// Which maps there are. `None`: storage can't say.
    pub fn shelf(&mut self, maps: Option<Vec<Kept>>) {
        self.shelf_silent = maps.is_none();
        self.maps = maps.unwrap_or_default();
        if let Page::Maps { sel } = &mut self.open {
            *sel = (*sel).min(self.maps.len() + 1);
        }
    }

    /// News from the line. True if it can be seen.
    pub fn line_news(&mut self, line: Line) -> bool {
        if self.far == line {
            return false;
        }
        let before = core::mem::replace(&mut self.far, line);
        // The map that is being looked at while it is checked.
        if let Line::Checking { id, .. } = before {
            let open = self.unchecked && self.map_id() == id;
            if matches!(&self.far, Line::Done(now, _) if *now == id) {
                self.maps.iter_mut().filter(|k| k.card.id == id).for_each(|k| k.whole = true);
            }
            let same = matches!(&self.far, Line::Checking { id: now, .. } if *now == id);
            if open && matches!(&self.far, Line::Done(now, _) if *now == id) {
                self.unchecked = false;
                self.word = "This map is checked, and all of it is right".into();
                self.far = Line::Idle;
                return true;
            }
            // Stopped by hand: it stays as it is, and is checked when it is opened next.
            if open && !same && self.far != Line::Idle {
                let why = if let Line::Failed(why) = &self.far { format!(" {why}") } else { String::new() };
                let page = matches!(self.open, Page::Getting);
                let last = self.last.clone();
                self.leave_map(&id);
                self.last = last;
                if !page {
                    self.open = Page::Map;
                    self.word = format!("The map didn't pass the check, so it was closed.{why}");
                }
                return true;
            }
        }
        // A walk goes on the map at once, if nobody has gone elsewhere.
        if let (Line::Walk(text), Page::Getting) = (&self.far, &self.open) {
            let text = text.clone();
            self.open = Page::Map;
            match self.take_gpx(&text) {
                Ok(()) => self.far = Line::Idle,
                Err(why) => {
                    self.far = Line::Failed(why);
                    self.open = Page::Getting;
                }
            }
            return true;
        }
        matches!(self.open, Page::Getting)
    }

    /// Is this another map than the island?
    pub fn is_other(id: &str) -> bool { !id.is_empty() && id != island_id() && !OLD_ISLANDS.contains(&id) }

    /// Said once, at the foot of the page.
    pub fn tell(&mut self, word: &str) { self.word = word.into(); }

    /// This map is about to go: back to the island if it is the one that is open.
    pub fn leave_map(&mut self, id: &str) {
        if self.map_id() == id {
            let page = core::mem::replace(&mut self.open, Page::Map);
            self.open_map(None);
            self.open = page;
        }
        if self.last == id {
            self.last = island_id();
        }
    }

    /// Before a map is opened because someone chose it.
    fn choose_map(&mut self, id: Option<String>) {
        self.last = id.clone().unwrap_or_else(island_id);
        self.order = Some(Order::Open(id));
    }

    pub(crate) fn open_maps(&mut self) {
        self.order = Some(Order::List);
        self.open = Page::Maps { sel: 0 };
    }

    pub(crate) fn on_maps(&mut self, key: Key, mut sel: usize) {
        let last = self.maps.len() + 1;
        match key {
            Key::Up => sel = sel.saturating_sub(1),
            Key::Down => sel = (sel + 1).min(last),
            Key::Backspace => return,
            Key::Enter if sel == 0 => return self.choose_map(None),
            Key::Enter if sel == last => {
                self.want = Want::Map;
                return self.open_form();
            }
            Key::Enter => {
                if self.maps[sel - 1].usable() {
                    let id = self.maps[sel - 1].card.id.clone();
                    return self.choose_map(Some(id));
                }
                self.word = "This one isn't all here. Offer the same map on your computer, and only the rest comes over.".into();
                self.want = Want::Map;
                return self.open_form();
            }
            Key::Char('d' | 'D') if (1..last).contains(&sel) => {
                self.open = Page::Remove { sel };
                return;
            }
            Key::Char('d' | 'D') if sel == 0 => self.word = "The island belongs to the app and stays".into(),
            _ => {}
        }
        self.open = Page::Maps { sel };
    }

    pub(crate) fn on_remove(&mut self, key: Key, sel: usize) {
        match key {
            Key::Enter => {
                let id = self.maps.get(sel - 1).map(|k| k.card.id.clone());
                self.order = id.map(Order::Remove);
                self.open = Page::Maps { sel: sel - 1 };
            }
            Key::Backspace => self.open = Page::Maps { sel },
            _ => self.open = Page::Remove { sel },
        }
    }

    /// Lines of the form that matter for what is wanted.
    fn fields(&self) -> usize { if self.want == Want::Map { FIELDS.len() } else { 2 } }

    pub(crate) fn open_form(&mut self) {
        if self.far.busy() {
            self.open = Page::Getting;
            return;
        }
        if self.form.text[0].is_empty() {
            self.form.text[0].clone_from(&self.computer);
        }
        if self.form.text[3].is_empty() {
            self.form.text[3] = "1".into();
        }
        let at = (0..2).find(|&i| self.form.text[i].is_empty()).unwrap_or(self.fields().min(3) - 1);
        self.open = Page::Form { at };
    }

    pub(crate) fn on_form(&mut self, key: Key, mut at: usize) {
        let fields = self.fields();
        let text = &mut self.form.text[at];
        match key {
            Key::Up => at = at.saturating_sub(1),
            Key::Down => at = (at + 1).min(fields - 1),
            Key::Backspace if !text.is_empty() => drop(text.pop()),
            Key::Backspace => return self.leave_form(),
            Key::Char(c) if text.chars().count() < FIELDS[at].1 && !c.is_control() => {
                // The code comes in fours: put the gaps in.
                if at == 1 {
                    if !c.is_ascii_alphanumeric() {
                        self.open = Page::Form { at };
                        return;
                    }
                    if text.len() % 5 == 4 {
                        text.push(' ');
                    }
                    text.push(c.to_ascii_uppercase());
                } else {
                    text.push(c);
                }
            }
            Key::Enter => {
                let [address, code, place, miles] = &self.form.text;
                let quarter_miles = quarters(miles.trim());
                let missing = if address.trim().is_empty() {
                    Some((0, "Your computer's address is missing. atlas-send shows it."))
                } else if code.len() < FIELDS[1].1 {
                    Some((1, "The code has 16 signs. atlas-send shows it."))
                } else if fields > 2 && !place.trim().is_empty() && !is_place(place) {
                    Some((2, "A zip code has five digits. Up to four fit here. A place can also be like 51.5,-0.12"))
                } else if fields > 2 && quarter_miles.is_none() {
                    Some((3, "Miles go from 0.25 to 10, in quarters: 0.5, 1, 2.25"))
                } else {
                    None
                };
                if let Some((field, why)) = missing {
                    at = field;
                    self.word = why.into();
                } else {
                    let wish = Wish { address: address.trim().into(), code: code.clone(), place: if fields > 2 { place.trim().into() } else { String::new() }, quarter_miles: quarter_miles.unwrap_or(4), want: self.want.clone() };
                    self.computer.clone_from(&wish.address);
                    self.order = Some(Order::Get(wish));
                    self.far = Line::Calling;
                    self.open = Page::Getting;
                    return;
                }
            }
            _ => {}
        }
        self.open = Page::Form { at };
    }

    fn leave_form(&mut self) {
        match self.want {
            Want::Map => self.open_maps(),
            Want::TakeWalk => self.open = Page::Trips { sel: 0 },
            Want::GiveWalk { .. } => self.open = if self.trip.is_some() { Page::Route } else { Page::Map },
        }
    }

    pub(crate) fn on_getting(&mut self, key: Key) {
        self.open = Page::Getting;
        let last = self.fields().min(3) - 1;
        match (key, &self.far) {
            // It came while another page was open.
            (Key::Enter, Line::Walk(_)) => {
                let far = core::mem::take(&mut self.far);
                self.line_news(far);
            }
            (Key::Enter | Key::Backspace, Line::Given(_)) => {
                self.far = Line::Idle;
                self.leave_form();
            }
            (Key::Enter, Line::Done(id, _)) => {
                let id = id.clone();
                self.far = Line::Idle;
                self.open = Page::Map;
                self.choose_map(Some(id));
            }
            (Key::Backspace, far) => {
                if far.busy() {
                    self.order = Some(Order::Stop);
                    self.word = if last > 1 { "Stopped. What came so far is kept." } else { "Stopped" }.into();
                    self.far = Line::Idle;
                    self.open = Page::Form { at: last };
                } else if matches!(far, Line::Done(..)) {
                    self.far = Line::Idle;
                    self.open_maps();
                } else {
                    self.open = Page::Form { at: last };
                }
            }
            // No need to wait for that.
            (Key::Enter, Line::Checking { id, .. }) => {
                let id = id.clone();
                self.open = Page::Map;
                self.choose_map(Some(id));
            }
            // Again, just as before.
            (Key::Enter, Line::Failed(_) | Line::Idle) => self.on_form(Key::Enter, last),
            _ => {}
        }
    }

    // What it looks like.

    pub(crate) fn paint_maps(&mut self, sel: usize) {
        head(&mut self.page, "Maps");
        let open = self.map_id();
        let own = island();
        let n = self.maps.len() + 2;
        let c = &mut self.page;
        let rows = ((c.h - 36 - 40) / tall()) as usize;
        let from = first(sel, n, rows);
        for i in from..n.min(from + rows) {
            let y = 36 + (i - from) as i32 * tall();
            chosen(c, Rect::new(4, y, c.w - 5, y + tall() - 3), i == sel);
            let (title, line, is_open) = if i == 0 {
                (own.title.clone(), "Invented. It comes with the app.".to_string(), open == island_id())
            } else if i == n - 1 {
                ("Get a map from your computer".into(), "Any place, by atlas-send".into(), false)
            } else {
                let k = &self.maps[i - 1];
                let line = if k.whole {
                    [say::size(k.card.size), say::date(k.card.made)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
                } else if k.usable() {
                    "All here, but not checked yet".into()
                } else if k.card.size > 0 {
                    format!("Not all here: {} of {} parts", k.have, k.card.pieces())
                } else {
                    "Parts that belong to nothing".into()
                };
                (k.card.title.clone(), line, k.card.id == open)
            };
            let mark = if is_open { "open" } else { "" };
            BOLD.text_right(c, c.w - EDGE, y + 5, mark);
            TITLE.text(c, EDGE + 6, y + 3, &TITLE.fit(&title, c.w - 2 * EDGE - 20 - BOLD.width(mark)));
            PLAIN_TEXT.text(c, EDGE + 6, y + 20, &PLAIN_TEXT.fit(&line, c.w - 2 * EDGE - 12));
        }
        more(c, from, rows, n, 36, 36 + rows as i32 * tall());
        if self.shelf_silent {
            PLAIN_TEXT.text(c, EDGE, c.h - 32, "Storage can't be read right now. Come back in a moment.");
        }
        if (1..n - 1).contains(&sel) { foot(c, &["Enter open", "D delete", "Backspace the map"]) } else { foot(c, &["Enter open", "Backspace the map"]) }
        self.say_word();
    }

    pub(crate) fn paint_remove(&mut self, sel: usize) {
        head(&mut self.page, "Delete this map?");
        let Some(k) = self.maps.get(sel - 1) else { return };
        let pins = self.pins.iter().filter(|p| p.map == k.card.id).count();
        let c = &mut self.page;
        let room = c.w - 2 * EDGE;
        let y = TITLE.wrap(c, EDGE, 48, room, 3, &k.card.title);
        let y = PLAIN_TEXT.wrap(c, EDGE, y + 4, room, 2, &say::size(k.card.size));
        let more = match pins {
            0 => String::new(),
            1 => " Your pin on it is kept, for when the same map comes back.".into(),
            n => format!(" Your {n} pins on it are kept, for when the same map comes back."),
        };
        PLAIN_TEXT.wrap(c, EDGE, y + 12, room, 5, &format!("It goes from this Precursor. To have it again you need your computer.{more}"));
        foot(c, &["Enter delete it", "Backspace keep it"]);
    }

    pub(crate) fn paint_form(&mut self, at: usize) {
        let title = self.form_title();
        head(&mut self.page, title);
        let fields = self.fields();
        let c = &mut self.page;
        let room = c.w - 2 * EDGE;
        let start = match self.want {
            Want::TakeWalk => "Start atlas-send --lan walk.gpx on a computer on the same network. It shows an address and a code.",
            _ => "Start atlas-send --lan on a computer on the same network. It shows an address and a code.",
        };
        let mut y = PLAIN_TEXT.wrap(c, EDGE, 40, room, 3, start) + 6;
        for (i, (name, _)) in FIELDS.iter().enumerate().take(fields) {
            let text = &self.form.text[i];
            BOLD.text(c, EDGE, y, if i == 2 { if font::is_big() { "Zip code, for a new map" } else { "Zip code, if the computer should make a map" } } else if i == 3 { "Miles each way, 0.25 to 10" } else { name });
            y += 16;
            if i == at {
                field(c, y, text);
            } else {
                c.frame(Rect::new(EDGE - 4, y, c.w - 1 - EDGE + 4, y + 36), true);
                let (style, down) = if HUGE.width(text) > room - 16 { (TITLE, 10) } else { (HUGE, 1) };
                style.text(c, EDGE + 4, y + down, &style.fit(text, room - 16));
            }
            y += 46;
        }
        let note = match self.want {
            Want::Map => "Several zip codes make one map. Without any you get the one your computer offers. Zip codes go to zippopotam.us and OpenStreetMap.",
            Want::TakeWalk => "The walk is put on the map that is open. If it goes by streets you get the turns too.",
            Want::GiveWalk { .. } => "Your computer keeps the walk as a GPX file, in the folder where atlas-send was started. Other maps and watches can read it.",
        };
        PLAIN_TEXT.wrap(c, EDGE, y, room, 4, note);
        foot(c, &["Down next line", if matches!(self.want, Want::GiveWalk { .. }) { "Enter send it" } else { "Enter get it" }, "Backspace back"]);
        self.say_word();
    }

    fn form_title(&self) -> &'static str {
        match self.want {
            Want::Map => "Get a map",
            Want::TakeWalk => "Get a walk",
            Want::GiveWalk { .. } => "Send this walk",
        }
    }

    pub(crate) fn paint_getting(&mut self) {
        let title = self.form_title();
        head(&mut self.page, title);
        let c = &mut self.page;
        let room = c.w - 2 * EDGE;
        let bar = |c: &mut Canvas, y: i32, done: u32, of: u32| {
            let r = Rect::new(EDGE, y, c.w - 1 - EDGE, y + 20);
            c.frame(r, true);
            let long = (r.x1 - r.x0 - 4) as u64 * done.min(of) as u64 / of.max(1) as u64;
            if long > 0 {
                c.fill(Rect::new(r.x0 + 2, y + 2, r.x0 + 2 + long as i32, y + 18), true);
            }
        };
        let far = self.far.clone();
        match &far {
            Line::Idle | Line::Calling => {
                TITLE.wrap(c, EDGE, 60, room, 2, "Calling your computer");
            }
            Line::Working(what) => {
                let y = TITLE.wrap(c, EDGE, 60, room, 2, "Your computer is making the map");
                PLAIN_TEXT.wrap(c, EDGE, y + 8, room, 4, what);
            }
            Line::Getting { done, of, left } => {
                let y = TITLE.wrap(c, EDGE, 60, room, 2, "The map is coming over");
                bar(c, y + 10, *done, *of);
                PLAIN_TEXT.text(c, EDGE, y + 38, &format!("{} of {}", say::size(*done), say::size(*of)));
                BOLD.text(c, EDGE, y + 54, &pace::words(*left));
                // Read in the source of the PDDB, and seen: it asks every seven megabytes or so.
                let y = BOLD.wrap(c, EDGE, y + 86, room, 4, "If your Precursor asks about free space, name every secret basis you have. One you leave out can be overwritten.");
                PLAIN_TEXT.wrap(c, EDGE, y + 8, room, 4, "That is the storage speaking, not Atlas. A large map may make it ask. If the battery gives out, the parts that came are kept.");
            }
            Line::Checking { done, of, left, .. } => {
                let y = TITLE.wrap(c, EDGE, 60, room, 2, "It is all here. You can use it now.");
                let y = PLAIN_TEXT.wrap(c, EDGE, y + 10, room, 2, "Atlas reads it once more, to be sure of every byte.") - 23;
                bar(c, y + 30, *done, *of);
                BOLD.text(c, EDGE, y + 58, &pace::words(*left));
                PLAIN_TEXT.wrap(c, EDGE, y + 82, room, 4, "This goes on while you look at the map. Until it is done, a street could be missing or wrong. If a part is damaged, the map is closed and you are told.");
            }
            Line::Done(_, title) => {
                let y = TITLE.wrap(c, EDGE, 60, room, 3, title);
                PLAIN_TEXT.wrap(c, EDGE, y + 8, room, 3, "It is on this Precursor now, and needs no network any more.");
            }
            Line::Walk(_) => drop(TITLE.wrap(c, EDGE, 60, room, 2, "The walk is here")),
            Line::Given(file) => {
                let y = TITLE.wrap(c, EDGE, 60, room, 2, "Your computer has the walk");
                PLAIN_TEXT.wrap(c, EDGE, y + 8, room, 3, &format!("It is in the file {file}"));
            }
            Line::Failed(why) => {
                let y = TITLE.wrap(c, EDGE, 60, room, 2, "That didn't work");
                PLAIN_TEXT.wrap(c, EDGE, y + 8, room, 6, why);
            }
        }
        match far {
            Line::Walk(_) => foot(c, &["Enter put it on the map"]),
            Line::Given(_) => foot(c, &["Enter done"]),
            Line::Checking { .. } => foot(c, &["Enter open it", "Backspace stop checking"]),
            Line::Done(..) => foot(c, &["Enter open it", "Backspace all maps"]),
            Line::Failed(_) | Line::Idle => foot(c, &["Enter try again", "Backspace change something"]),
            _ => foot(c, &["Backspace stop"]),
        }
    }
}

/// Five digits, or a latitude and a longitude.
fn is_place(s: &str) -> bool {
    let s = s.trim();
    let number = |n: &str| {
        let n = n.trim().trim_start_matches('-');
        !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit() || b == b'.') && n.matches('.').count() <= 1 && n != "."
    };
    let zips = s.starts_with(|c: char| c.is_ascii_digit()) && s.split([' ', ',']).filter(|z| !z.is_empty()).all(|z| z.len() == 5 && z.bytes().all(|b| b.is_ascii_digit()));
    zips || s.split_once(',').is_some_and(|(a, b)| number(a) && number(b))
}

#[test]
fn miles_and_places() {
    for (t, q) in [("1", Some(4)), ("0.25", Some(1)), (".5", Some(2)), ("10", Some(40)), ("2.75", Some(11)), ("0", None), ("11", None), ("1.3", None), ("", None), ("-1", None), ("99999999999", None)] {
        assert_eq!(quarters(t), q, "{t}");
    }
    assert!(is_place("12345") && is_place("12345 12346,12347") && !is_place(",") && !is_place("12345 1") && is_place("51.5, -0.12") && !is_place("1234") && !is_place("a,b") && !is_place("1.2.3,4"));
}
