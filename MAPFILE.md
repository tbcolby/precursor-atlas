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

**In the PDDB.** `src/disk.rs` and `core/src/shelf.rs`. A dictionary `atlas.maps`, and in it for each map:

| Key | What |
|---|---|
| `<id>.part` | The card of a map that isn't complete. Written first, taken away last. |
| `<id>.000`, `<id>.001` and so on | The file in pieces of 1 MB. The last is shorter. |
| `<id>` | The card once every piece has been checked. Only a map with this key is offered. |

A card is JSON: id, title, size, the day it was made, and the SHA-256 of each piece. A copy that breaks off goes on with the first piece that isn't there. At the end every piece is read back from storage and checked before `<id>` is written. Deleting goes the other way round, so half a map never looks like a whole one.

All keys of a map go into one basis: the one opened last, when the copy begins. A map in the main basis can be read by anyone who has the device unlocked, and which places you carry a map of says something about you. So open a secret basis first if that matters. When it is locked, the app shows the island and says that the map isn't here. Unlock it, and the map is back.

From reading the source of Xous, and **not measured on a device**:

- The PDDB has 98 MB of flash on a Precursor (`PDDB_LEN`), shared with everything else.
- A read from the middle of a key moves at most one 4 KB message at a time and decrypts only the pages it touches, each 4,064 bytes of data. The app asks for single tiles and 4 KB pages.
- The PDDB's own memory is the limit, more than the flash. It keeps an entry for every page in use, about 17 bytes with the table's spare room, and the table doubles when it is full. A 20 MB map is some 5,200 pages, so a table of about 140 KB; 50 MB is 12,900 pages and 280 KB, of a heap that ends at 2 MB and holds everyone's keys. That is why `bake` speaks up at 20 MB, and `atlas-core` refuses more than 60 MB.
- How long it takes to write a megabyte, or to read a tile, is unknown to us.

## How a map gets there

`atlas-send` on a computer, `src/far.rs` on the device, and `link/` for both. One TCP connection, port 7766. The way it is encrypted is taken from the app Pocket: both ends make a new X25519 key, the shared secret is mixed with the one-time code (75 random bits, 16 signs with a check sign) by HKDF-SHA-256, and everything after that is AES-256-GCM-SIV with a counter as the nonce. The names of the ends are in the labels, so nobody can play one end's messages back to it. Someone who calls the computer without knowing the code can take one message home and try codes on it; that is why the code has 75 bits, and why it ends with the program. This way of putting published parts together is our own, and nobody outside has reviewed it.

The device asks, the computer answers: what do you have; make a map of this place; bytes `at` to `at + len` of map `id`, 32 KB at a time. What isn't hidden: that these two talk, and how much, so the size of the map.
