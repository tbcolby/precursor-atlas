//! The two letters of the map: a plain one for streets and small print, and an
//! engraver's roman for names of places. Both are drawn dot by dot in `fonts/`.

use crate::canvas::{Canvas, Rect};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

use crate::font_data::{PLAIN, ROMAN};

#[derive(Debug)]
pub struct Glyph {
    pub code: u32,
    pub width: u8,
    /// Row of the first line of dots.
    pub top: u8,
    pub rows: &'static [u16],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    Plain,
    Roman,
}

/// How a text looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    pub face: Face,
    pub bold: bool,
    /// Leaning, for water, as on engraved charts.
    pub slant: bool,
    /// Extra dots between letters.
    pub track: i32,
    /// Twice the size, with the steps smoothed.
    pub double: bool,
}

const fn style(face: Face) -> Style { Style { face, bold: false, slant: false, track: 0, double: false } }

pub const PLAIN_TEXT: Style = style(Face::Plain);
pub const BOLD: Style = Style { bold: true, ..style(Face::Plain) };
pub const SLANT: Style = Style { slant: true, track: 1, ..style(Face::Plain) };
pub const TITLE: Style = style(Face::Roman);
pub const WIDE: Style = Style { track: 2, ..style(Face::Roman) };
pub const HUGE: Style = Style { double: true, ..style(Face::Roman) };

/// Whether all letters are large. There is one screen, and one who reads it.
static BIG: AtomicBool = AtomicBool::new(false);

pub fn set_big(yes: bool) { BIG.store(yes, Relaxed); }
pub fn is_big() -> bool { BIG.load(Relaxed) }

/// `n` dots, or `big` if letters are large.
pub fn room(n: i32, big: i32) -> i32 { if is_big() { big } else { n } }

/// A letter with its accent, if it has one.
struct Shape {
    glyph: &'static Glyph,
    mark: Mark,
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    None,
    Grave,
    Acute,
    Hat,
    Tilde,
    Dots,
    Ring,
    Caron,
    Tail,
    Slash,
}

/// The plain letter under an accent. Search uses it too, so that "cafe" finds "café".
fn plain(c: char) -> (char, Mark) {
    const LETTERS: &str = "ÀAgÁAaÂAhÃAtÄAdÅAoÇCcÈEgÉEaÊEhËEdÌIgÍIaÎIhÏIdÑNtÒOgÓOaÔOhÕOtÖOdØOsÙUgÚUaÛUhÜUdÝYa\
        àagáaaâahãatäadåaoçccèegéeaêehëedìigíiaîihïidñntòogóoaôohõotöodøosùugúuaûuhüudýyaÿyd\
        ŠSvšsvŽZvžzvČCvčcvŘRvřrvĚEvěevŇNvňnvĆCaćcaŃNańnaŚSaśsaŹZaźzaŞScşscĄAcąacĘEcęecŁLsłls";
    if c.is_ascii() {
        return (c, Mark::None);
    }
    let mut it = LETTERS.chars();
    while let (Some(a), Some(b), Some(m)) = (it.next(), it.next(), it.next()) {
        if a == c {
            let mark = match m {
                'g' => Mark::Grave,
                'a' => Mark::Acute,
                'h' => Mark::Hat,
                't' => Mark::Tilde,
                'd' => Mark::Dots,
                'o' => Mark::Ring,
                'v' => Mark::Caron,
                'c' => Mark::Tail,
                _ => Mark::Slash,
            };
            return (b, mark);
        }
    }
    let other = match c {
        '’' | '‘' | '`' => '\'',
        '“' | '”' => '"',
        '–' | '—' | '−' => '-',
        '\u{a0}' => ' ',
        _ => c,
    };
    (other, Mark::None)
}

/// The letter without accent or capital, for comparing. `ß` and the like are two.
pub fn fold(c: char) -> impl Iterator<Item = char> {
    let (a, b) = match c {
        'ß' => ('s', Some('s')),
        'æ' | 'Æ' => ('a', Some('e')),
        'œ' | 'Œ' => ('o', Some('e')),
        'þ' | 'Þ' => ('t', Some('h')),
        'ð' | 'Ð' | 'đ' | 'Đ' => ('d', None),
        'ł' | 'Ł' => ('l', None),
        'ħ' | 'Ħ' => ('h', None),
        'ı' => ('i', None),
        _ => (plain(c).0, None),
    };
    a.to_lowercase().next().into_iter().chain(b)
}

/// Do we have this letter, with or without its accent?
pub fn knows(c: char) -> bool { [Some(plain(c).0), fold(c).next()].into_iter().flatten().any(|c| c == ' ' || PLAIN.binary_search_by_key(&(c as u32), |g| g.code).is_ok()) }

