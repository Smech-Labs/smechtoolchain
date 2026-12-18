> **Archived.** SSINCL is closed as a standalone project and this repository is read-only. It is not deleted. Please read [ARCHIVED.md](ARCHIVED.md).

# SmechToolchain

Smech Labs build tooling for SSINCL (formerly `ctng`). Drives crosstool-NG
from Rust: finds the newest release, checks its GPG signature, renders a
defconfig from Rust types, and returns the source (network) / build
(offline, `CT_FORBID_DOWNLOAD`) / usr-merge split scripts that SmechStage0
runs in its sandbox. crosstool-NG (GPL-2.0) is run as a separate program.

License: MIT. Registry: `stage0/TOOLS.md`.

## Credits

SmechToolchain only drives **crosstool-NG**, created by Yann E. MORIN and
maintained by the crosstool-NG project (releases currently signed by Chris
Packham) and its contributors, GPL-2.0. crosstool-NG is downloaded and run
as a separate program; none of its code is in this crate.
