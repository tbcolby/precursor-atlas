//! Calls the computer that has a map, on a thread of its own.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use atlas_core::maps::{Line, Want, Wish};
use atlas_core::pace::Pace;
use atlas_core::shelf::{self, Card, Shelf};
use atlas_link::fetch::{ask, bring, call, connect, keep, Step, Trouble};
use atlas_link::wire::{Code, LinkError, Talk};
use atlas_link::{Answer, Ask};
use precursor_appkit::entropy;
use precursor_appkit::rng::Trng;

use crate::disk::Disk;

const NO_RANDOM: &str = "No random numbers, so no safe call.";
const WRONG_CODE: &str = "The code isn't right. atlas-send makes a new one each time it starts.";
/// After a break it calls again by itself, so often.
const AGAIN: u32 = 3;
/// A call from which nothing is heard for so many seconds is given up. The time limit
/// of the line itself isn't enough: the network service of Xous looks at it only when
/// something else happens on a line, and may leave a caller waiting for good.
const QUIET: u32 = 60;
/// `connect` makes Xous drop a line that was silent for ten seconds.
const IDLE: Duration = Duration::from_secs(8);
/// Two for each piece of the largest map there may be.
const MOST_WAITS: u32 = 120;
const STORING: u32 = u32::MAX - 100;
const OVER: u32 = u32::MAX;

pub struct Far {
    cid: xous::CID,
    op: usize,
    line: Arc<Mutex<Line>>,
    /// Turned on to end the call under way. Each call has its own.
    stop: Arc<AtomicBool>,
}

impl Far {
    /// `op` is sent to `cid` when there is news.
    pub fn new(cid: xous::CID, op: usize) -> Self { Self { cid, op, line: Arc::default(), stop: Arc::default() } }

    pub fn news(&self) -> Option<Line> { self.line.lock().ok().map(|l| l.clone()) }

    pub fn stop(&mut self) {
        self.stop.store(true, SeqCst);
        // What the old thread still says goes nowhere.
        self.line = Arc::default();
    }

    pub fn call(&mut self, wish: Wish) {
        self.begin(Err(wish));
    }

    /// Make sure of a map that is here. No computer is needed.
    pub fn check(&mut self, id: String) { self.begin(Ok(id)); }

    fn begin(&mut self, what: Result<String, Wish>) {
        self.stop();
        self.stop = Arc::default();
        let (line, stop, cid, op) = (self.line.clone(), self.stop.clone(), self.cid, self.op);
        // Seconds since the last news. `OVER` after the end, `STORING` while it isn't
        // the computer that is waited for.
        let quiet = Arc::new(AtomicU32::new(0));
        let put = {
            let quiet = quiet.clone();
            move |l: Line| {
                quiet.store(if matches!(l, Line::Done(..) | Line::Walk(_) | Line::Given(_) | Line::Failed(_)) { OVER } else { 0 }, SeqCst);
                if let Ok(mut now) = line.lock() {
                    *now = l;
                }
                xous::send_message(cid, xous::Message::new_scalar(op, 0, 0, 0, 0)).ok();
            }
        };
        {
            let (put, stop, quiet) = (put.clone(), stop.clone(), quiet.clone());
            std::thread::spawn(move || {
                while !stop.load(SeqCst) {
                    std::thread::sleep(Duration::from_secs(5));
                    match quiet.load(SeqCst) {
                        OVER => return,
                        STORING => {}
                        n if (QUIET..STORING).contains(&n) && !stop.swap(true, SeqCst) => put(Line::Failed("Nothing was heard from your computer for a minute. Is it awake, and on the same network? What came so far is kept.".into())),
                        n => drop(quiet.compare_exchange(n, n + 5, SeqCst, SeqCst)),
                    }
                }
            });
        }
        let mut disk = Patient { disk: Disk::default(), quiet, slow: Arc::default() };
        std::thread::spawn(move || {
            let tell = |l: Line| {
                let on = !stop.load(SeqCst);
                if on {
                    put(l);
                }
                on
            };
            let done = |card: Card| Line::Done(card.id, card.title);
            let end = match match &what {
                Ok(id) => check(id, &mut disk, &tell).map(done),
                Err(wish) => {
                    tell(Line::Calling);
                    if wish.want == Want::Map { get(wish, &mut disk, &tell).map(done) } else { walk(wish) }
                }
            } {
                Ok(end) => end,
                Err(why) => Line::Failed(why),
            };
            tell(end);
        });
    }
}

