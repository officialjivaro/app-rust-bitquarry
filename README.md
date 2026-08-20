# BitQuarry

BitQuarry is a lightweight, Windows-first BitTorrent desktop downloader built with Rust, Tauri, Svelte, and TypeScript.

## Current build

BitQuarry 0.2 is an installer-free Windows application. It keeps downloads,
resume data, DHT state, logs, and WebView data in a `BitQuarry-data` folder
beside the executable. Windows may show a SmartScreen warning for unsigned
development builds. BitQuarry uses the WebView2 runtime included with current
supported Windows installations.

Version 0.2 downloads BitTorrent v1 `.torrent` files and magnets through
trackers, DHT, and explicit magnet peers. Adds are cancellable and never block
controls for existing downloads. Destination collisions are rejected by
default, and the UI loads large file lists in bounded pages. Protocol encryption
and v2-only torrents are intentionally deferred.

The source and desktop UI were reconstructed after a workstation reset and
verified on 2026-08-20. The current portable archive is a fully tested but
unsigned development artifact. Authenticode signing is the remaining blocker
before public distribution; see `docs/recovery-status.md` for the handoff plan.

The repository is deliberately split into reusable layers:

- `crates/bitquarry-protocol` parses and encodes BitTorrent data.
- `crates/bitquarry-engine` owns authoritative download state and background work.
- `apps/desktop/src-tauri` exposes a narrow desktop IPC adapter.
- `apps/desktop/src` contains the Svelte user interface and no networking or filesystem logic.

## Development

Prerequisites are Rust stable (MSVC on Windows), Microsoft C++ Build Tools, WebView2, and Node.js. This workspace uses `pnpm` for frontend dependencies.

```powershell
cd apps/desktop
pnpm install
pnpm tauri dev
```

Run the complete local verification suite from the repository root:

```powershell
cargo fmt --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cd apps/desktop
pnpm test
pnpm check
pnpm build
```

Create an installer-free Windows executable with:

```powershell
cd apps/desktop
pnpm tauri build --no-bundle
```

The raw executable still uses the WebView2 runtime included with supported Windows installations.

To copy the release executable into `dist`, generate dependency notices and
checksums, and create a portable license-bearing archive, run:

```powershell
.\scripts\build-portable.ps1
```

Code signing is a separate release-owner step because it requires an
Authenticode certificate.
