# Threat model

## Assets

- pre-existing files in a chosen download folder
- private tracker tokens embedded in magnet or tracker URLs
- queue and fast-resume state
- the integrity and availability of the desktop process

## Trust boundaries

Torrent metainfo, magnet parameters, trackers, DHT nodes, peers, filenames, and
progress values are untrusted. The Svelte WebView is less trusted than the Rust
desktop adapter: it may request approved operations but does not receive direct
filesystem or network access. The librqbit backend is isolated behind the engine
API so validation and policy remain BitQuarry-owned.

## Required controls

- Bound and validate bencode depth, lengths, allocations, and torrent size.
- Normalize metainfo paths and reject traversal, absolute paths, links, reparse
  points, reserved Windows names, and ambiguous trailing characters.
- Reject destination collisions by default. An explicit reuse choice may hash
  existing regular files, but must never silently grant blanket overwrite access.
- Keep all mutable app state beside the portable executable and protect it with
  single-instance coordination plus an exclusive lock.
- Resolve metadata in deadline-bound, cancellable jobs so hostile or unavailable
  peers cannot deny service to the command actor.
- Restrict Tauri capabilities and CSP; keep dialogs and filesystem reads in Rust
  or an approved bridge operation.
- Do not log magnet URIs, tracker credentials, torrent filenames, or absolute
  paths. Bound and rotate diagnostic files.
- Verify downloaded pieces before completion and publish checksums for release
  artifacts.

## Current non-goals

BitQuarry 0.2 does not claim anonymity, malicious-content scanning, protocol
encryption, sandboxing of downloaded files, or protection from a fully
compromised operating-system account. The user remains responsible for the
content they download and open.