fn find(face: Face, c: char) -> Shape {
    let set: &'static [Glyph] = if face == Face::Plain { &PLAIN } else { &ROMAN };
    // The plain ones stand in a row.
    let first = set[0].code;
    if let Some(glyph) = (c as u32).checked_sub(first).and_then(|i| set.get(i as usize)).filter(|g| g.code == c as u32 && c.is_ascii()) {
        return Shape { glyph, mark: Mark::None };
    }
    let look = |c: char| set.binary_search_by_key(&(c as u32), |g| g.code).ok().map(|i| &set[i]);
    let (base, mark) = plain(c);
    if let Some(glyph) = look(base) {
        return Shape { glyph, mark };
    }
    let other = fold(c).next().and_then(look).or_else(|| look('?'));
    Shape { glyph: other.unwrap_or(&set[0]), mark: Mark::None }
}

/// The dots of an accent over (or under) a letter: `(row above the letter, bits)`.
fn accent(mark: Mark, w: i32) -> [(i32, u32); 2] {
    let c = (w - 1) / 2;
    let at = |bits: u32| if c > 0 { bits << (c - 1) } else { bits >> 1 };
    match mark {
        Mark::Grave => [(-3, at(0b001)), (-2, at(0b010))],
        Mark::Acute => [(-3, at(0b100)), (-2, at(0b010))],
        Mark::Hat => [(-3, at(0b010)), (-2, at(0b101))],
        Mark::Caron => [(-3, at(0b101)), (-2, at(0b010))],
        Mark::Tilde => [(-3, at(0b110)), (-2, at(0b011))],
        Mark::Dots => [(-2, at(0b101)), (-2, 0)],
        Mark::Ring => [(-3, at(0b010)), (-2, at(0b010))],
        _ => [(0, 0), (0, 0)],
    }
}

impl Style {
    /// What it is with large letters: small print grows to the size of a title, and
    /// titles are made bold.
    fn now(&self) -> Self {
        match self.face {
            _ if self.double || !is_big() => *self,
            Face::Plain => Self { face: Face::Roman, track: 0, ..*self },
            Face::Roman => Self { bold: true, ..*self },
        }
    }

    const fn base(&self) -> i32 {
        match self.face {
            Face::Plain => 8,
            Face::Roman => 11,
        }
    }

    const fn zoom(&self) -> i32 { if self.double { 2 } else { 1 } }

    /// From the top of a tall letter to the line it stands on.
    pub fn rise(&self) -> i32 {
        let me = self.now();
        (me.base() + 1) * me.zoom()
    }

    /// Height of a capital.
    pub fn capital(&self) -> i32 {
        let me = self.now();
        me.base() * me.zoom()
    }

    /// Top of a tall letter to bottom of a `g`.
    pub fn height(&self) -> i32 {
        let me = self.now();
        me.zoom() * if me.face == Face::Plain { 11 } else { 15 }
    }

    /// From one letter to the next.
    pub fn advance(&self, c: char) -> i32 {
        let me = self.now();
        let plain = me.face == Face::Plain;
        let gap = plain as i32 + me.track + me.bold as i32;
        let w = if c == ' ' || c == '\u{a0}' {
            if plain { 3 } else { 5 }
        } else {
            find(me.face, c).glyph.width as i32 + !plain as i32
        };
        (w + gap) * me.zoom()
    }

    pub fn width(&self, text: &str) -> i32 { text.chars().map(|c| self.advance(c)).sum::<i32>() - (1 + self.now().track) * self.zoom() }

