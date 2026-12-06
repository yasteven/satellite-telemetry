# Sat-Tel bonus revision — validation record

Verified on 2026-12-05 in x86_64 Linux with Rust 1.100.0, Python 3.12.16,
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

The shipped Kubernetes Job uses three repeats, concurrency 8/32 and longer
measurements with equal API resource budgets. No cluster performance results
have been fabricated. Close the cockpit and leave recording idle for a host
comparison; inspect error counts and Job completion alongside the JSON report.

## Remaining host checks

- Build and run the Compose images and Minikube profile. This workspace had no
  Docker/Podman engine or privileges for a local Kubernetes runtime.
- Validate native ARM64 on the Jetson and the intended client deployment host.
- Exercise the actual browser screen picker, microphone permissions and hardware.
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
