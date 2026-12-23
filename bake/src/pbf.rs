//! Reads OpenStreetMap's packed files, the kind that end in `.osm.pbf`
//! (<https://wiki.openstreetmap.org/wiki/PBF_Format>), block by block.

use crate::feed::*;
use crate::inflate::zlib;

const HEAD: usize = 64 * 1024;
const BLOB: usize = 32 * 1024 * 1024;
const ODD: &str = "a part of this file is damaged";
const NANO: f64 = 1e-9;

type Got<T> = Result<T, String>;

fn odd<T>() -> Got<T> { Err(ODD.into()) }

fn var(b: &mut &[u8]) -> Got<u64> {
    let mut v = 0u64;
    for i in 0..10 {
        let Some((&x, rest)) = b.split_first() else { return odd() };
        *b = rest;
        v |= ((x & 127) as u64) << (7 * i);
        if x < 128 {
            return Ok(v);
        }
    }
    odd()
}

fn zig(v: u64) -> i64 { (v >> 1) as i64 ^ -((v & 1) as i64) }

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

impl<'a> Value<'a> {
    fn bytes(&self) -> Got<&'a [u8]> {
        match self {
            Self::Bytes(b) => Ok(b),
            _ => odd(),
        }
    }

    fn number(&self) -> Got<u64> {
        match self {
            Self::Number(n) => Ok(*n),
            _ => odd(),
        }
    }

    /// Many numbers, whether written together or one at a time.
    fn numbers(&self, mut f: impl FnMut(u64) -> Got<()>) -> Got<()> {
        match self {
            Self::Number(n) => f(*n),
            Self::Bytes(mut b) => {
                while !b.is_empty() {
                    f(var(&mut b)?)?;
                }
                Ok(())
            }
        }
    }
}

fn part<'a>(b: &mut &'a [u8], n: u64) -> Got<&'a [u8]> {
    let (a, rest) = usize::try_from(n).ok().and_then(|n| b.split_at_checked(n)).ok_or(ODD)?;
    *b = rest;
    Ok(a)
}

/// The fields of a message.
fn fields<'a>(mut b: &'a [u8], mut f: impl FnMut(u64, Value<'a>) -> Got<()>) -> Got<()> {
    while !b.is_empty() {
        let k = var(&mut b)?;
        match k & 7 {
            0 => f(k >> 3, Value::Number(var(&mut b)?))?,
            1 => drop(part(&mut b, 8)?),
            2 => {
                let n = var(&mut b)?;
                f(k >> 3, Value::Bytes(part(&mut b, n)?))?;
            }
            5 => drop(part(&mut b, 4)?),
            _ => return odd(),
        }
    }
    Ok(())
}

/// Does it begin like one?
pub fn is_pbf(b: &[u8]) -> bool { b.len() > 15 && b[..2] == [0, 0] && b[4] == 0x0A && b[5] == 9 && &b[6..15] == b"OSMHeader" }

struct Blob {
    at: u64,
    size: usize,
    /// What is in it, once that is known.
    has: Option<Want>,
}

pub struct Pbf<'a> {
    from: &'a mut dyn Bytes,
    blobs: Vec<Blob>,
    bounds: Option<Bounds>,
    /// How much more may be unpacked, so that a small file can't become a huge one.
    left: u64,
}

