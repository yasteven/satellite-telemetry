# Cockpit controls and viewer load test

## Controls

**README >**, **COCKPIT**, **WATCHME ▶**, **RECORD** and **FLIP** are adjacent
text controls in one group immediately beside Sat-Tel. They use the same type,
spacing and interaction style. The service/backend controls stay at the right.
On narrow screens the navigation group wraps together below the title.

**COCKPIT** and **WATCHME ▶** switch views within the current page. The viewport
stays mounted, its render loop pauses while hidden, and camera/selection/filter
state is retained. Playback mounts only while WATCHME is visible, so hidden video
stops playing. **RECORD 📷** starts screen + microphone capture; **STOP 🔴** saves
it. Capture continues across cockpit, playback and README views. Name the next
recording in WATCHME; the default is “Sat-Tel session”.

**FLIP 🪞 >** moves the catalog and selected-satellite panes together to the other
side of the Earth view. Narrow screens stack the viewport above the information
panes. The Add entry fields start blank and label altitude in **km** and velocity
in **km/s**. Read-only text has no editing caret; form fields retain theirs.

Select a manual row in the telemetry log to show its stored measurements in the
selected-satellite pane. **Edit reading** updates that same row's altitude,
velocity, timestamp and status. Its UUID and satellite ID remain unchanged.
Catalog/prediction samples retain their original values and provenance.

**Set orbital elements** / **Edit orbital elements** opens an inline editor for
name, UTC epoch, inclination, ascending node, eccentricity, argument of perigee,
mean anomaly and mean motion. **Use LEO starting preset** fills editable starting
values; nothing changes until **Save orbit**. This reuses the existing SGP4
propagator. No vector integrator or new simulation engine is added. Position,
latitude, longitude, speed and period are derived from the saved mean elements;
a scalar altitude and speed alone do not determine an orbit.

Manual orbits use zero drag, WGS84 and the same seven-day validity window as the
catalog. Epoch defaults to the scene clock, including archive replay. Invalid
orbits are rejected before replacing the old one. IDs cannot replace satellites already in the loaded
catalog. At most 128 manual orbits are retained until backend restart; editing
one does not rewrite telemetry history. Manual orbit predictions are marked
`manual_sgp4` and have unknown health.

## Generate a retained dataset from the LAN tester

The APIs stay in the existing Minikube cluster. The native Rust client runs on
**10.0.0.13**, reaching the Jetson at **10.0.0.14**. From the project root on the
Jetson, start the existing profile, restore LAN mappings, then rebuild/deploy and
start the cockpit forward in one command:

```sh
minikube -p sat-tel start && ./run.sh minikube-lan up --bind 10.0.0.14 --client 10.0.0.13 && ./run.sh cockpit all
```

Leave that terminal running and open **http://localhost:8080** on the Jetson.
Stop an earlier cockpit/port-forward terminal with Ctrl+C before running it.
The LAN setup keeps four-CPU API allowances; the subsequent deploy preserves them.

On the tester, after pulling the updated source:

```sh
# Populate both independent API stores; leave rows in place.
./run.sh telemetry-load --host 10.0.0.14 --count 10000 --threads 12 --connections 128

# Or target just one backend; 100, 1000, 10000, etc. are accepted.
./run.sh telemetry-load --target rust=http://10.0.0.14:18080 --count 1000 --threads 12
```

The command above writes **10,000 entries per backend**, sequentially, with
128 persistent connections. It leaves accepted readings in place. Each fresh
archive store ends at **10,005 readings**, including five startup samples.
Restarting an API clears its readings, so complete deployment before the load.

Options include `--satellites 100`, `--connections 32`, and
`--output results/viewer`. Defaults are 1,000 new readings, up to 100 synthetic
satellite IDs and 32 persistent HTTP connections. Threads and connections are
independent settings. The program checks available capacity before each target,
prints accepted writes/s, then measures first/middle/last-page requests, numeric
sorting and filters. It prints p50/p95/max times and writes **report.txt**.
These are HTTP/API fetch timings, **not browser rendering or FPS measurements**.
The UI footer independently shows fetch duration for the current page.

The default runtime capacity is now **100,000** readings in both implementations;
`MAX_ENTRIES` may set 1–100,000. Five archive seed readings count toward capacity.
For example, a fresh archive backend fits 99,995 generated entries. The store is
still an actor-owned in-memory map, cleared on restart; no SQL database or Python
multiworker storage architecture has been added. The generator does not fabricate
10,000 orbital objects: it creates telemetry history for the table.

The generated run prefix and a cleanup command are printed before writes begin.
Use the exact printed command to remove only that run:

```sh
./run.sh telemetry-load --cleanup results/viewer/RUN-rust/manifest.json
```

The manifest is for the tool, not a report you need to read. Cleanup scans the
run's exact generated satellite IDs, including a write whose response was lost.
Writes are never automatically retried. Ctrl+C stops scheduling new writes and
lets in-flight requests finish; accepted rows remain. Cleanup can be rerun.