    /// As much of `text` as fits in `room` dots, with dots at the end if it was cut.
    pub fn fit<'a>(&self, text: &'a str, room: i32) -> alloc::borrow::Cow<'a, str> {
        if self.width(text) <= room {
            return text.into();
        }
        let dots = 3 * self.advance('.');
        let (mut w, mut end) = (0, 0);
        for (i, c) in text.char_indices() {
            w += self.advance(c);
            if w + dots > room {
                break;
            }
            end = i + c.len_utf8();
        }
        let mut s = alloc::string::String::from(text[..end].trim_end());
        s.push_str("...");
        s.into()
    }

    /// The dots of a letter, row by row: `f(row, bits)`.
    fn dots(&self, c: char, mut f: impl FnMut(i32, u32)) {
        let me = self.now();
        if c == ' ' || c == '\u{a0}' {
            return;
        }
        let Shape { glyph, mark } = find(me.face, c);
        let mut lean = |row: i32, bits: u32| {
            let bits = if me.bold { bits | bits << 1 } else { bits };
            f(row, if me.slant { bits << ((me.base() + 2 - row) / 3).max(0) } else { bits });
        };
        let top = glyph.top as i32;
        for (i, &r) in glyph.rows.iter().enumerate() {
            let row = top + i as i32;
            // An accent takes the place of the dot of an i.
            if mark != Mark::None && mark != Mark::Tail && glyph.code == 'i' as u32 && row < me.base() - 6 {
                continue;
            }
            let mut bits = r as u32;
            if mark == Mark::Slash && glyph.rows.len() > 2 {
                bits |= 1 << ((glyph.rows.len() - 1 - i) * (glyph.width as usize - 1) / (glyph.rows.len() - 1));
            }
            lean(row, bits);
        }
        let w = glyph.width as i32;
        if mark == Mark::Tail {
            lean(me.base() + 1, 1 << (w / 2));
            lean(me.base() + 2, 3 << (w / 2 - 1).max(0));
        } else {
            let high = if glyph.code == 'i' as u32 { me.base() - if me.face == Face::Plain { 5 } else { 7 } } else { top };
            for (dy, bits) in accent(mark, w) {
                if bits != 0 {
                    lean(high + dy, bits);
                }
            }
        }
    }

    /// The box around the ink of a text whose top left is at `x, y`.
    pub fn ink(&self, x: i32, y: i32, text: &str) -> Rect {
        let mut all = Rect::new(i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        let (mut at, k) = (x, self.zoom());
        for ch in text.chars() {
            self.dots(ch, |row, bits| {
                if bits != 0 {
                    all.x0 = all.x0.min(at + bits.trailing_zeros() as i32 * k);
                    all.x1 = all.x1.max(at + (32 - bits.leading_zeros() as i32) * k - 1);
                    all.y0 = all.y0.min(y + row * k);
                    all.y1 = all.y1.max(y + (row + 1) * k - 1);
                }
            });
            at += self.advance(ch);
        }
        if all.x1 < all.x0 { Rect::new(x, y, x, y) } else { all }
    }

    /// One letter with its top left at `x, y`.
    pub fn letter(&self, c: &mut Canvas, x: i32, y: i32, ch: char, on: bool) {
        if !self.double {
            return self.dots(ch, |row, bits| c.put_bits(x, y + row, bits, on));
        }
        // Twice the size: a corner is filled where two neighbours agree and the
        // other two don't, which turns steps into slopes.
        let mut rows = [0u32; 24];
        self.dots(ch, |row, bits| {
            if (0..20).contains(&row) {
                rows[row as usize + 2] |= bits << 1;
            }
        });
        let at = |x: i32, y: i32| rows[y as usize] >> x & 1 == 1;
        for r in 1..23 {
            for i in 1..30 {
                let (p, up, down, left, right) = (at(i, r), at(i, r - 1), at(i, r + 1), at(i - 1, r), at(i + 1, r));
                let pick = |a: bool, b: bool, other: bool| if a == b && other { a } else { p };
                let odd = left != right && up != down;
                let (dx, dy) = (x + (i - 1) * 2, y + (r - 2) * 2);
                for (k, v) in [pick(left, up, odd), pick(right, up, odd), pick(left, down, odd), pick(right, down, odd)].into_iter().enumerate() {
                    if v {
                        c.dot(dx + k as i32 % 2, dy + k as i32 / 2, on);
                    }
                }
            }
        }
    }

    /// The letter turned to be read upwards, `x, y` where its foot begins: letters
    /// go up the page and their tops point left. `x` is the column of the baseline.
    pub fn letter_up(&self, c: &mut Canvas, x: i32, y: i32, ch: char, on: bool) {
        let base = self.now().base();
        self.dots(ch, |row, bits| {
            for i in 0..32 {
                if bits >> i & 1 == 1 {
                    c.dot(x + row - base, y - i, on);
                }
            }
        });
    }

    /// Clear a rim one dot wide around where a letter will be.
    pub fn halo(&self, c: &mut Canvas, x: i32, y: i32, ch: char) {
        self.dots(ch, |row, bits| {
            for dy in -1..=1 {
                c.put_bits(x - 1, y + row + dy, bits | bits << 1 | bits << 2, false);
            }
        });
    }

    pub fn halo_up(&self, c: &mut Canvas, x: i32, y: i32, ch: char) {
        let base = self.now().base();
        self.dots(ch, |row, bits| {
            let x = x + row - base;
            for i in 0..32 {
                if bits >> i & 1 == 1 {
                    c.fill(Rect::new(x - 1, y - i - 1, x + 1, y - i + 1), false);
                }
            }
        });
    }

    /// A line of text, its top left at `x, y`. Returns where it ended.
    pub fn text(&self, c: &mut Canvas, x: i32, y: i32, text: &str) -> i32 {
        if let Some(all) = &mut c.texts {
            all.push((self.ink(x, y, text), text.into()));
        }
        let mut at = x;
        for ch in text.chars() {
            self.letter(c, at, y, ch, true);
            at += self.advance(ch);
        }
        at
    }

    /// Light letters, for a dark ground.
    pub fn text_light(&self, c: &mut Canvas, x: i32, y: i32, text: &str) {
        let mut at = x;
        for ch in text.chars() {
            self.letter(c, at, y, ch, false);
            at += self.advance(ch);
        }
    }

    pub fn text_right(&self, c: &mut Canvas, x: i32, y: i32, text: &str) { self.text(c, x - self.width(text), y, text); }

    pub fn text_centre(&self, c: &mut Canvas, x: i32, y: i32, text: &str) { self.text(c, x - self.width(text) / 2, y, text); }

    /// Text over a picture, with a light rim.
    pub fn text_over(&self, c: &mut Canvas, x: i32, y: i32, text: &str) {
        let mut at = x;
        for ch in text.chars() {
            self.halo(c, at, y, ch);
            at += self.advance(ch);
        }
        self.text(c, x, y, text);
    }

    /// Text in lines of at most `room` dots. Returns the `y` below the last one.
    pub fn wrap(&self, c: &mut Canvas, x: i32, y: i32, room: i32, most: usize, text: &str) -> i32 {
        let mut y = y;
        for line in self.lines(text, room, most) {
            self.text(c, x, y, &line);
            y += self.height() + 2;
        }
        y
    }

    /// `text` cut into lines of at most `room` dots, `most` of them.
    pub fn lines(&self, text: &str, room: i32, most: usize) -> alloc::vec::Vec<alloc::string::String> {
        let mut out: alloc::vec::Vec<alloc::string::String> = alloc::vec::Vec::new();
        let mut line = alloc::string::String::new();
        for word in text.split(' ') {
            let mut longer = line.clone();
            if !line.is_empty() {
                longer.push(' ');
            }
            longer.push_str(word);
            if self.width(&longer) <= room || line.is_empty() {
                line = longer;
            } else {
                out.push(core::mem::take(&mut line));
                line.push_str(word);
            }
        }
        out.push(line);
        if out.len() > most && most > 0 {
            let rest = out[most - 1..].join(" ");
            out.truncate(most - 1);
            out.push(rest);
        }
        for l in out.iter_mut() {
            if self.width(l) > room {
                *l = self.fit(l, room).into_owned();
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_a_letter_and_letters_stay_in_their_box() {
        for face in [Face::Plain, Face::Roman] {
            for c in ('a'..='z').chain('A'..='Z').chain('0'..='9') {
                assert_eq!(find(face, c).glyph.code, c as u32, "{c}");
            }
        }
        // Said on every map made from OpenStreetMap.
        assert_eq!(find(Face::Plain, '©').glyph.code, '©' as u32);
        for c in ' '..='~' {
            assert!(c == ' ' || matches!(c, '^' | '`' | '{' | '|' | '}' | '~') || find(Face::Plain, c).glyph.code == c as u32, "{c}");
        }
        for g in PLAIN.iter() {
            assert!(g.top as usize + g.rows.len() <= 11);
        }
        for g in ROMAN.iter() {
            assert!(g.top as usize + g.rows.len() <= 15);
        }
    }

    #[test]
    fn accents_fold_away() {
        let f = |s: &str| s.chars().flat_map(fold).collect::<alloc::string::String>();
        assert_eq!(f("Café Ærø Straße Łódź"), "cafe aero strasse lodz");
        // Each accented letter goes with its own plain one.
        assert_eq!(f("ÀÁÂÃÄÅÇÈÉÊËÌÍÎÏÑÒÓÔÕÖØÙÚÛÜÝŠŽČŘĚŇĆŃŚŹŞĄĘŁ"), "aaaaaaceeeeiiiinoooooouuuuyszcrencnszsael");
        assert_eq!(f("àáâãäåçèéêëìíîïñòóôõöøùúûüýÿšžčřěňćńśźşąęł"), "aaaaaaceeeeiiiinoooooouuuuyyszcrencnszsael");
    }

    #[test]
    fn text_is_cut_to_fit() {
        for room in 20..200 {
            let s = PLAIN_TEXT.fit("Saint Orlo's Harbour Office", room);
            assert!(PLAIN_TEXT.width(&s) <= room, "{room} {s}");
            for l in TITLE.lines("Saint Orlo's Harbour Office and a longword", room, 3) {
                assert!(TITLE.width(&l) <= room, "{room} {l}");
            }
        }
    }
}
