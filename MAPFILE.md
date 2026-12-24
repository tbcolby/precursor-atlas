# The map file

One file holds a map: pictures of the ground in tiles, an index of names, and the roads as a network. It is read a few kilobytes at a time and never held whole. `bake/src/build.rs` writes it, `core/src/format.rs` reads it. All numbers are lowest byte first; "var" is seven bits to a byte, small numbers short; "zig" is a var that can be negative.

## Units

Positions are two `i32`. On the invented islands a unit is half a metre. On a map from OpenStreetMap it is half a metre at the equator and less further north (Mercator); nine rows of scale in the header turn units into decimetres. `y` grows southwards. At zoom `s` a dot is `2^s` units.

## Header, 1024 bytes

`ATLMAP`, version (u16), length, id, `min`, `max`, where to look first and at which zoom, the scale table, the offset and length of each of 12 sections, the levels, then title, credit and note as text. After the note come a byte 1 and two `f64`: the longitude of `x` = 0, and the latitude of `y` = 0 as Mercator stretches it, both in degrees. Maps from before 0.6 have a 0 there, and can't take or give GPX files. The invented islands say they lie in the Atlantic, on the equator. It ends with a CRC-32. A file with another version, or that fails the check, isn't opened. The rest has no checksum: every read is checked for sense, and what makes none is left out of the picture.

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
| 10 | Places | What people look for, a second time, by what it is good for. Empty in maps from before 0.5 |
| 11 | Hours | When a place is open |
| 12 | Times | Buses and trains, if they were added. Not in the table with the others: its place stands after the corner in the header, where Atlas before 0.8 doesn't look, so older apps open such a map and only lack the buses |

A **tile** is a list of parts: names, water, wood, park, sand, town, building, road, stream, rail, point, pier, height. Each is a kind byte, a length and data; points are steps from the one before, rounded to what can be seen at that level. Areas are cut at the edge of the tile. Unknown parts are passed over, so new ones can be added. Height came with 0.7: place and metres above the sea for each top among the points that has one, at the very same place as its point. Since then paths of more than 200 m are also in the level for zoom 5 and 6, which only the look for hiking draws.

**Finding a word**: a search by halves in the root, then one page. The root of a town fits in one 4 KB read, so a word that few names have takes two.

**Places.** The number of groups in 4 bytes, then where each begins and how many things it has. A group is a table of boxes, one for each 64 neighbours, then the things, 16 bytes each: place, name's record plus one, kind, hours plus one in 3 bytes. To find the nearest, the boxes are gone through from near to far until none can hold anything nearer. The last group is of things that are only there for their hours.

**Hours.** A byte of bits (1: public holidays are different, 2: only text follows), then spans of the week in minutes since Monday: how many, and for each its beginning and length. `bake/src/hours.rs` works them out of what OpenStreetMap says. What it doesn't understand to the last word is kept as text, and the app shows the text instead of claiming to know.

**Times** (`core/src/times.rs`, `bake/src/times.rs`). A head, then: for each day, a bit for each service that runs on it (or seven rows, if every week is the same); stops, 26 bytes each, with the street they are on; lines; patterns; which patterns stop where; the minutes on foot to stops close by, by real streets; texts. A pattern is all trips of a line with the same stops, none of which overtakes another. In it, trips that take equally long everywhere share their minutes, so a trip is 4 bytes: when it starts, and its service. A question reads whole patterns, 1 to 60 KB, one at a time.

A ride is looked for in rounds: where can one be with one bus, with two, with three. Only the time of arrival is kept for each stop and round, 2 bytes, for there is little memory, and the buses that led to the best one are found again from the end. 800 stops take 13 KB of memory that way.

**The networks** are contraction hierarchies: crossings are put in order of importance, and shortcuts over the unimportant ones are stored with the crossing they skip. A search climbs from both ends and never needs to go down. Nodes are written the most important first, and arcs only ever point back in the file, so that a damaged file can't lead a search in a circle. Costs are tenths of a second. A forbidden turn is a second node for the same crossing, for those who come by that street, without the arcs they may not take.

## Sizes

| Map | Streets | File | Tiles | Names | Roads |
|---|---|---|---|---|---|
| Isle of Orlock, in the app | 673 | 354 KB | 161 KB | 45 KB | 141 KB |
| Great Quern, for tests | 10,328 | 5.2 MB | 2.2 MB | 0.6 MB | 2.3 MB |

