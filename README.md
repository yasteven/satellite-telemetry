# Sat-Tel

![Sat-Tel](docs/images/sat-tel-demo-20261207.webp)


WAIT! Don't waste your time reading this and searching through code. Instead, I do that for you in this video:

https://www.youtube.com/watch?v=HOcEq0_WPoA

First few minutes are rambling and referencing this README. 
Basically: Test was strict on backend with the REST API and lax with the technology; I went with Axum Rust and used a strict lock-free async actor architecture. 1st commit of this project is that initial working version. This version included Kubernetes setup and a Fast API phython-based version of the backend. 

@2:40, I show the backend responding as specified to a test suite for the scope of the REST API 

@7:00, I show the result of throughput testing of Rust vs Python on the backend as docker containers in Minikube. Rust ~2-10x better performance.


Throughout the video, I show the frontend being used; the specified telemetry record adding happens at 14:37 

@8:35, I explain why I wanted video record/playback/download functionality. This youtube video is such a recording; My webcam video is displayed on one side of the selected satellite, playback of screen + audio capture videos can be projected onto the earth from a selected satellite. 

@10:49, You have a glimpse at a recording of a 5k satellite simulation.

Here I show the app looks great on mobile also: 

https://www.youtube.com/watch?v=G-M9it-UVOk


## Customer requirements and Docker quickstart

This v0.6 submission includes the React/TypeScript cockpit, independent Rust/Axum
and Python/FastAPI telemetry APIs, Kubernetes manifests, throughput testing and
basic screen/microphone recording with playback.

**Prerequisites: Docker Engine with the Docker Compose plugin. No host Cargo,
Rust, Node.js or Python installation is required for these commands.** Compilers
and frontend dependencies run inside the build containers.

From this repository, build and start the complete application in one line:

```sh
docker compose up --build -d
```

Open **http://localhost:8080**. The header's Rust/Python selector chooses the API.
Both APIs have independent in-memory stores; restarting an API clears its
telemetry. Bundled archive data works without a live satellite-data connection.
Recordings use a separate service and persistent volume. Rendering runs in the
browser; the backend does not require CUDA or a GPU.

| Required backend behavior | Implementation |
| --- | --- |
| GET /telemetry | List readings; optional exact satelliteId/status filters combined with AND |
| POST /telemetry | satelliteId, timestamp, altitude, velocity and status; 201 plus UUID and Location |
| GET /telemetry/:id | Retrieve the saved reading; 404 for an absent UUID |
| DELETE /telemetry/:id | 204; the reading remains deleted for this API session |
| Runtime storage | In-memory data shared across requests; no persistence across API restarts |
| Timestamp validation | ISO 8601/RFC3339 with an explicit timezone, normalized to UTC |
| Measurement validation | Finite, positive altitude (km) and velocity (km/s) |
| Bonuses | Pagination with limit/offset and X-Total-Count, API tests and Docker |

The frontend displays all five fields, filters by satellite ID and health,
validates additions, deletes readings, sorts and paginates, and shows loading and
request errors. Component and browser tests are included. The [requirements
checklist](docs/requirements.md) links the implementation and remaining manual
verification. The [API guide](docs/api.md) describes assumptions and examples.

To exercise the demo, switch APIs; add a valid reading; try an invalid timestamp
or non-positive measurement; apply both filters; sort/page; retrieve its UUID
through GET /telemetry/:id; then delete it and confirm GET returns 404.

### Optional address, port and data changes

Use another local port (for example when Minikube already occupies 8080):

```sh
SAT_TEL_PORT=8082 RECORDING_ORIGIN=http://localhost:8082 docker compose up --build -d
```

Expose the viewer on the host's LAN interface instead of loopback:

```sh
SAT_TEL_BIND=0.0.0.0 docker compose up --build -d
```

Open http://HOST_LAN_IP:8080 on another device. Camera/microphone, screen capture
and WebGPU need a supported browser and a secure context; LAN HTTP does not have
localhost's exception. For an HTTPS gateway, set RECORDING_ORIGIN to its exact
browser origin. Public orbital predictions can be selected with:

```sh
SATELLITE_FEED=stations docker compose up --build -d
```

Inspect or stop the containers without removing the recording volume:

```sh
docker compose ps
docker compose logs --tail=100
docker compose down
```

### Container tests and throughput demonstration

The Rust image build runs Rust API tests and frontend component tests/build.
With the application running, build/run the shared API contract and throughput
rig (both Rust and Python targets) in containers:

