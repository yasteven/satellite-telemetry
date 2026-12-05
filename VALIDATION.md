# Delivery verification — Sat-Tel documentation revision

Environment: x86_64 Linux, Rust 1.100.1, Node 24.22.3, npm 11.19.1.

This revision changes frontend presentation, documentation and the Docker build
context. The Rust API implementation is unchanged from the tested first draft.

Completed checks:

- 25 Rust tests: 9 unit tests and 16 API integration tests. CRUD, validation,
  timestamp normalization, combined filters, numeric sorting, pagination,
  concurrent writes, mailbox overload, capacity, shutdown, CORS, archive startup,
  sample provenance/deletion, orbital freshness, coordinate conversion, track
  bounds and static UI serving all pass.
- Strict Clippy passes for the service and standalone developer tool.
- 18 frontend unit/component tests pass. These cover date/measurement validation,
  UTF-8 limits, API error messages, form retry preserving input, table selection,
  sorting/paging, globe coordinates and both date-line crossing directions.
- TypeScript compilation and Vite production build pass. The UI and graphics
  module are separate bundles. Three.js produces an expected large-chunk warning
  (the renderer bundle is roughly 967 kB minified / 279 kB gzipped).
- Seven Playwright browser workflows pass against a real native Axum process:
  globe/map rendering, shared selection and sample recording; manual CRUD and
  validation; numeric sorting and pagination; disconnected backend handling;
  mobile layout and keyboard dismissal of the form; keyboard title toggling,
  linked README/API/requirements navigation and retained cockpit state; mobile
  documentation tables and both overview metrics.
- WebGL2 rendering was exercised through Chromium 158 / SwiftShader. Both 3D and
  2D screenshots were visually inspected. Mobile was checked at 390 × 844.
- The optional Playwright WebGPU test passes for both views using Chromium 158 with a
  Google SwiftShader WebGPU adapter. It reported `data-renderer=webgpu` and no
  page errors or graphics-failure state. This verifies the WebGPU code path, not
  physical GPU performance. The README round trip also resumes the WebGPU view
  without errors. Desktop images were visually inspected.
- Vite development serving was checked for all six Markdown imports outside the
  frontend folder. Production compilation bundles those same repository documents;
  README links stay inside the documentation view.
- Developer source export includes Rust, TypeScript, CSS, frontend configuration,
  tests, Dockerfile and documentation, excluding build/dependency output and large
  map coordinates. The distributable archive includes those map coordinates.

All automated orbital tests use bundled data and require no provider network
requests. The bundled five-satellite catalog was obtained from CelesTrak once;
no repeated live-provider requests were made during browser testing.

Not verified here: Docker/Podman image execution (no engine available), ARM64
execution, physical GPU performance, Safari/Firefox and physical touch devices.
The final Alpine image needs no graphics devices: browser graphics belong to the
client. Container builds run Rust and frontend unit tests, and compile both apps.

The manifest declares Rust 1.88 as its minimum, but that minimum was not separately
tested; use current stable Rust with the committed lockfile. The frontend is
verified on Node 24. Tests and implementation source are included for local reruns.

The repository URL and container/device verification are tracked in the
[requirements checklist](docs/requirements.md).
