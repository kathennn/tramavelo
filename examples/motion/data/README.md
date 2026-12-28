# Map data

`ne_50m_land.geojson` is Natural Earth 1:50m land polygons
(https://www.naturalearthdata.com/), taken from the `natural-earth-vector`
repository. Natural Earth is public domain: no permission is needed to use,
copy or redistribute it, and no attribution is required (we credit it here
anyway).

`examples/motion/story-map-route.json` was generated from it with a
Pacific-centred equirectangular projection: rings unwrapped across the
antimeridian, clipped to the map window and simplified to about 1.4 px. The
scene embeds the resulting outlines, so rendering it needs no data file; this
file is only needed to regenerate the map.
