# Security policy

BitQuarry writes untrusted network data to user-selected folders. Please do not
use development builds for sensitive data, and keep a backup of important
files.

Report a vulnerability privately to the repository owner. Include the affected
version, reproduction steps, impact, and any suggested mitigation. Do not put
active exploits, private tracker credentials, magnet links, or local paths in a
public issue.

Security fixes are supported for the latest released version. Release artifacts
must publish a SHA-256 checksum. Unsigned development builds are identified as
such; a public Windows release is not considered production-ready until it is
Authenticode-signed.

BitQuarry logs operational categories and error codes, but must not log full
magnet URIs, tracker credentials, download filenames, or absolute user paths.
