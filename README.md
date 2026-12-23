# Atlas

An offline map for [Precursor](https://precursor.dev) on the Xous OS, drawn like an engraving. Look around, find a name from its first letters, get a way there on foot, by bike or by car, and be told each turn. Once a map is on it, it works without a network, and nobody learns where you looked.

Status: builds at the toolkit's xous-core anchor and passes its host tests (`cd core && cargo test`, `cd bake && cargo test --release`, the same in `link` and `send`). **It has not been run in the emulator or on a real device.** The island that comes with it is invented. [What's new](CHANGELOG.md).

## What it does

- **A map worth looking at.** Water is ruled in fine lines that crowd at the shore, woods are little trees, towns are hatched with the streets cut out of them, buildings are solid. Ten steps of zoom, from single houses to the whole island.
- **Names that don't touch.** Towns first, then the busiest streets, along the street they belong to. Where there's no room, a name is left out.
- **Find**: type a few letters. The nearest comes first, one wrong letter is forgiven, two words work in any order, and `library` or `pub` finds what a place is. `14 mill lane` finds a house; if that number isn't on the map you get the place between its neighbours, marked "about there".
- **Ways** on foot, by bike or by car. One way streets and forbidden turns are kept to (on foot neither counts).
- **Walking**: the next turn in large letters, with a picture of the corner as you see it coming. Enter at each corner.
- **Where am I?** The map can't tell: Precursor has no satellite receiver. You say so, most easily by the names of two streets that cross. Lost on the way? F3, two streets, and the way starts from there.
- **Your own maps**: type a zip code and some miles, and `atlas-send` on your computer fetches that place, makes the map and sends it over. Change between maps on the page Maps.
- **Pins** with a note, up to 200. **Measuring**: lengths, and the area inside three points or more. Kilometres or miles.

## Keys

| Where | Key | Action |
|---|---|---|
| Map | arrows | Move the map |
| | `+` or `=`, `-` | Nearer, further |
| | Space | Small steps, and back to large ones |
| | Enter | What is under the cross: the way there, a way from here, a pin, "I am here", measure |
| | letters, digits | Find a name |
| | Backspace | Back to where you looked before a jump |
| Anywhere | F1, F2, F3 | Menu, find, the way you have or a new one (F1 and F3 not while typing) |
| | F4 | Leave |
| Find | up, down, Enter | Choose, go there |
| Way | Enter | Start walking |
| | `T` `M` `X` `N` `C` | Turns, next way to travel, the way back, a new way, clear |
| Walking | Enter or right | I'm at the corner: next turn |
| | left | The corner before |
| | `T`, F3 | Turns, lost |
| Maps | Enter, `D` | Open, delete |
| Measuring | Enter, Backspace | Add a point, take it back |

## Storage

Dictionary `atlas` in the PDDB, key `state`: where you looked, your pins, the way you are on, where you said you are. It is saved a few seconds after the last key, when another app comes to the front, and on leaving. Pins remember which map they are on. A save that is damaged is copied to `state.damaged` before a new one is written. One from a newer version is left alone, and nothing is saved until the app is updated. Your pins are as private as the basis they are in.

Maps are in the dictionary `atlas.maps`, in the basis that was opened last when they came. **The key `state` names the map you had open and keeps your place on every map, and it stays in the basis where it was first written.** To hide that you have a map of some place, open your secret basis before you use Atlas for the first time.

## Getting a map onto the device

On a computer on the same network, with Rust and `curl`:

```bash
cd send
cargo run --release -- --zip 12345 --miles 1 --lan    # look up, fetch, make, offer
cargo run --release -- --at 51.5,-0.12 --lan          # any place, 1 mile each way
cargo run --release -- town.map --lan                 # a map you made yourself
cargo run --release -- --lan                          # wait for a zip code typed on the Precursor
```

It shows an address and a code. On the Precursor: F1, Maps, Get a map from your computer, and type both. With a zip code (or `51.5,-0.12`) and miles in the lines below, the computer makes that map first. Miles go from 0.25 to 10 each way. Past 3 miles, buildings and house numbers are left out.

