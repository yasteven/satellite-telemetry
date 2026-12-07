# Sat-Tel — validation record

The local automated checks below were recorded on **2026-12-05**. The
**2026-12-06** user-supplied Jetson Kubernetes/LAN result is recorded separately
at the end. Physical browser/microphone acceptance is still pending.

Local environment: x86_64 Linux with Rust 1.100.0, Python 3.12.16,
Node 24.22.3, Chromium 158/SwiftShader and FFmpeg 7.1.5. Python dependencies were
synchronized to `python_backend/requirements-dev.txt` for the final gateway tests.

## Checks completed

| Area | Evidence |
| --- | --- |
| Rust service | 25 unit/API tests pass; strict Clippy passes for both binaries and the developer tool. |
| Python service | 3 unit tests pass: capacity/restart behavior, immediate mailbox overload, and retaining a catalog after a bad CSV refresh. |
| Shared HTTP contract and recorder | 67 checks pass against real Rust, Python and recorder processes; the same 67 pass through a native Nginx 1.28.0 gateway. |
| Frontend | 22 unit/component tests pass, including capture cancellation, microphone denial, chunk ordering and bounded buffering. TypeScript and production builds pass. |
| Existing browser workflows | Seven cockpit/README workflows pass: CRUD, validation, filters, sorting, pagination, connection failure, mobile layout and retained state. |
| WebGPU | Focused 3D/2D/README browser workflow passes using a software WebGPU adapter; this does not measure physical GPU performance. |
| Bonus browser workflows | Three pass: real MediaRecorder → WebSocket → disk → FFmpeg → browser playback/seeking; Python cockpit routing; 390-pixel layout. |
| Kubernetes resources | All 12 resources validate with kubeconform strict schemas; no skipped or invalid resources. |
| Developer workflows | `check`, `bonus-check`, `lint`, `export-source`, local release builds and the local throughput runner were exercised. |

The HTTP contract verifies validation, UTC normalization, exact combined filters,
numeric and timestamp sorting, stable ID ties, pagination totals, UUIDs, status
codes, error envelopes, missing data, body limits, and the satellite/scene/track
extensions. Fixed-time ISS propagation agrees across implementations within one
metre. Framework error wording may differ; Python timestamps have microsecond
precision.

Recording tests verify bytes arrive **before stop**, both video and audio streams
exist in finalized media, byte ranges return 206, interruption remains visible,
active captures cannot be deleted, invalid origins/media types are rejected,
and saved video survives a recorder process restart. The browser tests replace
only the OS screen/microphone pickers with controlled canvas/audio sources;
encoding, sockets, files, remux and playback are real.

The production gateway configuration was exercised with native Nginx; upstream
DNS names were replaced with local ports for that test. It forwarded the same
API contract, streaming WebSockets and video byte ranges successfully. This is
separate from validation of the container image or Kubernetes runtime.

## Throughput smoke run

`docs/benchmarks/local-smoke-20261205.json` records an actual local run: release
Rust, one event-loop worker per API, 200 generated entries, concurrency 4,
one-second warmup, two-second measurements, one repeat, three workloads per API.
All **8,629 measured requests succeeded**, with no reported errors. It verifies
the rig and report generation. It is not a controlled Minikube benchmark or a
production capacity claim; no container CPU/memory limits were active.

The historical Kubernetes Job uses its own Python load loop. The preferred
performance comparison now uses the native LAN tester, with the backends still
in Kubernetes. Close the cockpit and leave recording idle while benchmarking;
inspect completion, errors and the readable terminal/HTML report.

## Remaining host checks

- Rehearse Compose from a clean clone on the intended delivery host. Both ARM64
  APIs in the Jetson's Minikube profile have now completed the real LAN run;
  this is separate from verifying every documented launch path.
- Exercise the actual browser screen picker, microphone permissions and hardware.
- Verify saved recording playback and persistence across a recorder pod restart
  on that cluster; the earlier restart check used local processes.
- Check physical WebGPU/WebGL behavior and any additional client browsers/devices.

The frontend renderer remains entirely in the browser. The recording container
uses FFmpeg codec copying, with no GPU, headless scene renderer or transcoding.
One replica per in-memory API is intentional. Recordings and benchmark results
have separate persistent volumes.

The existing declared Rust minimum (1.88) was not separately tested; use current
stable Rust. Three.js still produces an expected bundle-size warning. FastAPI's
test client emits an upstream httpx deprecation warning; its tests pass.

See the [bonus guide](docs/bonus.md) for rerun commands and deployment assumptions,
and the [requirements checklist](docs/requirements.md) for submission items.

## Native LAN tester — 2026-12-06