impl<'a> Pbf<'a> {
    /// Finds the blocks and reads the first, which says what one has to know to read the rest.
    pub fn open(from: &'a mut dyn Bytes) -> Got<Self> {
        let size = from.size();
        let (mut at, mut blobs, mut first) = (0, Vec::new(), None);
        while at < size {
            let mut n = [0; 4];
            from.read(at, &mut n)?;
            let n = u32::from_be_bytes(n) as usize;
            if n > HEAD {
                return odd();
            }
            let mut head = vec![0; n];
            from.read(at + 4, &mut head)?;
            let (mut kind, mut long) = (&b""[..], 0);
            fields(&head, |k, v| {
                match k {
                    1 => kind = v.bytes()?,
                    3 => long = v.number()?,
                    _ => {}
                }
                Ok(())
            })?;
            at += 4 + n as u64;
            if long > BLOB as u64 {
                return odd();
            }
            if long > size - at {
                return Err("the file ends too early. Was the download finished?".into());
            }
            let blob = Blob { at, size: long as usize, has: None };
            match (kind, &first) {
                (b"OSMHeader", None) => first = Some(blob),
                (b"OSMData", Some(_)) => blobs.push(blob),
                (_, None) => return Err("this isn't an OpenStreetMap file".into()),
                // Something added since: the paper says to pass over it.
                _ => {}
            }
            at += long;
        }
        let Some(first) = first else { return Err("there is nothing in this file".into()) };
        let left = size.saturating_mul(60) + BLOB as u64;
        let mut me = Self { from, blobs, bounds: None, left };
        let head = me.unpack(first.at, first.size)?;
        let mut bounds = None;
        fields(&head, |k, v| {
            match k {
                1 => {
                    let mut b = [None; 4];
                    // Written west, east, north, south.
                    fields(v.bytes()?, |k, v| {
                        if let Some(b) = [0, 2, 3, 1].get((k as usize).wrapping_sub(1)).and_then(|&i| b.get_mut(i)) {
                            *b = Some(zig(v.number()?) as f64 * NANO);
                        }
                        Ok(())
                    })?;
                    if let [Some(w), Some(s), Some(e), Some(n)] = b {
                        bounds = Some([w, s, e, n]);
                    }
                }
                4 => match v.bytes()? {
                    b"OsmSchema-V0.6" | b"DenseNodes" => {}
                    b"HistoricalInformation" => return Err("this file holds the whole history of the map. Take a normal extract instead".into()),
                    other => return Err(format!("this file needs a reader that knows {}, and this one doesn't", String::from_utf8_lossy(&other[..other.len().min(60)]))),
                },
                _ => {}
            }
            Ok(())
        })?;
        me.bounds = bounds;
        Ok(me)
    }

    fn unpack(&mut self, at: u64, size: usize) -> Got<Vec<u8>> {
        let mut b = vec![0; size];
        self.from.read(at, &mut b)?;
        let (mut raw, mut packed, mut long) = (None, None, None);
        fields(&b, |k, v| {
            match k {
                1 => raw = Some(v.bytes()?),
                2 => long = Some(v.number()?),
                3 => packed = Some(v.bytes()?),
                4..=7 => {
                    let how = ["LZMA", "bzip2", "LZ4", "Zstandard"][k as usize - 4];
                    return Err(format!("this file is packed with {how}, which can't be read here. This turns it into one that can: osmium cat -f pbf,pbf_compression=zlib -o new.osm.pbf old.osm.pbf"));
                }
                _ => {}
            }
            Ok(())
        })?;
        let out = match (raw, packed, long) {
            (Some(r), ..) => r.to_vec(),
            (_, Some(p), Some(n)) if n <= BLOB as u64 && n <= self.left => zlib(p, n as usize)?,
            _ => return odd(),
        };
        Ok(out)
    }

    /// How many blocks there are.
    pub fn len(&self) -> usize { self.blobs.len() }

    /// One block as it was before packing.
    pub fn block(&mut self, i: usize) -> Got<Vec<u8>> {
        let (at, size) = self.blobs.get(i).map(|b| (b.at, b.size)).ok_or(ODD)?;
        self.unpack(at, size)
    }

    pub fn is_empty(&self) -> bool { self.blobs.is_empty() }
}

