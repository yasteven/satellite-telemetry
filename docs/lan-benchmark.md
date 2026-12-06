# Native LAN throughput comparison

Run the **Rust tester directly on a separate LAN computer**. It sends HTTP/1.1
requests over persistent TCP connections to each API. There is no tester
container, Kubernetes Job, gateway, `kubectl port-forward`, browser, or Python
request loop in this measurement path.

The tester needs a Rust toolchain (1.88 or newer), a C linker, and Git. It builds
its own small crate; it does not build the cockpit or install Python packages.
On Ubuntu install `build-essential` if the linker is missing. The normal
`run.sh` developer tool dispatches the new commands.

## Jetson: expose the two backends directly

Apply the source update and commit/push it so the tester can clone the same
revision. Existing host Docker images from `minikube-build` can be reused: no
backend implementation changed for the native tester. To build from source
without starting Minikube, run `./run.sh bench-host build`.

For a quiet baseline, stop Minikube before starting the separate benchmark
containers; its stored volumes are retained:

```sh
cd /mnt/storage/ext/rktlab/satellite-telemetry
./run.sh minikube-stop
# Replace this example address with the Jetson's LAN IPv4 address:
./run.sh bench-host up --bind 192.168.1.50
```

This starts `sat-tel-lan-rust` on port **18080** and `sat-tel-lan-python` on
**18081**, bound to the specific address supplied. It requires a local, rootful Linux Docker Engine with
host networking. No NAT or application proxy is inserted. Each has a default
**four-CPU allowance / 512 MiB memory limit**; `--cpus 1` is available for a
controlled baseline. CPU limits are shared ceilings, not dedicated core
assignments. Images run their existing non-root user, with read-only root
filesystems and no extra capabilities.

These containers have independent, disposable in-memory telemetry stores.
The orbital feed and HTTP access logging are disabled. Rust runs four Tokio
workers; **Python retains one Uvicorn worker** because its store is process-local.
Starting four independent Python workers would split the data and break CRUD.
This measures the current implementations with equal CPU allowances; it does
not claim four-core parallel processing by Python.

Use a trusted LAN: the demo API has no authentication. Allow inbound TCP
18080/18081 from the tester if the Jetson's firewall requires it. Prefer wired
Ethernet and avoid unrelated builds, orbit simulations and heavy network use
during the run. A limited LAN link can become the next throughput ceiling.

## LAN computer: clone and run

```sh
git clone git@github.com:yasteven/satellite-telemetry.git
cd satellite-telemetry
# Use the Jetson address printed by bench-host up:
./run.sh bench-lan --host 192.168.1.50 --threads 12
```

For an existing clone, `git pull --ff-only` first. GitHub HTTPS can also be used
if this machine has no SSH key configured. No Docker or Minikube is needed on
the tester. `bench-lan` always compiles and runs in **release** mode. Subsequent
runs reuse the binary. The program refuses a debug-mode performance run.

Defaults: 8, 32 and 128 simultaneous connections, 2 seconds of warmup, 10 seconds
of measurement, three repetitions, and 200 seeded rows per backend. There are
54 measured trials: about **11 minutes**, plus initial compilation, setup and
cleanup. Targets are run sequentially, alternating their order between repeats.
It prints progress after each trial and a final comparison table.

A short connectivity and correctness smoke run:

```sh
./run.sh bench-lan --host 192.168.1.50 --threads 12 \
  --connections 8 --seconds 1 --warmup 0.2 --repeats 1
```

For a longer sweep:

```sh
./run.sh bench-lan --host 192.168.1.50 --threads 12 \
  --connections 8,32,128,256 --seconds 20 --warmup 3 --repeats 3
```

Explicit direct endpoints are supported, including reachable Kubernetes
NodePorts if routing is already configured:

```sh
./run.sh bench-lan \
  --target rust=http://192.168.1.50:18080 \
  --target python=http://192.168.1.50:18081 --threads 12
```

Targets must be plain HTTP origins. TLS, redirects, HTTP proxies and path-prefix
gateways are intentionally outside this direct LAN comparison. Environment
variables such as `HTTP_PROXY` have no effect on the tester's sockets.

## What is measured

| Workload | Operation |
| --- | --- |
| `get` | Fetch one of the 200 seeded readings by ID |
| `list` | Exact satellite/status filter, altitude sort descending, limit 20 |
| `crud` | POST a reading, GET that generated ID, DELETE it |

