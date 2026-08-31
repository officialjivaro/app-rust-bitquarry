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
- Keep mutable app state under the current user's `Jivaro/BitQuarry` root,
  separate durable state from disposable cache, and protect engine state with
  single-instance coordination plus an exclusive lock.
- Resolve metadata in deadline-bound, cancellable jobs so hostile or unavailable
  peers cannot deny service to the command actor.
- Restrict Tauri capabilities and CSP; keep dialogs and filesystem reads in Rust
  or an approved bridge operation.
- Do not log magnet URIs, tracker credentials, torrent filenames, or absolute
  paths. Bound and rotate diagnostic files.
- Verify downloaded pieces before completion and publish checksums for release
  artifacts.
- Bound the entire MSE/PE negotiation, padding scans, initial payload, and
  Diffie-Hellman values. Required encryption must reject plaintext and preferred
  fallback must reconnect through the same transport policy.
- Never delete downloaded payload automatically. Permanent deletion requires an
  explicit confirmation and must remain inside validated torrent-owned paths.
- Treat strict proxy mode as a fail-closed network policy and test for direct
  socket and DNS leaks rather than trusting configuration state.
- In strict mode, resolve tracker destinations through SOCKS5h, route peer TCP
  and HTTP(S) trackers only through the proxy, keep PEX inside those proxied
  peer sessions, and disable DHT, LSD, UDP trackers, incoming TCP, port mapping,
  and updater networking. If the proxy is unavailable, only the configured
  proxy endpoint may receive connection attempts.
- Probe proxy health by negotiating only with the configured SOCKS5 endpoint;
  do not open a CONNECT request to a third-party health target. Distinguish
  authentication failure from endpoint reachability and retry recovery.
- Store proxy passwords only in Windows Credential Manager. Never serialize or
  expose them through settings JSON, logs, frontend state, or Tauri IPC.
- Bound blocklist downloads, require HTTPS for remote sources and redirects,
  reject linked local files, and use only a validated last-known-good cache.
- Renew and remove BitQuarry-owned UPnP/NAT-PMP mappings without modifying the
  Windows firewall. Report each mapping protocol independently.
- Verify automatic-update metadata and artifacts cryptographically before any
  replacement or restart.
- Open only allowlisted jtorrent.net support links in the system browser; do not
  embed remote pages or attach application state to their URLs.

## Current non-goals

BitQuarry does not claim anonymity, malicious-content scanning, sandboxing of
downloaded files, or protection from a fully compromised operating-system
account. MSE/PE support only obfuscates peer traffic and provides neither peer
authentication nor modern confidentiality. The user remains responsible for
the content they download and open. Version 0.6 includes MSE/PE, subject to
those limitations.

The hermetic loopback lab observes process-level TCP, SOCKS5 destination, and
UDP behavior. It does not replace an elevated packet capture, a real-router
UPnP/NAT-PMP test, or validation against every proxy implementation.
