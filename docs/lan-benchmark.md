# Native LAN throughput comparison

Run the **Rust tester directly on a separate LAN computer**. It sends HTTP/1.1
requests over persistent TCP connections to each API. There is no tester
container, Kubernetes Job, gateway, `kubectl port-forward`, browser, or Python
request loop in this measurement path.

The tester needs a Rust toolchain (1.88 or newer), a C linker, and Git. It builds
its own small crate; it does not build the cockpit or install Python packages.
On Ubuntu install `build-essential` if the linker is missing. The normal
`run.sh` developer tool dispatches the new commands.

## Measured Jetson run — 2026-12-06

The supplied terminal capture records a complete **54/54-trial run with 2,889,681
measured HTTP requests and zero errors**. The separate Jetson setup output
confirms that both targets remained in the existing Kubernetes deployments.

| Setting | Recorded configuration |
| --- | --- |
| API host | Jetson Orin Nano, ARM64 Linux, Docker-backed Minikube profile `sat-tel` |
| LAN addresses | Jetson `10.0.0.14`; tester `10.0.0.13` |
| Request path | Native tester → Jetson kernel forwarding → NodePort → existing API pod |
| API ports | Rust `18080` → NodePort `30782`; Python `18081` → NodePort `30767` in this run |
| API CPU ceilings | Four CPUs each; Minikube node outer CPU ceiling reported unlimited |
| API workers | Rust: four Tokio threads; Python: one Uvicorn worker and one shared process-local store |
| Load source | Separate Linux x86_64 machine; native release-mode Rust tester, 12 worker threads |
| Dataset | Five existing demo readings per API, plus 200 generated readings per API |
| Trials | 8/32/128 persistent connections × 3 workloads × 3 repeats × 2 backends |
| Timing | Two-second warmup; ten-second measured interval plus final in-flight drain per trial |
| Ordering | One target measured at a time; target order alternates between repeats |

The command on the tester was `./run.sh bench-lan --host 10.0.0.14 --threads 12`.
The tables below reproduce its final aggregate summary; ratios are calculated
from the printed request rates.

| Workload | Connections | Rust requests/s | Python requests/s | Rust / Python |
| --- | ---: | ---: | ---: | ---: |
| GET one | 8 | 4,436.9 | 1,669.8 | 2.66× |
| GET one | 32 | 9,419.5 | 1,751.1 | 5.38× |
| GET one | 128 | 19,718.0 | 1,507.4 | 13.08× |
| Filtered list | 8 | 2,398.2 | 1,306.3 | 1.84× |
| Filtered list | 32 | 5,169.0 | 1,342.2 | 3.85× |
| Filtered list | 128 | 8,093.4 | 1,176.9 | 6.88× |
| Create/read/delete | 8 | 4,318.5 | 1,684.9 | 2.56× |
| Create/read/delete | 32 | 9,158.2 | 1,752.3 | 5.23× |
| Create/read/delete | 128 | 19,754.0 | 1,545.0 | 12.79× |

All nine workload/concurrency pairs favored the Rust implementation. At 128
connections the CRUD results are **6,584.7 completed transactions/s for Rust**
and **515.0/s for Python**; each transaction is POST + GET + DELETE. The table
above counts those as three HTTP requests, not one transaction.

| Workload | Connections | Rust p95 ms | Python p95 ms | Rust p99 ms | Python p99 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| GET one | 8 | 2.877 | 6.215 | 4.563 | 7.747 |
| GET one | 32 | 5.071 | 19.471 | 7.027 | 68.095 |
| GET one | 128 | 9.335 | 134.783 | 11.583 | 140.031 |
| Filtered list | 8 | 4.987 | 7.759 | 6.875 | 9.567 |
| Filtered list | 32 | 9.319 | 25.199 | 11.863 | 74.303 |
| Filtered list | 128 | 22.959 | 158.207 | 27.087 | 165.119 |
| Create/read/delete | 8 | 2.923 | 6.119 | 4.307 | 7.579 |
| Create/read/delete | 32 | 5.219 | 19.887 | 6.847 | 68.927 |
| Create/read/delete | 128 | 9.543 | 134.655 | 12.055 | 146.431 |

