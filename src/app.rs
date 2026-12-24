//! Between the device and the map: keys, storage and the glass. What the app does
//! and every dot it draws is in `atlas-core`.

use atlas_core::atlas::{Action, Atlas};
use atlas_core::map::Map;
use atlas_core::maps::{Line, Order};
#[cfg(target_family = "wasm")]
use atlas_core::maps::{Want, Wish};
use atlas_core::saved::{LoadError, Saved};
use atlas_core::shelf::{self, Card, Pieces, Shelf, PIECE};
use gam::menu::Point;
use precursor_appkit::keys::Key;
use precursor_appkit::pump::Pump;
use precursor_appkit::screen::Screen;
use precursor_appkit::store::Store;

#[cfg(not(target_family = "wasm"))]
use crate::disk::Disk;
#[cfg(not(target_family = "wasm"))]
use crate::far::Far;
#[cfg(not(target_family = "wasm"))]
use crate::feet::{self, Feet};
/// A web page keeps maps only while it is open.
#[cfg(target_family = "wasm")]
use atlas_core::shelf::Loose as Disk;

/// PDDB dictionary and key.
pub const DICT: &str = "atlas";
const KEY: &str = "state";
/// Where a damaged save is put, so that nothing is thrown away.
const DAMAGED: &str = "state.damaged";
/// What changed is saved after one to two of these without a key.
pub const PAUSE_MS: usize = 3_000;

pub struct App {
    screen: Screen,
    store: Store,
    atlas: Atlas,
    /// What is on flash, so that only a change is written.
    last_saved: Saved,
    /// Saved data couldn't be used: leave it alone.
    read_only: bool,
    /// Runs from a key until the state is saved.
    pump: Option<Pump>,
    /// A key came since the last tick.
    busy: bool,
    disk: Disk,
    /// For what is open now.
    clock: llio::LocalTime,
    /// The call to a computer.
    #[cfg(not(target_family = "wasm"))]
    far: Option<Far>,
    /// Whoever counts the steps.
    #[cfg(not(target_family = "wasm"))]
    feet: Option<Feet>,
}

impl App {
    /// The screen shouldn't be `buffered`: the core keeps its own picture of it, a
    /// sixth of the size, and sends only what changed.
    pub fn new(screen: Screen, store: Store) -> Self {
        let size = screen.size();
        let atlas = Atlas::new(size.x as i32, size.y as i32, None);
        let last_saved = atlas.to_saved();
        let mut app = Self {
            screen,
            store,
            atlas,
            last_saved,
            read_only: false,
            pump: None,
            busy: false,
            disk: Disk::default(),
            clock: llio::LocalTime::new(),
            #[cfg(not(target_family = "wasm"))]
            far: None,
            #[cfg(not(target_family = "wasm"))]
            feet: None,
        };
        app.reload();
        app.draw();
        app
    }

    pub fn screen(&self) -> &Screen { &self.screen }

    /// Load from the PDDB, at the start and when the set of open bases changes, so
    /// that nothing of a locked one stays on the screen.
    pub fn reload(&mut self) {
        let size = self.screen.size();
        let new = |map| Atlas::new(size.x as i32, size.y as i32, map);
        // A map on its way was going into a set of compartments that has changed.
        #[cfg(not(target_family = "wasm"))]
        if let Some(f) = &mut self.far {
            f.stop();
        }
        self.atlas = new(None);
        self.read_only = false;
        match self.store.load::<Saved>(KEY) {
            Ok(Some(saved)) => {
                // The map that was open last, if it is here now.
                let wanted = Some(if saved.last.is_empty() { &saved.map } else { &saved.last }).filter(|id| !id.is_empty() && Atlas::is_other(id));
                let map = wanted.map(|id| self.stored(id));
                if let Some(Ok((map, checked))) = map {
                    self.atlas = new(Some(map));
                    if !checked {
                        self.atlas.not_checked();
                    }
                } else if map.is_some() {
                    self.atlas.trouble("The map you had open isn't here now. This is the island.");
                }
                if let Err(LoadError::NewerVersion(v)) = self.atlas.load(saved) {
                    log::warn!("saved state version {} is newer than this app", v);
                    self.read_only = true;
                    self.atlas.trouble("Pins from a newer version are left alone. Nothing is saved.");
                }
            }
            Ok(None) => {}
            Err(e) => {
                log::error!("couldn't load saved state: {:?}", e);
                // Keep the bytes and begin again. Without a copy, or if they
                // couldn't be read at all, they stay and nothing is saved.
                let kept = match self.store.read_bytes(KEY) {
                    Ok(Some(bytes)) if e.kind() == std::io::ErrorKind::InvalidData => self.store.write_bytes(DAMAGED, &bytes).is_ok(),
                    _ => false,
                };
                self.read_only = !kept;
                self.atlas.trouble(if kept { "What was saved is damaged. A copy was kept." } else { "Can't read what was saved. Nothing will be saved now." });
            }
        }
        self.last_saved = self.atlas.to_saved();
        // A web page doesn't feel how it is carried.
        #[cfg(target_family = "wasm")]
        self.atlas.no_sensor();
        self.mind_the_feet();
    }