impl Feed for Pbf<'_> {
    fn pass(&mut self, want: Want, each: &mut dyn FnMut(Item) -> Got<()>) -> Got<()> {
        if let Some(b) = self.bounds {
            each(Item::Bounds(b))?;
        }
        for i in 0..self.blobs.len() {
            let Blob { at, size, has } = self.blobs[i];
            if has.is_some_and(|h| !(h.nodes && want.nodes || h.ways && want.ways || h.relations && want.relations)) {
                continue;
            }
            let b = self.unpack(at, size)?;
            if has.is_none() {
                match self.left.checked_sub(b.len() as u64) {
                    Some(l) => self.left = l,
                    None => return Err("this file unpacks to far more than a map would".into()),
                }
            }
            self.blobs[i].has = Some(block(&b, want, each)?);
        }
        Ok(())
    }
}

struct Block<'a> {
    texts: Vec<&'a [u8]>,
    /// For each text the key it is, if we ask about it.
    keys: Vec<Option<&'static str>>,
    grain: i64,
    east: i64,
    north: i64,
}

impl Block<'_> {
    fn degrees(&self, off: i64, v: i64) -> f64 { off.wrapping_add(v.wrapping_mul(self.grain)) as f64 * NANO }

    fn text(&self, i: u64) -> Got<String> {
        let t = usize::try_from(i).ok().and_then(|i| self.texts.get(i)).ok_or(ODD)?;
        Ok(String::from_utf8_lossy(t).into_owned())
    }

    fn put(&self, tags: &mut Tags, k: u64, v: u64) -> Got<()> {
        match usize::try_from(k).ok().and_then(|k| self.keys.get(k)) {
            None => odd(),
            Some(None) => Ok(()),
            Some(Some(k)) => {
                tags.put(k, self.text(v)?);
                Ok(())
            }
        }
    }

    fn tags(&self, keys: &[u64], values: &[u64]) -> Got<Tags> {
        let mut t = Tags::default();
        if keys.len() != values.len() {
            return odd();
        }
        keys.iter().zip(values).try_for_each(|(&k, &v)| self.put(&mut t, k, v))?;
        Ok(t)
    }
}

/// One block. Gives back which sorts are in it.
fn block(b: &[u8], want: Want, each: &mut dyn FnMut(Item) -> Got<()>) -> Got<Want> {
    let mut has = Want { nodes: false, ways: false, relations: false };
    let mut me = Block { texts: Vec::new(), keys: Vec::new(), grain: 100, east: 0, north: 0 };
    let mut groups = Vec::new();
    fields(b, |k, v| {
        match k {
            1 => fields(v.bytes()?, |k, v| {
                if k == 1 {
                    let t = v.bytes()?;
                    me.texts.push(t);
                    me.keys.push(std::str::from_utf8(t).ok().and_then(key));
                }
                Ok(())
            })?,
            2 => groups.push(v.bytes()?),
            17 => me.grain = v.number()? as i32 as i64,
            19 => me.north = v.number()? as i64,
            20 => me.east = v.number()? as i64,
            _ => {}
        }
        Ok(())
    })?;
    for g in groups {
        fields(g, |k, v| {
            match k {
                1 | 2 => has.nodes = true,
                3 => has.ways = true,
                4 => has.relations = true,
                _ => {}
            }
            match k {
                1 if want.nodes => node(&me, v.bytes()?, each),
                2 if want.nodes => dense(&me, v.bytes()?, each),
                3 if want.ways => way(&me, v.bytes()?, each),
                4 if want.relations => relation(&me, v.bytes()?, each),
                _ => Ok(()),
            }
        })?;
    }
    Ok(has)
}

fn all(v: Value) -> Got<Vec<u64>> {
    let mut out = Vec::new();
    v.numbers(|n| {
        out.push(n);
        Ok(())
    })?;
    Ok(out)
}

fn node(me: &Block, b: &[u8], each: &mut dyn FnMut(Item) -> Got<()>) -> Got<()> {
    let (mut id, mut lat, mut lon, mut keys, mut values) = (None, None, None, Vec::new(), Vec::new());
    fields(b, |k, v| {
        match k {
            1 => id = Some(zig(v.number()?)),
            2 => keys.extend(all(v)?),
            3 => values.extend(all(v)?),
            8 => lat = Some(zig(v.number()?)),
            9 => lon = Some(zig(v.number()?)),
            _ => {}
        }
        Ok(())
    })?;
    let (Some(id), Some(lat), Some(lon)) = (id, lat, lon) else { return odd() };
    each(Item::Node { id, lon: me.degrees(me.east, lon), lat: me.degrees(me.north, lat), tags: me.tags(&keys, &values)? })
}