/// Fetch a walk or hand one over: one question, one answer.
fn walk(wish: &Wish) -> Result<Line, String> {
    const OLD: &str = "Your computer didn't understand. For walks it needs atlas-send 0.6 or newer.";
    let code = Code::parse(&wish.code).ok_or("There is a typing mistake in the code.")?;
    let mut trng = xous_names::XousNames::new().ok().and_then(|x| Trng::new(&x).ok()).ok_or(NO_RANDOM)?;
    let mut random = [0u8; 32];
    entropy::fill(&mut trng, &mut random).map_err(|_| NO_RANDOM)?;
    let mut talk = connect(&wish.address).and_then(|line| call(line, &code, random)).map_err(|e| if e == LinkError::Code { WRONG_CODE } else { e.text() })?;
    let what = match &wish.want {
        Want::GiveWalk { name, text } => Ask::Keep { name: name.clone(), gpx: text.clone() },
        _ => Ask::Walk,
    };
    match ask(&mut talk, &what) {
        Ok(Answer::Walk(text)) => Ok(Line::Walk(text)),
        Ok(Answer::Kept(file)) => Ok(Line::Given(file)),
        Ok(Answer::No(why)) => Err(why),
        // One from before 0.6 hangs up at a word it doesn't know.
        Ok(_) | Err(LinkError::Line | LinkError::Left) => Err(OLD.into()),
        Err(e) => Err(e.text().into()),
    }
}

/// A line that is hung up by a thread of its own: hanging up one that is dead already
/// can take until something happens on another.
struct Call(Option<Talk<TcpStream>>);

impl Drop for Call {
    fn drop(&mut self) {
        if let Some(t) = self.0.take() {
            std::thread::spawn(move || drop(t));
        }
    }
}

/// Storage that takes its time: it may have to ask someone where there is room.
struct Patient {
    disk: Disk,
    quiet: Arc<AtomicU32>,
    /// It took so long that the line is dead by now.
    slow: Arc<AtomicBool>,
}

impl Patient {
    fn wait<T>(&mut self, what: impl FnOnce(&mut Disk) -> T) -> T {
        self.quiet.store(STORING, SeqCst);
        let from = Instant::now();
        let done = what(&mut self.disk);
        if from.elapsed() > IDLE {
            self.slow.store(true, SeqCst);
        }
        self.quiet.store(0, SeqCst);
        done
    }
}

impl Shelf for Patient {
    fn names(&mut self) -> Option<Vec<String>> { self.wait(|d| d.names()) }

    fn size(&mut self, name: &str) -> Option<u32> { self.wait(|d| d.size(name)) }

    fn read(&mut self, name: &str, at: u32, out: &mut [u8]) -> bool { self.wait(|d| d.read(name, at, out)) }

    fn begin(&mut self, name: &str, size: u32) -> bool { self.wait(|d| d.begin(name, size)) }

    fn add(&mut self, bytes: &[u8]) -> bool { self.wait(|d| d.add(bytes)) }

    fn settle(&mut self) -> bool { self.wait(|d| d.settle()) }

    fn remove(&mut self, name: &str) -> bool { self.wait(|d| d.remove(name)) }
}

/// Steps of a copy as news, with the time that is left.
struct Steps<'a> {
    id: String,
    from: Instant,
    getting: Pace,
    checking: Pace,
    tell: &'a dyn Fn(Line) -> bool,
}

