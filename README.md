# BitQuarry

BitQuarry is a lightweight, Windows-first BitTorrent desktop downloader built with Rust, Tauri, Svelte, and TypeScript.

## Current build

BitQuarry 0.3 is an installer-free Windows application. Application-owned data
is kept under `%USERPROFILE%\Jivaro\BitQuarry`, separated into durable config,
downloads, engine state, managed metainfo, logs, and disposable cache folders.
Windows may show a SmartScreen warning for unsigned development builds.
BitQuarry uses the WebView2 runtime included with current supported Windows
installations.

Version 0.3 downloads BitTorrent v1 `.torrent` files and magnets through
trackers, DHT, and explicit magnet peers. A preflight displays metadata and lets
the user choose files, destination, rate limits, and seeding behavior before
downloading. Settings persist atomically; queue order and active limits survive
restart; completed downloads seed at a configurable 100 kbps default upload
cap. Removal keeps payload and managed metainfo unless the user explicitly
selects permanent deletion. Protocol encryption and v2-only torrents remain
deferred.

The source and desktop UI were reconstructed after a workstation reset and the
v0.3 core-controls milestone was verified on 2026-08-21. Direct packages remain
unsigned for now and include SHA-256 checksums. The accepted path to the public
jtorrent.net release is recorded in `docs/build-plan.md`.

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

Windows Authenticode signing is deferred. Direct packages record their unsigned
status and include SHA-256 checksums. Future automatic-update packages use a
separate cryptographic update signature whose private key is never committed.
