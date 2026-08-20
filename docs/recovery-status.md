# BitQuarry recovery status

Status date: 2026-08-21

## Outcome

BitQuarry v0.2 was reconstructed in the existing repository as a Windows-x64
portable BitTorrent v1 downloader. The restored build accepts `.torrent` files
and magnets, downloads through trackers, DHT, and explicit peers, persists its
queue and resume data, and protects pre-existing destination files.

The original damaged Git database and surviving build evidence remain under
ignored `dist/recovery` paths. The recovered history was pushed to the existing
private `officialjivaro/rust-bitquarry` repository; no replacement repository
was created.

## Verified baseline

- reconstructed Tauri desktop adapter and Svelte interface
- narrow capability/IPC boundary and portable path ownership
- single-instance locking, graceful shutdown, and redacted rotating logs
- bounded, cancellable `.torrent` and magnet adds
- destination collision rejection and explicit reuse-and-verify recovery
- queue persistence, pause/resume/remove controls, and paged file inspection
- 74 Rust tests and 11 frontend tests at recovery time
- local real-peer `.torrent` and magnet transfers
- dependency advisory, license, source, and production npm audits
- portable executable and license-bearing archive verification
- path-with-spaces, single-instance, native UI, and shutdown smoke checks
- hosted GitHub CI for Windows verification and supply-chain policy

PR #11 fixed the hosted supply-chain runner and an engine poll-timer race. It
was merged into `main` as `a37f94b` after all hosted checks passed.

## Current release decision

Windows Authenticode signing is deferred. Self-signed Authenticode certificates
are reserved for internal testing because they provide no public Windows trust.
Public direct packages may be unsigned if they disclose that status and include
verified SHA-256 checksums.

Automatic updates will use a separate application-update signature. Its public
verification key may be embedded in the application, but its private key must
never be stored in this repository.

## Next work

The accepted product scope, milestones, security constraints, update endpoints,
and resource budgets are maintained in `build-plan.md`. The v0.3 core-controls
milestone is complete. The immediate next step is v0.4 desktop integration:
drag-and-drop, Windows activation/associations, tray behavior, notifications,
autostart, installer packaging, and verified update checks.

## Space policy

Generated Rust build output, frontend dependencies, frontend bundles, and smoke
profiles are ignored and may be deleted after verification. Locked dependency
files recreate them. Source, final release artifacts, checksums, notices, and
recovery evidence are retained.
