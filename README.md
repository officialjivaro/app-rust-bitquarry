# BitQuarry

BitQuarry is a lightweight, Windows-first BitTorrent desktop downloader built with Rust, Tauri, Svelte, and TypeScript.

## Official downloads and support

The canonical BitQuarry product page is
[jtorrent.net/software/bitquarry](https://www.jtorrent.net/software/bitquarry/).
Immutable source releases and their assets are also available through
[GitHub Releases](https://github.com/officialjivaro/app-rust-bitquarry/releases/latest).
The current public build supports Windows 10 and 11 on x64; Linux and macOS are
not yet supported. Windows packages are currently unsigned with Authenticode,
so Windows may display Unknown Publisher or SmartScreen warnings. Verify the
published SHA-256 checksum before running a downloaded package.

See the [security policy](SECURITY.md), [MIT](LICENSE-MIT) and
[Apache-2.0](LICENSE-APACHE) license terms,
[issue tracker](https://github.com/officialjivaro/app-rust-bitquarry/issues),
and [current release](https://github.com/officialjivaro/app-rust-bitquarry/releases/latest)
before installing or reporting a problem.

## Current build

BitQuarry 0.6 is a lightweight Windows application available as a per-user
installer and a portable executable. Application-owned data is kept under
`%USERPROFILE%\Jivaro\BitQuarry`, separated into durable config, downloads,
engine state, managed metainfo, logs, and disposable cache folders. BitQuarry
uses the WebView2 runtime included with supported Windows installations.

Version 0.6 downloads BitTorrent v1 `.torrent` files and magnets through
trackers, DHT, PEX, LSD, and explicit magnet peers. A preflight displays metadata and lets
the user choose files, destination, rate limits, and seeding behavior before
downloading. Settings persist atomically; queue order and active limits survive
restart; completed downloads seed at a configurable 100 kbps default upload
cap. Removal keeps payload and managed metainfo unless the user explicitly
selects permanent deletion.

Networking controls include a stable configurable incoming TCP/uTP port, DHT, PEX,
LSD, independent UPnP and NAT-PMP mappings, exact per-torrent and total peer
caps, and bounded local/HTTPS IP blocklists with a last-known-good cache. SOCKS5
peer and HTTP(S) tracker proxying supports optional authentication stored in
Windows Credential Manager. Strict proxy mode is enabled by default whenever a
proxy is active and disables DHT, LSD, UDP trackers, incoming listening, port
mapping, and update networking. An endpoint-only proxy health check reports
availability and authentication failures without contacting a third-party
target. Hermetic loopback tests verify remote tracker DNS and the absence of
direct peer, tracker, and UDP fallback. BitQuarry also provides BitTorrent MSE/PE
protocol-encryption modes for disabled, preferred with one same-route plaintext
retry, and encrypted-only operation. New installs prefer encryption while
existing settings retain plaintext behavior during migration. MSE/PE is traffic
obfuscation, not anonymity, confidentiality, or a replacement for a VPN. The
v0.6 packages include this transport milestone. BitTorrent v2-only torrents
remain deferred.

Desktop integration includes drag-and-drop, single-instance activation, browser
magnet links, Open With registration for `.torrent`, tray controls,
close-to-tray, optional start-with-Windows, privacy-safe notifications, and
automatic signed update checks. Windows default-app choices are never replaced
silently. The portable build registers nothing and opens the downloads page
instead of downloading an installer.

Direct packages remain unsigned with Authenticode, so Windows may show an
Unknown Publisher or SmartScreen warning. Every package includes a SHA-256
checksum, and installed-build updates also require BitQuarry's separate
cryptographic updater signature. Version 0.3 did not contain an updater and
therefore needs a one-time manual install of 0.4 or later. Installed 0.4 and 0.5
builds can use the signed updater for 0.6 after the versioned installer and feed
are published on the official update endpoint.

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

Create an installer-free Windows executable with the explicit portable build:

```powershell
cd apps/desktop
pnpm tauri build --no-bundle -- --locked --no-default-features --features portable-build
```

The raw executable still uses the WebView2 runtime included with supported Windows installations.

To copy the release executable into `dist`, generate dependency notices and
checksums, and create a portable license-bearing archive, run:

```powershell
.\scripts\build-portable.ps1
```

Build the per-user NSIS package and signed updater feed with:

```powershell
.\scripts\build-installer.ps1
```

This requires the external encrypted updater key described in
`docs/updater-release.md`; the private key is never stored in the repository.
Every publication keeps the current complete release set plus up to three
prior complete release sets for rollback. `scripts/verify-release-history.ps1`
checks that inventory and never deletes artifacts automatically.

The installer writes only to the current user's `%LOCALAPPDATA%` and HKCU
registry hive. It offers BitQuarry through Windows Registered Applications and
Open With without changing protected default-app choices. The portable build
does not register file or URL handlers. To exercise install, upgrade, handler,
and uninstall behavior on a clean current-user installation state, run:

```powershell
.\scripts\test-windows-integration.ps1 -InstallerPath .\dist\BitQuarry-v0.6.0-windows-x64-setup.exe
```

Windows Authenticode signing is deferred. Direct packages record their unsigned
status and include SHA-256 checksums. Automatic-update packages use a separate
mandatory signature whose private key is never committed. See
`docs/updater-release.md` for the manual jtorrent.net publishing procedure.
