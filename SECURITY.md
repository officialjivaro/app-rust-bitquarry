# Security policy

BitQuarry writes untrusted network data to user-selected folders. Please do not
use development builds for sensitive data, and keep a backup of important
files.

Report a vulnerability with GitHub's
[private vulnerability reporting form](https://github.com/officialjivaro/app-rust-bitquarry/security/advisories/new).
Include the affected version, reproduction steps, impact, and any suggested
mitigation. Do not put active exploits, private tracker credentials, magnet
links, or local paths in a public issue.

Security fixes are supported for the latest released version. Release artifacts
must publish a SHA-256 checksum. Public Windows packages may be distributed
without Authenticode while that signing remains unfunded, but their unsigned
status and possible Unknown Publisher or SmartScreen warnings must be disclosed.
Installed-build updates additionally require BitQuarry's separate application
update signature.

BitQuarry logs operational categories and error codes, but must not log full
magnet URIs, tracker credentials, download filenames, or absolute user paths.
