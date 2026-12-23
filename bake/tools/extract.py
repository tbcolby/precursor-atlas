#!/usr/bin/env python3
"""Writes OpenStreetMap's packed files, to test the reader with. Made apart from the
reader, after the paper on the format, so that they can't share a mistake.

  extract.py pack FROM.osm TO.osm.pbf     the same data, packed in every allowed way
  extract.py invent TO.osm.pbf COLS ROWS  a region of towns 2 km apart, all made up
"""
import random, struct, sys, zlib
import xml.etree.ElementTree as ET


def var(n):
    n &= (1 << 64) - 1
    out = bytearray()
    while n > 127:
        out.append(n & 127 | 128)
        n >>= 7
    out.append(n)
    return bytes(out)


def zig(n): return var(n << 1 if n >= 0 else (-n << 1) - 1)
def num(k, n): return var(k << 3) + var(n)
def data(k, b): return var(k << 3 | 2) + var(len(b)) + b
def packed(k, it): return data(k, b"".join(it))


def deltas(ns):
    last = 0
    for n in ns:
        yield zig(n - last)
        last = n


def blob(kind, raw, how=6):
    if how == "raw":
        body = data(1, raw)
    else:
        level, plan = (9, zlib.Z_FIXED) if how == "fixed" else (how, zlib.Z_DEFAULT_STRATEGY)
        c = zlib.compressobj(level, zlib.DEFLATED, 15, 8, plan)
        body = num(2, len(raw)) + data(3, c.compress(raw) + c.flush())
    head = data(1, kind) + num(3, len(body))
    return struct.pack(">I", len(head)) + head + body


def header(box=None, needs=(b"OsmSchema-V0.6", b"DenseNodes")):
    h = b""
    if box:  # west, east, north, south
        h = data(1, b"".join(var(i + 1 << 3) + zig(round(v * 1e9)) for i, v in enumerate(box)))
    return h + b"".join(data(4, n) for n in needs) + data(16, b"extract.py, invented")


class Texts:
    def __init__(self): self.at, self.list = {b"": 0}, [b""]

    def __call__(self, t):
        t = t.encode()
        if t not in self.at:
            self.at[t] = len(self.list)
            self.list.append(t)
        return self.at[t]

    def table(self): return data(1, b"".join(data(1, t) for t in self.list))


def block(texts, group, grain=100, north=0, east=0):
    more = b"" if grain == 100 else num(17, grain)
    return texts.table() + data(2, group) + more + (num(19, north) if north else b"") + (num(20, east) if east else b"")


def dense(texts, nodes, grain=100, north=0, east=0):
    """nodes: (id, lon, lat in degrees, tags)"""
    place = lambda v, off: round((v * 1e9 - off) / grain)
    words = []
    for _, _, _, t in nodes:
        for k, v in t.items():
            words += [var(texts(k)), var(texts(v))]
        words.append(var(0))
    if not any(t for *_, t in nodes):
        words = []
    ids, lats, lons = [n[0] for n in nodes], [place(n[2], north) for n in nodes], [place(n[1], east) for n in nodes]
    return data(2, packed(1, deltas(ids)) + packed(8, deltas(lats)) + packed(9, deltas(lons)) + (packed(10, words) if words else b""))


def tags(texts, t): return packed(2, (var(texts(k)) for k in t)) + packed(3, (var(texts(v)) for v in t.values())) if t else b""


def way(texts, i, refs, t): return data(3, num(1, i) + tags(texts, t) + packed(8, deltas(refs)))


def relation(texts, i, members, t):
    kinds = {"node": 0, "way": 1, "relation": 2}
    return data(4, num(1, i) + tags(texts, t) + packed(8, (var(texts(r)) for _, _, r in members))
                + packed(9, deltas([m for _, m, _ in members])) + packed(10, (var(kinds[k]) for k, _, _ in members)))


def pack(source, to):
    root = ET.parse(source).getroot()
    b = root.find("bounds")
    box = [float(b.get(k)) for k in ("minlon", "maxlon", "maxlat", "minlat")] if b is not None else None
    t = lambda e: {x.get("k"): x.get("v") for x in e.findall("tag")}
    nodes = [(int(e.get("id")), float(e.get("lon")), float(e.get("lat")), t(e)) for e in root.findall("node") if e.get("lat")]
    ways = [(int(e.get("id")), [int(n.get("ref")) for n in e.findall("nd")], t(e)) for e in root.findall("way")]
    rels = [(int(e.get("id")), [(m.get("type"), int(m.get("ref")), m.get("role")) for m in e.findall("member")], t(e)) for e in root.findall("relation")]
    with open(to, "wb") as f:
        f.write(blob(b"OSMHeader", header(box), "raw"))
        # Dense, some in another grain and from another corner, and some one by one.
        third = len(nodes) // 3 + 1
        x = Texts()
        f.write(blob(b"OSMData", block(x, dense(x, nodes[:third])), "fixed"))
        f.write(blob(b"SomethingNew", b"pass over this", "raw"))
        x = Texts()
        some = dense(x, nodes[third:2 * third], 1000, 49_000_000_000, -31_000_000_000)
        f.write(blob(b"OSMData", block(x, some, 1000, 49_000_000_000, -31_000_000_000), 9))
        x = Texts()
        plain = b"".join(data(1, var(8) + zig(i) + tags(x, g) + var(8 << 3) + zig(round(lat * 1e7)) + var(9 << 3) + zig(round(lon * 1e7))) for i, lon, lat, g in nodes[2 * third:])
        f.write(blob(b"OSMData", block(x, plain), 0))
        x = Texts()
        f.write(blob(b"OSMData", block(x, b"".join(way(x, *w) for w in ways)), 6))
        x = Texts()
        f.write(blob(b"OSMData", block(x, b"".join(relation(x, *r) for r in rels)), "raw"))


