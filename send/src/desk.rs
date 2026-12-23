//! What is handed over, and what is being made, while the Precursor asks.

use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

use atlas_core::shelf::Card;
use atlas_link::{card, serve::Desk, Answer};

use crate::place::{make, miles, Place};
use crate::web::Web;

#[derive(Default)]
enum Now {
    #[default]
    Nothing,
    Working(String),
    Ready(Card, Vec<u8>),
    No(String),
}

/// The map that is offered, the web to make another of, and a word for the screen.
#[derive(Clone)]
pub struct Counter {
    now: Arc<Mutex<Now>>,
    web: Arc<Web>,
    say: Arc<dyn Fn(&str) + Send + Sync>,
    maker: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl Counter {
    pub fn new(web: Web, say: impl Fn(&str) + Send + Sync + 'static) -> Self { Self { now: Arc::default(), web: Arc::new(web), say: Arc::new(say), maker: Arc::default() } }

    /// Offer a finished map.
    pub fn offer(&self, map: Vec<u8>) -> Result<Card, String> {
        let made = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let c = card(&map, made)?;
        self.set(Now::Ready(c.clone(), map));
        Ok(c)
    }

    fn set(&self, n: Now) {
        if let Ok(mut now) = self.now.lock() {
            *now = n;
        }
    }

    /// The finished map, to keep a copy.
    pub fn map(&self) -> Option<Vec<u8>> {
        match &*self.now.lock().ok()? {
            Now::Ready(_, m) => Some(m.clone()),
            _ => None,
        }
    }

    /// Make a map and offer it. Comes back when that is done.
    pub fn make(&self, place: &Place, miles: f64) -> Result<Card, String> {
        let mut tell = |what: String| {
            (self.say)(&what);
            self.set(Now::Working(what));
        };
        let end = make(&self.web, place, miles, &mut tell).and_then(|(map, _)| self.offer(map));
        if let Err(why) = &end {
            (self.say)(why);
            self.set(Now::No(why.clone()));
        }
        end
    }
}

impl Desk for Counter {
    fn look(&mut self) -> Answer {
        match self.now.lock().as_deref() {
            Ok(Now::Working(w)) => Answer::Working(w.clone()),
            Ok(Now::Ready(c, _)) => Answer::Ready(c.clone()),
            Ok(Now::No(why)) => Answer::No(why.clone()),
            _ => Answer::Nothing,
        }
    }

    fn part(&mut self, id: &str, at: u32, len: u32) -> Option<Vec<u8>> {
        match &*self.now.lock().ok()? {
            Now::Ready(c, m) if c.id == id => m.get(at as usize..(at as usize).checked_add(len as usize)?).map(<[u8]>::to_vec),
            _ => None,
        }
    }

    fn make(&mut self, place: &str, quarter_miles: u32) -> Answer {
        let (place, miles) = match (Place::parse(place), miles(quarter_miles as f64 / 4.0)) {
            (Ok(p), Ok(m)) => (p, m),
            (Err(e), _) | (_, Err(e)) => return Answer::No(e),
        };
        let Ok(mut maker) = self.maker.lock() else { return Answer::Nothing };
        // One at a time: the servers are other people's.
        if maker.as_ref().is_some_and(|m| !m.is_finished()) {
            return Answer::No("Your computer is still making another map. Ask again in a minute.".into());
        }
        let first = "Your computer has begun.".to_string();
        self.set(Now::Working(first.clone()));
        let me = self.clone();
        *maker = Some(std::thread::spawn(move || {
            // Whatever happens, the Precursor doesn't wait for ever.
            let end = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(me.make(&place, miles))));
            if end.is_err() {
                me.set(Now::No("Your computer couldn't make that map. Something in it is odd.".into()));
            }
        }));
        Answer::Working(first)
    }
}