Request rates are total successes divided by total measured elapsed time across
three repeats. **p95/p99 are medians of the three trial percentiles**, not pooled
percentiles. Latency includes the full LAN request/response path. This is a
closed-loop load sweep; it does not measure fixed-arrival-rate tail latency.

The busiest reported tester trial used **0.99 CPU cores**, with its busiest
runtime thread at **10%**. These measurements show no tester CPU saturation in
this run. The capture does not include server CPU/quota, temperatures, clocks,
NIC link speed or network utilization, so it does not establish which resource
limits either backend or their maximum sustainable capacity.

Both APIs have a four-CPU allowance, but Python's single worker does not provide
four-way application parallelism. Simply adding Uvicorn workers would create
independent telemetry stores. A multiprocess Python design with shared storage
would be a different architecture to implement, validate and measure. This run
supports the choice of Rust for **these shipped configurations**; it is not a
universal language speed ratio or evidence about AI-generated code correctness.

Evidence: [captured terminal output](https://github.com/yasteven/satellite-telemetry/blob/main/docs/benchmarks/jetson-lan-20261206.txt).
The original HTML report and trial CSV remain on the tester at
`/home/seeab/ext/rktlab/satellite-telemetry/results/lan-1796546646/`. Open
`report.html` there for the generated report. The supplied evidence contains
rounded console results, not the CSV's individual elapsed times and counts;
no missing raw samples have been reconstructed. A source commit ID and server
resource samples were not recorded with this capture. For a later reproducible
rerun, retain `git rev-parse HEAD` and the `minikube-lan stats` CSV alongside the
HTML and trial CSV.

## Jetson: keep both backends in Kubernetes

Keep the existing `sat-tel` Minikube profile and backend deployments running.
The Rust tester is the only component moved to the separate LAN machine.
The data path is the tester's native TCP sockets, the Jetson's two LAN port
mappings, Kubernetes NodePort Services, and the existing API pods.

```sh
cd /mnt/storage/ext/rktlab/satellite-telemetry
# Only if the existing profile is stopped:
minikube -p sat-tel start
# Measured setup: Jetson = 10.0.0.14, tester = 10.0.0.13
./run.sh minikube-lan up --bind 10.0.0.14 --client 10.0.0.13
```

This exposes **18080 for Rust** and **18081 for Python** on the Jetson LAN IP,
restricted by these forwarding rules to the supplied tester IP. It creates two
NodePort Services selecting the existing pods. It never starts a tester Job or
creates replacement backend containers. The normal cockpit, recording service,
ClusterIP Services and volumes stay in the same cluster.

The helper defaults to a **four-CPU allowance for each existing API** and four
Tokio workers for Rust. `--cpus 1` is available for a controlled baseline. A
changed pod configuration restarts that API and resets its runtime telemetry;
reapplying the same settings does not request a rollout restart. Memory limits,
orbital feed settings and Python's coherent single-process store are preserved.
A CPU allowance is a shared ceiling, not four dedicated physical cores.
The helper displays the Minikube node's outer CPU ceiling and refuses an outer
limit below the requested API allowance. Other pods still share that node.

Minikube's Docker bridge IP is normally reachable only from the Jetson itself.
The helper adds narrowly scoped Linux DNAT/SNAT and forwarding rules so the
other LAN computer can use the **Jetson's LAN IP**. There is no userspace TCP/HTTP
proxy or Kubernetes API-server port-forward in the request path. Kernel NAT and
Kubernetes networking are included in the measured end-to-end throughput.

Run as your **normal Minikube user**. The helper requests `sudo` only for
`iptables`; it does not run Minikube under root. It requires Linux, the local
Docker driver, IPv4 forwarding, and Docker's iptables firewall backend
(`iptables-nft` compatibility mode is supported; Docker's native nftables
backend is not). Existing Docker firewall chains/policies are not flushed or
replaced. The added rules are tagged and tracked under `info/` for exact cleanup.

Re-running the same `up` command restores missing rules without duplicates.
After changing either machine's IP or the Minikube node IP, run
`./run.sh minikube-lan down` before setting up the new addresses. Rules are
runtime-only; re-run `up` after a Jetson reboot. There is no route to add on the
tester. `up` verifies each NodePort from the Jetson; the tester's preflight then
verifies the complete LAN path. Existing host firewall extensions may need
additional configuration if they run before these Docker forwarding rules.

If you already followed the superseded standalone-container instructions,
remove only those extra containers, then resume the existing profile:

```sh
./run.sh bench-host down
minikube -p sat-tel start
./run.sh minikube-lan up --bind 10.0.0.14 --client 10.0.0.13
```

`bench-host` now supports only that cleanup operation. The native tester itself
and its command line are unchanged. Prefer wired Ethernet and avoid concurrent
builds, recordings or a second throughput run while measuring.

## LAN computer: clone and run

```sh
git clone git@github.com:yasteven/satellite-telemetry.git
cd satellite-telemetry
# Use the Jetson address printed by minikube-lan up:
./run.sh bench-lan --host 10.0.0.14 --threads 12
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
./run.sh bench-lan --host 10.0.0.14 --threads 12 \
  --connections 8 --seconds 1 --warmup 0.2 --repeats 1
```

For a longer sweep:

```sh
./run.sh bench-lan --host 10.0.0.14 --threads 12 \
  --connections 8,32,128,256 --seconds 20 --warmup 3 --repeats 3
```

Explicit direct endpoints are supported, including reachable Kubernetes
NodePorts if routing is already configured:

```sh
./run.sh bench-lan \
  --target rust=http://10.0.0.14:18080 \
  --target python=http://10.0.0.14:18081 --threads 12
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
list workloads, begin with matching row counts on both APIs. The helper keeps
the existing Kubernetes data; it does not reset or delete it. A paired run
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
./run.sh minikube-lan stats
```

It prints CPU cores consumed and CPU-quota throttling for the **actual API
containers in Kubernetes**, and saves timestamped CSV under
`results/kube-lan-host-<timestamp>.csv`. It samples container cgroup counters
through short `kubectl exec` reads every five seconds, outside the measured
request path. This monitoring adds some control-plane work; increase
`--interval` or omit it for a run with less monitoring overhead. A container
restart resets the monitor's baseline. Keep the machines' clocks synchronized
to correlate CSV timestamps with the tester's trial starts. CPU throttling is
reported as scheduling periods in which the quota was hit, not thermal
throttling or percent of elapsed time. Jetson `tegrastats` can separately show
power, temperature and clock behavior.

## Remove LAN access and test the source

```sh
# Jetson: remove only the LAN mappings and their two NodePort Services.
./run.sh minikube-lan down
# The backend deployments and Minikube continue running.

# Source checks (Rust and Python 3.10+ standard library):
./run.sh bench-check
```

Native tests use real loopback HTTP sockets, including all three workloads,
timeouts, oversized responses, reconnects and preserving pre-existing data.
The Kubernetes helper tests selectors, CPU patches, scoped rule generation,
idempotence, rollback, cgroup parsing and preserving backend deployments on
cleanup. Local checks validate the native code and helper orchestration. The
2026-12-06 user-supplied setup output and complete LAN benchmark validate the
actual two-machine NodePort/forwarding path; results and limits are recorded
above and in the [validation record](../VALIDATION.md).

References: [Kubernetes NodePort Services](https://kubernetes.io/docs/concepts/services-networking/service/#type-nodeport),
[Minikube access](https://minikube.sigs.k8s.io/docs/handbook/accessing/), and
[Docker's iptables forwarding rules](https://docs.docker.com/engine/network/firewall-iptables/).
