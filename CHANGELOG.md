# What's new

## 0.3.0: Maps on the device

- A page of maps (F1, Maps): the island and every map you brought, with size and date. Enter opens one. D deletes one, after asking.
- `atlas-send` on your computer hands a map over on your own network, encrypted, with a one-time code. If the line breaks, it goes on where it was. Every byte is checked before the map is offered.
- **Type a zip code and some miles on the Precursor**, and your computer looks the place up, fetches its streets, makes the map and sends it. Or on the computer: `atlas-send --zip 02903 --miles 1 --lan`.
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