The native Rust tester is separate from the historical Python/Kubernetes rig.
See [LAN benchmark methodology and commands](docs/lan-benchmark.md). Its tests
exercise real loopback TCP connections, GET/filter/CRUD, exact HTTP status
checks, timeouts, response size limits, reconnection and selective cleanup.
Host-helper tests cover CPU/quota deltas and safe container ownership checks.
Run `./run.sh bench-check`. These local checks do not establish Jetson capacity
or validate Linux Docker host networking on the actual LAN.

Validated in the development environment: 10 native tester tests, 5 host-helper
tests, 7 existing developer-tool CLI tests, Rust formatting/compilation, Python
linting and the frontend production build. A release-mode loopback smoke run
against the actual Rust and Python services completed 18 trials and 558,821
measured HTTP requests with zero errors; both temporary stores were empty after
cleanup. This was one-second trials on shared x86_64 development hardware, with
12 tester threads and four Rust server threads. It is a functional/load smoke
check, not a Jetson LAN performance result or a controlled CPU-limit comparison.

## Kubernetes LAN access correction — 2026-12-06

The supported LAN topology keeps the original Rust and Python deployments in
Minikube. `minikube-lan` adds only two NodePort Services and scoped Linux kernel
forwarding rules; the native tester runs on the separate LAN computer. The
standalone `bench-host up` path is disabled, with `bench-host down` retained only
for removing containers from that superseded setup.

The new helper's tests cover selection of the existing pods, four-CPU patches,
source/destination restrictions, idempotence, rollback of failed setup,
non-destructive access cleanup and cgroup v1/v2 units. These mocked orchestration
checks do not validate actual packet forwarding: the development environment has
no Docker/Minikube/iptables installation or network-administration capability.
The user's subsequent Jetson/LAN result below supplies that end-to-end evidence.

Correction validation: 10 native tester tests, 12 Python helper/legacy-cleanup
tests, 7 developer-tool CLI tests, formatting/lint checks and the frontend
production build passed. The native request engine is unchanged by this
Kubernetes access correction.

## Actual Jetson Kubernetes/LAN run — 2026-12-06

Evidence supplied by the user: successful `minikube-lan up` output on
`10.0.0.14`, restricted to tester `10.0.0.13`, and the complete native tester
terminal output captured in `docs/benchmarks/jetson-lan-20261206.txt`. The two
NodePorts selected the existing Rust and Python API pods. Minikube stayed running.

- **54/54 trials; 2,889,681 measured HTTP requests; zero errors.**
- Separate x86_64 native tester, 12 threads, persistent HTTP/1.1; API host ARM64
  Jetson, four-CPU allowance per API, Rust four Tokio threads, Python one worker.
- Equal starting row counts (five demo readings each), 200 additional seeded
  readings, 8/32/128 connections, two-second warmup, ten-second measurements,
  three repeats, sequential targets with alternating order.
- At 128 connections: Rust **19,718.0 / 8,093.4 / 19,754.0 requests/s** for
  single GET / filtered list / CRUD; Python **1,507.4 / 1,176.9 / 1,545.0**.
- Highest reported tester CPU use was 0.99 cores and busiest runtime thread 10%.
  The supplied capture does not contain server utilization or thermal/network
  measurements, so it does not identify the limiting resource.

The [LAN benchmark guide](docs/lan-benchmark.md) contains all nine aggregate
comparisons, percentile definitions, topology and interpretation. This is the
observed performance of these configurations, not an equal-four-worker Python
comparison or a universal language benchmark. The input is the rounded console
capture; the original HTML and trial CSV remain on the tester. No source commit
hash was captured. The setup/benchmark does not validate physical screen/mic
permissions, the recording PVC across a pod restart, or every UI interaction.

## Documentation/results update — 2026-12-06

The README now records the Rust choice and actual LAN results. The full tables
were generated from the supplied terminal summary, and the original capture is
preserved unchanged. The requirements checklist distinguishes implemented
features, completed deployment evidence and remaining manual acceptance work.
The recording guide includes local/SSH access and refreshing the bundled README.

Fresh local checks: **22 frontend unit/component tests pass**, TypeScript and the
full-stack production build pass, the adjusted existing README browser test
passes formatting, and documentation links/code fences were checked. The
installer is checked for dry-run behavior, application, backups, repeat use and
conflict handling. The update changes documentation, benchmark evidence and one
outdated assertion in the existing browser test; application behavior is unchanged.

The two README browser workflows could not be rerun here: `/usr/bin/chromium`
exists but its actual executable is missing, and downloading Playwright's
Chromium returned HTTP 403. They failed at browser launch, before application
interaction. The earlier browser results above remain historical evidence, not
a claim of a fresh browser pass. Rerun `./run.sh e2e` on a machine with Chromium.

## Current-tab capture and Python cockpit fixes — 2026-12-06

The user's Brave screenshots exposed two deployment/browser issues:

- The capture picker omitted Sat-Tel itself. The request now explicitly includes
  and prefers the current tab while retaining window and screen capture choices.
  The existing recorder test checks those request options along with streaming.
