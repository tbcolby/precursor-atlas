//! Finds a name from its first letters, nearest first, and forgives one wrong letter.
//!
//! Words are kept in order, in pages of 2 KB, and a table holds the first word of
//! each page: one read of the table and one page lead to any word.

use alloc::string::String;
use alloc::vec::Vec;

use crate::canvas::{distance, P};
use crate::font::fold;
use crate::format::{Kind, Take, RECORDS, WORDS, WORD_KEY, WORD_PAGE, WORD_ROOT};
use crate::map::Map;
use crate::stream::Stream;

/// Longest word that is told apart.
const LONGEST: usize = 24;
/// Pages looked at for one word before asking for more letters: 256 KB.
const PAGES: u32 = 128;
/// Names looked at for a second word.
const CHECKS: usize = 3000;

/// What people type, and the word for it in the index.
#[rustfmt::skip]
const SAME: [(&str, &str); 17] = [
    ("atm", "cash"), ("bar", "pub"), ("bathroom", "toilets"), ("bike", "bicycle"), ("campground", "campsite"), ("cinema", "theatre"), ("coffee", "cafe"), ("drugstore", "pharmacy"),
    ("fountain", "drinking"), ("groceries", "food"), ("grocery", "food"), ("harbor", "harbour"), ("movies", "theatre"), ("overlook", "viewpoint"), ("restroom", "toilets"), ("supermarket", "food"), ("theater", "theatre"),
];

/// The words of a text, in small letters without accents.
pub fn words(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut word = String::new();
    for c in text.chars().chain([' ']) {
        if c == '\'' || c == '’' || c == '.' {
            continue;
        }
        if c.is_alphanumeric() {
            word.extend(fold(c).filter(|c| c.is_alphanumeric()));
        } else if !word.is_empty() {
            let mut n = word.len().min(LONGEST);
            while !word.is_char_boundary(n) {
                n -= 1;
            }
            word.truncate(n);
            out.push(core::mem::take(&mut word));
        }
    }
    out
}

/// A name and what there is to know about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub id: u32,
    pub kind: Kind,
    pub rank: u8,
    pub at: P,
    /// The town's record, and whether the thing is only near it.
    pub town: Option<u32>,
    pub near: bool,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub record: Record,
    pub town: String,
    /// A house number that was asked for, and whether that very house is known.
    pub number: Option<(u32, bool)>,
    /// Decimetres from where one is looking.
    pub far: u32,
}

#[derive(Debug, Default)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// Nothing had these letters: a letter was changed.
    pub guessed: bool,
    /// There was more than could be looked at.
    pub more: bool,
}

pub fn record(map: &mut Map, id: u32) -> Option<Record> {
    let mut s = Stream::new(map, RECORDS, id);
    let (kind, rank, bits) = (Kind::from(s.u8()?), s.u8()?, s.u8()?);
    let at = (s.i32()?, s.i32()?);
    let town = s.var()?.checked_sub(1);
    let name = s.text()?;
    Some(Record { id, kind, rank, at, town, near: bits & 1 == 1, name })
}

/// Only the name.
pub fn name_of(map: &mut Map, id: u32) -> String { record(map, id).map(|r| r.name).unwrap_or_default() }

/// Where house `number` is, and whether it is known or only guessed from its neighbours.
pub fn house(map: &mut Map, id: u32, number: u32) -> Option<(P, bool)> {
    let start = record(map, id)?;
    if start.kind != Kind::Street {
        return None;
    }
    let mut s = Stream::new(map, RECORDS, id);
    (0..11).try_for_each(|_| s.u8().map(drop))?;
    s.var()?;
    s.text()?;
    let count = s.var()?;
    let (mut n, mut at) = (0u32, start.at);
    let mut below: Option<(u32, P)> = None;
    for _ in 0..count {
        n = n.checked_add(s.var()?)?;
        at = (at.0.wrapping_add(s.zig()?.wrapping_shl(2)), at.1.wrapping_add(s.zig()?.wrapping_shl(2)));
        if n == number {
            return Some((at, true));
        }
        // Odd and even are on two sides of the street.
        if n % 2 != number % 2 {
            continue;
        }
        if n > number {
            return Some((below.map_or(at, |(m, p)| {
                let part = |a: i32, b: i32| a + ((b as i64 - a as i64) * (number - m) as i64 / (n - m) as i64) as i32;
                (part(p.0, at.0), part(p.1, at.1))
            }), false));
        }
        below = Some((n, at));
    }
    below.filter(|b| number - b.0 <= 40).map(|b| (b.1, false))
}

