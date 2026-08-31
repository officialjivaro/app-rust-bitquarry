# Transport encryption

BitQuarry current source implements BitTorrent Message Stream Encryption and
Protocol Encryption (MSE/PE) for peer-wire interoperability. The published
v0.5 packages predate this milestone.

MSE/PE is legacy traffic obfuscation. It can make BitTorrent peer traffic less
obvious to passive classification, but it does not authenticate peers, hide IP
addresses, provide modern confidentiality, or replace a VPN.

## Modes

| Mode | Outgoing | Incoming |
| --- | --- | --- |
| Disabled | Plaintext only | Plaintext only; encrypted handshakes rejected |
| Prefer | MSE/PE first, then one fresh plaintext retry through the same route | MSE/PE and plaintext accepted |
| Require | MSE/PE only; no downgrade | MSE/PE only; plaintext rejected |

New settings files default to **Prefer**. Settings created by v0 through v3
migrate to **Disabled** to preserve existing behavior. Changing the mode
requires restarting BitQuarry because peer listeners and the session connector
are startup-owned.

The implementation covers direct TCP, uTP, and SOCKS-proxied peer TCP. A SOCKS
retry invokes the same proxy-only connector and cannot fall back to a direct
socket. Strict proxy mode still disables incoming connections, uTP/DHT/LSD/UDP
routes, port mapping, and other networking that cannot be carried by its SOCKS
policy.

## Defensive limits

- the full negotiation uses the configured peer read/write timeout
- Diffie-Hellman public values are fixed at 96 bytes and invalid boundary values are rejected
- PadA, PadB, PadC, and PadD synchronization is bounded to 512 bytes
- an encrypted initial payload is bounded to 4 KiB
- RC4 drops the first 1,024 keystream bytes as required for MSE compatibility
- unknown torrents and a mismatch between the encrypted selection and the later BitTorrent handshake fail closed

RC4, 768-bit Diffie-Hellman, and SHA-1 are used solely because the BitTorrent
MSE wire protocol requires them. They must not be reused as a general-purpose
security construction.

## Verification

Automated tests cover encrypted bidirectional streams, plaintext migration
semantics, required-mode rejection, invalid Diffie-Hellman values, bounded
synchronization, unknown torrents, verified local TCP and uTP transfers, and a
SOCKS preferred-mode retry with an observed absence of direct fallback.

Release qualification additionally uses a maintained open-source reference
client and a bounded legal public swarm. That check is manual/local rather than
CI: stop after encrypted connectivity and a verified piece, retain no payload,
and do not seed test data.

The 2026-08-31 qualification used the Authenticode-valid official Transmission
4.1.3 x64 package from its GitHub release. A temporary Transmission seeder and
BitQuarry downloader both required encryption and completed a verified local
payload. A second required-encryption check used Ubuntu's official 24.04.4
desktop AMD64 torrent (`SHA-256 12f81ae05a3a867ebd410ed8e6b47599b587f790440326c6589a23334a3eda14`)
and stopped after verified progress. Both tests disabled test seeding on the
BitQuarry side and deleted their payloads, extracted client, installer, and
metainfo immediately afterward.
