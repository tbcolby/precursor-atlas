//! For every point in a file on which sides of the frame it lies, in about two
//! bytes each: a large extract has tens of millions of points.

pub const WEST: u8 = 1;
pub const EAST: u8 = 2;
pub const NORTH: u8 = 4;
pub const SOUTH: u8 = 8;

const STEP: usize = 64;

#[derive(Default)]
pub struct Sides {
    /// Step to the next number and the sides, together a var.
    packed: Vec<u8>,
    /// Each 64th: the number before it and where it begins.
    marks: Vec<(i64, usize)>,
    n: usize,
    last: i64,
    /// Those out of order: rare, but allowed.
    others: Vec<(i64, u8)>,
    /// Where `get` stopped: the number, what comes after it, how many to the next mark.
    reader: (i64, usize, usize),
}

impl Sides {
    pub fn put(&mut self, id: i64, side: u8) {
        let step = id.wrapping_sub(self.last) as u64;
        if self.n > 0 && id <= self.last || step >= 1 << 59 {
            self.others.push((id, side));
            return;
        }
        if self.n % STEP == 0 {
            self.marks.push((self.last, self.packed.len()));
        }
        let mut v = step << 4 | side as u64;
        while v > 127 {
            self.packed.push(v as u8 | 128);
            v >>= 7;
        }
        self.packed.push(v as u8);
        self.last = id;
        self.n += 1;
    }

    /// After the last `put`.
    pub fn close(&mut self) { self.others.sort_unstable(); }

    pub fn len(&self) -> usize { self.n + self.others.len() }

    pub fn is_empty(&self) -> bool { self.len() == 0 }

    /// `None`: no such point.
    pub fn get(&mut self, id: i64) -> Option<u8> {
        // Neighbours on a way often have neighbouring numbers: go on from the last one.
        let found = if id > self.reader.0 { self.ahead(id) } else { None };
        found.or_else(|| {
            let i = self.marks.partition_point(|m| m.0 < id).saturating_sub(1);
            let (now, at) = *self.marks.get(i)?;
            self.reader = (now, at, STEP);
            self.ahead(id)
        }).or_else(|| self.others.binary_search_by_key(&id, |o| o.0).ok().map(|i| self.others[i].1))
    }

    fn ahead(&mut self, id: i64) -> Option<u8> {
        let (mut now, mut at, mut left) = self.reader;
        while left > 0 {
            let (mut v, mut shift) = (0u64, 0);
            loop {
                let b = *self.packed.get(at)?;
                at += 1;
                v |= ((b & 127) as u64) << shift;
                shift += 7;
                if b < 128 {
                    break;
                }
            }
            now = now.wrapping_add((v >> 4) as i64);
            left -= 1;
            if now >= id {
                // Only when it is the one asked for: else the reader would be past it.
                if now == id {
                    self.reader = (now, at, left);
                    return Some(v as u8 & 15);
                }
                return None;
            }
        }
        None
    }
}

#[test]
fn every_point_is_found_again() {
    let mut s = Sides::default();
    let mut ids: Vec<i64> = (0..5000).map(|i: i64| i * i * 7919 + i).collect();
    ids.extend([-5, -1, -900, 3, i64::MAX, i64::MIN]);
    ids.iter().enumerate().for_each(|(i, &id)| s.put(id, i as u8 & 15));
    s.close();
    ids.iter().enumerate().rev().chain(ids.iter().enumerate()).for_each(|(i, &id)| {
        assert_eq!(s.get(id), Some(i as u8 & 15), "{id}");
    });
    for no in [1, 2, 7921, -2, i64::MAX - 1] {
        assert_eq!(s.get(no), None, "{no}");
    }
    let mut below = Sides::default();
    [-10i64, -4, 0, 9].iter().for_each(|&i| below.put(i, 1));
    below.close();
    assert!([-10, -4, 0, 9].iter().all(|&i| below.get(i) == Some(1)));
}