/// Go through the words from `from` on until `f` says stop. False if there were too many.
fn scan(map: &mut Map, from: &[u8], mut f: impl FnMut(&[u8], u32, &[u8]) -> bool) -> bool {
    let count = map.section_len(WORD_ROOT) / WORD_KEY as u32;
    if count == 0 {
        return true;
    }
    let mut key = [0u8; WORD_KEY];
    let n = from.len().min(WORD_KEY);
    key[..n].copy_from_slice(&from[..n]);
    // The last page that begins before the word.
    let (mut lo, mut hi) = (0, count);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        match map.get::<WORD_KEY>(WORD_ROOT, mid * WORD_KEY as u32) {
            Some(k) if k < key => lo = mid,
            _ => hi = mid,
        }
    }
    let mut page = alloc::vec![0u8; WORD_PAGE];
    for number in lo..count.min(lo + PAGES) {
        if map.read(WORDS, number * WORD_PAGE as u32, &mut page) < WORD_PAGE {
            return true;
        }
        let used = u16::from_le_bytes([page[0], page[1]]) as usize;
        let Some(data) = page.get(2..2 + used) else { return true };
        let mut t = Take::new(data);
        let mut word: Vec<u8> = Vec::new();
        while let (Some(same), Some(more)) = (t.u8(), t.u8()) {
            let Some(rest) = t.bytes(more as usize) else { return true };
            word.truncate(same as usize);
            word.extend(rest);
            let Some(n) = t.var() else { return true };
            let start = t.left;
            for _ in 0..n {
                if t.var().is_none() || t.bytes(3).is_none() {
                    return true;
                }
            }
            if word.as_slice() >= from && !f(&word, n, &start[..start.len() - t.left.len()]) {
                return true;
            }
        }
    }
    lo + PAGES >= count
}

/// Does `word` begin with `typed` but for one letter: a wrong one, a missing one,
/// one too many, or two in the wrong order?
pub fn nearly(typed: &[u8], word: &[u8]) -> bool {
    let i = typed.iter().zip(word).take_while(|(a, b)| a == b).count();
    if i == typed.len() {
        return true;
    }
    let (t, w) = (&typed[i..], &word[i..]);
    let begins = |w: Option<&[u8]>, t: Option<&[u8]>| matches!((w, t), (Some(w), Some(t)) if w.starts_with(t));
    begins(w.get(1..), t.get(1..)) || begins(Some(w), t.get(1..)) || begins(w.get(1..), Some(t)) || t.len() > 1 && w.len() > 1 && t[0] == w[1] && t[1] == w[0] && begins(w.get(2..), t.get(2..))
}

/// The words that are nearly `typed`.
fn guesses(map: &mut Map, typed: &str) -> Vec<String> {
    let t = typed.as_bytes();
    let mut out: Vec<String> = Vec::new();
    if t.len() < 3 || !typed.is_ascii() {
        return out;
    }
    let mut take = |w: &[u8]| {
        if let Ok(w) = core::str::from_utf8(w) {
            if out.len() < 12 && !out.iter().any(|o| w.starts_with(o.as_str())) {
                out.push(w.into());
            }
        }
    };
    // Most often the first two letters are right.
    scan(map, &t[..2], |w, _, _| {
        if nearly(t, w) {
            take(w);
        }
        w.starts_with(&t[..2])
    });
    // Else one of them is wrong, and the rest is right.
    let mut tries: Vec<Vec<u8>> = Vec::new();
    for i in 0..2 {
        let (a, b) = (&t[..i], &t[i..]);
        tries.push([a, &b[1..]].concat());
        for c in b'a'..=b'z' {
            tries.push([a, &[c], &b[1..]].concat());
            tries.push([a, &[c], b].concat());
        }
        tries.push([a, &[b[1], b[0]], &b[2..]].concat());
    }
    for v in tries {
        scan(map, &v, |w, _, _| {
            if w.starts_with(&v) {
                take(w);
            }
            false
        });
    }
    out
}

#[derive(Clone, Copy)]
struct Candidate {
    score: u32,
    id: u32,
}

