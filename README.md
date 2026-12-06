# Sat-Tel

**Repository:** [yasteven/satellite-telemetry](https://github.com/yasteven/satellite-telemetry)


Satellite telemetry dashboard: a **React / TypeScript** cockpit with independent **Rust / Axum**
and **Python / FastAPI** REST APIs. The table supports filtering, adding, deleting, sorting and pagination.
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

Open [localhost:8080](http://localhost:8080). Compose runs the Rust API, Python API,
Rust recording service and a gateway. Use **Rust / Python** in the header to select
the telemetry store; recordings are shared. The Dockerfiles use Alpine runtime
images and non-root users. `docker-build` / `docker-run` retain the standalone
Rust cockpit workflow. The developer tool also accepts `CONTAINER_ENGINE=podman`.
For live data: `SATELLITE_FEED=stations docker compose up`.

## Native LAN throughput test

The preferred throughput tester runs as a **native Rust release binary on a
separate LAN machine**, with persistent HTTP connections and multiple CPU
threads. It prints a comparison table and saves an HTML report; JSON is optional.

```sh
# Jetson: existing backend images, direct LAN listeners, four-CPU allowance each
./run.sh bench-host up --bind 192.168.1.50
# Separate LAN computer after cloning this repository
./run.sh bench-lan --host 192.168.1.50 --threads 12
```

Replace the example IP with the Jetson's LAN address. The [LAN benchmark guide](docs/lan-benchmark.md)
covers setup, host CPU/throttling monitoring, methodology, limitations and tests.
The existing in-cluster Python rig remains available for contract checks and
historical comparison; its single-process load loop can limit throughput.

## Python, Minikube and recording

The Python service implements the same telemetry API and satellite scene/track
extensions. The cockpit includes **screen + microphone recording**, continuous
upload to a separate Rust container, and saved-session selection/playback. Both
backends share one contract suite and a containerized throughput rig.

```sh
./run.sh minikube-up          # start profile, build images, deploy
./run.sh minikube-open        # keep localhost:8080 port-forward running
# Another terminal:
./run.sh minikube-bench       # contract checks, then throughput Job
./run.sh minikube-bench-logs
```

The [bonus guide](docs/bonus.md) covers setup, backend parity, benchmark settings,
recording storage/protocol, local development and all new commands. It is also a
page in the cockpit README view. Stop a recording before switching backend.

```sh
./run.sh python-setup         # Python 3.12+ virtual environment
./run.sh bonus-check          # Python tests + shared API/recording contract
./run.sh bonus-e2e            # browser recording/playback and Python cockpit
```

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
