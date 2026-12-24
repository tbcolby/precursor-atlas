# Atlas

An offline map for [Precursor](https://precursor.dev) on the Xous OS, drawn like an engraving. Look around, find a name from its first letters, get a way there on foot, by bike or by car, and be told each turn. Once a map is on it, it works without a network, and nobody learns where you looked.

Status: builds at the toolkit's xous-core anchor and passes its host tests (`cd core && cargo test`, `cd bake && cargo test --release`, the same in `link` and `send`). **It has run in the emulator, never on a real device.** The island that comes with it is invented. [What's new](CHANGELOG.md).

## What it does

- **A map worth looking at.** Water is ruled in fine lines that crowd at the shore, woods are little trees, towns are hatched with the streets cut out of them, buildings are solid. Ten steps of zoom, from single houses to the whole island.
- **Four looks**: engraved; bold, for bright sun; night, white on black on every page; hiking, with paths, tops and their height, springs and taps first. You try them on the map itself.
- **Names that don't touch.** Towns first, then the busiest streets, along the street they belong to. Where there's no room, a name is left out.
- **Find**: type a few letters. The nearest comes first, one wrong letter is forgiven, two words work in any order, and `library` or `bar` finds what a place is. `14 mill lane` finds a house; if that number isn't on the map you get the place between its neighbors, marked "about there".
- **What's near**: water, restrooms, something to eat, groceries, pharmacies, doctors, stations, ATMs, benches. The nearest first, with "open until 6 pm" where the map knows the hours. O leaves only what is open, left and right ask about another hour. If nobody knows the hours, it says that.
- **Ways** on foot, by bike or by car. One way streets and forbidden turns are kept to (on foot neither counts).
- **Buses and trains**, on maps that have a timetable: what leaves next from a stop, where it goes, and a way there with up to two changes and the walks between. No signal is needed. The times are the plan; Atlas can't know what is late, and it says when a timetable has run out.
- **Trips**: up to ten stops in the best order, walked in one go. A loop walk of the length you say, and N for another. Trips can be kept, and walks go in and out as GPX files.
- **Walking**: the next turn in large letters, with a picture of the corner as you see it coming. Enter at each corner.
- **It keeps up**: on foot the motion sensor feels your steps. The distance to the corner counts down, the map shows where you are on the way, and past a corner it goes on to the next. Enter at a corner puts it right and teaches it the length of your steps.
- **Where am I?** The map can't tell: Precursor has no satellite receiver. Steps say how far you came along a way, not where you are. You say so, most easily by the names of two streets that cross. Lost on the way? F3, two streets, and the way starts from there.
- **Your own maps**: type a zip code, or up to four for one map of them all, and some miles, and `atlas-send` on your computer fetches that place, makes the map and sends it over. Change between maps on the page Maps.
- **Pins** with a note, up to 200. **Measuring**: lengths, and the area inside three points or more. 
- **Large letters**, on every page and on the map: F1, Settings.
- **Miles and feet** on maps of the United States and the United Kingdom, kilometers elsewhere, and 6 pm or 18:00 as people there write it. Settings changes both.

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
| What's near | Enter | The nearest of a kind, then one of them on the map |
| | `O`, left and right, `N` | Only what is open; an hour earlier or later; now |
| Way | Enter | Start walking |
| | `T` `M` `X` `N` `C` | Turns, next way to travel, the way back, a new way, clear |
| | `S` `G` | Keep it with a name, give it to your computer as GPX |
| | `B` | The same by bus and train |
| Buses and trains | Enter, `M` | What leaves next from a stop, the stop on the map |
| | left and right, `N` | An hour earlier or later, or the ride before and after; now |
| | Enter | On a bus, its stops; on a walk, the way to the stop |
| Trips | Enter, `D` | Open, delete |
| Several stops | `A` `D` | Add a stop, take one out |
| | `O` `H` | Best order or your own; back to the start or not |
| | left and right | Move a stop up or down the list |
| A loop walk | left and right, `M`, Enter | Its length, on foot or by bike, find one |
| Walking | Enter or right | I'm at the corner: next turn |
| | left | The corner before, or not past this one yet |
| | up, down | A little further along the way, or back |
| | `T`, F3 | Turns, lost |
| Maps | Enter, `D` | Open, delete |
| How the map looks | up, down | Try the next one on |
| | Enter, Backspace | Keep it, leave it as it was |
| Settings | up, down, left, right | Which one, change it |
| Measuring | Enter, Backspace | Add a point, take it back |

## Storage

Dictionary `atlas` in the PDDB, key `state`: where you looked, your pins, your trips, the way you are on, where you said you are. It is saved a few seconds after the last key, when another app comes to the front, and on leaving. Pins remember which map they are on. A save that is damaged is copied to `state.damaged` before a new one is written. One from a newer version is left alone, and nothing is saved until the app is updated. Your pins are as private as the basis they are in.