    /// A map from storage, and whether it was ever checked.
    fn stored(&self, id: &str) -> Result<(Map, bool), &'static str> {
        let pieces = Pieces::open(self.disk.clone(), id).ok_or("That map isn't all here. Is its compartment open?")?;
        let checked = pieces.checked;
        Map::open(Box::new(pieces)).map(|m| (m, checked))
    }

    /// Open a finished map file held in memory, and put it with the others. If it is
    /// no good the one that is open stays, and the answer says why.
    #[cfg_attr(not(target_family = "wasm"), allow(dead_code))] // a page in a browser has files, this device hasn't
    pub fn open_map(&mut self, bytes: Vec<u8>) -> Result<(), &'static str> {
        let map = Map::whole(bytes.clone())?;
        let h = &map.header;
        let hashes = vec!["0".repeat(64); h.length.div_ceil(PIECE) as usize];
        let title = h.title.chars().filter(|c| !c.is_control()).take(60).collect();
        let card = Card { version: 1, id: format!("{:08x}", h.id), title, size: h.length, made: 0, hashes };
        let disk = &mut self.disk;
        let kept = shelf::start(disk, &card)
            && bytes[..h.length as usize].chunks(PIECE as usize).enumerate().all(|(n, p)| disk.begin(&shelf::piece(&card.id, n as u32), p.len() as u32) && disk.add(p))
            && shelf::finish(disk, &card);
        self.atlas.open_map(Some(map));
        if !kept {
            self.atlas.trouble("There was no room to keep this map. It is open until you leave it.");
        }
        self.draw();
        Ok(())
    }

    /// The way on the map as a GPX file, for a page to hand out: its name and the text.
    #[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
    pub fn trip_gpx(&self) -> Result<(String, String), String> { self.atlas.trip_gpx() }

    /// Put the walk of a GPX file on the map. If it is no good, the answer says why.
    #[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
    pub fn open_gpx(&mut self, text: &str) -> Result<(), String> {
        let done = self.atlas.take_gpx(text);
        self.draw();
        done
    }

    /// What a key asked for that isn't drawing.
    fn follow(&mut self, order: Order) {
        match order {
            Order::List => {
                let maps = shelf::list(&mut self.disk);
                self.atlas.shelf(maps);
            }
            Order::Open(None) => self.atlas.open_map(None),
            Order::Open(Some(id)) => match self.stored(&id) {
                Ok((map, checked)) => {
                    self.atlas.open_map(Some(map));
                    if !checked {
                        self.atlas.not_checked();
                        self.make_sure();
                    }
                }
                Err(why) => self.atlas.tell(why),
            },
            Order::Remove(id) => {
                // Not from under the reader's feet.
                self.atlas.leave_map(&id);
                // Some four seconds for each megabyte, and nothing else happens meanwhile.
                self.atlas.tell("Deleting. A large map takes a minute or two.");
                self.draw();
                self.atlas.tell("");
                if !shelf::remove(&mut self.disk, &id) {
                    self.atlas.tell("That didn't work. Try it once more.");
                }
                self.follow(Order::List);
            }
            #[cfg(not(target_family = "wasm"))]
            Order::Get(wish) => match &mut self.far {
                Some(f) => f.call(wish),
                None => drop(self.atlas.line_news(Line::Failed("This Precursor can't make calls now. Leave Atlas and open it again.".into()))),
            },
            #[cfg(not(target_family = "wasm"))]
            Order::Stop => {
                if let Some(f) = &mut self.far {
                    f.stop();
                }
            }
            #[cfg(target_family = "wasm")]
            Order::Get(Wish { want: Want::TakeWalk | Want::GiveWalk { .. }, .. }) => drop(self.atlas.line_news(Line::Failed("A web page can't call your computer. On a Precursor it does. Here, use the buttons for GPX files beside the screen.".into()))),
            #[cfg(target_family = "wasm")]
            Order::Get(_) => drop(self.atlas.line_news(Line::Failed("A web page can't call your computer. On a Precursor it does. Here, bring a map with the button beside the screen.".into()))),
            #[cfg(target_family = "wasm")]
            Order::Stop => {}
        }
    }

    #[cfg(not(target_family = "wasm"))]
    pub fn attach_far(&mut self, far: Far) {
        self.far = Some(far);
        self.make_sure();
    }

    /// Have the map that is open checked, if that was never done: the battery may have
    /// run out before.
    fn make_sure(&mut self) {
        #[cfg(not(target_family = "wasm"))]
        if let (Some(id), Some(far)) = (self.atlas.to_check(), &mut self.far) {
            far.check(id);
        }
    }

    /// Something happened on the line. True if there is something to draw.
    #[cfg(not(target_family = "wasm"))]
    pub fn far_news(&mut self) -> bool { self.far.as_ref().and_then(Far::news).is_some_and(|l: Line| self.atlas.line_news(l)) }

    pub fn attach_pump(&mut self, pump: Pump) { self.pump = Some(pump); }

    /// Save once a whole tick has gone by without a key. True if there is something to draw.
    pub fn tick(&mut self) -> bool {
        if core::mem::take(&mut self.busy) {
            return false;
        }
        self.save()
    }

    /// Write what changed. True if it went wrong.
    pub fn save(&mut self) -> bool {
        if let Some(p) = &self.pump {
            p.stop();
        }
        let now = self.atlas.to_saved();
        if self.read_only || now == self.last_saved {
            return false;
        }
        match self.store.save(KEY, &now) {
            Ok(()) => {
                self.last_saved = now;
                self.atlas.trouble("");
                false
            }
            Err(e) => {
                log::error!("save failed: {:?}", e);
                self.atlas.trouble("Couldn't save. It is tried again after the next key.");
                true
            }
        }
    }

    pub fn on_key(&mut self, key: Key) -> Action {
        self.busy = true;
        if let Some(p) = &self.pump {
            p.run();
        }
        self.look_at_the_clock();
        let action = self.atlas.on_key(key);
        if let Some(order) = self.atlas.order() {
            self.follow(order);
        }
        self.mind_the_feet();
        action
    }

    #[cfg(not(target_family = "wasm"))]
    pub fn attach_feet(&mut self, feet: Feet) { self.feet = Some(feet); }

    /// Count while that says something, and not a moment longer: it keeps the device awake.
    fn mind_the_feet(&mut self) {
        #[cfg(not(target_family = "wasm"))]
        if let Some(f) = &mut self.feet {
            f.count(self.atlas.counts());
        }
    }

    /// They took so many steps. True if there is something to draw.
    #[cfg(not(target_family = "wasm"))]
    pub fn stepped(&mut self, steps: usize) -> bool {
        let draw = if steps == feet::NONE {
            self.atlas.no_sensor();
            true
        } else {
            self.atlas.stepped(steps as u32)
        };
        self.mind_the_feet();
        draw
    }

    /// `None` until someone has set the time.
    fn look_at_the_clock(&mut self) { self.atlas.clock(self.clock.get_local_time_ms().map(|ms| ms / 1000)); }

    /// Something else has been on the screen: paint all of it.
    pub fn invalidate(&mut self) { self.atlas.repaint(); }

    pub fn on_foreground(&mut self) {
        self.screen.refresh_size();
        let size = self.screen.size();
        self.atlas.resize(size.x as i32, size.y as i32);
        self.draw();
    }

    pub fn draw(&mut self) {
        let screen = &self.screen;
        let mut batch: Vec<(Point, Point)> = Vec::with_capacity(32);
        let mut colour = false;
        let color = |dark: bool| if dark { gam::PixelColor::Dark } else { gam::PixelColor::Light };
        let mut drew = false;
        self.atlas.draw(|r, dark| {
            if dark != colour || batch.len() == 32 {
                if !batch.is_empty() {
                    screen.fill_rects(batch.drain(..), color(colour));
                }
                colour = dark;
            }
            batch.push((Point::new(r.x0 as _, r.y0 as _), Point::new(r.x1 as _, r.y1 as _)));
            drew = true;
        });
        if !batch.is_empty() {
            screen.fill_rects(batch, color(colour));
        }
        if drew {
            screen.flush();
        }
    }
}
