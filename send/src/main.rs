//! `atlas-send`: hands a map to Atlas on a Precursor. See `USE`.

use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, TcpListener, UdpSocket};
use std::sync::atomic::AtomicBool;

use atlas_link::serve::serve;
use atlas_link::wire::{Code, LinkError, PORT};
use atlas_send::desk::Counter;
use atlas_send::place::{miles, Place};
use atlas_send::web::Web;

const USE: &str = "\
Hands a map or a walk to Atlas on a Precursor.

  atlas-send town.map --lan               a map you made with bake
  atlas-send --zip 12345 --miles 1 --lan  look up a zip code, fetch and make its map
  atlas-send --zip 12345,12346 --lan      one map with a mile around both
  atlas-send --at 51.5,-0.12 --lan        the same for a latitude and longitude
  atlas-send --lan                        wait for a zip code typed on the Precursor

  atlas-send walk.gpx --lan               a walk, for Trips on the Precursor

A walk that the Precursor sends is written into the folder you start this in.

  --times FILE buses and trains for the map: a GTFS file of your transit agency, zip or folder
  --miles N    how far each way, 0.25 to 10 (1 if you don't say)
  --lan        let the network this computer is on reach it. Without it, only this computer can.
  --port N     another port than 7766
  --save FILE  also keep the map that was made as a file

Up to four zip codes make one map, if they are close enough together.
A zip code goes to zippopotam.us, and the square around it to overpass-api.de, a server
of OpenStreetMap. Without a zip code or a place, nothing is asked of the internet until
your Precursor asks for one.";

/// Like `println!`, but goes on when nobody reads it any more.
macro_rules! say {
    ($($t:tt)*) => { writeln!(std::io::stdout(), $($t)*).unwrap_or(()) };
}

#[derive(Default)]
struct Args {
    walk: Option<String>,
    file: Option<String>,
    place: Option<Place>,
    miles: Option<f64>,
    lan: bool,
    port: Option<u16>,
    save: Option<String>,
    times: Option<String>,
    curl: Option<String>,
}

fn args() -> Result<Args, String> {
    let mut out = Args::default();
    let mut a = std::env::args().skip(1);
    while let Some(x) = a.next() {
        let mut next = || a.next().ok_or(format!("{x} needs something after it."));
        match x.as_str() {
            "--zip" | "--at" => out.place = Some(Place::parse(&next()?)?),
            "--miles" => out.miles = Some(next()?.parse().map_err(|_| "Miles are a number.".to_string()).and_then(miles)?),
            "--lan" => out.lan = true,
            "--port" => out.port = Some(next()?.parse().map_err(|_| "A port is a number up to 65535.")?),
            "--times" => out.times = Some(next()?),
            "--save" => out.save = Some(next()?),
            // For tests: a program that stands in for curl.
            "--curl" => out.curl = Some(next()?),
            _ if x.to_lowercase().ends_with(".gpx") && out.walk.is_none() => out.walk = Some(x),
            _ if x.starts_with('-') || out.file.is_some() => return Err(USE.into()),
            _ => out.file = Some(x),
        }
    }
    if out.file.is_some() && out.place.is_some() {
        return Err("Either a file or a place, not both.".into());
    }
    if out.miles.is_some() && out.place.is_none() {
        return Err("Miles belong to a place: add --zip or --at.".into());
    }
    Ok(out)
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    getrandom::getrandom(&mut b).expect("this computer has no random numbers");
    b
}

/// The address others on the network know this computer by. Nothing is sent to find out.
fn own_address() -> Option<IpAddr> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    s.local_addr().ok().map(|a| a.ip()).filter(|a| !a.is_unspecified())
}

fn run() -> Result<(), String> {
    let a = args()?;
    let web = a.curl.map_or_else(Web::default, |c| Web { curl: c.into() });
    if let Some(t) = a.times.as_ref().filter(|t| !std::path::Path::new(t).exists()) {
        return Err(format!("{t}: there is no such file."));
    }
    let mut counter = Counter::new(web, |w| say!("{w}")).times(a.times);
    if let Some(f) = &a.walk {
        let text = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
        let name = counter.offer_walk(&String::from_utf8_lossy(&text)).map_err(|e| format!("{f}: {e}"))?;
        say!("The walk {} is ready. On the Precursor: Atlas, F1, Trips, Get a walk from your computer.", if name.is_empty() { f } else { &name });
    }
    if let Some(f) = &a.file {
        let map = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
        let c = counter.offer(map).map_err(|e| format!("{f}: {e} Make one with bake."))?;
        say!("{}, {:.1} MB, is ready.", c.title, c.size as f64 / 1e6);
    }
    if let Some(p) = &a.place {
        // Its words have been said already.
        let Ok(c) = counter.make(p, a.miles.unwrap_or(1.0)) else { std::process::exit(1) };
        say!("{}, {:.1} MB, is ready.", c.title, c.size as f64 / 1e6);
        if let (Some(f), Some(m)) = (&a.save, counter.map()) {
            std::fs::write(f, m).map_err(|e| format!("{f}: {e}"))?;
            say!("A copy is in {f}.");
        }
    }
    let host = if a.lan { Ipv4Addr::UNSPECIFIED } else { Ipv4Addr::LOCALHOST };
    let door = TcpListener::bind((host, a.port.unwrap_or(PORT))).map_err(|e| format!("Can't listen: {e}. Is atlas-send running already? --port takes another one."))?;
    let port = door.local_addr().map_err(|e| e.to_string())?.port();
    let me = if a.lan { own_address().map_or("the address of this computer".into(), |a| a.to_string()) } else { "127.0.0.1".into() };
    let me = if port == PORT { me } else { format!("{me}:{port}") };
    let code = Code::new(random());
    say!("\nOn the Precursor: Atlas, F1, Maps, Get a map from your computer.\n\n  Address  {me}\n  Code     {}\n", code.text());
    if !a.lan {
        say!("Only this computer can reach it now. For a Precursor, start it with --lan.");
    }
    say!("The code is good until this program ends. Ctrl-C ends it.");
    serve(&door, &code, random, &mut counter.clone(), &AtomicBool::new(false), &mut |e| {
        say!("{}", if e == LinkError::Code { "Somebody called with another code." } else { "A call broke off. The Precursor can call again and goes on where it was." });
    })
    .map_err(|e| e.to_string())
}

fn main() {
    if let Err(why) = run() {
        eprintln!("{why}");
        std::process::exit(2);
    }
}
