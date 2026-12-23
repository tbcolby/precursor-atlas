# What's new

## 0.2.0: Real maps

- `bake` reads OpenStreetMap's packed files (`.osm.pbf`) as well as `.osm`, and keeps just the part you want: `--around 51.5,-0.12 --km 15`. Streets, woods and coast are cut cleanly at the edge, and you can walk right up to it.
- A large extract is read block by block. Cutting a town out of an invented region of 24 million points took under 90 MB of memory.
- Maps too large for the device say so, and suggest a smaller distance.
- Every map keeps its own place, way and pins. Go to another and back, and you're where you were.
- Making a map of a large town is several times faster.

## 0.1.0: Atlas

- An engraved map, a search that forgives, ways by foot, bike and car, and the next turn in large letters.
