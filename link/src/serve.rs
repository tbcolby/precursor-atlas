//! The computer's end: answers one Precursor at a time.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;

use crate::wire::{Code, LinkError, Talk};
use crate::{words, Answer, Ask, CHUNK, LONGEST_WALK, PART, WORDS};

/// What the program behind it can do.
pub trait Desk {
    fn look(&mut self) -> Answer;
    /// Bytes of the map that is offered.
    fn part(&mut self, id: &str, at: u32, len: u32) -> Option<Vec<u8>>;
    fn make(&mut self, place: &str, quarter_miles: u32) -> Answer;
    /// The walk that is offered.
    fn walk(&mut self) -> Answer { Answer::No("Your computer has no walk to offer. Start atlas-send with a GPX file.".into()) }
    fn keep(&mut self, _name: &str, _gpx: &str) -> Answer { Answer::No("Your computer doesn't keep walks.".into()) }
}

/// One conversation, until the other end is done.
pub fn answer(line: impl Read + Write, code: &Code, random: [u8; 32], desk: &mut dyn Desk) -> Result<(), LinkError> {
    let mut talk = Talk::answer(line, code, random)?;
    loop {
        let got = match talk.receive() {
            Err(LinkError::Line) => return Ok(()),
            got => got?,
        };
        let Some((&WORDS, b)) = got.split_first() else { return Err(LinkError::Garbled) };
        let back = match serde_json::from_slice::<Ask>(b).map_err(|_| LinkError::Garbled)? {
            Ask::Look => words(&desk.look())?,
            Ask::Make { place, quarter_miles } => words(&desk.make(&place, quarter_miles))?,
            Ask::Walk => words(&desk.walk())?,
            Ask::Keep { name, gpx } if gpx.len() <= LONGEST_WALK => words(&desk.keep(&name, &gpx))?,
            Ask::Keep { .. } => words(&Answer::No("That walk is too long.".into()))?,
            Ask::Part { id, at, len } => match desk.part(&id, at, len.min(CHUNK)) {
                Some(b) => [&[PART], &b[..]].concat(),
                None => words(&Answer::No("That map isn't offered any more.".into()))?,
            },
        };
        talk.send(&back)?;
    }
}

/// Answer calls until `stop`. `say` hears of those that went wrong.
pub fn serve(door: &TcpListener, code: &Code, random: impl Fn() -> [u8; 32], desk: &mut dyn Desk, stop: &AtomicBool, say: &mut dyn FnMut(LinkError)) -> std::io::Result<()> {
    door.set_nonblocking(true)?;
    while !stop.load(SeqCst) {
        match door.accept() {
            Ok((line, _)) => {
                line.set_nonblocking(false)?;
                line.set_read_timeout(Some(Duration::from_secs(20)))?;
                line.set_write_timeout(Some(Duration::from_secs(20)))?;
                if let Err(e) = answer(line, code, random(), desk) {
                    say(e);
                    // Whoever tries codes gets few tries.
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
            Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::ConnectionAborted) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
