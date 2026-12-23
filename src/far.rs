//! Calls the computer that has a map, on a thread of its own.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use atlas_core::maps::{Line, Wish};
use atlas_core::shelf::Card;
use atlas_link::fetch::{ask, call, connect, fetch, Step, Trouble};
use atlas_link::wire::{Code, LinkError};
use atlas_link::{Answer, Ask};
use precursor_appkit::entropy;
use precursor_appkit::rng::Trng;

use crate::disk::Disk;

/// After a break it calls again by itself, so often.
const AGAIN: u32 = 3;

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
        self.stop();
        self.stop = Arc::default();
        let (line, stop, cid, op) = (self.line.clone(), self.stop.clone(), self.cid, self.op);
        std::thread::spawn(move || {
            let tell = |l: Line| {
                if let Ok(mut now) = line.lock() {
                    *now = l;
                }
                xous::send_message(cid, xous::Message::new_scalar(op, 0, 0, 0, 0)).ok();
                !stop.load(SeqCst)
            };
            tell(Line::Calling);
            let end = match get(&wish, &tell) {
                Ok(card) => Line::Done(card.id, card.title),
                Err(why) => Line::Failed(why),
            };
            tell(end);
        });
    }
}

fn get(wish: &Wish, tell: &dyn Fn(Line) -> bool) -> Result<Card, String> {
    let code = Code::parse(&wish.code).ok_or("There is a typing mistake in the code.")?;
    let xns = xous_names::XousNames::new().map_err(|_| "No random numbers, so no safe call.")?;
    let mut trng = Trng::new(&xns).map_err(|_| "No random numbers, so no safe call.")?;
    let mut disk = Disk::default();
    // What is wanted: once it is made, the map itself.
    let mut found: Option<Card> = None;
    let mut asked = wish.place.is_empty();
    let mut breaks = 0;
    loop {
        let mut once = || -> Result<Card, Result<Trouble, String>> {
            let mut random = [0u8; 32];
            entropy::fill(&mut trng, &mut random).map_err(|_| Err("No random numbers, so no safe call.".to_string()))?;
            let line = connect(&wish.address).map_err(|e| Ok(e.into()))?;
            let mut talk = call(line, &code, random).map_err(|e| Ok(e.into()))?;
            let card = match &found {
                Some(c) => c.clone(),
                None => {
                    let mut next = Ask::Look;
                    if !asked {
                        next = Ask::Make { place: wish.place.clone(), quarter_miles: wish.quarter_miles };
                    }
                    loop {
                        let answer = ask(&mut talk, &next).map_err(|e| Ok(e.into()))?;
                        asked = true;
                        next = Ask::Look;
                        match answer {
                            Answer::Ready(c) => break c,
                            Answer::Nothing => return Err(Err("Your computer has no map to offer. Give a zip code here, or start atlas-send with a map.".into())),
                            Answer::No(why) => return Err(Err(why)),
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
            let mut step = |s: Step| {
                tell(match s {
                    Step::Getting { done, of } => Line::Getting { done, of },
                    Step::Checking { done, of } => Line::Checking { done, of },
                })
            };
            fetch(&mut talk, &card, &mut disk, &mut step).map_err(Ok)?;
            Ok(card)
        };
        match once() {
            Ok(card) => return Ok(card),
            Err(Err(why)) => return Err(why),
            Err(Ok(t)) if t.passes() && breaks < AGAIN && (asked || found.is_some()) => {
                breaks += 1;
                log::info!("the line broke, calling again");
                if !tell(Line::Calling) {
                    return Err(Trouble::Stopped.text().into());
                }
                std::thread::sleep(Duration::from_secs(2));
            }
            // A wrong code looks like this from here.
            Err(Ok(Trouble::Line(LinkError::Code))) => return Err("The code isn't right. atlas-send makes a new one each time it starts.".into()),
            Err(Ok(t)) => return Err(t.text().into()),
        }
    }
}
