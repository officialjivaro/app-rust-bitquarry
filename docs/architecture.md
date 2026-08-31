# Architecture

BitQuarry has four one-way layers:

```text
Svelte UI -> Tauri adapter -> download engine -> BitTorrent protocol
```

State updates travel back through the same boundaries. Rust owns download state; Svelte keeps only a view cache.

## Protocol crate

`bitquarry-protocol` handles hostile wire and metainfo input. It has no knowledge of Tauri, application folders, or UI state. Parsers use explicit allocation, depth, and message limits.

## Engine crate

`bitquarry-engine` exposes an actor-style handle. Callers enqueue commands
through a bounded channel and subscribe to compact queue snapshots. Metadata
resolution and backend attachment run as cancellable, deadline-bound jobs;
their results re-enter the actor as internal events. Long network work therefore
cannot stall pause, remove, snapshot, or shutdown commands. Network, disk,
scheduling, and future transport implementations stay behind this API.

Recurring snapshots contain summaries. File lists remain engine-owned and are
requested in bounded pages only for the selected inspector item.

## Desktop adapter

The Tauri crate validates IPC inputs, resolves the per-user
`Jivaro/BitQuarry` folder layout, invokes the engine, and forwards engine
events. It owns atomic settings, the managed metainfo store, single-instance
coordination, the state-directory lock, graceful close, and bounded diagnostic
logging. It also owns proxy credential storage, strict-network policy,
BitQuarry-managed UPnP/NAT-PMP leases, and blocklist acquisition/cache policy.
It must not grow tracker, peer-wire, or piece-selection logic.

The engine uses a narrowly vendored librqbit 9.0.1 source patch for controls the
upstream session API does not expose completely: a session-wide peer semaphore,
an explicit PEX switch, UDP-tracker filtering, TCP/uTP listener selection, and
bounded MSE/PE negotiation. Peer TCP and HTTP(S) tracker requests share the
configured SOCKS5h endpoint without direct peer fallback. An encryption retry
re-enters that same connector, so strict SOCKS routing cannot silently become a
direct TCP connection.

Desktop integration is split into typed services for activation validation,
lifecycle transitions, tray/autostart behavior, notifications, distribution
identity, fixed external actions, and updates. The portable and installed
features are mutually exclusive. Only the installed NSIS package registers
BitQuarry through current-user Windows capabilities; it does not write
protected `UserChoice` values or claim `.torrent`/`magnet` defaults directly.

## Frontend

All Tauri calls live in `src/bridge`. Features own their components and
presentation state. Operation state is scoped per download, so a pending magnet
does not disable unrelated controls. Shared visual values are CSS tokens,
allowing broad restyling without rewriting components.