- `/python/` loaded Python's separately built HTML, whose absolute asset URLs
  were served by Rust. A different frontend build produced missing JavaScript
  hashes. The gateway now serves the same Rust-hosted frontend at both cockpit
  URLs; `/python/telemetry`, `/python/scene` and related API calls remain Python.

`test_rig/check_gateway.py` provides a read-only HTTP check of the deployed
frontend routes, script/style assets and both API health routes. Physical
current-tab selection in Brave and the updated gateway rollout require the
Jetson/browser pass; this environment has no working Chromium or Nginx binary.

The replacement installer merges the documentation rather than requiring exact
old line context. It handles the supplied README's spacing and submission
paragraph, earlier requirements wording, and a previously applied docs update.
All changes are checked before a backup and one atomic patch application;
unrelated working-tree changes and staged files are retained.

Fresh checks: all **22 frontend tests** pass with the current-tab regression
assertion, and TypeScript/production build and Python helper lint/compilation
pass. The gateway checker passed local HTTP fixtures for a correct deployment,
different HTML builds, missing assets and HTML returned in place of JavaScript.
Those fixtures validate the checker, not a live Nginx rollout. Installer tests
pass for the original baseline, the supplied README variant with extra notes,
older requirements wording, and the previous docs update; they also verify
backups, repeat application, staged-index preservation and refusing conflicting
source edits before any project file changes.

## 2026-12-06 cockpit layout and retained-data population

Validated on the local x86_64 execution host; these checks do not replace the
Jetson/browser acceptance pass:

- Rust: 25 unit/integration tests passed.
- Python: 3 unit tests passed; shared HTTP/recording suite: 72 passed across the
  running Rust and Python services. Includes manual update validation, unchanged
  reading IDs/history, custom mean elements, invalid-orbit rollback, catalog ID
  protection and Rust/Python SGP4 track agreement.
- Frontend: 25 component/unit tests passed, including virtual-view switching,
  recording lifetime across views, pane flip, saved manual measurements, inline
  editing and explicit preset save. TypeScript and full-stack production build
  passed. The Three.js renderer remains a large lazily loaded bundle.
- Native benchmark crate: 12 tests passed. Developer tool: 7 tests passed;
  `./run.sh telemetry-load --help` exercised the actual command dispatch.
- Retained-data check: native client inserted 10,000 readings into each API,
  verified totals of 10,005 with the five demo rows and paged near the end,
  exercised seven viewer query cases, then removed exactly the generated 10,000
  rows per backend. A separately created manual row and all five demo readings
  survived cleanup. Repeat cleanup removed zero; insufficient-capacity preflight
  rejected a larger run before writing. A separate Ctrl+C test stopped a partial
  run, saved its report/manifest and cleaned back to the five original readings.
  This was a loopback functional check,
  not a new Jetson throughput comparison.
- Installer fixtures cover the user's exact requirements file and pre-fix
  source, already-applied updates, unrelated local source edits, several
  simultaneous source/documentation conflicts, missing files, and a doc-only
  conflict. Every payload path is checked before any application write; source
  conflicts leave application files unchanged. Conflicts include saved diffs.

The current host has no usable Chromium installation; no new physical browser
or WebGPU test is claimed. The revised Playwright recording workflow is included
for the target host. Kubernetes image rebuild/rollout, same-tab screen picker,
microphone, visual responsive layout and playback must be checked on the Jetson
or through the documented localhost SSH tunnel. Recording transport/storage
contracts passed with the existing FFmpeg service; the recorder container is not
changed by this update.


## 2026-12-06 Jetson image-build correction (v4)

The supplied Jetson log confirms the v3 installer applied all 44 files. Its
Docker build then reported five Vitest fork-worker startup timeouts while Cargo
was compiling in another stage; two files / five tests completed. No failed test
assertion, Rust compilation error or OOM-kill message appeared. Resource
contention is the inferred cause, not a measured CPU/memory diagnosis.

The correction runs isolated frontend files sequentially with one worker, limits
Docker Cargo compilation to two jobs and Rust tests to two threads, and caches
Cargo registry/git/target directories with BuildKit. Binaries are exported to
`/out` so runtime COPY instructions do not depend on cache mounts being present.
Application runtime resources and Kubernetes deployments are unchanged.

Local verification:

- All seven frontend test files / 25 tests passed with CPU affinity restricted
  to one available CPU (13.47 seconds on this x86_64 host).
- TypeScript, full-stack production build and frontend format checks passed.
- All 25 Rust unit/integration tests passed using `--jobs 2 -- --test-threads=2`.
- The focused installer was checked against v3, rerun/idempotency, unrelated
  local edits, and simultaneous conflicts in multiple target files. All target
  files are examined before any application writes; documentation conflicts
  are retained without blocking clean source updates.

There is no Docker daemon in this execution environment. The revised Alpine
ARM64 image build and cache reuse must be confirmed on the Jetson; no completed
container build is claimed here.