/// Many nodes, each written as the difference to the one before.
fn dense(me: &Block, b: &[u8], each: &mut dyn FnMut(Item) -> Got<()>) -> Got<()> {
    let (mut ids, mut lats, mut lons, mut words) = (&b""[..], &b""[..], &b""[..], &b""[..]);
    fields(b, |k, v| {
        match k {
            1 => ids = v.bytes()?,
            8 => lats = v.bytes()?,
            9 => lons = v.bytes()?,
            10 => words = v.bytes()?,
            _ => {}
        }
        Ok(())
    })?;
    let (mut id, mut lat, mut lon) = (0i64, 0i64, 0i64);
    while !ids.is_empty() {
        id = id.wrapping_add(zig(var(&mut ids)?));
        lat = lat.wrapping_add(zig(var(&mut lats)?));
        lon = lon.wrapping_add(zig(var(&mut lons)?));
        let mut tags = Tags::default();
        // Key, value, key, value, nought. Nothing at all if no node here has any.
        while !words.is_empty() {
            let k = var(&mut words)?;
            if k == 0 {
                break;
            }
            me.put(&mut tags, k, var(&mut words)?)?;
        }
        each(Item::Node { id, lon: me.degrees(me.east, lon), lat: me.degrees(me.north, lat), tags })?;
    }
    Ok(())
}

fn way(me: &Block, b: &[u8], each: &mut dyn FnMut(Item) -> Got<()>) -> Got<()> {
    let (mut id, mut keys, mut values, mut nodes) = (None, Vec::new(), Vec::new(), Vec::new());
    let mut last = 0i64;
    fields(b, |k, v| {
        match k {
            1 => id = Some(v.number()? as i64),
            2 => keys.extend(all(v)?),
            3 => values.extend(all(v)?),
            8 => v.numbers(|n| {
                last = last.wrapping_add(zig(n));
                if nodes.last() != Some(&last) {
                    nodes.push(last);
                }
                Ok(())
            })?,
            _ => {}
        }
        Ok(())
    })?;
    let Some(id) = id else { return odd() };
    each(Item::Way { id, nodes, tags: me.tags(&keys, &values)? })
}

fn relation(me: &Block, b: &[u8], each: &mut dyn FnMut(Item) -> Got<()>) -> Got<()> {
    let (mut id, mut keys, mut values) = (None, Vec::new(), Vec::new());
    let (mut roles, mut ids, mut sorts) = (Vec::new(), Vec::new(), Vec::new());
    fields(b, |k, v| {
        match k {
            1 => id = Some(v.number()? as i64),
            2 => keys.extend(all(v)?),
            3 => values.extend(all(v)?),
            8 => roles.extend(all(v)?),
            9 => ids.extend(all(v)?),
            10 => sorts.extend(all(v)?),
            _ => {}
        }
        Ok(())
    })?;
    let Some(id) = id else { return odd() };
    if roles.len() != ids.len() || sorts.len() != ids.len() {
        return odd();
    }
    let tags = me.tags(&keys, &values)?;
    let (mut last, mut members) = (0i64, Vec::new());
    // Bus routes and borders have thousands, and nobody will ask.
    if matches!(tags.get("type"), "multipolygon" | "restriction") {
        for ((r, m), s) in roles.into_iter().zip(ids).zip(sorts) {
            last = last.wrapping_add(zig(m));
            let sort = match s {
                0 => Sort::Node,
                1 => Sort::Way,
                2 => Sort::Relation,
                _ => return odd(),
            };
            members.push(Member { sort, id: last, role: me.text(r)? });
        }
    }
    each(Item::Relation { id, members, tags })
}
