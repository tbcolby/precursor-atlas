//! What is handed over, and what is being made, while the Precursor asks.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

use atlas_core::gpx;
use atlas_core::shelf::Card;
use atlas_link::{card, serve::Desk, Answer, LONGEST_WALK};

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
    walk: Option<String>,
    /// A timetable to put on every map that it covers.
    times: Option<String>,
    /// Where walks from the Precursor are kept.
    folder: PathBuf,
}

/// A name for a file out of a name for a walk, which may be anything.
fn file_name(name: &str) -> String {
    let plain: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { ' ' }).collect();
    let words = plain.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect::<String>();
    if words.is_empty() { "walk".into() } else { words }
}

impl Counter {
    pub fn new(web: Web, say: impl Fn(&str) + Send + Sync + 'static) -> Self { Self { now: Arc::default(), web: Arc::new(web), say: Arc::new(say), maker: Arc::default(), walk: None, times: None, folder: ".".into() } }

    pub fn folder(self, folder: PathBuf) -> Self { Self { folder, ..self } }

    pub fn times(self, times: Option<String>) -> Self { Self { times, ..self } }

    /// Offer a GPX file, thinner if it is long. Gives the name of the walk.
    pub fn offer_walk(&mut self, text: &str) -> Result<String, String> {
        let mut t = gpx::read(text)?;
        let mut most = 2000;
        let mut out = text.to_string();
        while out.len() > LONGEST_WALK {
            most = most * 3 / 4;
            t.thin(most, 40);
            out = gpx::write(&t);
            if most < 10 {
                return Err("This GPX file is too long.".into());
            }
        }
        self.walk = Some(out);
        Ok(t.name)
    }

    /// Offer a finished map.
    pub fn offer(&self, mut map: Vec<u8>) -> Result<Card, String> {
        if let Some(path) = &self.times {
            match atlas_bake::gtfs::add(map.clone(), path) {
                Ok((with, added, table)) => {
                    map = with;
                    (self.say)(&format!("Buses and trains: {} stops, {} lines. {}", added.stops, added.lines, atlas_bake::gtfs::until(&table)));
                }
                // A map without them is better than none.
                Err(why) => (self.say)(&format!("No buses and trains on this map. {why}")),
            }
        }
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

    fn walk(&mut self) -> Answer {
        match &self.walk {
            Some(w) => Answer::Walk(w.clone()),
            None => Answer::No("Your computer has no walk to offer. Start atlas-send with a GPX file.".into()),
        }
    }

    fn keep(&mut self, name: &str, text: &str) -> Answer {
        if let Err(why) = gpx::read(text) {
            return Answer::No(why.into());
        }
        let name = file_name(name);
        // Nothing that is there already is written over.
        for n in 1..1000 {
            let file = if n == 1 { format!("{name}.gpx") } else { format!("{name} {n}.gpx") };
            match std::fs::File::options().write(true).create_new(true).open(self.folder.join(&file)) {
                Ok(mut f) => {
                    if let Err(e) = f.write_all(text.as_bytes()) {
                        return Answer::No(format!("Your computer couldn't write it: {e}"));
                    }
                    (self.say)(&format!("A walk came from the Precursor. It is in {file}."));
                    return Answer::Kept(file);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Answer::No(format!("Your computer couldn't write it: {e}")),
            }
        }
        Answer::No("Your computer has too many walks of that name.".into())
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
