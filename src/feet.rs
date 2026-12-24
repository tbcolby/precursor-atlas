//! Feels the steps, on a thread of its own, while someone is on their way.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

use atlas_core::steps::Steps;

/// A reading so often. Three steps a second have to be told apart.
const EACH: Duration = Duration::from_millis(40);
/// Steps are handed on so often, for each time something may be drawn.
const TELL: Duration = Duration::from_millis(1_500);
/// The sensor always feels its own weight. So many readings of nothing: there is none.
const NOTHING: u32 = 50;
/// Instead of a number of steps: no sensor.
pub const NONE: usize = usize::MAX;

pub struct Feet {
    cid: xous::CID,
    op: usize,
    /// Turned off to end the thread that counts. Each has its own.
    on: Option<Arc<AtomicBool>>,
}

impl Feet {
    /// `op` is sent to `cid` with a number of steps.
    pub fn new(cid: xous::CID, op: usize) -> Self { Self { cid, op, on: None } }

    pub fn count(&mut self, yes: bool) {
        match (&self.on, yes) {
            (None, true) => {
                let on = Arc::new(AtomicBool::new(true));
                self.on = Some(on.clone());
                let (cid, op) = (self.cid, self.op);
                std::thread::spawn(move || feel(&on, |n| drop(xous::send_message(cid, xous::Message::new_scalar(op, n, 0, 0, 0)))));
            }
            (Some(on), false) => {
                on.store(false, SeqCst);
                self.on = None;
            }
            _ => {}
        }
    }
}

fn feel(on: &AtomicBool, tell: impl Fn(usize)) {
    let Some(com) = xous_names::XousNames::new().ok().and_then(|x| com::Com::new(&x).ok()) else { return tell(NONE) };
    let (start, mut steps, mut nothing) = (Instant::now(), Steps::default(), 0);
    let (mut told, mut new) = (start, 0);
    while on.load(SeqCst) {
        // Signed numbers, whatever the types say. The fourth is the name of the part.
        match com.gyro_read_blocking() {
            Ok((x, y, z, _)) if (x, y, z) != (0, 0, 0) => {
                nothing = 0;
                new += steps.feel(start.elapsed().as_millis() as u32, [x as i16, y as i16, z as i16]);
            }
            _ => nothing += 1,
        }
        if nothing > NOTHING {
            return tell(NONE);
        }
        if new > 0 && told.elapsed() > TELL {
            tell(core::mem::take(&mut new) as usize);
            told = Instant::now();
        }
        std::thread::sleep(EACH);
    }
}
