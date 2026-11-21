# SmechToolchain

Smech Labs build tooling for SSINCL (formerly `ctng`). Drives crosstool-NG
from Rust: finds the newest release, checks its GPG signature, renders a
defconfig from Rust types, and returns the source (network) / build
(offline, `CT_FORBID_DOWNLOAD`) / usr-merge split scripts that SmechStage0
runs in its sandbox. crosstool-NG (GPL-2.0) is run as a separate program.

License: MIT. Registry: `stage0/TOOLS.md`.
