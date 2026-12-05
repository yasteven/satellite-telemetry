# Requirements and next steps

The customer-facing feature set is implemented. Remaining work is verification
and submission preparation. A Dockerfile is included; a successful container run
has not yet been demonstrated. Repository: [yasteven/satellite-telemetry](https://github.com/yasteven/satellite-telemetry). A hosted demo has not been deployed.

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
| Docker bonus | Included; runtime check pending | Multistage build, non-root Alpine runtime and Compose instructions. |

## Frontend requirements

| Customer requirement | Status | Implementation / evidence |
| --- | --- | --- |
| Table with Satellite ID, Timestamp, Altitude, Velocity, Health Status | Implemented | Required columns plus provenance and delete action. Units and UTC are labelled. |
| Satellite ID and health filters | Implemented | Server-backed filters; changing filters resets pagination. |
| Add telemetry form | Implemented | Required fields, validation, pending state and retained inputs on errors. |
| Delete telemetry | Implemented | Row action, pending indicator, refreshed result set and errors. |
| Backend or mock integration | Implemented | Uses the actual Axum REST API. |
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
| Backend repository link | Linked | [yasteven/satellite-telemetry](https://github.com/yasteven/satellite-telemetry) |
| Backend local run instructions | Included | README; Cargo and developer-tool commands. |
| Dockerfile and run instructions | Included | Dockerfile, compose.yaml and README. |
| Frontend repository link | Linked | [yasteven/satellite-telemetry](https://github.com/yasteven/satellite-telemetry) |
| Frontend local run instructions | Included | README; npm/Vite and combined demo instructions. |
| Live demo link, if applicable | Optional | No hosted deployment has been created. |
| Short README: approach, assumptions, testing | Included | Root README, also rendered inside the cockpit. |

## Finish before handoff

1. **Verify the delivery on a clean target machine.** Build/run the Alpine image;
   exercise create, filter, detail lookup and delete; confirm restart semantics,
   offline archive mode and graceful shutdown. Check native ARM64 if it is a
   supported delivery target, and verify the intended CPU deployment host.
2. **Tag the submitted revision and confirm customer access.** The repository URL is recorded in the README.

3. **Do the final client-browser pass.** Check physical WebGPU and WebGL fallback,
   3D/2D switching, drag/pinch/zoom, narrow screens, keyboard focus and error
   recovery. Recheck the README toggle preserves the cockpit state.
4. **Rehearse the acceptance demo.** Start from the documented commands; show all
   five required fields, both filters, invalid input, create/delete, sorting and
   paging. Confirm archive predictions remain clearly distinguished from manual
   telemetry and unknown health is not presented as healthy.

## Optional final touches

- Add CI for the existing format, Clippy, API/component tests and frontend build.
- Publish an HTTPS demo and add its URL to the README if the customer wants one.
- Add a short visual walkthrough for the submission if useful.

The client did not request authentication, disk persistence, bulk ingestion or a
server rendering service; these are not gaps in this exercise.

See the [validation record](../VALIDATION.md) for tested coverage and limits, or
[return to the README](../README.md).