impl<'a> Steps<'a> {
    fn new(id: &str, tell: &'a dyn Fn(Line) -> bool) -> Self { Self { id: id.into(), from: Instant::now(), getting: Pace::default(), checking: Pace::default(), tell } }

    fn hear(&mut self, s: Step) -> bool {
        let ms = self.from.elapsed().as_millis() as u64;
        (self.tell)(match s {
            Step::Getting { done, of } => Line::Getting { done, of, left: self.getting.step(done, of, ms) },
            Step::Checking { done, of } => Line::Checking { id: self.id.clone(), done, of, left: self.checking.step(done, of, ms) },
        })
    }
}

fn check(id: &str, disk: &mut Patient, tell: &dyn Fn(Line) -> bool) -> Result<Card, String> {
    let (card, _) = shelf::here(disk, id).ok_or("That map isn't all here. Get it once more, and only the rest comes over.")?;
    let mut steps = Steps::new(id, tell);
    keep(&card, disk, &mut |s| steps.hear(s)).map_err(|t| t.text().to_string())?;
    Ok(card)
}

fn get(wish: &Wish, disk: &mut Patient, tell: &dyn Fn(Line) -> bool) -> Result<Card, String> {
    let code = Code::parse(&wish.code).ok_or("There is a typing mistake in the code.")?;
    let xns = xous_names::XousNames::new().map_err(|_| NO_RANDOM)?;
    let mut trng = Trng::new(&xns).map_err(|_| NO_RANDOM)?;
    // What is wanted: once it is made, the map itself.
    let mut found: Option<Card> = None;
    let mut asked = wish.place.is_empty();
    // Breaks of the line, and how often storage was too slow for it.
    let (mut breaks, mut waits) = (0, 0);
    // The time that is left is known better after each break, not worse.
    let mut steps: Option<Steps> = None;
    loop {
        let mut once = || -> Result<Card, Result<Trouble, String>> {
            let mut random = [0u8; 32];
            entropy::fill(&mut trng, &mut random).map_err(|_| Err(NO_RANDOM.to_string()))?;
            let line = connect(&wish.address).map_err(|e| Ok(e.into()))?;
            let mut line = Call(Some(call(line, &code, random).map_err(|e| Ok(e.into()))?));
            let Some(talk) = &mut line.0 else { return Err(Ok(LinkError::Line.into())) };
            let card = match &found {
                Some(c) => c.clone(),
                None => {
                    let mut next = Ask::Look;
                    if !asked {
                        next = Ask::Make { place: wish.place.clone(), quarter_miles: wish.quarter_miles };
                    }
                    loop {
                        let answer = ask(talk, &next).map_err(|e| Ok(e.into()))?;
                        asked = true;
                        next = Ask::Look;
                        match answer {
                            Answer::Ready(c) => break c,
                            Answer::Nothing => return Err(Err("Your computer has no map to offer. Give a zip code here, or start atlas-send with a map.".into())),
                            Answer::No(why) => return Err(Err(why)),
                            Answer::Walk(_) | Answer::Kept(_) => return Err(Ok(Trouble::Line(LinkError::Garbled))),
                            Answer::Working(what) => {
                                if !tell(Line::Working(what)) {
                                    return Err(Ok(Trouble::Stopped));
                                }
                                std::thread::sleep(Duration::from_secs(1));
                            }
                        }
                    }
                }
            };
            found = Some(card.clone());
            let slow = disk.slow.clone();
            slow.store(false, SeqCst);
            let steps = steps.get_or_insert_with(|| Steps::new(&card.id, tell));
            let mut step = |s: Step| {
                steps.hear(s) && !(slow.load(SeqCst) && matches!(s, Step::Getting { .. }))
            };
            match bring(talk, &card, disk, &mut step) {
                Err(Trouble::Stopped) if disk.slow.load(SeqCst) => return Err(Ok(LinkError::Line.into())),
                done => done.map_err(Ok)?,
            }
            drop(line);
            keep(&card, disk, &mut step).map_err(Ok)?;
            Ok(card)
        };
        match once() {
            Ok(card) => return Ok(card),
            Err(Err(why)) => return Err(why),
            Err(Ok(t)) if t.passes() && breaks < AGAIN && waits < MOST_WAITS && (asked || found.is_some()) => {
                if disk.slow.load(SeqCst) {
                    waits += 1;
                } else {
                    breaks += 1;
                }
                log::info!("{t:?}, calling again");
                if !tell(Line::Calling) {
                    return Err(Trouble::Stopped.text().into());
                }
                std::thread::sleep(Duration::from_secs(2));
            }
            // A wrong code looks like this from here.
            Err(Ok(Trouble::Line(LinkError::Code))) => return Err(WRONG_CODE.into()),
            Err(Ok(t)) => return Err(t.text().into()),
        }
    }
}
