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

## Supply chain and packaging

- [ ] Rust advisory and license policy checks pass
- [ ] JavaScript high-severity audit passes or has a documented exception
- [ ] release archive includes `LICENSE-MIT`, `LICENSE-APACHE`, `THIRD-PARTY-NOTICES.txt`, and checksum
- [ ] executable version and product metadata match the tag
- [ ] public executable is Authenticode-signed and signature is verified
- [ ] checksum and signing certificate identity are published with release notes

## Privacy and recovery

- [ ] logs contain no magnet URI, tracker credential, filename, or absolute user path
- [ ] startup failure is visible and points to the portable log directory
- [ ] `BitQuarry-data` contains all application-owned mutable state
- [ ] clean close completes within five seconds during an active transfer
