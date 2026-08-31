# Protocol support

The first implementation targets BitTorrent v1.

| Capability | Current source support |
| --- | --- |
| `.torrent` metainfo | BitTorrent v1, single and multi-file |
| Magnet links | `btih` hexadecimal/Base32, trackers, display name, and `x.pe` explicit peers |
| Peer transport | Outbound and incoming TCP/uTP on a stable configurable port by default |
| Trackers | HTTP, HTTPS, UDP |
| DHT | Public v1 swarms |
| PEX and LSD | PEX on by default, LSD optional; both suppressed for private torrents |
| SOCKS5 | Peer TCP and HTTP(S) trackers, remote tracker DNS, optional authentication, and endpoint-only health monitoring |
| Strict proxy | Disables direct peer/tracker fallback, DHT, LSD, UDP trackers, incoming TCP, port mapping, blocklist refresh without the proxy, and all updater networking |
| Port mapping | Optional, independent UPnP and NAT-PMP mappings with discovery retry, renewal, and shutdown cleanup |
| Peer caps | 80 per torrent and 200 total by default, both configurable |
| IP blocklist | Bounded local file or HTTPS source with validated last-known-good cache |
| Metadata exchange | BEP 9 over BEP 10 |
| Piece verification | SHA-1, required before completion |
| Protocol encryption | MSE/PE disabled, prefer, and require modes across TCP, uTP, and SOCKS-proxied TCP |
| BitTorrent v2-only | Deferred and rejected clearly |
| Pre-download selection | Metadata preview with bounded file paging and selected-file transfer |
| Bandwidth limits | Persistent global and per-torrent upload/download limits in decimal kbps |
| Post-completion seeding | Configurable disabled, indefinite, ratio, or time policy; 100 kbps default upload cap |

Remote data is untrusted. Metainfo paths, bencode sizes, tracker replies, peer frames, and metadata messages must be bounded and validated before allocation or disk access.

Protocol-encryption defaults are migration-aware: a new settings file uses
`prefer`, while settings written by v0 through v3 migrate to `disabled` so an
upgrade does not silently change established connectivity. `prefer` attempts
MSE/PE first and makes at most one fresh plaintext connection through the same
transport route. `require` rejects plaintext incoming and outgoing peers and
never downgrades. See [transport encryption](transport-encryption.md). These
changes are newer than the published v0.5 binaries.

The accepted post-recovery protocol and product roadmap is maintained in
`build-plan.md`. A roadmap entry is not considered supported until its tests and
release notes say so.

PEX messages travel inside established peer connections, so PEX may remain on
in strict mode while every resulting peer TCP connection still uses SOCKS5.
Non-strict mode may use explicitly enabled DHT, LSD, UDP tracker, incoming,
port-mapping, blocklist, and updater routes directly. Configured peer TCP and
HTTP(S) trackers do not silently bypass the proxy in either mode.
