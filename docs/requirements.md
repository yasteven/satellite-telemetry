# Requirements and next steps

The required feature set and all listed implementation bonuses are present.
Remaining work is manual acceptance and submission preparation. The 2026-12-06
Jetson run exercised both ARM64 API containers in Kubernetes through the real
LAN path: 54 benchmark trials, 2,889,681 measured requests, zero errors. That
verifies deployment and throughput for the APIs; physical capture permissions
and the customer browser still need a manual pass.

The customer permits a backend framework of our choice; Python is an example,
not a mandatory language. Rust/Axum meets that requirement, and the separate
FastAPI implementation is an additional bonus. The repository is
[yasteven/satellite-telemetry](https://github.com/yasteven/satellite-telemetry);
an optional hosted demo URL is not set.

## Backend requirements

| Customer requirement | Status | Implementation / evidence |
| --- | --- | --- |
| GET /telemetry | Implemented | Returns all matching readings as an array; optional pagination. |
| Filter by satelliteId and status | Implemented | Exact filters combine with AND; filtering precedes sorting/paging. |
| POST /telemetry with five specified fields | Implemented | Validated request creates a reading UUID; returns 201 and Location. |
| GET /telemetry/:id | Implemented | Fetches the reading by UUID; missing IDs return 404. |
| DELETE /telemetry/:id | Implemented | Returns 204; deletion persists for the server session. |
| In-memory storage, runtime persistence | Implemented | Actor-owned map shared by HTTP requests; restart clears it. |
| Valid ISO 8601 timestamp | Implemented | RFC3339 subset with explicit timezone; responses use UTC. |
| Positive altitude and velocity | Implemented | Both must be finite and strictly greater than zero. |
| Framework, modular code and comments | Implemented | Axum routes, validation models, store/orbit actors and runtime modules. |
| Pagination bonus | Implemented | limit, offset and X-Total-Count. |
| API tests bonus | Verified | Unit and integration tests plus browser workflows against the real API. |
| Docker bonus | Verified on Jetson / Minikube | ARM64 API containers completed the real LAN run. Multistage builds and Compose instructions included; a clean-clone Compose walkthrough remains. |

## Frontend requirements

| Customer requirement | Status | Implementation / evidence |
| --- | --- | --- |
| Table with Satellite ID, Timestamp, Altitude, Velocity, Health Status | Implemented | Required columns plus provenance and delete action. Units and UTC are labelled. |
| Satellite ID and health filters | Implemented | Server-backed filters; changing filters resets pagination. |
| Add telemetry form | Implemented | Required fields, validation, pending state and retained inputs on errors. |
| Delete telemetry | Implemented | Row action, pending indicator, refreshed result set and errors. |
| Backend or mock integration | Implemented | Uses either independent Axum or FastAPI REST service. |
| Modern framework and state management | Implemented | React/TypeScript components and hooks. |
| Responsive, user-friendly UI | Implemented; target-device review pending | Desktop/mobile layouts, keyboard dialog controls and explicit empty/error states. |
| Validate before submitting | Verified | Calendar/timezone, positive measurements, IDs and status checks. |
| Sorting bonus | Implemented | Timestamp, altitude and velocity; numeric/instant comparison on the server. |
| API error handling bonus | Implemented | Connection errors, retained scene, retry and mutation feedback. |
| Component tests bonus | Verified | Form validation/retry and table interactions. |
| Loading spinner bonus | Implemented | Fetching, form save, sample recording and row deletion. |

## Documentation and submission

| Customer requirement | Status | Location |
| --- | --- | --- |
| Backend repository link | Linked | [Shared repository](https://github.com/yasteven/satellite-telemetry). |
| Backend local run instructions | Included | README; Cargo and developer-tool commands. |
| Dockerfile and run instructions | Included | Dockerfile, compose.yaml and README. |
| Frontend repository link | Linked | Same repository as the backend. |
| Frontend local run instructions | Included | README; npm/Vite and combined demo instructions. |
| Live demo link, if applicable | Optional | No hosted deployment has been created. |
| Short README: approach, assumptions, testing | Included | Root README, also rendered inside the cockpit. |

## Finish before handoff

1. **Test real screen + microphone recording and playback.** Open the gateway at
   `http://localhost:8080`, capture 20–30 seconds, watch the received-byte count,
   stop/save, listen to playback, seek, refresh, and delete a test session. Check
   screen-picker cancellation, microphone denial and an interrupted session.
   Then verify a saved session survives a recorder pod restart. The
   [bonus guide](bonus.md) gives the exact steps. This is the main remaining
   manual check for the requested recording bonus.
2. **Rehearse the customer's acceptance flow on both backends.** Add valid data;
   show all five columns; use each filter separately and together; fetch by ID;
   delete and confirm 404 for that ID. Reject malformed dates, missing fields and
   zero/negative measurements. Check sorting, paging, empty results, loading and
   a visible API failure. Rust and Python have independent stores, so create test
   data separately. The automated suites cover these behaviors; record the
   manual outcome for the submitted revision.
3. **Finish the physical-browser pass.** Test WebGPU, WebGL fallback, 3D/2D
   switching, selection, zoom/drag, narrow layouts and keyboard focus. Recheck
   the Sat-Tel title/README toggle preserves cockpit state. Keep archive
   predictions labelled as predictions and unknown health distinct from healthy.
4. **Rehearse a clean-clone launch and test run.** Follow the README without local
   build caches or undocumented setup. The ARM64 Minikube API deployment is
   already demonstrated; separately check the Compose entry point and the
   intended customer's host. Run `./run.sh check`, `./run.sh lint`,
   `./run.sh bonus-check` and `./run.sh bench-check` with their documented
   prerequisites. Telemetry reset on restart is intentional; recordings persist.
5. **Submit a reproducible revision.** Commit the implementation, lockfiles,
   documentation and captured benchmark evidence, confirm the customer can
   access the repository, then tag the tested revision. Retain the original
   HTML/CSV benchmark reports with the handoff; a future rerun should also record
   the source commit and server CPU/throttling samples.

## Optional final touches

- Add CI for the existing format, Clippy, API/component tests and frontend build;
  this is the most useful small automation addition before handoff.
- Publish an HTTPS demo and add its URL to the README if the customer wants one.
- Add a short visual walkthrough for the submission if useful.

Telemetry is intentionally runtime-only. Saved recordings use persistent storage
in their separate service. Rendering and encoding happen in the browser.

See the [validation record](../VALIDATION.md) for tested coverage and limits, or
[return to the README](../README.md).

## Additional requested bonuses

- Independent Python/FastAPI backend with the same required API and orbit extensions.
- Minikube deployments for both telemetry APIs, a Rust recorder and a gateway.
- Native LAN throughput tester: separate load machine, persistent connections,
  readable terminal/HTML reports and a completed Jetson comparison. The original
  in-cluster test-rig Job remains available for contract checks and smoke runs.
- Browser screen + microphone capture streamed continuously to recording storage.
- Saved recording selection/playback, seeking, deletion and restart persistence.
- [Setup, tests, assumptions and remaining host checks](bonus.md).
- [Measured results and benchmark methodology](lan-benchmark.md).

## Cockpit and viewer test additions

Virtual playback view, persistent capture controls, mirrored information panes,
inline manual-reading/orbit editing and a native retained-data generator are
implemented. See [controls, commands and acceptance checks](cockpit-update.md).
These additions reuse SGP4 and the existing in-memory stores.