Maps are in the dictionary `atlas.maps`, in the basis that was opened last when they came. **The key `state` names the map you had open and keeps your place on every map, and it stays in the basis where it was first written.** To hide that you have a map of some place, open your secret basis before you use Atlas for the first time.

## Getting a map onto the device

On a computer on the same network, with Rust and `curl`:

```bash
cd send
cargo run --release -- --zip 12345 --miles 1 --lan    # look up, fetch, make, offer
cargo run --release -- --zip 12345,12346 --lan         # one map with a mile around both
cargo run --release -- --at 51.5,-0.12 --lan          # any place, 1 mile each way
cargo run --release -- town.map --lan                 # a map you made yourself
cargo run --release -- walk.gpx --lan                 # a walk for the map that is on the Precursor
cargo run --release -- --lan                          # wait for a zip code typed on the Precursor
```

It shows an address and a code. On the Precursor: F1, Maps, Get a map from your computer, and type both. With a zip code (or `51.5,-0.12`) and miles in the lines below, the computer makes that map first. Miles go from 0.25 to 10 each way. Past 3 miles, buildings and house numbers are left out.

Walks: F1, Trips, Get a walk takes the file you named. G on a way, on the Precursor, puts it as a GPX file into the folder where `atlas-send` runs. It never writes over a file that is there.

**Who learns what.** The zip code goes to api.zippopotam.us, and the square around it to overpass-api.de, a server of OpenStreetMap. Both see your network's address. Nothing else is sent, and nothing at all until you ask for a place. With a file you made yourself nobody is asked. Without `--lan` only the same computer can reach the program. The map crosses your network encrypted. How, and how it is stored: [MAPFILE.md](MAPFILE.md). What we found in Xous on the way: [docs/xous-findings.md](docs/xous-findings.md).

## Buses and trains

Transit agencies publish their timetables as GTFS, a zip file that is free to download at most of them. Get the one for your town, and add it to a map when you make it, or to a map that is there:

```bash
cd bake
cargo run --release --bin bake -- town.osm town.map "Name" --times gtfs.zip
cargo run --release --bin bake -- town.map town-with-buses.map --times gtfs.zip
cd ../send
cargo run --release -- --zip 12345 --miles 2 --times gtfs.zip --lan   # on every map it hands over
```

A map with other times is a new map to Atlas, so pins stay with the old one. Agencies change their times a few times a year; the tool says until when a timetable is good, and so does the page on the device.

## Making a map

`bake/` runs on a computer, not on the device, and needs no crate but the app's own. Give it an extract of OpenStreetMap, `.osm` or `.osm.pbf`, and say which part you want:

```bash
cd bake
cargo run --release --bin bake -- region.osm.pbf town.map "Name of the map" --around 51.5,-0.12 --km 15
```

It keeps a square, `--km` each way from the place. Without `--around` it takes the whole file, up to 600,000 streets and shapes. A map over 20 MB still gets made, but it tells you, and suggests a smaller distance.