/// Look for `text`, nearest to `near` first, at most `most`.
pub fn find(map: &mut Map, text: &str, near: P, most: usize, only: impl Fn(Kind) -> bool) -> Found {
    let mut out = Found::default();
    let mut typed = words(text);
    // "14 mill lane": a number in front of a name, or behind it.
    let mut number = None;
    if typed.len() > 1 {
        for i in [0, typed.len() - 1] {
            if number.is_none() {
                number = typed[i].parse::<u32>().ok().filter(|&n| n > 0 && n < 100_000);
                if number.is_some() {
                    typed.remove(i);
                }
            }
        }
    }
    if typed.is_empty() {
        return out;
    }
    // For each word typed, the beginnings it may stand for and how many names have them.
    let mut parts: Vec<(Vec<String>, u32)> = Vec::new();
    for t in &typed {
        let mut forms = alloc::vec![t.clone()];
        forms.extend(SAME.iter().filter(|s| t.len() > 2 && s.0.starts_with(t.as_str()) && !s.1.starts_with(t.as_str())).map(|s| s.1.into()));
        forms.dedup();
        let mut n: u32 = forms.iter().map(|f| count(map, f, &mut out.more)).sum();
        if n == 0 {
            forms = guesses(map, t);
            out.guessed |= !forms.is_empty();
            n = forms.iter().map(|f| count(map, f, &mut out.more)).sum();
        }
        if n == 0 {
            return Found::default();
        }
        parts.push((forms, n));
    }
    let lead = (0..parts.len()).min_by_key(|&i| parts[i].1).unwrap_or(0);
    let (forms, _) = parts.swap_remove(lead);
    let (min, max) = (map.header.min, map.header.max);
    // Good ones so far, the best first. More than asked, since the place in the
    // list is only a rough one.
    let keep = most * 2 + 8;
    let mut best: Vec<Candidate> = Vec::new();
    let mut left = CHECKS;
    let mut late: Vec<Candidate> = Vec::new();
    for form in &forms {
        let done = scan(map, form.as_bytes(), |word, _, postings| {
            if !word.starts_with(form.as_bytes()) {
                return false;
            }
            let mut t = Take::new(postings);
            let mut id = 0u32;
            while let (Some(d), Some(b)) = (t.var(), t.bytes(3)) {
                id = id.wrapping_add(d);
                let kind = Kind::from(b[0]);
                if !only(kind) || number.is_some() && kind != Kind::Street {
                    continue;
                }
                let place = |v: u8, lo: i32, hi: i32| lo + ((hi as i64 - lo as i64) * (2 * v as i64 + 1) / 512) as i32;
                let far = distance((place(b[1], min.0, max.0), place(b[2], min.1, max.1)), near);
                let c = Candidate { score: score(kind, word.len() == form.len(), far), id };
                if parts.is_empty() {
                    insert(&mut best, c, keep);
                } else if left > 0 {
                    left -= 1;
                    late.push(c);
                } else {
                    return false;
                }
            }
            true
        });
        out.more |= !done;
    }
    if !parts.is_empty() {
        out.more |= left == 0;
        // Every other word must be in the name too, or be what the thing is.
        late.sort_unstable_by_key(|c| (c.id, c.score));
        late.dedup_by_key(|c| c.id);
        for c in late {
            let Some(r) = record(map, c.id) else { continue };
            let mut have = words(&r.name);
            if r.kind != Kind::Street {
                have.extend(words(r.kind.word()));
            }
            if parts.iter().all(|(forms, _)| forms.iter().any(|f| have.iter().any(|h| h.starts_with(f.as_str())))) {
                // A town's name helps to choose, but isn't needed.
                insert(&mut best, c, keep);
            }
        }
    }
    let mut hits: Vec<(u32, Hit)> = Vec::new();
    for c in best {
        let Some(mut r) = record(map, c.id) else { continue };
        let mut found = None;
        if let Some(n) = number {
            let Some((at, sure)) = house(map, c.id, n) else { continue };
            r.at = at;
            found = Some((n, sure));
        }
        let far = distance(r.at, near);
        let exact = words(&r.name).iter().any(|w| typed.contains(w));
        let town = r.town.map(|t| name_of(map, t)).unwrap_or_default();
        hits.push((score(r.kind, exact, far), Hit { far: map.header.decimetres(near, r.at), town, number: found, record: r }));
    }
    hits.sort_by_key(|h| (h.0, h.1.record.id));
    out.more |= hits.len() > most;
    hits.truncate(most);
    out.hits = hits.into_iter().map(|h| h.1).collect();
    out
}

fn count(map: &mut Map, form: &str, more: &mut bool) -> u32 {
    let mut n = 0;
    let done = scan(map, form.as_bytes(), |w, k, _| {
        let hit = w.starts_with(form.as_bytes());
        n += if hit { k } else { 0 };
        hit
    });
    *more |= !done;
    n
}

fn insert(best: &mut Vec<Candidate>, c: Candidate, keep: usize) {
    if let Some(i) = best.iter().position(|b| b.id == c.id) {
        if best[i].score <= c.score {
            return;
        }
        best.remove(i);
    }
    let i = best.partition_point(|b| (b.score, b.id) <= (c.score, c.id));
    if i < keep {
        best.insert(i, c);
        best.truncate(keep);
    }
}

/// Smaller is better: towns before all else, then the nearest; a whole word is
/// worth a detour of a few hundred metres.
fn score(kind: Kind, exact: bool, far: i64) -> u32 {
    let town = match kind {
        Kind::City | Kind::Town | Kind::Village => 0,
        _ => 1 << 30,
    };
    town + (far.min(1 << 29) as u32) + if exact { 0 } else { 800 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_a_name() {
        assert_eq!(words("Saint Orlo's Harbour-Office"), ["saint", "orlos", "harbour", "office"]);
        assert_eq!(words("  Café № 9 "), ["cafe", "9"]);
        assert!(words("…").is_empty());
    }

    #[test]
    fn one_wrong_letter() {
        for t in ["lantern", "lantren", "lnatern", "lanern", "lantterm", "xantern", "antern", "lante"] {
            assert_eq!(nearly(t.as_bytes(), b"lantern"), t != "lantterm", "{t}");
        }
        assert!(nearly(b"lib", b"library") && !nearly(b"xyb", b"library"));
    }
}