def invent(to, cols, rows):
    """Every town has 8,000 points: 24 by 24 bent streets and houses between them."""
    rnd = random.Random(7)
    west, south, step = -40.0, 45.0, 0.02
    grid, bend = 24, 3
    points, wide = [], step / grid
    for r in range(grid):
        for c in range(grid):
            for k in range(bend):  # along the row, then along the column
                points.append((c * wide + k * wide / bend, r * wide + rnd.uniform(-1, 1) * wide / 9))
            for k in range(1, bend):
                points.append((c * wide + rnd.uniform(-1, 1) * wide / 9, r * wide + k * wide / bend))
    streets = len(points)
    per = 2 * bend - 1
    while len(points) + 4 <= 8000:
        x, y = rnd.uniform(0, step), rnd.uniform(0, step)
        w, h = rnd.uniform(5e-5, 2e-4), rnd.uniform(5e-5, 1.5e-4)
        points += [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
    size = len(points)
    ids = lambda town: town * size + 1
    with open(to, "wb") as f:
        f.write(blob(b"OSMHeader", header([west, west + cols * step, south + rows * step, south])))
        # Only the first number and the corner differ from town to town.
        flat = lambda i: b"".join(zig(b - a) for a, b in zip([0] + [round(p[i] * 1e7) for p in points], [round(p[i] * 1e7) for p in points]))
        lats, lons, ones = packed(8, [flat(1)]), packed(9, [flat(0)]), zig(1) * (size - 1)
        for town in range(cols * rows):
            c, r = town % cols, town // cols
            group = data(2, packed(1, [zig(ids(town)), ones]) + lats + lons)
            f.write(blob(b"OSMData", block(Texts(), group, 100, round((south + r * step) * 1e9), round((west + c * step) * 1e9)), 1))
        last = cols * rows * size + 1
        x = Texts()
        places = [(last + t, west + (t % cols + .5) * step, south + (t // cols + .5) * step, {"place": "village", "name": f"Town {t % cols}-{t // cols}"}) for t in range(cols * rows)]
        # A wood round the whole region, its corners far from everything.
        ring = [(last + cols * rows + i, *p, {}) for i, p in enumerate([(west - .1, south - .1), (west + cols * step + .1, south - .1), (west + cols * step + .1, south + rows * step + .1), (west - .1, south + rows * step + .1)])]
        f.write(blob(b"OSMData", block(x, dense(x, places + ring))))
        n = 1
        for town in range(cols * rows):
            c, r = town % cols, town // cols
            at = lambda i, j, k=0, up=False: ids(town) + (j * grid + i) * per + (k + bend - 1 if up else k)
            x, out = Texts(), []
            for j in range(grid):
                line = [at(i, j, k) for i in range(grid) for k in range(bend)] + ([ids(town + 1) + j * grid * per] if c + 1 < cols else [])
                out.append(way(x, n, line, {"highway": "secondary" if j == 12 else "residential", "name": f"Row {j} of {c}-{r}", "surface": "asphalt"}))
                line = [at(j, i, k, k > 0) for i in range(grid) for k in range(bend)] + ([ids(town + cols) + j * per] if r + 1 < rows else [])
                out.append(way(x, n + 1, line, {"highway": "secondary" if j == 12 else "residential", "name": f"Column {j} of {c}-{r}"}))
                n += 2
            for h in range((size - streets) // 4):
                p = ids(town) + streets + 4 * h
                out.append(way(x, n, [p, p + 1, p + 2, p + 3, p], {"building": "yes", "addr:street": f"Row {h % grid} of {c}-{r}", "addr:housenumber": str(h % 90 + 1)}))
                n += 1
            f.write(blob(b"OSMData", block(x, b"".join(out)), 1))
        x, w = Texts(), ring[0][0]
        f.write(blob(b"OSMData", block(x, b"".join(way(x, n + i, [w + i, w + (i + 1) % 4], {}) for i in range(4)))))
        x = Texts()
        f.write(blob(b"OSMData", block(x, relation(x, 1, [("way", n + i, "outer") for i in range(4)], {"type": "multipolygon", "natural": "wood", "name": "All Round Wood"}))))


if __name__ == "__main__":
    what, *rest = sys.argv[1:] or [""]
    if what == "pack" and len(rest) == 2:
        pack(*rest)
    elif what == "invent" and len(rest) == 3:
        invent(rest[0], int(rest[1]), int(rest[2]))
    else:
        sys.exit(__doc__)