## Where a map lives on the device

**In the app (now).** Orlock is part of the program (`include_bytes!`). Such data belongs to the program's read-only part, which Xous is able to run from flash; whether this app is placed so depends on how the image is built, and we haven't measured it. Good for a small map, not for a country: every build carries it, and it isn't secret.

**In the PDDB.** `src/disk.rs` and `core/src/shelf.rs`. A dictionary `atlas.maps`, and in it for each map:

| Key | What |
|---|---|
| `<id>.part` | The card of a map that isn't complete. Written first, taken away last. |
| `<id>.000`, `<id>.001` and so on | The file in pieces of 1 MB. The last is shorter. |
| `<id>` | The card once every piece has been checked. |

A card is JSON: id, title, size, the day it was made, and the SHA-256 of each piece. A copy that breaks off goes on with the first piece that isn't there. At the end every piece is read back from storage and checked before `<id>` is written. A map whose pieces are all there can be opened before that: Atlas checks it in the background, says so, and closes it if a piece is wrong. Nothing read from a map is trusted anyway, so a wrong byte can show a wrong street but not stop the app. If the battery gives out during the check, the map opens again and is checked anew, without the computer. Deleting goes the other way round, so half a map never looks like a whole one.

All keys of a map go into one basis: the one opened last, when the copy begins. A map in the main basis can be read by anyone who has the device unlocked, and which places you carry a map of says something about you. So open a secret basis first if that matters. When it is locked, the app shows the island and says that the map isn't here. Unlock it, and the map is back.

From reading the source of Xous 0.10.2, and from trying it in the emulator. **Nothing is measured on a device**, and the emulator doesn't know how slow flash is.

- The PDDB has 98 MB of flash on a Precursor (`PDDB_LEN`), shared with everything else.
- A read from the middle of a key moves at most one 4 KB message at a time and decrypts only the pages it touches, each 4,064 bytes of data. The app asks for single tiles and 4 KB pages.
- The PDDB's own memory is the limit, more than the flash. It keeps an entry for every page in use, about 17 bytes with the table's spare room, and the table doubles when it is full. A 20 MB map is some 5,200 pages, so a table of about 140 KB; 50 MB is 12,900 pages and 280 KB, of a heap that ends at 2 MB and holds everyone's keys. That is why `bake` speaks up at 20 MB, and `atlas-core` refuses more than 60 MB.
- `PddbKey::write` puts the whole table in order after every 4 KB, which took 17 seconds for the first megabyte and 41 for the fifth. `src/file.rs` uses the messages of `std::fs` instead, 32 KB at a time, and syncs once for each piece: 29 seconds for each megabyte, the first or the last. Of these about 8 go into making the room. Reading back and checking takes 7.
- Atlas's heap was 256 KB on opening a map and at most 384 KB while one of 20 MB came in. That map opened within three seconds.
- The PDDB keeps a list of some 2,000 free pages and must ask for every secret basis to make a new one, about once in 7 MB.
- Deleting writes each freed page into a log with room for 3,328 of them. When it is full while keys are deleted, the PDDB stops and must be started again. So Atlas has the log emptied before each piece. Deleting 20 MB took a minute and a half.

## How a map gets there

`atlas-send` on a computer, `src/far.rs` on the device, and `link/` for both. One TCP connection, port 7766. The way it is encrypted is taken from the app Pocket: both ends make a new X25519 key, the shared secret is mixed with the one-time code (75 random bits, 16 signs with a check sign) by HKDF-SHA-256, and everything after that is AES-256-GCM-SIV with a counter as the nonce. The names of the ends are in the labels, so nobody can play one end's messages back to it. Someone who calls the computer without knowing the code can take one message home and try codes on it; that is why the code has 75 bits, and why it ends with the program. This way of putting published parts together is our own, and nobody outside has reviewed it.

The device asks, the computer answers: what do you have; make a map of this place; bytes `at` to `at + len` of map `id`, 32 KB at a time; the walk you were given, as GPX; keep this walk. A walk is no longer than 32 KB either way: points that say little are left out, by the computer or by the device, whichever sends it. What isn't hidden: that these two talk, and how much, so the size of the map.
