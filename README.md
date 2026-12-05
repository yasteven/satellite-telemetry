# Sat-Tel

**Repository:** [yasteven/satellite-telemetry](https://github.com/yasteven/satellite-telemetry)

Satellite telemetry dashboard: a **React / TypeScript** cockpit and a **Rust / Axum**
REST API. The table supports filtering, adding, deleting, sorting and pagination.
A browser-rendered WebGPU globe and 2D ground-track map share satellite selection,
with WebGL2 fallback. Click the **Sat-Tel** title to switch between the cockpit and
this README; selections, camera position, display options and filters are retained.

## Run locally

Requirements: current stable Rust, a C compiler, Node.js 24 and npm. On Ubuntu,
install `build-essential` and `ca-certificates` for the Rust TLS dependency.
Run from the project root:

```sh
./run.sh setup
./run.sh demo
```

Open [localhost:8080](http://localhost:8080). The archive demo uses bundled real
CelesTrak elements for ISS, Hubble, Tiangong, Terra and Envisat, plus a Natural Earth
map. Its clock starts at **2026-12-04 20:00 UTC**. It needs no network after setup.
Ctrl+C stops the server. The distribution also includes a built frontend.

For separate development servers:

```sh
# Terminal 1 — Rust API on :8080
SATELLITE_FEED=demo ./run.sh run
# Terminal 2 — React hot reload on :5173; API requests are proxied
./run.sh web-dev
```

Direct commands: `cargo run --locked` starts the API with an empty store and the
orbital feed disabled; `npm --prefix frontend ci` installs frontend dependencies;
`npm --prefix frontend run dev` starts Vite. Build the UI with
`npm --prefix frontend run build` before serving it from Axum.

For current orbital predictions, `./run.sh live` selects CelesTrak's stations
catalog. The log starts empty; add a reading or record a predicted sample.
Catalogs refresh every two hours. Reuse the archive during repeated development.

## Approach and assumptions

- Two actors own the telemetry store and orbital catalog. Bounded typed mailboxes
  and completion lanes keep I/O waits outside their `select!` callbacks.
- Telemetry uses an in-memory map shared across requests. Restart clears it;
  archive mode seeds five readings once at startup. Deletion stays deleted during
  runtime. At the default 10,000-entry limit, inserts return an explicit error.
- Timestamps require ISO 8601/RFC3339 with a timezone and display in UTC. Altitude
  is positive km; velocity is positive km/s. Both frontend and backend validate.
- A reading has its own UUID. `satelliteId` identifies a satellite and may be any
  nonblank ID. Filters use exact matching; health status is an extensible string.
- Orbital states are **predictions**, with unknown health, labelled source and
  element epoch. They are separate from submitted telemetry. Graphics run on the
  client; the backend needs no GPU. WebGPU needs HTTPS or localhost.

See the [API guide](docs/api.md), [architecture](docs/architecture.md), and
[data sources](docs/data-sources.md) for endpoint details and orbital conventions.

## Docker

```sh
docker compose up --build
# Or:
./run.sh docker-build
./run.sh docker-run
```

Open [localhost:8080](http://localhost:8080). The multistage build tests and compiles
the frontend and backend. The final Alpine container runs as a non-root user and
serves both from Axum. For live data: `SATELLITE_FEED=stations docker compose up`.
The developer tool also accepts `CONTAINER_ENGINE=podman`.

## Testing and developer tools

```sh
./run.sh check          # formatting, Rust checks/tests, UI tests and build
./run.sh lint           # strict Clippy
./run.sh fmt            # Rust, TypeScript and CSS formatting
./run.sh export-source  # timestamped source dump under info/

# Install Chromium once, then run browser/API workflows:
npm --prefix frontend exec -- playwright install chromium
./run.sh e2e
```

Direct tests: `cargo test --locked` and `npm --prefix frontend test`.
`./run.sh` opens the developer menu. Browser tests start their own archive backend
on port 18080. Set `PLAYWRIGHT_CHROMIUM_EXECUTABLE=/path/to/chromium` to use an
existing browser. For the optional WebGPU test:
`TEST_WEBGPU=1 npm --prefix frontend run test:e2e -- webgpu.spec.ts`.

The [validation record](VALIDATION.md) states what was tested and where. Docker
execution, ARM64 and physical GPU/touch behavior still need target-machine checks.

## Requirements and submission

The required API and frontend features are implemented, along with the listed
pagination, tests, Docker, sorting, errors and loading bonuses. See the
[requirements checklist and next steps](docs/requirements.md) for the audit.

**Submission remaining:** verify the container on the target host, complete the client-browser review, and tag the submission. A hosted HTTPS demo is optional.
