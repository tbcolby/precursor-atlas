# The map file

One file holds a map: pictures of the ground in tiles, an index of names, and the roads as a network. It is read a few kilobytes at a time and never held whole. `bake/src/build.rs` writes it, `core/src/format.rs` reads it. All numbers are lowest byte first; "var" is seven bits to a byte, small numbers short; "zig" is a var that can be negative.

## Units

Positions are two `i32`. On the invented islands a unit is half a metre. On a map from OpenStreetMap it is half a metre at the equator and less further north (Mercator); nine rows of scale in the header turn units into decimetres. `y` grows southwards. At zoom `s` a dot is `2^s` units.

## Header, 1024 bytes

`ATLMAP`, version (u16), length, id, `min`, `max`, where to look first and at which zoom, the scale table, the offset and length of each of 12 sections, the levels, then title, credit and note as text. It ends with a CRC-32. A file with another version, or that fails the check, isn't opened. The rest has no checksum: every read is checked for sense, and what makes none is left out of the picture.

## Sections

| # | Section | What |
|---|---|---|
| 0 | Tiles | Levels for zoom 0-2, 3-4, 5-6, 7-8 and 9 up. A table of blocks of 16 by 16 tiles, each entry 6 bytes: offset, length. Offset 0: nothing there; 1: only sea |
| 1 | Word root | The first word of each page of section 2, 12 bytes each |
| 2 | Words | 2 KB pages of sorted words, each with what it shares with the last one left out, and for each word the names that have it: record, kind, and place to 1/256 of the map |
| 3 | Records | One for each name: kind, rank, place, town, name. Streets add their house numbers |
| 4 | Edges | Stretches of road between crossings: ends, class, who may use it, one way, length, name, shape |
| 5 | Junctions | Crossings: place, the edges that meet, the node in each network, and doubles for turns that are forbidden |
| 6 | Grid | Which edges pass through each square of 1024 units |
| 7-9 | Networks | On foot, by bike, by car |

A **tile** is a list of parts: names, water, wood, park, sand, town, building, road, stream, rail, point, pier. Each is a kind byte, a length and data; points are steps from the one before, rounded to what can be seen at that level. Areas are cut at the edge of the tile. Unknown parts are passed over, so new ones can be added.

**Finding a word**: a search by halves in the root, then one page. The root of a town fits in one 4 KB read, so a word that few names have takes two.

**The networks** are contraction hierarchies: crossings are put in order of importance, and shortcuts over the unimportant ones are stored with the crossing they skip. A search climbs from both ends and never needs to go down. Nodes are written the most important first, and arcs only ever point back in the file, so that a damaged file can't lead a search in a circle. Costs are tenths of a second. A forbidden turn is a second node for the same crossing, for those who come by that street, without the arcs they may not take.

## Sizes

| Map | Streets | File | Tiles | Names | Roads |
|---|---|---|---|---|---|
| Isle of Orlock, in the app | 673 | 334 KB | 147 KB | 45 KB | 141 KB |
| Great Quern, for tests | 10,328 | 4.9 MB | 2.0 MB | 0.6 MB | 2.3 MB |

## Where a map lives on the device

**In the app (now).** Orlock is part of the program (`include_bytes!`). Such data belongs to the program's read-only part, which Xous is able to run from flash; whether this app is placed so depends on how the image is built, and we haven't measured it. Good for a small map, not for a country: every build carries it, and it isn't secret.

**In the PDDB (planned, not built).** From reading the source of Xous, not from trying it:

- The PDDB has 98 MB of flash on a Precursor (`PDDB_LEN`), shared with everything else.
- A key can be far larger than any map and can be read from the middle: `PddbKey` has `Seek`, and a read moves at most one 4 KB message at a time. That fits what the app asks for: single tiles and 4 KB pages.
- Each 4 KB page of flash is encrypted for itself and carries 4,064 bytes or a little less. A read from the middle decrypts the pages it touches, not the whole key.
- The PDDB keeps an entry in memory for every page in use, and its heap ends at 2 MB. A 50 MB map is some 12,900 pages. That is the real limit, more than the flash. We would stay under 20 MB until it has been measured.

So: a dictionary `atlas.maps`, and in it for each map the keys `<id>.000`, `<id>.001` and so on, 1 MB each, with a key `<id>` written last that holds the header and the number of pieces. Pieces rather than one key, because writing 20 MB takes long: a copy that breaks off can go on where it stopped, and a map without its last key isn't offered. In the app this is one more `Source` (`core/src/map.rs`), two methods: `read(at, out)` and `size()`. A piece is opened once and kept open, and reads are lined up with 4 KB.

A map in the main basis can be read by anyone who has the device unlocked. Which places you carry a map of says something about you, so a map can go into a secret basis too: `Source` returns false when the basis is locked, and the app falls back to the island.

How a file gets onto the device is a separate matter: over USB as a disk, or from a computer on the same network. Neither is built.
