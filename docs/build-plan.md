# BitQuarry build plan

Status: v0.6 transport hardening approved for release on 2026-08-31; broader v1.0 qualification remains future work

This document is the canonical roadmap after the v0.2 recovery. It records
product decisions separately from implemented behavior so release notes and the
UI never claim support before the corresponding acceptance tests pass.

## Product direction

BitQuarry is a lightweight Windows 10/11 x64 BitTorrent v1 downloader. The
first complete release supports `.torrent` files and magnets without accounts,
advertising, analytics, telemetry, or cloud services. Logs, configuration,
queue state, and managed metainfo remain local.

The v1 protocol scope is:

- BitTorrent v1 single-file and multi-file metainfo
- hexadecimal and Base32 `btih` magnets
- HTTP, HTTPS, and UDP trackers
- DHT, peer exchange (PEX), and local service discovery (LSD)
- incoming and outgoing TCP peers
- BitTorrent metadata exchange and verified piece storage

BitTorrent v2/hybrid torrents and web seeds remain deferred until the v1
client is complete and stable.

## Accepted defaults

- Display transfer rates in decimal `kbps` and `Mbps` wherever possible.
- Convert rate limits to bytes per second only at the engine boundary.
- Seed completed downloads indefinitely at a default upload cap of 100 kbps
  (12,500 bytes per second).
- Allow no seeding, indefinite seeding, ratio limits, time limits, unlimited
  upload, and per-torrent overrides.
- Never delete downloaded files automatically.
- Preserve the original `.torrent` selected by the user.
- Maintain a BitQuarry-managed metainfo copy that can be deleted independently.
- Permanently delete payload files only after an explicit user confirmation.
- Enable strict no-leak behavior by default whenever a SOCKS5 proxy is active,
  while allowing the user to turn strict mode off.
- Start with Windows is available but disabled by default.
- Use a minimal 16:9 desktop layout, initially 1280 by 720 pixels.

## Current v0.6 baseline

| Area | Implemented through v0.6 | Remaining |
| --- | --- | --- |
| Input | v1 `.torrent`, magnets, drag/drop, browser activation, bounded preview and file selection | v2/hybrid and web seeds |
| Discovery | HTTP/HTTPS/UDP trackers, DHT, PEX, LSD, explicit peers, private-torrent suppression, MSE/PE | v2/hybrid and web seeds |
| Storage | collision rejection, verified reuse, resume data, managed metainfo, safe explicit deletion | no current v1 gap |
| Lifecycle | pause/resume/cancel/remove, persistent queues, tray, notifications, autostart | scheduler deferred |
| Bandwidth | persistent global and per-torrent limits in decimal kbps | no current v1 gap |
| Privacy | redacted logs, restricted IPC, SOCKS5h, strict mode, credential manager, blocklists, proxy health, hermetic leak lab, MSE/PE | elevated external traffic validation |
| Networking | outgoing/incoming TCP and uTP, UPnP, NAT-PMP, peer caps, MSE/PE | broader real-swarm compatibility evidence |
| Desktop | portable and current-user installer, associations, tray, autostart, notifications | Authenticode deferred |
| Releases | portable/installed packages, notices, checksums, signed update checks | jtorrent.net upload is manual |

The recovered v0.2 executable is approximately 5.45 MB and its portable ZIP is
approximately 2.56 MB. These figures are the baseline for size regressions.

## Milestone 1: v0.3 core controls — completed 2026-08-21

### Persistent settings

- Add a versioned, atomically written `settings.json` under
  `%USERPROFILE%\Jivaro\BitQuarry\config`.
- Validate and migrate settings before starting the engine.
- Separate live-applied values from settings that require an engine restart.
- Add functional settings for downloads, bandwidth, queues, seeding, and
  appearance. Connection, privacy, desktop-integration, and update fields land
  with their implementing milestones so saved controls are never inert.

### Add and file-selection workflow

- Use one preflight flow for `.torrent` files and magnets.
- Resolve and validate metadata before disk-bound download work begins.
- Display destination, total size, trackers, and a bounded, paged file tree.
- Support select all, select none, folder selection, and individual files.
- Pass the selected file indices through the engine API into the backend.
- Copy validated metainfo into a bounded BitQuarry-managed store keyed by info
  hash. Never modify or delete the user's original `.torrent` file.

### Removal workflow

Removing a queue entry presents two independent, unchecked options:

- permanently delete downloaded payload files
- delete BitQuarry's managed `.torrent` copy

Before permanent payload deletion, show the resolved destination, file count,
and total size. Refuse paths outside the exact torrent-owned destination and
refuse links, reparse points, traversal, or ambiguous Windows paths.

### Seeding, bandwidth, and queues

- Apply the 100 kbps default seeding cap.
- Add global and per-torrent upload/download limits.
- Add seed ratio and time policies plus an explicit no-seeding mode.
- Add maximum active downloads and maximum active seeds.
- Persist queue ordering and expose move-up/move-down controls.
- Keep file sizes in suitable MB/GB units while using kbps/Mbps for rates.

## Milestone 2: v0.4 desktop and distribution — completed 2026-08-21

The accepted, implementation-ready plan is in
[docs/v0.4-build-plan.md](v0.4-build-plan.md). It records the architecture,
settings migration, security boundaries, package variants, updater key
custody, phased delivery gates, and acceptance matrix.

