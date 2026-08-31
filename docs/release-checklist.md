# Release checklist

## Verification

- [ ] `cargo fmt --check`
- [ ] `cargo clippy --locked --workspace --all-targets -- -D warnings`
- [ ] `cargo test --locked --workspace`
- [ ] `pnpm install --frozen-lockfile`, `pnpm test`, `pnpm check`, and `pnpm build`
- [ ] collision test proves a pre-existing sentinel is unchanged
- [ ] stalled-magnet test proves snapshots and cancellation remain responsive
- [ ] close/reopen test verifies queue persistence and bounded shutdown
- [ ] portable executable starts from a path containing spaces
- [ ] a second launch focuses the existing instance without touching shared state
- [ ] installed and portable features compile independently and cannot be enabled together
- [ ] current-user install, upgrade, and uninstall pass without administrator access
- [ ] `.torrent` and `magnet` defaults/UserChoice values remain unchanged
- [ ] portable launch creates no handler registry entries
- [ ] uninstall preserves `%USERPROFILE%\Jivaro\BitQuarry` and downloaded data
- [ ] required MSE/PE downloads and verifies pieces over TCP and uTP
- [ ] preferred-mode plaintext retry remains on the configured SOCKS route
- [ ] a maintained external client and one bounded legal public swarm pass the
      manual interoperability check; no payload is retained and no test seeding continues

## Supply chain and packaging

- [ ] Rust advisory and license policy checks pass
- [ ] JavaScript high-severity audit passes or has a documented exception
- [ ] release archive includes `LICENSE-MIT`, `LICENSE-APACHE`, `THIRD-PARTY-NOTICES.txt`, and checksum
- [ ] executable version and product metadata match the tag
- [ ] release manifest records the Authenticode status accurately
- [ ] release manifests identify `portable` or `installed` distribution explicitly
- [ ] `scripts/verify-release-history.ps1` confirms the current complete
      release plus up to three prior complete rollback releases; no older set
      is removed without an explicit inventory and decision
- [ ] unsigned packages clearly disclose Unknown Publisher behavior and publish SHA-256 checksums
- [ ] the canonical product page is `https://www.jtorrent.net/software/bitquarry/`
      and links to the exact version being published
- [ ] GitHub Releases and the canonical product page expose the same complete
      package set and matching SHA-256 values for that exact version
- [ ] the current complete release and no more than three previous complete
      versions remain available for rollback
- [ ] update artifacts and metadata have a valid application-update signature when automatic updates are enabled
- [ ] production update metadata and artifact URLs use HTTPS only
- [ ] valid local signed fixture is accepted; invalid signature, malformed/missing
      feed, downgrade/replay, missing size, and offline feed fail closed
- [ ] updater private key, DPAPI credential, and recovery password are absent
      from repository, logs, `dist`, and CI artifacts
- [ ] encrypted updater-key recovery copy is verified on offline removable media

## Privacy and recovery

- [ ] logs contain no magnet URI, tracker credential, filename, or absolute user path
- [ ] proxy credentials are absent from settings, logs, events, and crash text
- [ ] startup failure is visible and points to the per-user log directory
- [ ] `%USERPROFILE%\Jivaro\BitQuarry` contains all application-owned mutable state
- [ ] clean close completes within five seconds during an active transfer
- [ ] release notes state the manual-upgrade path for versions before v0.4
- [ ] strict proxy mode has no direct peer, DNS, DHT, LSD, UDP tracker, incoming,
      port-mapping, blocklist, or updater fallback path
- [ ] proxy passwords are absent from settings JSON, logs, events, IPC, release
      artifacts, and repository history
- [ ] UPnP and NAT-PMP results are independent and active mappings are removed on shutdown
- [ ] endpoint-only SOCKS5 health reports available, authentication-failed, and
      unreachable states and recovers after the endpoint returns
- [ ] hermetic leak tests prove tracker hostnames reach SOCKS5h as domains and
      unavailable proxies do not fall back to direct peer, tracker, or UDP paths
