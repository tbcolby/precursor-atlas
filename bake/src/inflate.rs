//! Unpacks zlib (RFC 1950 and 1951). Written for files from strangers: the result
//! is never longer than was promised, and anything odd is an error.

/// Codes up to this long are looked up in one step.
const QUICK: u32 = 10;
const ODD: &str = "a packed part is damaged";

struct Bits<'a> {
    from: &'a [u8],
    at: usize,
    held: u64,
    n: u32,
}

impl Bits<'_> {
    /// At least 32 bits ready, or noughts after the end.
    fn fill(&mut self) {
        while self.n <= 56 {
            // Past the end nought bytes come in, counted, so that `over` can tell.
            self.held |= (self.from.get(self.at).copied().unwrap_or(0) as u64) << self.n;
            self.at += 1;
            self.n += 8;
        }
    }

    fn take(&mut self, n: u32) -> u32 {
        if self.n < n {
            self.fill();
        }
        let v = self.held & ((1 << n) - 1);
        self.held >>= n;
        self.n -= n;
        v as u32
    }

    /// Were more bits taken than there are?
    fn over(&self) -> bool { self.at - (self.n / 8) as usize > self.from.len() }
}

/// A Huffman code: a table for short codes and counting for the long ones.
struct Code {
    quick: Vec<u16>,
    count: [u16; 16],
    signs: Vec<u16>,
}

impl Code {
    fn new(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut count = [0u16; 16];
        lengths.iter().for_each(|&l| count[l as usize] += 1);
        count[0] = 0;
        let mut left = 1i32;
        for c in &count[1..] {
            left = (left << 1) - *c as i32;
            if left < 0 {
                return Err(ODD);
            }
        }
        let mut start = [0u16; 16];
        for l in 1..15 {
            start[l + 1] = start[l] + count[l];
        }
        let mut signs = vec![0u16; lengths.len()];
        let mut quick = vec![0u16; 1 << QUICK];
        let mut next = [0u32; 16];
        for l in 1..15 {
            next[l + 1] = (next[l] + count[l] as u32) << 1;
        }
        for (s, &l) in lengths.iter().enumerate().filter(|l| *l.1 > 0) {
            signs[start[l as usize] as usize] = s as u16;
            start[l as usize] += 1;
            let code = next[l as usize];
            next[l as usize] += 1;
            if l as u32 <= QUICK {
                let first = code.reverse_bits() >> (32 - l as u32);
                for i in (first..1 << QUICK).step_by(1 << l) {
                    quick[i as usize] = (s as u16) << 4 | l as u16;
                }
            }
        }
        Ok(Self { quick, count, signs })
    }

    fn sign(&self, b: &mut Bits) -> Result<u32, &'static str> {
        if b.n < 15 {
            b.fill();
        }
        let q = self.quick[(b.held & ((1 << QUICK) - 1)) as usize];
        if q > 0 {
            b.held >>= q & 15;
            b.n -= (q & 15) as u32;
            return Ok((q >> 4) as u32);
        }
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for l in 1..16 {
            code |= (b.held & 1) as i32;
            b.held >>= 1;
            b.n -= 1;
            let c = self.count[l] as i32;
            if code - c < first {
                return Ok(self.signs[(index + code - first) as usize] as u32);
            }
            index += c;
            first = (first + c) << 1;
            code <<= 1;
        }
        Err(ODD)
    }
}

const LENGTH: [(u16, u8); 29] = {
    let mut t = [(0, 0); 29];
    let (mut i, mut base) = (0, 3);
    while i < 28 {
        let more = if i < 8 { 0 } else { i / 4 - 1 };
        t[i] = (base, more as u8);
        base += 1 << more;
        i += 1;
    }
    t[28] = (258, 0);
    t
};

const BACK: [(u16, u8); 30] = {
    let mut t = [(0, 0); 30];
    let (mut i, mut base) = (0, 1u32);
    while i < 30 {
        let more = if i < 4 { 0 } else { i / 2 - 1 };
        t[i] = (base as u16, more as u8);
        base += 1 << more;
        i += 1;
    }
    t
};

