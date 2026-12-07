# Python parity, Minikube comparison and recording

Sat-Tel now has independent **Rust/Axum** and **Python/FastAPI** telemetry APIs,
a containerized HTTP test rig, and a separate **Rust recording service**. The
React cockpit uses either telemetry API. Screen capture, microphone capture and
video encoding happen in the browser. The recorder receives media continuously
and writes it to its own persistent volume; it does not render the scene.

## Native LAN throughput testing

Use the [native LAN tester](lan-benchmark.md) for throughput measurements from a
separate computer. It removes the single-process Python request generator and
exposes the existing Kubernetes API pods through NodePort Services and scoped
Jetson LAN mappings, with readable reports and CPU/throttling measurements.
The backends stay in Minikube; only the load source moves to the other machine.
The Kubernetes workflows below remain available for the original demo and
contract suite; their throughput results may be client-limited.

## Full demo with Compose

Requirements: Docker with Compose, or a compatible Podman Compose installation.
The images build natively on the host architecture; no GPU runtime is needed.

```sh
docker compose up --build
```

Open **http://localhost:8080**. Use **Rust / Python** in the header to choose the
telemetry API. These are **independent in-memory stores**, each seeded once with
five archive readings. Switching backend reloads the cockpit. The recording list
is shared because both views use the same recording service.

The four long-running services are:

| Service | Internal port | Responsibility |
| --- | ---: | --- |
| `sat-tel-rust` | 8080 | Original Axum API, orbit actor, static cockpit |
| `sat-tel-python` | 8081 | Independent FastAPI API, SGP4 catalog and static cockpit |
| `sat-tel-recorder` | 8090 | Streaming capture, persistent catalog and playback |
| `sat-tel-gateway` | 8080 | Same-origin HTTP/WebSocket routing |

Only the gateway is published, bound to localhost. `/telemetry`, `/scene` and
`/satellites` use Rust; `/python/telemetry`, `/python/scene` and
`/python/satellites` use Python through the gateway. Both services expose the
original unprefixed API internally. `/recordings` always uses the recorder.

The gateway serves the **same Rust-hosted frontend at `/` and `/python/`**.
The URL selects the API; it does not select a separately built set of JavaScript
files. This avoids a Python HTML page requesting hashes absent from Rust's
`/assets/` route after only one image has been rebuilt. Python can still serve its
own bundled frontend when accessed directly outside this gateway.

```sh
# On-demand fifth container: contract checks, then throughput comparison.
docker compose --profile bench run --build --rm test-rig
# Stop containers, retain recordings and benchmark results.
docker compose down
```

Named volumes hold recordings and results. `docker compose down --volumes`
deletes them. Telemetry remains runtime-only by design.

## Kubernetes with Minikube

Install Minikube and host Docker with Buildx. Confirm `minikube version` and
`docker info` succeed as your normal user. The default driver is Docker; image
builds also require host Docker when selecting another Minikube driver. For the
normal edit/build/open cycle on the existing stack, run from the repository root:

```sh
./run.sh cockpit
```

This command checks that its local port is free and the existing Rust/gateway
deployments and gateway service are present. It then builds the Rust/shared-UI
image with **host Docker**, loads and verifies it in Minikube, restarts Rust,
waits for Rust and the gateway, and starts the foreground port-forward. Open
**http://localhost:8080** after `Forwarding from` appears and keep the terminal
running. Ctrl+C closes the forward without stopping Kubernetes.

Use `./run.sh cockpit all` after editing Python, the recorder or gateway as well:
it builds all five images, then restarts and waits for the four services before
opening the forward. It does not launch the throughput Job. The default command
only restarts Rust, whose frontend is shared by both backend views. Neither
command reapplies the manifests or changes CPU budgets, environment, LAN access
or volumes. Restarted APIs clear runtime-only telemetry. Saved recordings persist;
stop an active recording before using `cockpit all`.