The startup command already forwards the cockpit. To reopen it later without
rebuilding, use `./run.sh minikube-open` and visit **http://localhost:8080**.
Select Rust or Python and refresh the telemetry log
with its refresh action (or reload the page after external population). Use the
page number field, first/last buttons, sort headings and filters to test the large
dataset. For a tester-machine browser, keep the Jetson port-forward running and
use `ssh -N -L 8080:127.0.0.1:8080 seejn@10.0.0.14`, then open localhost there.
Recording uses the gateway and localhost/HTTPS; the direct throughput ports are
not the full recording cockpit.

## API additions

| Endpoint | Behavior |
| --- | --- |
| `PUT /telemetry/:uuid` | Same five-field body as POST; edits a manual reading; satellite ID is fixed. |
| `GET /manual-orbits/:satelliteId` | Retrieve saved mean elements. |
| `PUT /manual-orbits/:satelliteId` | Create/replace validated mean elements; returns 200. |
| `GET /manual-orbits/:satelliteId/track` | Existing 181-point SGP4 track; optional timestamp. |
| `POST /manual-orbits/:satelliteId/sample` | Append a predicted reading; health remains unknown. |
| `GET /health` | Also reports `maxEntries` for population preflight. |

Angular elements are degrees; mean motion is revolutions/day; eccentricity is
unitless. Mean motion is limited to 0.5–18, inclination 0–180, other angles
0–less than 360, eccentricity 0–less than 1. Perigee must be above the Earth.
Both backends implement the same extensions and validation rules.

## Installer conflict handling

The installer checks **all** target files before writing project files. It
recognizes the original LAN baseline, prior cockpit fixes and the supplied
requirements-file variant. It attempts three-way merges for local edits.

Every conflict is listed, with current/base/proposed files, a diff and a merge
candidate under the printed `info/` report directory. Source conflicts block
application of the whole runtime update, without discarding local edits.
Documentation conflicts preserve those files and do not block application fixes;
the new guide remains available from the cockpit README navigation. A complete
backup and an applied patch are saved before writing. Rerunning is idempotent.

Use `--check` to inspect the whole update without applying, or `--print-patch`
for its prepared diff. Both modes evaluate every payload path.

The header/staging update installer runs **`git add --all -- .`** after applying.
This stages all pending project changes, including earlier edits, new source
folders and deletions. Build outputs, reports and downloaded installers remain
ignored. It then leaves only the commit and push for you; it makes neither.
The executing installer removes itself on success, with a recovery copy under
its printed `info/` backup directory. Dry runs, conflicts and staging failures
keep the installer available. If Git staging fails after application, the output
says so explicitly; fix the Git error and rerun the same script to stage the
already-applied changes. Existing local edits are still merged or preserved.

## Manual acceptance

1. Confirm both Rust and Python cockpit URLs load; switch to 3D and 2D views.
2. Start a recording of **this Sat-Tel tab**, move the globe, switch to WATCHME
   and back, then stop. Play the saved session with sound and seek it.
3. Flip the information panes and verify camera/selection stay unchanged. Review
   at desktop and narrow widths and navigate controls by keyboard.
4. Add a manual reading with blank measurement fields, select it, edit the saved
   values inline, then save a preset orbit and alter an element. Earlier readings
   must remain unchanged. Invalid input must leave the old orbit intact.
5. Populate 10,000 rows from the tester, then page, sort, filter, add/edit/delete
   in each backend. Save the readable reports and run scoped cleanup.

The customer-required features remain in place. Physical browser permission,
WebGPU and ARM64 deployment checks are still performed on your machines.


## Jetson container build recovery

The layout v3 installer successfully applied all 44 files on the Jetson. The
subsequent Rust image build failed in Vitest: five isolated workers timed out
starting while Cargo compiled in parallel. Two files ran successfully; the five
startup failures are not successful test coverage. The log does not establish
an out-of-memory kill; concurrent build resource pressure is the working cause.

The build correction keeps every test enabled and isolated, but runs frontend
test files one at a time (`fileParallelism: false`, `maxWorkers: 1`). Cargo uses
**two compiler jobs** and **two Rust test threads** inside the image build.
These are build settings; Kubernetes CPU limits, Tokio runtime threads and the
external 12-thread LAN tester are unchanged. Keep Minikube running.

BuildKit now caches downloaded crates and compiled artifacts. Completed work
can be reused after a source edit or interrupted build. Target caches are
separated by CPU architecture and locked while used. The final executables are
copied out of the cache into `/out` before the runtime image copies them.
The first build using these new mounts starts with empty caches; subsequent
builds reuse them. Build with the normal Docker/Minikube commands; do not delete
the builder cache to retry this failure.

After applying the build correction, resume:

```sh
./run.sh minikube-build rust python gateway
```

The failed command stopped before deployment restart, so it did not roll out the
new cockpit. Once all three images build and load successfully, restart the
three deployments and wait for each rollout before reopening the port-forward.
The separate recorder deployment does not need rebuilding for this correction.

References: [Vitest file parallelism](https://vitest.dev/config/fileparallelism)
and [Docker cache mounts](https://docs.docker.com/build/cache/optimize/).
