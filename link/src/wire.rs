//! The link: one short encrypted conversation at a time over TCP.
//!
//! Taken from Pocket (precursor-pocket, `core/src/wire.rs`, with its paper in
//! `docs/protocol.md`) and changed in three things: the code is shorter because it
//! is used once, the messages are bytes, and the words mixed in say "atlas", so
//! that neither can be taken for the other.
//!
//! Both ends know a code that the computer made up when it started: 75 random
//! bits, typed into the Precursor. For each conversation they also swap fresh
//! X25519 keys. HKDF-SHA256 mixes the shared secret, the code and both public
//! keys into one AES-256-GCM-SIV key for each direction. So:
//!
//! * without the code nobody can pretend to be either end,
//! * a recording can't be read later, even by someone who then learns the code,
//! * nothing recorded can be played back: the keys are new every time.
//!
//! Somebody who calls the computer himself can take its first word home and try
//! codes on it. That is why there are 75 bits and not 20, and why a code ends with
//! the program that made it.
//!
//! The parts are published crates, but this way of putting them together is our
//! own and nobody outside has reviewed it.

use std::io::{self, Read, Write};

use aes_gcm_siv::aead::{Aead, KeyInit, Payload};
use aes_gcm_siv::{Aes256GcmSiv, Nonce};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::{Zeroize, Zeroizing};

pub const PORT: u16 = 7766;
const HELLO: &[u8; 4] = b"ATL1";
/// The computer's first encrypted word: it knows the code.
const READY: u8 = 1;
/// The most one message may hold, before encryption.
pub const MAX_MESSAGE: usize = 48 * 1024;
/// Messages are padded up to a multiple of this, so their length says little.
const STEP: usize = 512;
const TAG: usize = 16;

/// Letters and digits that can't be mistaken for each other.
const SIGNS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const CODE_LEN: usize = 16;

/// The code: fifteen random signs and one that catches typing mistakes.
#[derive(Clone, PartialEq, Eq)]
pub struct Code([u8; CODE_LEN]);

impl Drop for Code {
    fn drop(&mut self) { self.0.zeroize(); }
}

impl core::fmt::Debug for Code {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result { f.write_str("Code(hidden)") }
}

fn check_sign(v: &[u8]) -> u8 {
    // Weighted, so two swapped neighbours are noticed as well as one wrong sign.
    (v.iter().enumerate().map(|(i, &x)| (2 * i as u32 + 1) * x as u32).sum::<u32>() % 32) as u8
}

impl Code {
    /// From random bytes, five bits of each.
    pub fn new(random: [u8; CODE_LEN - 1]) -> Self {
        let mut c = [0u8; CODE_LEN];
        for (a, b) in c.iter_mut().zip(random) {
            *a = b & 31;
        }
        c[CODE_LEN - 1] = check_sign(&c[..CODE_LEN - 1]);
        Self(c)
    }

    /// What someone typed: spaces, dashes and small letters are fine, and so
    /// are O for 0 and I or L for 1.
    pub fn parse(typed: &str) -> Option<Self> {
        let mut c = [0u8; CODE_LEN];
        let mut n = 0;
        for ch in typed.chars().filter(|c| !c.is_whitespace() && *c != '-') {
            let ch = match ch.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            };
            let v = SIGNS.iter().position(|&s| s as char == ch)?;
            *c.get_mut(n)? = v as u8;
            n += 1;
        }
        (n == CODE_LEN && check_sign(&c[..CODE_LEN - 1]) == c[CODE_LEN - 1]).then_some(Self(c))
    }

    /// In groups of four, to read and type.
    pub fn text(&self) -> String {
        let mut s = String::new();
        for (i, &v) in self.0.iter().enumerate() {
            if i > 0 && i % 4 == 0 {
                s.push(' ');
            }
            s.push(SIGNS[v as usize] as char);
        }
        s
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum LinkError {
    /// Nobody answered, or the line went dead.
    Line,
    /// The Precursor itself isn't on a network.
    NoNetwork,
    /// Nothing has that name.
    NoName,
    /// The computer is there, but no program answers.
    Closed,
    /// Something answered, but it isn't Atlas on a computer, or another version of it.
    Stranger,
    /// It said hello and then nothing: another code, or a line that broke.
    Left,
    /// The codes differ, or somebody changed what was sent.
    Code,
    /// More than [`MAX_MESSAGE`].
    TooBig,
    /// Decrypted fine but made no sense.
    Garbled,
}

impl LinkError {
    pub fn text(self) -> &'static str {
        match self {
            Self::Line => "Your computer didn't answer.",
            Self::NoNetwork => "This Precursor isn't on a network. Join one under Preferences.",
            Self::NoName => "There is no computer by that name. Try its number, like 192.168.1.20.",
            Self::Closed => "That computer is there, but atlas-send isn't running on it.",
            Self::Stranger => "Something else answered at that address.",
            Self::Left => "The line broke off.",
            Self::Code => "The code isn't right.",
            Self::TooBig => "Your computer sent more than fits here.",
            Self::Garbled => "Your computer sent something unreadable.",
        }
    }
}

impl From<io::Error> for LinkError {
    fn from(_: io::Error) -> Self { Self::Line }
}

