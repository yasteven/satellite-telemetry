# API and operation guide

## REST API

| Method | Path | Result |
| --- | --- | --- |
| GET | `/telemetry` | Array of stored entries; filtered total in `X-Total-Count` |
| POST | `/telemetry` | `201`, created entry and `Location` header |
| GET | `/telemetry/{id}` | One reading by generated UUID; `404` if missing |
| DELETE | `/telemetry/{id}` | `204`; `404` if missing |
| GET | `/health` | Service status and stored entry count |
| GET | `/satellites` | Catalog identities, epochs and feed status |
| GET | `/scene` | Predicted positions, updated locally once per second |
| GET | `/satellites/{noradId}/track` | 181 points over one orbital period |
| POST | `/satellites/{noradId}/sample` | Store a predicted state with unknown health |

The required API works with `SATELLITE_FEED=off`, the default for plain
`cargo run` / `./run.sh run`. Demo and container commands select archive mode.

```sh
curl -i http://localhost:8080/telemetry \
  -H 'Content-Type: application/json' \
  -d '{"satelliteId":"SAT-001","timestamp":"2026-12-04T20:00:00Z","altitude":420,"velocity":7.66,"status":"healthy"}'

curl 'http://localhost:8080/telemetry?satelliteId=SAT-001&status=healthy&limit=20&offset=0&sortBy=altitude&order=asc'
```

Filters combine with AND and are exact/case-sensitive after trimming. Pagination
follows filtering/sorting: `limit=1..1000`, nonnegative `offset`; no limit returns
all matches. Sorting is numeric or by timestamp instant, with UUID ties. Default
is `timestamp` descending. Track requests accept an optional RFC3339 `timestamp`,
otherwise using the scene clock.

The request schema is the five customer fields. Responses add `id`, `source` and
optional `orbit` metadata. The reading ID is a UUID; one satellite can have many
readings. Errors use `{"error":{"code":"...","message":"..."}}`.

## Assumptions and data semantics

- Altitude is positive, finite **km**; velocity is positive, finite **km/s**.
  Predictions use WGS84 ellipsoid height and TEME inertial speed, not ground speed.
- Timestamps use ISO 8601/RFC3339 with `Z` or a UTC offset. Responses normalize to
  UTC; the form's datetime input is explicitly UTC.
- IDs/status are trimmed, reject controls, and allow 64/32 UTF-8 bytes. Unknown
  JSON/query fields are rejected. JSON bodies are limited to 8 KiB.
- Storage is an actor-owned in-memory map, default capacity 100,000. Capacity gives
  `409`; readings are never silently evicted. Restart clears the log (archive mode
  then seeds its five initial samples again).
- Catalog-derived states are **SGP4 predictions**, not received spacecraft
  telemetry. Source and epoch are retained. Three-day-old elements are flagged;
  predictions beyond seven days from epoch are refused. Archive age is measured
  against the displayed replay clock. Restarting begins the archive again.
- Coordinates include TEME and approximate pseudo-Earth-fixed (PEF) vectors.
  UTC approximates UT1 and polar motion is omitted. This is a demo visualization,
  not precision navigation. See [architecture](architecture.md).
- Authentication and disk persistence are outside this exercise. Listeners and
  container ports default to loopback. Retrying POST after losing a response can
  create another entry; no idempotency keys are implemented.


## Settings

| Variable | Default / purpose |
| --- | --- |
| `BIND_ADDR` | `127.0.0.1:8080`; container uses `0.0.0.0:8080` |
| `MAX_ENTRIES` | `100000`, permitted range 1–100000 |
| `SATELLITE_FEED` | `off`, `demo`, or a small CelesTrak group |
| `SATELLITE_CSV` | Local CSV instead of a feed |
| `FRONTEND_DIR` | `frontend/dist`; container uses `/app/frontend` |
| `FRONTEND_ORIGIN` | Optional single CORS origin; Vite proxy does not need it |
| `API_URL` | Tool HTTP destination, default `http://127.0.0.1:8080` |
| `RUST_LOG` | Service info logging |

Sources and attribution: [docs/data-sources.md](data-sources.md).

[Back to README](../README.md).