**Who learns what.** The zip code goes to api.zippopotam.us, and the square around it to overpass-api.de, a server of OpenStreetMap. Both see your network's address. Nothing else is sent, and nothing at all until you ask for a place. With a file you made yourself nobody is asked. Without `--lan` only the same computer can reach the program. The map crosses your network encrypted. How, and how it is stored: [MAPFILE.md](MAPFILE.md).

## Making a map

`bake/` runs on a computer, not on the device, and needs no crate but the app's own. Give it an extract of OpenStreetMap, `.osm` or `.osm.pbf`, and say which part you want:

```bash
cd bake
cargo run --release --bin bake -- region.osm.pbf town.map "Name of the map" --around 51.5,-0.12 --km 15
```

It keeps a square, `--km` each way from the place. Without `--around` it takes the whole file, up to 600,000 streets and shapes. A map over 20 MB still gets made, but it tells you, and suggests a smaller distance.

It reads roads, water, coast, woods, parks, buildings, rails, places, house numbers, one way streets and forbidden turns. It copes with real data: names in other letters (it takes the English or international name, or the road's number), pavements without a name, roads not built yet, private drives, paths that stop short of the street, outlines with gaps. Maps made from it say so on the page "About this map", as its licence asks. [MAPFILE.md](MAPFILE.md) describes the file.

To try things out:

```bash
cargo run --release --bin bake -- fixtures/fennel.osm.pbf fennel.map "Little Fennel"
cargo run --release --bin island -- small ../core/maps/orlock.map   # the island in the app
cargo run --release --bin island -- big quern.big                    # the test island: 10,328 streets
cargo run --release --bin play -- quern.big out- enter lib shot      # press keys, keep pictures
python3 tools/extract.py invent region.osm.pbf 50 60                 # a made-up region, 100 MB
```

## How it is tested

- 1,050 ways between random places on the big island cost exactly what a plain search over every street finds, and none breaks a one way street. They look at 45 of 14,765 crossings on average.
- 1,000 random views: no two names touch, none leaves the screen, and no ink lies outside a name's box.
- 600 names looked up as written, 535 with a wrong letter.
- The app takes 285 KB of heap at its worst moment on the big island, while the way across it is worked out included (counted on a 64-bit computer).
- The same data as `.osm` and `.osm.pbf` gives the same map to the byte; the packed test files are written by a separate program. A part of a map has the same ground under it as the whole, point by point. 13,000 broken files are refused or read, and never stop the program.
- The program `atlas-send` itself, over a real connection on one computer: a zip code asked for from the other end becomes a map there. A stand-in for `curl` gives the answers, good and bad. Copies broken off at every step, damaged storage, wrong codes and changed bytes.
- `bake/fixtures/mess.osm`: what goes wrong in real data, once each, and a wood of 200,000 points with 300 clearings.
- Random keys on every page, damaged maps, storage that stops answering, damaged and future saves.

On a computer a step of the map takes about 15 million instructions and some 4,000 rectangles, from which we guess half a second on the device. That is a guess until someone tries it.

## Limits

- Storing and fetching maps on the device has been compiled and its parts tested on a computer, but it never ran on Xous. How fast the PDDB writes megabytes, nobody has measured. Zip codes are those of the United States.
- A page in a browser can't call a computer; there, maps come from the page's own button.
- Times are guesses from the kind of road. No hills, no traffic, no timetables. On foot and by bike, quiet streets count as a little shorter than busy ones, so the way isn't always the shortest.
- Turns that are forbidden by way of a whole street, not a corner, are not known. Nor are rules that hold only at certain hours, gates and bollards. A street for residents only counts as open.
- The search knows letters with European accents. Other scripts can be neither typed nor shown: what has no other name and no number there stays without one.
- `.osm` files are read into the computer's memory whole; `.osm.pbf` files aren't. Blocks packed with anything but zlib must be repacked first, and the tool says how.
- A square at sea with no coast in it comes out as land: the file says nowhere that it is water. So does one across the 180th meridian lose its far side.

## Build

```bash
xous-dev-toolkit/bin/integrate --xous-root ~/xous-core --check precursor-atlas
cd ~/xous-core && cargo xtask run atlas     # hosted mode
```

The letters are our own: `fonts/*.txt`, made into `core/src/font_data.rs` by `tools/font.py`.
