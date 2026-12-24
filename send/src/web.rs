//! The two questions asked of the internet, through the system's `curl`.
//!
//! It is started with fixed words, never through a shell, and what it may take is
//! bounded in time and size. Nothing about you goes along but the place itself and,
//! as with every call, the address of your network.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Both services ask programs to say what they are.
const NAME: &str = "atlas-send/0.10 (offline map maker)";
const LARGEST: u64 = 400 << 20;

pub struct Web {
    /// The `curl` to use. Another one stands in for it in tests.
    pub curl: PathBuf,
}

impl Default for Web {
    fn default() -> Self { Self { curl: "curl".into() } }
}

impl Web {
    /// Fetch a page, or send a form with one field, `data`. `who` is for the sentence if it fails.
    pub fn ask(&self, url: &str, form: Option<&str>, seconds: u32, largest: u64, who: &str) -> Result<Vec<u8>, String> {
        let largest = largest.min(LARGEST);
        let mut c = Command::new(&self.curl);
        // -q must come first: no settings of the user's own.
        c.args(["-q", "--silent", "--proto", "=https", "--user-agent", NAME, "--connect-timeout", "15"]);
        c.args(["--max-time", &seconds.to_string(), "--max-filesize", &largest.to_string()]);
        // What it says goes to the pipe, and after it, on a line of its own, the answer's number.
        c.args(["--write-out", "\n%{http_code}"]);
        if form.is_some() {
            c.args(["--data-urlencode", "data@-"]);
        }
        c.args(["--url", url]);
        c.stdin(if form.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = c.spawn().map_err(|_| "This needs the program curl, which isn't here.".to_string())?;
        if let (Some(f), Some(mut to)) = (form, child.stdin.take()) {
            // If it stopped listening, its exit says why.
            to.write_all(f.as_bytes()).ok();
        }
        let mut got = Vec::new();
        let read = child.stdout.take().map_or(Ok(0), |out| out.take(largest + 16).read_to_end(&mut got));
        if got.len() as u64 > largest + 8 {
            child.kill().ok();
        }
        let end = child.wait().map_err(|e| e.to_string())?;
        if got.len() as u64 > largest + 8 || end.code() == Some(63) {
            return Err(format!("{who} sent more than {} MB. Ask for fewer miles.", largest >> 20));
        }
        match end.code() {
            Some(0) if read.is_ok() => {}
            Some(6 | 7) => return Err(format!("{who} can't be reached. Is this computer online?")),
            Some(28) => return Err(format!("{who} took too long. Try again later, or ask for fewer miles.")),
            Some(35 | 51 | 58 | 60) => return Err(format!("The connection to {who} isn't safe, so nothing was taken from it.")),
            _ => return Err(format!("The connection to {who} broke off. Try again.")),
        }
        let cut = got.iter().rposition(|&b| b == b'\n').ok_or("curl answered oddly.")?;
        let number: u32 = std::str::from_utf8(&got[cut + 1..]).ok().and_then(|n| n.trim().parse().ok()).ok_or("curl answered oddly.")?;
        got.truncate(cut);
        match number {
            200 => Ok(got),
            404 => Err(NOT_THERE.into()),
            429 | 500..=599 => Err(format!("{who} is busy. Wait a few minutes, then ask again.")),
            n => Err(format!("{who} refused, with the number {n}.")),
        }
    }
}

pub const NOT_THERE: &str = "It isn't there.";
