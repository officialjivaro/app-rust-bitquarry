# Protocol support

The first implementation targets BitTorrent v1.

| Capability | v0.2 support |
| --- | --- |
| `.torrent` metainfo | BitTorrent v1, single and multi-file |
| Magnet links | `btih` hexadecimal/Base32, trackers, display name, and `x.pe` explicit peers |
| Peer transport | Outbound TCP; incoming listening is disabled by default |
| Trackers | HTTP, HTTPS, UDP |
| DHT | Public v1 swarms |
| Metadata exchange | BEP 9 over BEP 10 |
| Piece verification | SHA-1, required before completion |
| Protocol encryption | Deferred |
| BitTorrent v2-only | Deferred and rejected clearly |
| Post-completion seeding | Deferred |

Remote data is untrusted. Metainfo paths, bencode sizes, tracker replies, peer frames, and metadata messages must be bounded and validated before allocation or disk access.
