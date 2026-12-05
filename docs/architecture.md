# Browser cockpit and actor backend

This independent demo retains SOLS-style ownership and developer-tool conventions.
Axum runs on the CPU. React/TypeScript owns the cockpit, and all rendering, camera
state and input handling live in the browser. There is no server render/video layer.

```mermaid
flowchart TD
    UI["React cockpit"] -->|"REST"| API["Axum handlers"]
    UI -->|"snapshots and controls"| VIEW["TypeScript viewport"]
    VIEW -->|"selection"| UI
    API -->|"commands / replies"| STORE["Telemetry actor"]
    API -->|"commands / replies"| ORBIT["Orbit actor"]
    ORBIT -->|"owned jobs"| WORK["Catalog I/O / track computation"]
    WORK -->|"completion lanes"| ORBIT
```

## Backend ownership

- `TelemetryActor` owns a `BTreeMap<Uuid, Telemetry>`. HTTP handlers hold a sender.
  List/get/insert/delete/count commands return typed oneshot replies.
- `OrbitActor` owns elements, propagation constants, scene snapshots, timers,
  diagnostics and worker sets. Its select lanes handle commands, refresh ticks,
  fetch completions, track completions, scene ticks and shutdown. Callbacks are
  synchronous: no `.await` or blocking I/O inside them.
- One tracked asynchronous worker handles catalog I/O. Track requests use owned
  `JoinSet::spawn_blocking` jobs, bounded to four jobs and 181 points each. Replies
  are sent from the completion lane. Running blocking jobs finish their bounded
  calculation during shutdown; they cannot be forcibly cancelled mid-calculation.
- Current-frame propagation is bounded to 128 satellites at 1 Hz. CRUD is
  independent of the feed. Filtering/sorting runs inside the telemetry actor,
  appropriate for this bounded demo store.
- Mailboxes contain 128 commands. `try_send` reports overload immediately; HTTP
  handlers may await a oneshot with a three-second timeout. A cancelled request
  skips mutation if its reply receiver was already closed at dispatch. Losing a
  response after mutation does not undo that mutation.
- The runtime supervises both actors and coordinates graceful shutdown. No
  application-level Mutex/RwLock state containers are used; this does not claim
  that Tokio or its channels have no internal synchronization.

## Frontend ownership

`App` owns selected satellite, view mode, toggles, paused snapshot, query and
mutation feedback. Components own the dialog, table and viewport mount boundary.
`api.ts` centralizes timeouts/errors; hooks cancel stale requests and avoid overlap.

`ViewportController` owns Three.js objects, cameras, OrbitControls, GPU resources,
raycasts, resizing and animation. React sends snapshots/options and receives
selection events; it does not update per frame. The graphics code loads separately
so table and forms can start first. WebGPU is preferred, with WebGL2 fallback.
One renderer switches between perspective 3D and orthographic 2D scenes.

Controls are orbit/pan/zoom, object focus/follow, reset and touch gestures. This
small browser implementation is inspired by the SOLS cockpit; it does not import
Hagi, Makepad, WASM Rust or SOLS network services.

Scene polling is 1 Hz (five seconds in hidden tabs), scheduled after completion.
Errors retain the last successful scene. Pause freezes only the displayed snapshot.
Paths refresh at most every 30 seconds or on selection changes. Table queries use
server filtering/sorting/pagination; AbortController prevents stale results from
overwriting newer queries. Manual entries have no fabricated positions.

## Coordinates and time

`/scene` declares Earth origin, TEME `positionKm`/`velocityKmS`, PEF
`earthFixedPositionKm`, geodetic `latitude`/`longitude` in degrees, WGS84 radii,
km/km/s units, UTC timestamp, element epoch and source. Longitude is east-positive
in [-180,180]. PEF rotates TEME by GMST, approximating UT1 with UTC and omitting
polar motion. It is not a full ITRF precision transformation.

The browser maps PEF `[x,y,z]` to Three's Y-up `[x,z,-y]`, scaled by equatorial
radius. The flat view maps longitude horizontally and latitude vertically. Each
path point uses its own future timestamp for the Earth rotation. Thus the 3D line
is a trajectory relative to rotating Earth, not a closed inertial ellipse. Flat
tracks interpolate/split date-line crossings at opposite map edges.

The track endpoint covers one mean-motion period using 181 points. Supported
periods are one minute to two days, subject to the seven-day element age rule.
Health is not inferred from propagation success or altitude.

Archive mode uses unmodified bundled elements and a replay clock. Live/CSV modes
use current UTC. Only archive mode seeds readings, once before startup. Scene
updates never add or restore telemetry history.

## Documentation view

The Sat-Tel title toggles between cockpit and documentation without navigation or
page reload. The cockpit remains mounted so camera, selection and filters survive.
Its animation loop stops while hidden. README and linked Markdown guides are
imported from the repository at build time; there is no separate copy to maintain.
React Markdown renders GFM tables and code blocks with raw HTML disabled. Local
document links stay in the view, and external links open in a separate tab.

## Deployment

Vite proxies API requests during development. Production Axum serves the built
index at `/` and bundles under `/assets`. Unknown API routes retain JSON errors.
One Alpine container holds the Rust binary, CA certificates and static frontend;
Node is only present in the build stage.