If port 8080 is occupied, the command stops **before building** and explains the
conflict. Stop the older `minikube-open`/`cockpit` forward with Ctrl+C, or use
`COCKPIT_PORT=8082 ./run.sh cockpit` and browse localhost:8082. The tool never kills
the process using the port. `COCKPIT_PORT` also works with `minikube-open`, which
continues to forward an existing deployment without rebuilding it.

For first-time setup, `./run.sh minikube-up` starts the `sat-tel` profile, builds
and loads all five images, applies the deployments/services/PVCs, and waits for
readiness. `cockpit` expects an existing running stack; after a profile stop,
resume that profile before using it. No registry push is required. Host Docker
handles build stages and arguments consistently with Minikube's containerd runtime.
Use another terminal for the test rig:

```sh
./run.sh minikube-bench
./run.sh minikube-bench-logs
./run.sh minikube-bench-report
./run.sh minikube-status
```

The Kubernetes Job first runs the identical HTTP contract against both APIs.
A failure stops the job before load generation. Readable progress and a final
comparison table appear in the job logs. Results are written to the
`sat-tel-results` PVC and served at **http://localhost:8080/benchmarks/latest.html**.
HTML, Markdown and raw JSON versions are retained with timestamps. Failed or
incomplete runs are marked explicitly. `minikube-bench-report` prints the latest
table and saves all three formats under the local `results/` directory; it also
works with older JSON-only reports. Check the Job status and the report's errors.

### Four-CPU comparison on the six-core Jetson

```sh
./run.sh minikube-bench 4
./run.sh minikube-bench-logs
./run.sh minikube-bench-report
```

This applies a four-CPU **limit** to each API and sets Rust's Tokio runtime to
four worker threads. Requests remain 500m so both deployments can be scheduled
on the same node. Memory limits remain 512 MiB. Targets run sequentially; the
rig keeps its two-CPU limit. These are shared CPU budgets, not eight reserved or
dedicated cores. The helper verifies the Docker host has at least six CPUs and
raises the existing Minikube container's outer CPU quota to six when necessary.
It checks that the container belongs to the selected profile and preserves its
images, Kubernetes state and persistent volumes. No profile deletion is needed.

Python retains **one Uvicorn worker and one process-local store**. A four-CPU
ceiling does not turn that application into a four-process server. Starting four
independent Uvicorn workers would create four different telemetry stores and
break CRUD consistency. This pass compares the existing implementations with
larger CPU budgets; it does not claim four-worker Python scaling. Both worker
configurations and the actual deployment CPU limits are printed in the report.

Use `./run.sh minikube-bench 1` for another single-CPU baseline with the same
updated rig. Omitting the number preserves the current API settings. Changing
CPU/thread settings restarts the APIs and clears runtime telemetry; recordings
are retained. `minikube-deploy` reapplies the base one-CPU manifests, so run
`minikube-bench 4` after deployment when testing the four-CPU budget. The helper
refuses to change settings or replace a pending/running benchmark Job.

The load generator remains one Python process to keep the same request loop as
the earlier baseline. It now measures its own CPU time during every trial. If it
approaches one full core, the report flags possible client saturation. Higher
server CPU limits cannot remove a client-side bottleneck; these measurements
should not be presented as maximum backend capacity without that check.

```sh
# Rebuild/deploy/open after changing the whole application:
./run.sh cockpit all
# Individual operations remain available for setup and diagnostics:
./run.sh minikube-build rust recorder
./run.sh minikube-deploy
# Stop the profile without deleting its volumes:
./run.sh minikube-stop
```

Deploying restarts the APIs and clears their runtime telemetry. Recordings survive
pod replacement via the `sat-tel-recordings` PVC. Each stateful service has one
replica and a Recreate deployment strategy. This is a **single-node demo**;
replicating the in-memory backends would create separate stores. Deleting the
Minikube profile deletes its local volumes.

The first native Rust image build compiles tests and release binaries. Later
builds reuse the host Docker cache; the recorder also shares the Rust build stage.
An image built previously inside Minikube does not populate host Docker's build
cache, but it remains usable in the cluster. A failed build or image load stops
the tool before deployment. Deployment refuses missing images; a readiness
failure prints pod status and recent events. The 300-second timeout is the wait
for each deployment to become ready, not a limit on compilation. Do not delete
the profile or its volumes to recover a failed build.

