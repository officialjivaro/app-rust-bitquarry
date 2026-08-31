# BitQuarry updater release procedure

BitQuarry's application-update signature is mandatory and independent from
Windows Authenticode. Authenticode remains deferred, so a manually downloaded
installer can still show Unknown Publisher even though the updater refuses any
artifact that is not signed by BitQuarry's embedded updater public key.

## Key custody

The encrypted private key and its Windows DPAPI-protected password live outside
the repository at:

```text
%USERPROFILE%\Jivaro\ReleaseKeys\BitQuarry\updater.key
%USERPROFILE%\Jivaro\ReleaseKeys\BitQuarry\updater.password.dpapi
```

`updater.key.pub` is public. The production public key is embedded in
`apps/desktop/src-tauri/tauri.conf.json`. Never commit the private key, its
password file, a recovery password, or an unencrypted backup. Losing the private
key prevents publishing updates to installed copies of BitQuarry.

The key-generation script refuses to overwrite an existing key and restricts
the key directory to the current Windows user:

```powershell
.\scripts\new-updater-key.ps1
```

Use `-BackupDirectory` only with an encrypted removable drive on a different
volume. Store that drive offline after the script verifies the backup. Do not
use a cloud-synced folder or keep the recovery password on the computer.

## Build and verify

From a clean `main` checkout with the coordinated version already set, run:

```powershell
.\scripts\build-installer.ps1 `
  -Version 0.5.0 `
  -ReleaseNotes "BitQuarry 0.5 networking and privacy release."
.\scripts\build-portable.ps1 -Version 0.5.0
.\scripts\verify-release.ps1 `
  -ArtifactPath .\dist\BitQuarry-v0.5.0-windows-x64-installed.zip `
  -ExpectedVersion 0.5.0
.\scripts\verify-release.ps1 `
  -ArtifactPath .\dist\BitQuarry-v0.5.0-windows-x64-portable.zip `
  -ExpectedVersion 0.5.0
```

The installer script exposes the private-key path and decrypted password only
to the Tauri build child process, restores any previous environment values, and
clears its plaintext password variable afterward. It produces:

- the per-user NSIS installer and SHA-256 checksum;
- a detached updater signature;
- `latest.json` and its SHA-256 checksum;
- an installed release manifest and license-bearing archive.

The local hostile-feed harness proves that only a valid signature is accepted:

```powershell
.\scripts\test-signed-update-fixture.ps1 `
  -CurrentVersion 0.5.0 `
  -FixtureVersion 0.5.1 `
  -SkipBuild
```

Its HTTP endpoint is restricted to the test-only Tauri configuration on
`127.0.0.1`. The production configuration accepts HTTPS only.

## Manual jtorrent.net upload

Upload these public files to `https://jtorrent.net/bitquarry/updates/`:

- `BitQuarry-v0.5.0-windows-x64-setup.exe`
- `BitQuarry-v0.5.0-windows-x64-setup.exe.sha256`
- `BitQuarry-v0.5.0-windows-x64-setup.exe.sig`
- `latest.json`
- `latest.json.sha256`

Upload the versioned files first and `latest.json` last so clients never see
metadata that points to an unavailable artifact. Confirm the public files match
the local hashes, the installer URL in `latest.json` is HTTPS, and the endpoint
returns the JSON body without redirects to an insecure scheme. Keep the private
key local; jtorrent.net receives only public artifacts.

Version 0.3 has no updater, so keep a current installer on the
[canonical BitQuarry product page](https://www.jtorrent.net/software/bitquarry/)
for a one-time manual upgrade. Automatic signed updates are available to
installed versions beginning with 0.4.

Keep the current complete portable and installed release set plus up to three
prior complete version sets on the website. Before publishing `latest.json`,
run:

```powershell
.\scripts\verify-release-history.ps1
```

The inventory check is read-only. Build and verification scripts may replace
files for the same version being rebuilt, but they never remove another
version. If more than three rollback versions exist, the script only reports
the older candidates; removal is always a separate explicit decision.