Every logical client owns one socket. Tokio uses the requested number of native
worker threads. Request counts, status codes and latency histograms are local
to each task and merged after the timed phase. There is no shared request-counter
lock or per-request terminal/disk logging. Latency histograms use three significant
digits and microsecond units; they do not retain a growing array of samples.

The tester checks write/read/delete consistency across fresh connections and
checks filtering/sorting before timed trials. GET response bodies are fully read
but not repeatedly JSON-decoded during timing. POST responses are decoded to
obtain the generated ID. Every response must have the exact expected status;
unexpected 2xx responses, HTTP errors, body-limit errors, timeouts and malformed
POST IDs are failures. No write is automatically retried. Reconnects are counted
separately. A failed warmup/trial stops the run and marks the report failed.

All connections open before warmup; the same sockets continue into measurement.
Setup, warmup, report writing and cleanup are excluded. Elapsed time includes
finishing in-flight requests/transactions after the deadline. CRUD throughput
is reported both as HTTP requests/sec and completed three-request transactions/sec.
Latency is request-to-full-response time on the tester, including client scheduling
and network transit; it is not isolated backend handler execution time.

This is a **closed-loop concurrency sweep**, not a fixed-arrival-rate latency
benchmark. It answers how many operations complete at each concurrency. The
latencies should not be used as production SLA predictions under an independent
arrival process. Increase concurrency until throughput levels off and examine
CPU and network measurements before attributing that ceiling to the backend.

Temporary rows use a unique run prefix. Cleanup removes only matching entries,
including orphaned POSTs whose responses were lost. Ctrl-C stops issuing work,
drains outstanding transactions, cleans up, and saves an INCOMPLETE report.
A process kill or unreachable backend can prevent cleanup; the report records
cleanup failures and the prefix. Existing data is preserved. For comparable
list workloads, begin with the two empty benchmark containers. A paired run
refuses unknown or unequal starting row counts.

## Read the results

The final terminal table shows successful requests/sec, CRUD transactions/sec,
p95/p99, tester CPU cores consumed and errors. Reports are saved on the tester:

- `results/lan-<timestamp>/report.html`: readable standalone browser report.
- `report.txt`: the same comparison in plain text.
- `trials.csv`: individual trials for spreadsheets, including Unix start times.
- `report.json`: optional machine-readable audit data; no need to read it.

The exact HTML path is printed at the end. Use `--output results/my-run` to choose
it. That directory's report files are replaced during the run. Throughput is
aggregated as total successful requests divided by total elapsed seconds. The
summary p95/p99 values are **medians of trial percentiles**, not pooled
percentiles. Individual trials remain visible. A relative lead is shown only
for complete, error-free paired results; one run does not establish a general
language or framework ranking.

Tester CPU is shown as cores consumed: `3.50` means an average of three and a
half fully busy CPUs. The busiest native thread is also measured on Linux so a
single-thread bottleneck is not hidden by the machine's total core count. The
report flags possible tester saturation. Response payload Mbit/s helps identify
LAN limits; headers and TCP/Ethernet overhead are additional.

On the **Jetson**, run this while the LAN computer benchmarks:

```sh
./run.sh bench-host stats
```

It prints each backend's CPU cores consumed, CPU-quota throttling and memory,
and saves timestamped CSV under `results/lan-host-<timestamp>.csv`. It reads
Docker's local stats API out of band every two seconds and does not insert an
HTTP hop into the benchmark. The Unix socket must be accessible to the same
user who runs Docker. Keep both machines' clocks synchronized if correlating
this CSV with individual trial start times. CPU throttling is reported as the
percentage of scheduling periods in which a quota was hit, not percent of all
elapsed time. It is distinct from thermal throttling; Jetson `tegrastats` can
be used separately to observe temperature, clocks and power behavior.

## Stop and test

```sh
# Jetson: remove only the two dedicated benchmark containers and their runtime data.
./run.sh bench-host down
# Resume the existing Minikube profile when wanted:
minikube -p sat-tel start

# Source validation (Rust plus Python 3.10+ standard library):
./run.sh bench-check
```

Native tests use real loopback HTTP sockets, including all three workloads,
timeouts, oversized responses, reconnects and preserving pre-existing data.
The host helper tests CPU/throttling deltas, Docker stats HTTP exchange and
refusal to remove unrelated containers. Host networking, ARM64 containers and
the real two-machine network must be validated on the user's equipment.