Configuration: `MINIKUBE_PROFILE=sat-tel`, `MINIKUBE_DRIVER=docker`,
`MINIKUBE_CPUS=4`, `MINIKUBE_MEMORY=4096`. All tool invocations use the selected
profile, rather than whichever kubectl context happens to be current. Use the
same values for subsequent commands. `COCKPIT_PORT=8080` selects the local port
for `cockpit` and `minikube-open`. A working driver and sufficient build
memory/disk are prerequisites; the tool does not install Docker or Minikube.

The manifests are in `deploy/k8s/stack.yaml` and `deploy/k8s/throughput.yaml`.
Pods use non-root users, dropped capabilities, read-only root filesystems and
explicit writable volumes. The recorder's PVC is 10 GiB; its demo retention
budget is smaller to leave headroom for remuxing.

## What the comparison measures

Both APIs use the same archive feed, 200 generated readings and identical
payloads. The base manifests use one worker and a **1 CPU / 512 MiB limit** for
each API, with matching requests. The four-CPU mode described above changes
the API CPU ceilings and Rust's worker count. The test rig has its own
2 CPU / 512 MiB limit. It accesses the services directly so the gateway is
excluded from the comparison.

- Workloads: fetch one reading, filtered/sorted/paginated list, and a create →
  fetch → delete cycle. CRUD results count HTTP requests, not whole cycles.
- Concurrency: 8 and 32; 2-second warmup followed by 10-second measurement.
- Three repeats; backend order alternates to reduce ordering effects.
- JSON includes successful requests/sec, p50/p95/p99 request latency, HTTP status
  counts, errors and run settings. Latencies include failed requests. The clock
  includes draining requests already in flight when the measurement ends.
- Only benchmark-owned records are removed after a trial. No reset endpoint or
  deletion of the user's telemetry is used.
- The readable comparison pools successful request counts and elapsed time
  across repeats. Displayed p95 values are the median of the runs' p95 values,
  not an invented pooled percentile. Run-to-run throughput ranges are shown in
  HTML. The observed lead is descriptive, not a significance test.

Report, CPU-budget and load-generator regression checks:

```sh
# Use the project venv for the HTTP-client tests (requires httpx).
.venv/bin/python -m unittest discover -s test_rig -p test_benchmark_tools.py
```

This is a closed-loop HTTP comparison, not a claim about maximum production
capacity. A slow client, shared CPU, background recording or open cockpit can
limit or distort results. Keep the cockpit closed and recording idle during
comparisons, inspect errors, and repeat on the target machine. Orbital propagation
is not a measured request workload; Python's SGP4 package can use a native C++
extension. The Python HTTP application and telemetry store are independent Python
implementations, not wrappers around the Rust service.

For a short local smoke run (release Rust binaries, no container isolation):

```sh
./run.sh python-setup
./run.sh bench --seconds 2 --warmup 1 --repeats 1 --concurrency 4
```

Run `./run.sh bench --help` for workload bounds. `test_rig/throughput.py` also
accepts `--targets rust=http://HOST:PORT,python=http://HOST:PORT` for running
services. Change the Kubernetes Job's `args` for alternate bounded workloads.
Local results go to `results/throughput.json`.

## Open the existing Kubernetes cockpit

With the `sat-tel` cluster already running, use this on the **Jetson**:

```sh
cd /mnt/storage/ext/rktlab/satellite-telemetry
./run.sh minikube-open
```

