# Protocol support

The first implementation targets BitTorrent v1.

| Capability | v0.5 support |
| --- | --- |
| `.torrent` metainfo | BitTorrent v1, single and multi-file |
| Magnet links | `btih` hexadecimal/Base32, trackers, display name, and `x.pe` explicit peers |
| Peer transport | Outbound TCP; incoming TCP on a stable configurable port by default |
| Trackers | HTTP, HTTPS, UDP |
| DHT | Public v1 swarms |
| PEX and LSD | PEX on by default, LSD optional; both suppressed for private torrents |
| SOCKS5 | Peer TCP and HTTP(S) trackers, remote tracker DNS, optional authentication |
| Strict proxy | Disables direct peer fallback, DHT, LSD, UDP trackers, incoming TCP, port mapping, and direct updater fallback |
| Port mapping | Optional, independent UPnP and NAT-PMP mappings with renewal and shutdown cleanup |
| Peer caps | 80 per torrent and 200 total by default, both configurable |
| IP blocklist | Bounded local file or HTTPS source with validated last-known-good cache |
| Metadata exchange | BEP 9 over BEP 10 |
| Piece verification | SHA-1, required before completion |
| Protocol encryption | Deferred |
| BitTorrent v2-only | Deferred and rejected clearly |
| Pre-download selection | Metadata preview with bounded file paging and selected-file transfer |
| Bandwidth limits | Persistent global and per-torrent upload/download limits in decimal kbps |
| Post-completion seeding | Configurable disabled, indefinite, ratio, or time policy; 100 kbps default upload cap |

Remote data is untrusted. Metainfo paths, bencode sizes, tracker replies, peer frames, and metadata messages must be bounded and validated before allocation or disk access.

The accepted post-recovery protocol and product roadmap is maintained in
`build-plan.md`. A roadmap entry is not considered supported until its tests and
release notes say so.
