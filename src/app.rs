//! Between the device and the map: keys, storage and the glass. What the app does
//! and every dot it draws is in `atlas-core`.

use atlas_core::atlas::{Action, Atlas};
use atlas_core::map::Map;
use atlas_core::saved::{LoadError, Saved};
use gam::menu::Point;
use precursor_appkit::keys::Key;
use precursor_appkit::pump::Pump;
use precursor_appkit::screen::Screen;
use precursor_appkit::store::Store;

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
}

impl App {
    /// The screen shouldn't be `buffered`: the core keeps its own picture of it, a
    /// sixth of the size, and sends only what changed.
    pub fn new(screen: Screen, store: Store) -> Self {
        let size = screen.size();
        let atlas = Atlas::new(size.x as i32, size.y as i32, None);
        let last_saved = atlas.to_saved();
        let mut app = Self { screen, store, atlas, last_saved, read_only: false, pump: None, busy: false };
        app.reload();
        app.draw();
        app
    }

    pub fn screen(&self) -> &Screen { &self.screen }

    /// Load from the PDDB, at the start and when the set of open bases changes, so
    /// that nothing of a locked one stays on the screen.
    pub fn reload(&mut self) {
        let size = self.screen.size();
        self.atlas = Atlas::new(size.x as i32, size.y as i32, None);
        self.read_only = false;
        match self.store.load::<Saved>(KEY) {
            Ok(Some(saved)) => {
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
    }

    /// Open a finished map file held in memory. If it is no good the one that is
    /// open stays, and the answer says why.
    pub fn open_map(&mut self, bytes: Vec<u8>) -> Result<(), &'static str> {
        let map = Map::whole(bytes)?;
        self.atlas.open_map(Some(map));
        self.draw();
        Ok(())
    }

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
        self.atlas.on_key(key)
    }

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