Leave that terminal running. In desktop Chrome on the Jetson, open
**[http://localhost:8080](http://localhost:8080)**. This forwards the full gateway:
the cockpit, both API choices, recordings and playback. The LAN throughput ports
18080/18081 reach individual APIs and are not the full-stack recording entry point.
Opening the cockpit does not require rebuilding or redeploying the cluster.

To use the browser and microphone on the **tester at 10.0.0.13** instead, keep
that Jetson port-forward running and run this in a tester terminal:

```sh
ssh -N -L 8080:127.0.0.1:8080 seejn@10.0.0.14
```

Open **http://localhost:8080** on the tester. Leave both terminals running. Port
8080 must be free on the tester. This tunnel is only for the cockpit; the native
benchmark keeps using the direct LAN mappings. It also preserves the configured
recording origin and the localhost secure-context exception for browser capture.
Use `localhost` exactly, rather than `127.0.0.1` or an HTTP LAN address.
See MDN's [screen capture requirements](https://developer.mozilla.org/en-US/docs/Web/API/MediaDevices/getDisplayMedia)
and [secure contexts](https://developer.mozilla.org/en-US/docs/Web/Security/Defenses/Secure_Contexts).

## Recording and playback

1. Optionally name the recording in **WATCHME ▶**, then click **RECORD 📷** in the header.
2. Choose **This Tab / Sat-Tel**, a window or a screen in the browser's picker,
   and allow the microphone. Both are required. Capture begins after the server
   accepts it. The app explicitly includes and prefers its own tab; the browser
   still owns the picker and requires your selection.
3. The received-byte counter advances while recording. There is no accumulated
   recording file on the client and no upload-after-stop step.
4. Click **STOP 🔴**, or use the browser's stop-sharing control. Capture ends
   immediately; the final chunk is sent before the stop message.
5. The server finalizes the media, then the saved session is selected in
   **WATCHME ▶** for playback. The playback pane supports normal video controls and seeking.

For the first manual pass, name it **Manual screen + mic test**, record 20–30
seconds while speaking and moving the cockpit view, then stop. The capture
status should reach **SAVED**, and the session should show **ready**. Use the
video controls to play, hear your voice, pause, and seek. Choose another saved
session to verify selection; **Refresh recordings** reloads the list and
**Delete recording** removes the selected inactive session.

The capture request sets `selfBrowserSurface: "include"` and
`preferCurrentTab: true`, with a browser-surface preference. Chromium otherwise
may omit the calling tab. Window and whole-screen choices remain available;
microphone audio is captured separately. These are browser hints, not permission
bypasses. See [Chrome's screen-sharing controls](https://developer.chrome.com/docs/web-platform/screen-sharing-controls).

### Manual acceptance checks

| Action | Expected result |
| --- | --- |
| Start a screen + microphone capture | Browser asks for the capture source and microphone permission; recording begins after both succeed. |
| Speak and move the view for 20–30 seconds | The received-byte counter advances during capture, before Stop & save. |
| Stop & save | Processing finishes; SAVED / ready appears and the session is selected. |
| Play, pause and seek | Recorded movement and microphone audio play together; seeking changes playback position. |
| Refresh the page, then select the saved session | The session remains listed and plays again from server storage. |
| Cancel the screen picker or deny the microphone | A clear cancellation/error is shown, controls recover, and capture does not remain active. Restore microphone permission before retrying. |
| End sharing using the browser's control | The normal stop/save flow runs. |
| Close the page during a separate disposable capture | After the connection closes, the unfinished session is listed as interrupted, not ready; it can be deleted. |
| Restart only the recorder after a completed save | The saved session remains listed and playable from the persistent volume. |
| Delete a disposable saved/interrupted session | It disappears from the list and stays deleted after refresh. |

For the persistence check, finish the recording first, then on the Jetson:

```sh
minikube -p sat-tel kubectl -- -n sat-tel rollout restart deployment/sat-tel-recorder
minikube -p sat-tel kubectl -- -n sat-tel rollout status deployment/sat-tel-recorder --timeout=300s
```

Refresh the list and replay the saved session. Keep the Kubernetes persistent
volume; deleting storage would be a different test. These physical screen/mic
checks are pending until performed on the user's browser. The automated tests
exercise the real encoder, transport, storage and playback with controlled sources.

The browser uses MediaRecorder (WebM VP8/VP9 + Opus) with one-second chunk requests.
Actual event timing is controlled by the browser and can vary. Each chunk is sent
on a same-origin WebSocket, split into frames of at most 256 KiB. ACKs report bytes
written by the server; final save synchronizes the file and metadata. Client
unacknowledged data is capped at 8 MiB. A stalled connection stops capture with an
error rather than silently retaining a whole recording in browser memory.

The recording actor owns the metadata map and bounded mailbox. Socket/file I/O,
delete operations and FFmpeg completion run in owned workers outside actor
callbacks. FFmpeg **copies the encoded streams** into a WebM with duration and
seek indexes; it does not render or re-encode the video. Playback supports HTTP
Range requests. Files are named by server-generated UUIDs, not user-supplied paths.

The demo permits two active sessions, 100 retained recordings, 256 MiB input per
recording, a one-hour limit and a 2 GiB retention budget. An interrupted stream is
listed explicitly and can be deleted, but is not advertised as playable. On
service restart, unfinished sessions are marked interrupted. A recording is
shown as saved only after finalization succeeds.

Use a desktop browser supporting screen capture and WebM/Opus recording, on
**HTTPS or localhost**. The automated browser tests use controlled screen/mic
sources with real MediaRecorder and transport. Physical permission pickers,
real microphone hardware, Safari and mobile capture still need device testing.
Changing **Sat-Tel / README** preserves the recording controls and playback;
changing backend or closing the page interrupts an active recording.

`RECORDING_ORIGIN` must equal the cockpit's browser origin exactly. The default
is `http://localhost:8080`; `http://127.0.0.1:8080` is a different origin. Change
the environment value in Compose or the recorder deployment when using another
host. These are local demo services without user accounts or authentication.

## Refresh the bundled cockpit README

The Sat-Tel title opens build-time Markdown imports. Editing the repository
README does not change an already running container's frontend bundle. The
gateway serves that bundle from the **Rust image**, even when Python is selected
for telemetry. After applying documentation changes, run on the Jetson:

```sh
./run.sh minikube-build rust
minikube -p sat-tel kubectl -- -n sat-tel rollout restart deployment/sat-tel-rust
minikube -p sat-tel kubectl -- -n sat-tel rollout status deployment/sat-tel-rust --timeout=300s
```

Reload `http://localhost:8080` and click **Sat-Tel**. This restarts only the Rust
API, resetting its in-memory telemetry to the configured startup data; Python,
the recorder, its saved media and the Minikube cluster remain running. Do it
between benchmark/recording sessions. Keep `minikube-open` running in its other
terminal, or start it again if needed. To refresh Python's separately served
frontend too, build `python` and restart `deployment/sat-tel-python`; the main
gateway cockpit only needs the Rust image refresh.

### Apply the current-tab and Python-view fixes

For the first rollout of these fixes, rebuild **Rust and the gateway**. Finish
any active recording and benchmark first, then run on the Jetson:

```sh
./run.sh minikube-build rust gateway &&
minikube -p sat-tel kubectl -- -n sat-tel rollout restart deployment/sat-tel-rust deployment/sat-tel-gateway &&
minikube -p sat-tel kubectl -- -n sat-tel rollout status deployment/sat-tel-rust --timeout=300s &&
minikube -p sat-tel kubectl -- -n sat-tel rollout status deployment/sat-tel-gateway --timeout=300s
```

The gateway rollout ends an existing port-forward. Run `./run.sh minikube-open`
again, reload `http://localhost:8080`, and test both backend buttons and recording
the current Sat-Tel tab. Python's process and the recorder are not restarted;
Rust's in-memory telemetry resets. Saved recordings remain on their volume.

In another terminal, this read-only check catches the asset-routing regression:

```sh
python3 test_rig/check_gateway.py
```

It verifies both cockpit routes return the same HTML, all referenced entry
scripts/styles load, and both API health routes respond. It does not simulate
the browser's native screen picker or change telemetry data.

## Recorder API

| Method/path | Behavior |
| --- | --- |
| `GET /recordings` | Newest-first metadata list |
| `WS /recordings/stream` | Incremental screen/audio stream |
| `GET /recordings/{uuid}/media` | Ready WebM, including byte ranges |
| `DELETE /recordings/{uuid}` | Delete inactive media and metadata; active → 409 |
| `GET /health` on recorder port | Recorder process health |

WebSocket protocol: first send JSON `{ "name": "Session", "mimeType":
"video/webm;codecs=vp8,opus" }`. Wait for `started` with the server ID and limits.
Then send binary chunks in order; the service replies `ack` with cumulative bytes.
Send the literal text `stop` after the last binary chunk. Responses are
`processing`, then `saved` with recording metadata, or `error` with a message.
Unexpected disconnects and invalid media never become a ready recording.

## Local development and tests

Requirements: Python 3.12+, Rust, Node 24, and FFmpeg/ffprobe for the recording
service and its tests. The container images provide Python and FFmpeg themselves.
If the Jetson system Python is older, use
`PYTHON_EXECUTABLE=python3.12 ./run.sh python-setup` after installing Python 3.12
and its venv support; there is no need to replace the system Python.

```sh
./run.sh setup
./run.sh python-setup
./run.sh check
./run.sh bonus-check
# Install Playwright's Chromium once:
npm --prefix frontend exec -- playwright install chromium
./run.sh e2e
./run.sh bonus-e2e
```

`bonus-check` runs Python lint/unit tests and the shared API/recording contract.
The contract runner owns temporary services on ports 18080, 18081 and 18090 and
cleans them up on exit. Browser bonus tests use Vite on 15173 and temporary
recording storage. They test continuous upload, audio/video playback and seeking,
Python routing, and narrow-screen layout. Recording unit tests cover permission
failure, cancellation races, stream ordering and backpressure.

For four development terminals, from the repository root:

```sh
SATELLITE_FEED=demo ./run.sh run
SATELLITE_FEED=demo ./run.sh python-run
RECORDING_ORIGIN=http://localhost:5173 ./run.sh record
VITE_FULL_STACK=1 ./run.sh web-dev
```

Open `http://localhost:5173`. Vite proxies both APIs and the recording socket.
The simpler `./run.sh demo` runs the Rust cockpit alone. The backend switch and
recording pane are enabled by `VITE_FULL_STACK=1`, set by the full-stack container
builds and the development command above. Backend-only tests remain
`cargo test --locked` and `PYTHONPATH=python_backend .venv/bin/python -m pytest
python_backend/tests -q`.

## Parity and assumptions

FastAPI uses strict Pydantic request models, standard HTTP handlers, a bounded
asyncio store mailbox, and lifespan-managed background tasks. Both versions
implement the same required API and orbit extensions, including camelCase fields,
201/204 responses, UUID IDs, UTC timestamps, `Location`/`X-Total-Count`, error
objects, body/store limits, exact filters, sorting and stable ID tie-breaking.
Validation error wording can differ between framework parsers. Python datetime
uses microsecond precision; the orbit comparison checks agreement to 1 metre
using the same timestamp, WGS84 constants and reference-frame conversion.
Neither implementation infers spacecraft health from an orbit prediction.

The [validation record](../VALIDATION.md) distinguishes local automated checks,
the completed ARM64 Jetson Kubernetes/LAN run, and the physical browser/capture
checks still requiring the target device.

Implementation references: [FastAPI lifespan](https://fastapi.tiangolo.com/advanced/events/),
[python-sgp4](https://pypi.org/project/sgp4/),
[MediaRecorder chunks](https://developer.mozilla.org/en-US/docs/Web/API/MediaRecorder/dataavailable_event),
[screen capture](https://developer.mozilla.org/en-US/docs/Web/API/MediaDevices/getDisplayMedia),
[Minikube image builds](https://minikube.sigs.k8s.io/docs/commands/image/), and
[FFmpeg WebM/Matroska](https://ffmpeg.org/ffmpeg-formats.html#matroska-1).
