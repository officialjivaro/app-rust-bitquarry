# v1 transport source qualification

> Historical note: this source-only snapshot predates the v0.6.0 package
> release. See [v0.6 release evidence](v0.6-release.md) for final Windows
> artifacts and distribution checks.

Qualification date: 2026-08-31

This is source-milestone evidence, not a published BitQuarry release. The
application version remains 0.5.0 and no release tag, updater feed, installer,
or public package was created.

## Automated verification

- root workspace formatting and Clippy passed with warnings denied
- 124 non-ignored root workspace Rust tests passed; the two external-network
  qualification tests remain ignored in ordinary runs
- the vendored librqbit manifest passed Clippy and five focused MSE/PE tests
- 14 frontend tests, Svelte diagnostics, and the production frontend build passed
- the installed-build feature set and optimized portable-build feature set compiled
- all nine PowerShell release scripts parsed successfully
- regenerated third-party notices include the new RustCrypto and big-integer dependencies
- the production pnpm audit reported no known vulnerabilities

## External interoperability

The manual checks used a temporary, Authenticode-valid official Transmission
4.1.3 x64 package and Ubuntu's official 24.04.4 desktop AMD64 torrent. Required
encryption completed a verified local Transmission transfer and downloaded
verified progress from the public Ubuntu swarm. Test payloads, metainfo, and the
extracted reference client were deleted immediately; BitQuarry test seeding was
disabled.

## Size and local resource observations

The optimized portable executable is 9,419,776 bytes (8.983 MiB), which is
89.8% of the 10 MiB target. It is 81,920 bytes (0.88%) larger than the published
v0.5 executable. A temporary six-entry license-bearing portable archive is
4,574,654 bytes (4.363 MiB), or 72.7% of the 6 MiB target. The executable is
not Authenticode signed, as disclosed in the release policy.

An isolated hidden launch recorded engine startup in 24 ms. After settling, the
root process used 30.8 MiB working set and no measurable CPU over a two-second
sample. Windows denied process-tree inspection, and the hidden WebView launch
did not emit the final desktop-startup marker before the measurement ended.
Consequently, this run does not claim process-tree memory or full desktop
startup-budget compliance; those remain manual release checks.

The clean release build temporarily expanded the Cargo target directory to
21.486 GiB. That directory, frontend dependencies, the repo-local pnpm store,
frontend bundle, and isolated test profile are disposable and were removed
after qualification.