/// Unpack `from` into exactly `size` bytes.
pub fn zlib(from: &[u8], size: usize) -> Result<Vec<u8>, &'static str> {
    let Some((head, rest)) = from.split_at_checked(2) else { return Err(ODD) };
    if head[0] & 15 != 8 || head[1] & 32 != 0 || (head[0] as u32 * 256 + head[1] as u32) % 31 != 0 {
        return Err(ODD);
    }
    let (out, mut b) = unpack(rest, size)?;
    b.take(b.n % 8);
    let sum = (0..4).fold(0, |s, _| s << 8 | b.take(8));
    if out.len() != size || b.over() || sum != adler(&out) {
        return Err(ODD);
    }
    Ok(out)
}

/// The same as it is in zip files: nothing before it, and no checksum after it.
pub fn raw(from: &[u8], size: usize) -> Result<Vec<u8>, &'static str> { unpack(from, size).map(|u| u.0).and_then(|o| if o.len() == size { Ok(o) } else { Err(ODD) }) }

fn unpack(rest: &[u8], size: usize) -> Result<(Vec<u8>, Bits<'_>), &'static str> {
    // No packing makes things more than 1032 times smaller.
    if size / 1032 > rest.len() {
        return Err(ODD);
    }
    let mut b = Bits { from: rest, at: 0, held: 0, n: 0 };
    let mut out = Vec::with_capacity(size);
    loop {
        let last = b.take(1) == 1;
        match b.take(2) {
            0 => {
                b.take(b.n % 8);
                let (n, not) = (b.take(16), b.take(16));
                let at = b.at - (b.n / 8) as usize;
                if n != !not & 0xFFFF {
                    return Err(ODD);
                }
                let piece = rest.get(at..at + n as usize).ok_or(ODD)?;
                if out.len() + piece.len() > size {
                    return Err(ODD);
                }
                out.extend_from_slice(piece);
                (b.at, b.held, b.n) = (at + n as usize, 0, 0);
            }
            1 => {
                let mut l = [8u8; 288];
                l[144..256].fill(9);
                l[256..280].fill(7);
                shapes(&mut b, &Code::new(&l)?, &Code::new(&[5; 30])?, &mut out, size)?;
            }
            2 => {
                let (lits, backs, n) = (b.take(5) as usize + 257, b.take(5) as usize + 1, b.take(4) as usize + 4);
                if lits > 286 || backs > 30 {
                    return Err(ODD);
                }
                let mut l = [0u8; 19];
                for i in [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15].into_iter().take(n) {
                    l[i] = b.take(3) as u8;
                }
                let code = Code::new(&l)?;
                let mut l = [0u8; 320];
                let mut i = 0;
                while i < lits + backs {
                    let (what, times) = match code.sign(&mut b)? {
                        s @ 0..=15 => (s as u8, 1),
                        16 if i > 0 => (l[i - 1], 3 + b.take(2)),
                        17 => (0, 3 + b.take(3)),
                        18 => (0, 11 + b.take(7)),
                        _ => return Err(ODD),
                    };
                    let end = i + times as usize;
                    if end > lits + backs {
                        return Err(ODD);
                    }
                    l[i..end].fill(what);
                    i = end;
                }
                shapes(&mut b, &Code::new(&l[..lits])?, &Code::new(&l[lits..lits + backs])?, &mut out, size)?;
            }
            _ => return Err(ODD),
        }
        if b.over() {
            return Err(ODD);
        }
        if last {
            break;
        }
    }
    Ok((out, b))
}

fn shapes(b: &mut Bits, signs: &Code, backs: &Code, out: &mut Vec<u8>, size: usize) -> Result<(), &'static str> {
    loop {
        match signs.sign(b)? {
            s @ 0..=255 if out.len() < size => out.push(s as u8),
            256 => return Ok(()),
            s @ 257..=285 => {
                let (base, more) = LENGTH[s as usize - 257];
                let n = base as usize + b.take(more as u32) as usize;
                let (base, more) = *BACK.get(backs.sign(b)? as usize).ok_or(ODD)?;
                let back = base as usize + b.take(more as u32) as usize;
                if back > out.len() || out.len() + n > size {
                    return Err(ODD);
                }
                let at = out.len() - back;
                if back >= n {
                    out.extend_from_within(at..at + n);
                } else {
                    (at..at + n).for_each(|i| out.push(out[i]));
                }
            }
            _ => return Err(ODD),
        }
        // Noughts after the end could go on for ever.
        if b.over() {
            return Err(ODD);
        }
    }
}

fn adler(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for c in bytes.chunks(5552) {
        c.iter().for_each(|&x| {
            a += x as u32;
            b += a;
        });
        (a, b) = (a % 65521, b % 65521);
    }
    b << 16 | a
}