struct Way {
    key: Aes256GcmSiv,
    count: u64,
}

impl Way {
    fn nonce(&mut self) -> Nonce {
        let mut n = [0u8; 12];
        n[..8].copy_from_slice(&self.count.to_le_bytes());
        self.count += 1;
        n.into()
    }
}

/// An encrypted conversation.
pub struct Talk<S> {
    line: S,
    send: Way,
    receive: Way,
}

fn ways(secret: &StaticSecret, theirs: [u8; 32], device: [u8; 32], link: [u8; 32], code: &Code) -> Result<(Way, Way), LinkError> {
    let shared = secret.diffie_hellman(&PublicKey::from(theirs));
    if !shared.was_contributory() {
        return Err(LinkError::Code);
    }
    let transcript = Sha256::new().chain_update(HELLO).chain_update(device).chain_update(link).finalize();
    let mut input = Zeroizing::new([0u8; 32 + CODE_LEN]);
    input[..32].copy_from_slice(shared.as_bytes());
    input[32..].copy_from_slice(&code.0);
    let kdf = Hkdf::<Sha256>::new(Some(&transcript), &input[..]);
    let way = |label: &[u8]| {
        let mut k = Zeroizing::new([0u8; 32]);
        kdf.expand(label, &mut k[..]).expect("32 bytes is a valid length");
        Way { key: Aes256GcmSiv::new((&*k).into()), count: 0 }
    };
    Ok((way(b"atlas 1: device to link"), way(b"atlas 1: link to device")))
}

fn read_hello(line: &mut impl Read) -> Result<[u8; 32], LinkError> {
    let mut b = [0u8; 36];
    line.read_exact(&mut b)?;
    if &b[..4] != HELLO {
        return Err(LinkError::Stranger);
    }
    Ok(b[4..].try_into().expect("36 - 4 is 32"))
}

fn write_hello(line: &mut impl Write, public: &[u8; 32]) -> Result<(), LinkError> {
    let mut b = [0u8; 36];
    b[..4].copy_from_slice(HELLO);
    b[4..].copy_from_slice(public);
    line.write_all(&b)?;
    Ok(line.flush()?)
}

impl<S: Read + Write> Talk<S> {
    /// The Precursor's end. `random` must be fresh for every conversation.
    pub fn call(mut line: S, code: &Code, random: [u8; 32]) -> Result<Self, LinkError> {
        let secret = StaticSecret::from(random);
        let mine = PublicKey::from(&secret).to_bytes();
        write_hello(&mut line, &mine)?;
        let theirs = read_hello(&mut line)?;
        let (send, receive) = ways(&secret, theirs, mine, theirs, code)?;
        let mut talk = Self { line, send, receive };
        match talk.receive()?[..] {
            [READY] => Ok(talk),
            _ => Err(LinkError::Stranger),
        }
    }

    /// The computer's end.
    pub fn answer(mut line: S, code: &Code, random: [u8; 32]) -> Result<Self, LinkError> {
        let theirs = read_hello(&mut line)?;
        let secret = StaticSecret::from(random);
        let mine = PublicKey::from(&secret).to_bytes();
        write_hello(&mut line, &mine)?;
        let (receive, send) = ways(&secret, theirs, theirs, mine, code)?;
        let mut talk = Self { line, send, receive };
        talk.send(&[READY])?;
        Ok(talk)
    }

    pub fn send(&mut self, body: &[u8]) -> Result<(), LinkError> {
        if body.len() > MAX_MESSAGE {
            return Err(LinkError::TooBig);
        }
        let mut plain = Zeroizing::new(vec![0u8; (body.len() + 4).next_multiple_of(STEP)]);
        plain[..4].copy_from_slice(&(body.len() as u32).to_le_bytes());
        plain[4..4 + body.len()].copy_from_slice(body);
        let head = ((plain.len() + TAG) as u32).to_le_bytes();
        let nonce = self.send.nonce();
        let sealed =
            self.send.key.encrypt(&nonce, Payload { msg: &plain, aad: &head }).map_err(|_| LinkError::Garbled)?;
        self.line.write_all(&head)?;
        self.line.write_all(&sealed)?;
        Ok(self.line.flush()?)
    }

    pub fn receive(&mut self) -> Result<Vec<u8>, LinkError> {
        let mut head = [0u8; 4];
        self.line.read_exact(&mut head)?;
        let len = u32::from_le_bytes(head) as usize;
        if !(TAG + STEP..=MAX_MESSAGE + STEP + TAG).contains(&len) {
            return Err(LinkError::TooBig);
        }
        let mut sealed = vec![0u8; len];
        self.line.read_exact(&mut sealed)?;
        let nonce = self.receive.nonce();
        let plain = self.receive.key.decrypt(&nonce, Payload { msg: &sealed, aad: &head });
        let plain = Zeroizing::new(plain.map_err(|_| LinkError::Code)?);
        let n = u32::from_le_bytes(plain[..4].try_into().expect("at least one step long")) as usize;
        let body = plain.get(4..4usize.saturating_add(n)).ok_or(LinkError::Garbled)?;
        Ok(body.to_vec())
    }
}
