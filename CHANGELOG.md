# What's new

## 0.10.0: A whole region at once

- **Large letters**: F1, Settings, Large letters. On every page and on the map. Pages show a little less at once, and nothing touches or runs off.
- **Several zip codes, one map**: type up to four in the zip code line, like `12345 12346`, or `atlas-send --zip 12345,12346`. The map goes your miles past all of them. If they are too far apart for one, it says so.
- **Several files, one map**: `bake north.osm.pbf both.map "Name" --and south.osm.pbf`, as many as you like. Streets and ways go on from one to the next as if they had never been apart.
- **Moving the map is quicker**: a step in a dense town takes about half the work it did, for the same picture. On the invented big town 53% less, on a map of a real city center 38%.
- Loop walks are found with less reading. In dense towns, where 0.9 read 10 to 66 MB for one, it is now 2.5 to 15 MB. One that was found at the first try reads as much as before.
- Hints at the foot of a page that had no room are left out, instead of running into each other.
- Get your maps as before; nothing about them has changed.

## 0.9.0: Keeps up with you

- On foot, the motion sensor feels your steps. The page for walking counts down to the next corner, a mark comes nearer in the picture, and the map shows where you are along the way.
- When your steps say that you are past a corner, it goes on to the next one and tells you. Left takes it back, and then it waits for your Enter.
- Enter at a corner puts everything right, as before. Atlas learns from it how long your steps are.
- Up and down move the mark a little along the way or back, by hand. That works by bike, by car and in the browser too.
- Settings turns the counting off. Only the length of a step is kept.
- How long the stretch to a corner is now stands in its picture, with or without a sensor. On this page up and down used to do the same as left and right.

## 0.8.0: Buses and trains without a signal

- F1, Buses and trains: the stops around the cross and their lines. Enter shows what leaves next, and Enter again where it goes and when it gets there. Left and right ask about another hour.
- On any way, B looks for the same by bus and train, with up to two changes and the walks between them. Left and right take the ride before and the one after. Enter on a walk shows the way to the stop.
- The times come from the file your transit agency publishes: `--times gtfs.zip` with `bake` or `atlas-send`. When a timetable has run out, the page says so. The island has its own buses, a train and a ferry.
- **Miles and feet** by itself on maps of the United States and the United Kingdom, kilometers elsewhere: turns, the scale, what's near, loop walks, measuring, heights. Hours are 6 pm or 18:00 the same way. F1, Settings changes both.
- American words and spelling: Pharmacies, Restrooms, ATMs, bike shop. The old words still find things.
- Dense towns: looking around reads six times less from storage than in 0.7 (from 7.5 MB to 1.3 MB for 33 pictures of an invented town), and 14 times less on a real map of a city center. Only the ground that comes into view is drawn anew.
- Getting a map: the page says how long is left. As soon as all of it is there you can use it, and Atlas checks it meanwhile. If the battery gives out at any point, it goes on where it was.
- The menu has a new line, Buses and trains, after Settings. Settings has the place of Distances.

## 0.7.0: Four ways to look at it

- F1, How the map looks. Up and down try each one on the map itself, Enter keeps it, Backspace leaves it as it was.
- **Engraved** is the map as it was. **Bold** is for bright sun: thick black streets with their names in white, and little else. **Night** is white on black on every page, with thin lines. **Hiking** shows paths in thick dashes, from further away than the others do, and tops with their height, springs, taps and camp sites before shops.
- The line under the cross says how high a top is, in metres or feet.
- The sign and the name of a place you looked for no longer vanish under the cross.
- Heights come from OpenStreetMap where someone wrote them down. One that could mean two things, like "1,352" without a unit, is left out.
- Get your maps again for heights and for paths from far away. Maps made before 0.7 open as before and have all four looks.

## 0.6.0: Trips

- F1, Trips, Several stops: up to ten places, put in the best order and walked in one go, there and back or to the last. Enter on any place of the map adds it as a stop. At each stop the page for walking says so.
- F1, Trips, A round walk: say how long, and Atlas finds a loop by streets and paths that walks as little as it can twice. N shows another.
- S keeps a way with a name of your own, up to 20 trips. They are saved with their map.
- GPX files in and out. `atlas-send walk.gpx --lan` hands over a walk that someone recorded or drew; it follows the streets of your map where it can, and is drawn as a line where it can't. G on a way gives it to your computer as a GPX file.
- If you are lost on a trip, the new way still goes by the stops that are left.
- GPX needs a map made by 0.6 or later: older ones don't say where on the globe they are.

## 0.5.0: What's near, and open

- F1, What's near: water to drink, toilets, something to eat, groceries, chemists, doctors, stations, money and benches, each with the nearest one and how far it is.
- Lists say when a place closes or opens. O leaves only what is open now, and left and right ask about another hour: what will be open at six?
- The card of a place has its hours for the whole week. What can't be worked out is shown as it was written, and what nobody wrote down is called not known.
- Getting a map: storing it is quicker, for the storage puts its tables in order once for each megabyte instead of every 4 KB. A computer that falls silent is given up after a minute; before, Atlas could wait for ever. If the storage asks about free space, the page says what matters.
- Benches, taps, springs, food shops and cash machines are on the map, from close by.
- Get your maps again to have this: maps made before 0.5 open as before, but have no such lists.

## 0.4.0: The real world is messy

- Turns read like a person would say them. A pavement takes the name of its street, and a few metres over a crossing are no turn of their own.
- Names in letters the device can't draw are shown by their English or international name, or by the road's number.
- Roads not built yet, or given up, stay off the map. Nobody is sent up a private drive, or on foot onto a road for cars only.
- Footpaths that stop just short of the street are joined to it, and streets that meet exactly meet. Paths that hang on nothing are drawn, but no way starts there.
- Lakes and woods whose outline runs off the map, or has a gap, are mended where that is safe and left out where it isn't.
- Dense towns are drawn in a lighter tone, with more street names. No name has the cross through its letters.

## 0.3.0: Maps on the device

- A page of maps (F1, Maps): the island and every map you brought, with size and date. Enter opens one. D deletes one, after asking.
- `atlas-send` on your computer hands a map over on your own network, encrypted, with a one-time code. If the line breaks, it goes on where it was. Every byte is checked before the map is offered.
- **Type a zip code and some miles on the Precursor**, and your computer looks the place up, fetches its streets, makes the map and sends it. Or on the computer: `atlas-send --zip 12345 --miles 1 --lan`.
- The map you had open is open again next time. If it is in a compartment that is closed, you see the island until you open it.
- Maps of dense, large towns are made much faster.

## 0.2.0: Real maps

- `bake` reads OpenStreetMap's packed files (`.osm.pbf`) as well as `.osm`, and keeps just the part you want: `--around 51.5,-0.12 --km 15`. Streets, woods and coast are cut cleanly at the edge, and you can walk right up to it.
- A large extract is read block by block. Cutting a town out of an invented region of 24 million points took under 90 MB of memory.
- Maps too large for the device say so, and suggest a smaller distance.
- Every map keeps its own place, way and pins. Go to another and back, and you're where you were.
- Making a map of a large town is several times faster.

## 0.1.0: Atlas

- An engraved map, a search that forgives, ways by foot, bike and car, and the next turn in large letters.
