# Earth viewer reset repair — 2026-12-06

The cockpit layout update replaced React's stable selection setter with a new
selection callback on each App render. The viewport initialization effect depended
on that callback, so scene polling, recording progress and controls destroyed and
recreated the renderer. Its camera reset and its canvas briefly disappeared.
The replacement could also miss frame/options updates because its renderer type
was unchanged, so the readiness state did not trigger another synchronization.

The viewport now keeps the renderer for its component lifetime. A ref forwards
picks to the latest committed callback; frame, selection, display settings and
visibility update the existing controller. Hiding the cockpit still pauses drawing
without discarding its cameras or canvas. No renderer or orbital physics changes
are needed.

## Apply to the installed v3/v4 cockpit

Place `sat_tel_viewport_fix_20261206_v5.py` in the repository root. It checks all
five target files before applying, reports all conflicts together, preserves
unrelated edits and saves backups under `info/viewport-fix-*`. Existing README
and requirements files are not changed. After applying, it runs `git add` for the
repair's source, tests and documentation and prints their Git status. Other files
and existing staged changes are left alone; skipped documentation conflicts are
not staged. It does not commit or push. `--check` previews the full file preflight
without changing project files or the Git index. Rerunning also stages repair
files that were already applied, so staging can be retried safely.

On the Jetson:

```sh
(
  set -e
  cd /mnt/storage/ext/rktlab/satellite-telemetry
  python3 sat_tel_viewport_fix_20261206_v5.py
  ./run.sh minikube-build rust
  minikube -p sat-tel kubectl -- -n sat-tel rollout restart deployment/sat-tel-rust
  minikube -p sat-tel kubectl -- -n sat-tel rollout status deployment/sat-tel-rust --timeout=300s
)
```

The existing gateway serves this same frontend for Rust and Python, so only the
Rust image needs rebuilding for this repair. Keep the existing gateway port
forward running; if it is not running, start `./run.sh minikube-open`. Reload
http://localhost:8080 with Ctrl+Shift+R. Minikube stays running. Restarting the Rust
pod clears its runtime-only telemetry and manual orbit entries; Python's store and
the separate recording service are not restarted by these commands.

## Regression checks

The new tests were first run against the broken viewer: four failed. After the
repair, all **29 frontend tests** pass, along with TypeScript/build and formatting.
The tests exercise the real Viewport component, replacing only the GPU controller
at the jsdom boundary. They cover repeated scene/callback changes, the latest pick
callback, 3D/2D and visibility changes, updates during asynchronous initialization,
unmount during startup, recording controls, WATCHME/README and FLIP. The previous
App test mocked the whole Viewport and could not catch renderer recreation.

`frontend/e2e/viewport-lifecycle.spec.ts` also checks actual canvas identity across
four live scene refreshes and cockpit controls in a browser. That browser test
could not be executed in the repair workspace because Chromium is not installed;
physical Brave/WebGPU behavior remains a Jetson check. With Chromium installed,
the existing `./run.sh e2e` workflow includes it.

After verification, inspect `git diff --cached` and use your normal commit/push
commands. The installer stages its five target paths only; unrelated unfinished
work or earlier changes elsewhere are not added automatically.

For the manual check, rotate and zoom the globe, then leave it running for at least
ten seconds. The camera should stay where you left it while satellites update.
Flip the information panes; switch 2D/3D, WATCHME and README; start and stop a
recording. These updates must keep the existing canvas. Check both backend buttons.

## Jetson build test deadline correction

The v5 installation succeeded and staged its five files, but the subsequent Jetson
image build stopped at the frontend test step: 28 tests passed, including all four
viewport regression tests, while the full App interaction exceeded Vitest's default
five-second test deadline. It reported a timeout after about 9.7 seconds, with no
assertion failure. The command sequence therefore did not restart the deployment;
the running cockpit still had the old image.

`sat_tel_jetson_test_fix_20261206_v6.py` raises the frontend **per-test deadline to
30 seconds**. It keeps every assertion, the single worker, file isolation and
sequential test files. There are no retries or skipped tests. Application request
timeouts, renderer code and Kubernetes CPU limits are unchanged.

Run it from the repository root, then repeat the Rust build and rollout commands
above. The installer checks both its target files before applying, backs them up,
and runs `git add` for the applied changes. Earlier staged files stay staged;
committing and pushing remain manual. `--check` performs no source or index writes.
