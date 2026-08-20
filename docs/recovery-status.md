# BitQuarry recovery status

Status date: 2026-08-20

## Outcome

BitQuarry v0.2 has been reconstructed in the existing repository as a
Windows-x64 portable BitTorrent v1 downloader. The restored build accepts
`.torrent` files and magnet links, downloads through trackers, DHT, and explicit
peers, persists its queue and resume data beside the executable, and stops
completed downloads instead of automatically seeding them.

The original damaged Git database and the surviving v0.2 build evidence are
preserved under ignored `dist/recovery` paths. Git was reinitialized in this
same repository on branch `codex/recovery-v0.2`; no replacement repository was
created. No recoverable remote URL was present in the damaged Git data.

## Completed recovery work

- reconstructed the missing Tauri desktop adapter and Svelte interface
- restored a narrow capability/IPC boundary, portable paths, instance locking,
  rotating redacted logs, and graceful shutdown
- restored destination collision confirmation, cancellable adds, queue
  controls, status updates, and paged file inspection
- restored the historical verification totals: 74 Rust tests and 11 frontend
  tests, with zero Svelte diagnostics and strict Clippy passing
- passed local real-peer `.torrent` and magnet transfers
- passed dependency advisory, license, source, and production npm audits
- produced and strictly verified the portable executable and six-entry archive
- passed native UI, path-with-spaces, single-instance, and graceful-close smoke
  checks

## Remaining plan for the public v0.2 release

1. Obtain or provide a trusted Authenticode code-signing certificate and its
   signing method. Sign the executable, timestamp it, then run
   `scripts/build-portable.ps1 -RequireSignature` and
   `scripts/verify-release.ps1 -RequireSignature`.
2. Reconnect this repository to its existing public Git hosting remote. The
   remote URL cannot be recovered locally and must be supplied by the owner.
3. Push `codex/recovery-v0.2`, review the recovery diff, and merge it into the
   intended default branch without creating another repository.
4. Run the repository CI on the merged commit, tag `v0.2.0`, and publish the
   signed archive, checksum, signer identity, release notes, and known
   limitations.

Do not publish the current unsigned development archive as the public release.

## Deferred beyond v0.2

BitTorrent v2-only torrents, protocol encryption, incoming TCP peer listening,
and a seeding UI remain explicitly out of scope for this recovery release. They
should be prioritized only after the signed v0.2 baseline is public.

## Space policy

Generated Rust build output, frontend dependencies, frontend bundles, and smoke
profiles are intentionally ignored and may be deleted after verification. The
source repository, final portable artifacts, original recovery evidence, and
damaged Git snapshot should be retained. All deleted generated output can be
recreated from the locked dependency files and build scripts.
