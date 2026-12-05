# GP fixture

`stations-20261204.csv` contains the ISS (25544) and CSS Tianhe (48274) rows from
the public [CelesTrak stations GP CSV](https://celestrak.org/NORAD/elements/gp.php?GROUP=stations&FORMAT=csv),
retrieved on 2026-12-04. Original element epochs are retained. It is test data,
not a continuously updated catalog.

Orbit unit tests propagate at fixed times relative to those original epochs.
One HTTP integration test explicitly shifts the epochs in a temporary synthetic
copy to test sampling without depending on the day the test is run. It never
changes this fixture or treats that synthetic copy as a fresh observation.