The corresponding [execution plan](v0.4-implementation-plan.md) maps that work
to the current repository files and records the approved one-commit,
one-final-push procedure. Implementation and release verification are complete.

- Refresh the UI around a compact torrent list, thin toolbar, collapsible
  inspector, and simple settings surface.
- Use a 1280x720 default window and a 960x540 minimum window.
- Add `.torrent` drag-and-drop and safe handling of activation arguments.
- Register `magnet:` and `.torrent` associations in the installer.
- Add tray controls, minimize-to-tray, explicit Quit, and completion/error
  notifications.
- Add optional start-with-Windows integration, disabled by default.
- Produce both an installer and a portable ZIP.
- Continue publishing unsigned Windows packages with SHA-256 checksums while
  Authenticode signing is deferred.

Accepted desktop defaults are close-to-tray with a configurable close-to-quit
alternative, autostart hidden when enabled with a configurable visible-start
alternative, sequential preflights for multiple dropped torrents, private
notification text as an option, and user-confirmed Windows association
selection. The existing UI is refined rather than replaced.

### Automatic update checks

Use Tauri update signatures, which are cryptographic artifact signatures and
are separate from Windows Authenticode.

- Check once after startup and no more than once every 24 hours.
- Provide a manual Check for updates action.
- Never force an update or silently restart the application.
- Give installed builds a verified one-click update path.
- Give portable builds a verified download notification.
- Keep the update private key outside the repository and embed only the public
  verification key.

Planned public endpoints:

- `https://jtorrent.net/bitquarry/updates/latest.json`
- `https://www.jtorrent.net/software/bitquarry/`
- `https://jtorrent.net/donate`
- `https://jtorrent.net/proxies`
- `https://jtorrent.net/vpn`

The last three links open in the system browser from allowlisted UI actions.
BitQuarry does not embed remote pages or send application state to them.

## Milestone 3: v0.5 networking and privacy — completed 2026-08-24

- Add a configurable listening port or bounded random port range.
- Add optional UPnP and NAT-PMP mappings with shutdown cleanup.
- Add independent DHT, PEX, and LSD controls, respecting private torrents.
- Add SOCKS5 peer and HTTP(S) tracker proxying with optional authentication.
- Add local-file and HTTPS URL blocklists with strict size limits,
  last-known-good fallback, and explicit refresh status.
- Enforce maximum active torrents in BitQuarry and enforce peer connection caps
  at the transport boundary.

When strict proxy mode is active, disable any route that cannot be proven to
use the proxy, including DHT, LSD, UDP trackers, incoming listening, UPnP, and
NAT-PMP. Automated tests must observe sockets and DNS behavior; a settings
toggle without leak tests is not sufficient.

The post-release hardening pass adds that hermetic lab, endpoint-only proxy
health with recovery, fail-closed blocklist routing, and deterministic
port-mapping lease tests. Real-router and elevated packet-capture evidence
remain separate manual checks.

## Milestone 4: v0.6 transport hardening — release approved 2026-08-31

The maintained librqbit patch now enforces exact per-torrent and total peer
connection limits and provides a bounded MSE/PE transport extension without
replacing the engine.

Encryption modes are disabled, prefer encrypted with plaintext fallback, and
require encrypted. The UI and documentation describe protocol encryption as
traffic obfuscation, not anonymity, identity protection, or a VPN.

New installs default to preferred encryption. Existing v0-v3 settings migrate
to disabled. TCP and uTP required-mode transfers, strict SOCKS preferred-mode
retry behavior, Transmission 4.1.3 interoperability, and a bounded Ubuntu
public-swarm piece check pass. The manual external checks retain no payload and
do not run in CI.

Version 0.6 publishes the completed source milestone. Before v1.0, complete
broader real-swarm compatibility tests, elevated proxy leak validation,
clean-machine installer checks, and the remaining process-tree/startup resource
measurements. The local
source qualification, including portable compilation and size budgets, is
recorded in [docs/evidence/v1-transport-source.md](evidence/v1-transport-source.md).

## Lightweight budgets

Measure these on a clean supported Windows installation:

- release executable below 10 MB
- portable ZIP below 6 MB
- idle CPU below 1% after startup settles
- idle working set below 100 MB including WebView2
- typical warm startup below two seconds
- no swarm traffic while the queue is empty
- no more than one automatic update request per 24 hours

Generated Rust targets, frontend dependencies, and smoke profiles remain
disposable and should be removed after verification. Final release artifacts,
checksums, notices, and recovery evidence are retained. Publication keeps the
current complete release plus up to three prior complete releases; no build or
verification script silently deletes older versions.

The final v0.4 measurements are recorded in
[`docs/evidence/v0.4-release.md`](evidence/v0.4-release.md). Package size and
settled CPU pass these targets. The WebView2-based UI misses the aspirational
startup and process-tree memory targets on the release machine; this is an
explicit performance exception, not an unmeasured claim.

## Immediate implementation order

1. Confirm the hosted supply-chain policy after the source milestone reaches
   `main`; local formatting, linting, tests, frontend checks, portable compile,
   and size budgets are complete.
2. Perform optional elevated packet-capture and real-router validation on
   representative hardware.
3. Re-measure executable size, warm startup, idle CPU, and process-tree memory
   before setting v1.0 budgets.
4. Publish v1.0 only through a separate release decision; keep the current
   complete release plus up to three previous complete rollback versions.