It reads roads, water, coast, woods, parks, buildings, rails, places, house numbers, one way streets and forbidden turns. It copes with real data: names in other letters (it takes the English or international name, or the road's number), pavements without a name, roads not built yet, private drives, paths that stop short of the street, outlines with gaps. Maps made from it say so on the page "About this map", as its licence asks. [MAPFILE.md](MAPFILE.md) describes the file.

Several extracts become one map with `--and`, as often as you like:

```bash
cargo run --release --bin bake -- north.osm.pbf both.map "Name of the map" --and south.osm.pbf
```

They may overlap or just meet. Streets go on from one to the next if the extracts keep streets whole where they are cut, as most do. Finished maps can't be joined, only the files they are made from, and on the device you are on one map at a time.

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
- The app takes 297 KB of heap at its worst moment on the big island, zooming in the look for hiking, and 272 KB while it looks for a ride among 800 stops (counted on a 64-bit computer).
- A village cut in two and joined again, with a strip in both halves and with none, either half first: more than 500 ways cost and measure the same as on the whole.
- Some fifty pages in small and in large letters, in miles and in kilometers: no text touches another, leaves the page or is cut short, except long names.
- The same data as `.osm` and `.osm.pbf` gives the same map to the byte; the packed test files are written by a separate program. A part of a map has the same ground under it as the whole, point by point. 13,000 broken files are refused or read, and never stop the program.
- The program `atlas-send` itself, over a real connection on one computer: a zip code asked for from the other end becomes a map there. A stand-in for `curl` gives the answers, good and bad. Copies broken off at every step, damaged storage, wrong codes and changed bytes.
- `bake/fixtures/mess.osm`: what goes wrong in real data, once each, and a wood of 200,000 points with 300 clearings.
- What is near, 400 times, against a look at everything on the big island. Opening hours of 200 random weeks, minute by minute, against the plainest way to say what they mean, and 24 ways of writing them that must not be guessed at.
- The best order of 2 to 7 random stops costs the same as the best of all orders tried one by one. Loop walks asked for 68 times on Orlock, 1.5 to 12 km: 60 found, 15% off the length asked for on average, half of them walk less than 18% of it twice, and none takes a ferry.
- 34 ways, thinned and moved a little to the side as a recording would be, are followed by the same streets. A drawn line, cut and thinned files, and files that aren't GPX.
- In the emulator, the power cut twice for a map of 5 MB: while it was stored, and while it was checked. After the first it went on with what was there, after the second it could be opened, and was checked to the end.
- In the emulator, from typing a zip code to looking at the map: 1, 5 and 20 MB, and the last one deleted again. The computer's part was played by a second program in the same emulator, with a made-up map, so no real network was crossed. For 20 MB Xous's network service had to be mended first: as it is, its time limits don't work while nothing comes in, and calling again a program on the same device hangs. Atlas gives up on such a call after a minute.
- Buses and trains: 650 questions, each answered as well as by trying every trip of three days one by one, and each ride is a real one with time for the change. The timetables have the awkward things of real ones in them: trips past midnight, trips that overtake others, days off, stops where nobody may get on, a stop without a time.
- The battery gives out at 30 different steps of storing a map, with what wasn't settled gone, cut short or turned to noise. A map that says it was checked is right to the byte every time, and the copy goes on to its end.
- 400 made-up walks of three minutes, slow and fast, limping and swaying, with the sensor askew: 0.5% of the steps wrong on average, 3.5% at worst. Lying still, being turned over: none counted; an hour of shaking as in a car: about 60. **No recording of a real walk was at hand.**
- Walks along a way with steps from 55 to 95 cm, where only every second or third corner is confirmed: it learns their length to within 14%.
- In the emulator, with a made-up walk in place of the sensor: it counted 50 seconds of walking to within 2 m, went back to a corner when told, and moved the mark on the map.
- Random keys on every page, damaged maps, storage that stops answering, damaged and future saves.

On a computer a step of the map takes about 12 million instructions on the island, 17 to 22 million in a dense town, and some 4,000 rectangles, from which we guess half a second on the device. That is a guess until someone tries it.

## Limits

- Getting a map takes time. In the emulator, which doesn't know how slow flash is, storing took 29 seconds for each megabyte and checking 7: 3 minutes for a map of 5 MB, 12 for 20 MB. The page says how long is left, worked out from how it has gone so far. While it checks, you can use the map already. In the emulator the map moves as quickly while it is checked as after. A real device may well be slower. A map of 2 MB, a mile around a town, is the size to begin with.
- For a large map the storage of Xous stops about every 7 MB to ask about free space. Someone has to answer, and to name every secret basis. Atlas goes on by itself after that.
- Zip codes are those of the United States.
- A page in a browser can't call a computer; there, maps come from the page's own button.
- Steps are counted by what walking should feel like, and nobody has carried this on a real Precursor. Held in the hand it should do; in a pocket or a bag it may not. Between two corners an error grows, and it can't tell that you took another street. If only one foot can be felt, it learns a step twice as long, up to 1.5 m.
- Counting reads the sensor 20 times a second, which takes power and keeps the processor from resting. It happens only on foot, between starting a way and clearing it, also while another app is in front. If the device goes to sleep, steps are lost: press Enter at the next corner.
- Times are guesses from the kind of road. No hills, no traffic. On foot and by bike, quiet streets count as a little shorter than busy ones, so the way isn't always the shortest.
- Buses and trains: only what an agency publishes, and only as planned. At most two changes and stops within 1,300 m (0.8 miles) of each end. A change needs two minutes beside the walk. Up to 5,000 stops on a map. Looking for a ride reads up to 2 MB from storage in a dense city, so it can take a few seconds or more on a device.
- Whether a map is in the United States or the United Kingdom is told from a rough outline. Within a few kilometers of a border it can be wrong; Settings puts it right.
- A loop walk of 10 km in a dense city reads up to 15 MB from storage, so it can take a while on a device.
- A loop walk is a loop of about the length you asked for, not the prettiest one: Atlas doesn't know what is pretty. In a small village there may be none. A trip has ten stops at most.
- A walk from a GPX file loses its times and heights. One that leaves the map is cut to its first stretch on it.
- Opening hours are as good as what people wrote down in OpenStreetMap, and as old as your map. Rules for seasons, school holidays or "by appointment" aren't worked out; they are shown as written. Public holidays are mentioned, not known. The clock is the device's: if it isn't set, you choose the hour. Maps made before 0.5 have no list of what is near.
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
