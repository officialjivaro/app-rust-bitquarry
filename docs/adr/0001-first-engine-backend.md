# ADR 0001: First network backend

Status: accepted for v0.1

BitQuarry owns its application architecture, bounded metainfo and magnet validation, lifecycle model, IPC contract, and desktop UI. The first native release delegates live swarm networking and storage to `librqbit` through a private engine adapter.

This boundary is intentional:

- v0.1 can download real `.torrent` files and magnets through trackers and DHT.
- the Tauri shell and Svelte UI depend only on BitQuarry's `EngineHandle` and DTOs.
- deterministic tests use a simulated backend and never depend on a public swarm.
- individual tracker, peer-wire, scheduler, storage, and DHT implementations can replace the adapter incrementally without a UI refactor.

Protocol encryption is not claimed by this decision. It remains a later transport feature and must be described as traffic obfuscation rather than anonymity.
