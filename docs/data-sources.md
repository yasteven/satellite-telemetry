# Bundled data and attribution

## Satellite elements

`assets/demo-orbits-20261204.csv` contains five unmodified records selected from
CelesTrak's visual group CSV downloaded on 2026-12-04:

https://celestrak.org/NORAD/elements/gp.php?GROUP=visual&FORMAT=csv

| NORAD | Name | Element epoch, UTC |
| --- | --- | --- |
| 25544 | ISS (ZARYA) | 2026-12-04 13:17:03.930144 |
| 20580 | HST | 2026-12-04 09:40:19.290720 |
| 48274 | CSS (TIANHE) | 2026-12-04 11:20:13.214688 |
| 25994 | TERRA | 2026-12-04 19:37:50.511072 |
| 27386 | ENVISAT | 2026-12-04 14:48:10.885824 |

Demo readings are derived predictions, not spacecraft measurements. Health is
unknown. The UI identifies the archive date and prediction source. The separate
backend test fixture under `tests/fixtures` retains its recorded epochs.

- GP format: https://celestrak.org/NORAD/documentation/gp-data-formats.php
- Provider usage policy: https://celestrak.org/usage-policy.php
- Propagator: https://docs.rs/sgp4/2.4.0/sgp4/

Live mode fetches at startup and every two hours. Reuse archive/local snapshots
for development. Failed refreshes keep the last good catalog and report errors.

## World map

`frontend/src/viewport/land.json` extracts polygons and their holes from Natural
Earth's 1:110m land GeoJSON downloaded 2026-12-04:

https://raw.githubusercontent.com/nvkelso/natural-earth-vector/master/geojson/ne_110m_land.geojson

Natural Earth data is public domain:
https://www.naturalearthdata.com/about/terms-of-use/

`texture.ts` draws the polygons into a local CanvasTexture used by both views.
There are no runtime tile/texture downloads or map API keys. Lighting and
background stars are decorative, not computed solar illumination or a star catalog.