```sh
docker compose --profile bench build test-rig && docker compose --profile bench run --rm test-rig
```

Read the terminal comparison or **http://localhost:8080/benchmarks/latest.html**.
The in-container Python load generator is a demonstration, not the preferred
maximum-throughput measurement. The [LAN benchmark guide](docs/lan-benchmark.md)
describes the native external tester and measured Kubernetes comparisons.
See [VALIDATION.md](VALIDATION.md) for actual test evidence and platform limits.

The sections below describe the architecture and optional developer workflows;
their host toolchains are unnecessary for the Docker launch above.

---

**Repository:** [yasteven/satellite-telemetry](https://github.com/yasteven/satellite-telemetry)

Satellite telemetry dashboard: a **React / TypeScript** cockpit with a primary
**Rust / Axum** backend and an independent **Python / FastAPI** implementation of
the same REST API. The table supports filtering, adding, deleting, sorting and pagination.
A browser-rendered WebGPU globe and 2D ground-track map share satellite selection,
with WebGL2 fallback. Click the **Sat-Tel** title to switch between the cockpit and
this README; selections, camera position, display options and filters are retained.

**README >**, **COCKPIT**, **WATCHME ▶**, **RECORD 📷** and **FLIP 🪞 >** share
one compact header group directly beside the title. WATCHME opens saved playback;
RECORD / **STOP 🔴** controls capture; FLIP moves both information panes. Manual readings and mean orbital
elements are editable in the selected-satellite pane. See the
[cockpit controls and viewer load test](docs/cockpit-update.md).

## Why Rust

The main reasons are **performance and compile-time safety guarantees**. The LAN
comparison below shows substantially higher throughput and lower latency from
this Rust backend. Rust's [ownership and borrowing rules](https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html)
enforce memory safety, and its [concurrency type checks](https://doc.rust-lang.org/book/ch16-00-concurrency.html)
prevent data races in safe Rust. Actor-owned state and typed messages make the
service's ownership and concurrency boundaries explicit.

A secondary benefit is **AI-assisted development**: strong types, explicit error
handling and compiler feedback help catch invalid generated code before it runs,
making it easier to develop and review correct implementations. This is an
engineering reason for the choice, not a measured AI-accuracy result. Validation
and tests still establish the application behavior.

The customer allows a backend framework of our choice. FastAPI provides a
separate Python version for API parity and a measured implementation comparison.

## Optional native development (host toolchains)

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
  runtime. At the default 100,000-entry limit, inserts return an explicit error.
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

Measured on **2026-12-06**: both backends stayed in Kubernetes on the ARM64 Jetson;
a separate x86_64 LAN machine generated requests with 12 native tester threads.
All **54 trials / 2,889,681 measured HTTP requests completed with zero errors**.
At 128 simultaneous connections, aggregated over three repeats:

| Workload | Rust requests/s | Python requests/s | Rust / Python |
| --- | ---: | ---: | ---: |
| GET one reading | 19,718.0 | 1,507.4 | 13.1× |
| Filtered, sorted list | 8,093.4 | 1,176.9 | 6.9× |
| Create → read → delete | 19,754.0 | 1,545.0 | 12.8× |

Each API had a **four-CPU allowance**. Rust used four Tokio threads; Python used
one Uvicorn worker to preserve one coherent in-memory store. These are equal CPU
ceilings, not equal use of four cores. CRUD counts HTTP requests: completed
three-request transactions were **6,584.7/s vs 515.0/s** at this concurrency.
Rust led at all three tested connection counts. The [full results and methodology](docs/lan-benchmark.md)
include every 8/32/128-connection result, latency, and the captured terminal log.
These measurements compare the shipped configurations, not every Rust/Python design.

The preferred throughput tester runs as a **native Rust release binary on a
separate LAN machine**, with persistent HTTP connections and multiple CPU
threads. It prints a comparison table and saves an HTML report; JSON is optional.

```sh
# Jetson 10.0.0.14: expose the existing Kubernetes APIs to tester 10.0.0.13
./run.sh minikube-lan up --bind 10.0.0.14 --client 10.0.0.13
# Separate LAN computer after cloning this repository
./run.sh bench-lan --host 10.0.0.14 --threads 12
```

These are the addresses used for the measured run; change them for another LAN. Keep the
backends in the existing Minikube profile. The [LAN benchmark guide](docs/lan-benchmark.md)
covers setup, host CPU/throttling monitoring, methodology, limitations and tests.
The existing in-cluster Python rig remains available for contract checks and
historical comparison; its single-process load loop can limit throughput.

## Populate the viewer from the LAN tester

From the project root on the Jetson (**10.0.0.14**), start the existing profile,
restore LAN access, rebuild/deploy the full stack and keep the cockpit forwarded:

```sh
minikube -p sat-tel start && ./run.sh minikube-lan up --bind 10.0.0.14 --client 10.0.0.13 && ./run.sh cockpit all
```

Leave that terminal running and open **[localhost:8080](http://localhost:8080)**
on the Jetson. From the updated clone on the tester (**10.0.0.13**):

```sh
./run.sh telemetry-load --host 10.0.0.14 --count 10000 --threads 12 --connections 128
```

This inserts **10,000 readings into each backend**, testing them sequentially,
with 12 client threads and 128 persistent connections. It leaves the readings in
place and prints a readable write/read performance report. Refresh the telemetry
log, select Rust or Python, then test paging, sorting and filtering. A fresh
archive store shows **10,005 total readings** including its five seed entries.
Rebuild/restart before loading: an API restart clears its in-memory readings.
See the [viewer load guide](docs/cockpit-update.md) for smaller runs and scoped cleanup.

## Python, Minikube and recording

The Python service implements the same telemetry API and satellite scene/track
extensions. The cockpit includes **screen + microphone recording**, continuous
upload to a separate Rust container, and saved-session selection/playback. Both
backends share one contract suite and a containerized throughput rig.

```sh
./run.sh cockpit             # rebuild shared UI/Rust, deploy, wait, then port-forward
# Include Python, recorder and gateway changes:
./run.sh cockpit all
# Another terminal:
./run.sh minikube-bench       # contract checks, then throughput Job
./run.sh minikube-bench-logs
```

Use `./run.sh cockpit` for the normal edit/build/open cycle on the existing
Minikube stack. It checks the local port and deployments, builds and loads the
Rust image (which serves both frontend views), restarts Rust, waits for Rust and
the gateway, and keeps **[http://localhost:8080](http://localhost:8080)** forwarded.
Leave that terminal running. Ctrl+C closes the forward; Minikube keeps running.
Stop an older `minikube-open`/`cockpit` forward before replacing it, or choose
another port with `COCKPIT_PORT=8082 ./run.sh cockpit`.

`cockpit all` builds all five images and restarts the four services; it does not
start a benchmark Job. Both commands retain the current CPU limits, environment,
LAN services and volumes. Restarted APIs lose runtime-only telemetry; saved
recordings persist. Stop an active recording before `cockpit all`. Any failed
step stops the sequence. For first-time cluster/deployment setup, run
`./run.sh minikube-up` once; `cockpit` expects that stack to exist and be running.

The [bonus guide](docs/bonus.md) covers setup, backend parity, benchmark settings,
recording storage/protocol, local development and all new commands. It is also a
page in the cockpit README view. Stop a recording before switching backend.

**Just viewing an already deployed build?** Run `./run.sh minikube-open` on the Jetson,
leave it running, and open **[http://localhost:8080](http://localhost:8080)** in
desktop Chrome. The benchmark ports 18080/18081 expose individual APIs; use the
gateway on 8080 for the complete cockpit and recording service.

In **WATCHME**, name the session, then click **RECORD** in the header. Choose a
screen/window or **This Tab / Sat-Tel**, and allow the microphone. Speak and move
the view for 20–30 seconds; the **received** counter should increase before
stopping. Click **STOP**, wait for **SAVED** / **ready**, then play the selected session
and check sound and seeking. Refresh the page to check that it remains listed.
The [bonus guide](docs/bonus.md) also covers viewing from the other LAN computer,
the complete manual acceptance pass, and rebuilding the bundled README.
Both backend views use the same frontend build through the gateway; only the
telemetry API changes. Use `cockpit` for frontend/Rust edits and `cockpit all`
when updating Python, the gateway or recording service too.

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

The [validation record](VALIDATION.md) distinguishes local automated checks from
the completed ARM64 Kubernetes/LAN run. A clean-clone Compose run, physical
screen/microphone permissions, and client GPU/touch behavior remain manual checks.

## Requirements and submission

The required API and frontend features are implemented, along with the listed
pagination, tests, Docker, sorting, errors and loading bonuses. See the
[requirements checklist and next steps](docs/requirements.md) for the audit.

**Submission remaining:** finish the real recording/playback and browser acceptance
pass, rehearse a clean-clone launch, and tag an accessible revision for submission.
A hosted HTTPS demo and its URL are optional.
