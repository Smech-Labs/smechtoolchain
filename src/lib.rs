// SPDX-License-Identifier: MIT
//! SmechToolchain (`smechtoolchain`, formerly `ctng`): drive crosstool-NG from Rust.
//!
//! - [`Release::latest`] finds the newest crosstool-NG release on
//!   crosstool-ng.org; [`Release::fetch`] downloads it and checks its GPG
//!   signature.
//! - [`Config`] describes the toolchain in Rust types and renders a ct-ng
//!   `defconfig`.
//! - [`Config::source_script`] / [`Config::build_script`] return the shell
//!   steps a sandbox runner executes: the source phase (network on; ct-ng
//!   downloads and checks every tarball against its own shipped sha512
//!   sums) and the build phase (network off, `CT_FORBID_DOWNLOAD`).
//! - [`Config::split_script`] moves the finished sysroot into a usr-merged
//!   target root, so the cross tools and the target files can be packaged
//!   separately.
//!
//! crosstool-NG itself (GPL-2.0) is run as a separate program, never linked.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const DOWNLOAD_BASE: &str = "https://crosstool-ng.org/download/crosstool-ng/";
/// Tried in order. Plain HTTP is a fallback only: integrity comes from the
/// release's GPG signature, not the transport.
pub const MIRRORS: [&str; 2] = [DOWNLOAD_BASE, "http://crosstool-ng.org/download/crosstool-ng/"];

fn curl_to(url_path: &str, dst: Option<&Path>) -> Result<Vec<u8>> {
    let mut last = String::new();
    for base in MIRRORS {
        let url = format!("{base}{url_path}");
        let mut cmd = Command::new("curl");
        cmd.args(["-fsSL", "--retry", "2", "--connect-timeout", "10", "--max-time", "600"]);
        if let Some(d) = dst {
            cmd.arg("-o").arg(d);
        }
        let out = cmd.arg(&url).output()?;
        if out.status.success() {
            return Ok(out.stdout);
        }
        last = format!("{url}: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    msg(format!("download failed on all mirrors ({last})"))
}

/// Download a file from the crosstool-NG download area (mirror fallback).
pub fn download(name: &str, dst: &Path) -> Result<()> {
    curl_to(name, Some(dst)).map(|_| ())
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Msg(String),
}
pub type Result<T> = std::result::Result<T, Error>;

fn msg<T>(s: impl Into<String>) -> Result<T> {
    Err(Error::Msg(s.into()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
}

fn ver_key(v: &str) -> Vec<u64> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

impl Release {
    pub fn tarball(&self) -> String {
        format!("crosstool-ng-{}.tar.xz", self.version)
    }
    pub fn url(&self) -> String {
        format!("{DOWNLOAD_BASE}{}", self.tarball())
    }

    /// Newest release listed in the download index (needs `curl`).
    pub fn latest() -> Result<Release> {
        let html = curl_to("", None)?;
        Self::latest_from_index(&String::from_utf8_lossy(&html))
    }

    pub fn latest_from_index(html: &str) -> Result<Release> {
        let mut best: Option<String> = None;
        for part in html.split("crosstool-ng-").skip(1) {
            if let Some(v) = part.split(".tar.xz").next() {
                if !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.') && v.split('.').count() == 3 {
                    if best.as_ref().is_none_or(|b| ver_key(v) > ver_key(b)) {
                        best = Some(v.to_string());
                    }
                }
            }
        }
        best.map(|version| Release { version }).ok_or_else(|| Error::Msg("no release found in the index".into()))
    }

    /// Download the tarball and its `.sig` into `dir` and verify the
    /// signature with `gpgv` against `keyring`. Returns the tarball path.
    pub fn fetch(&self, dir: &Path, keyring: &Path) -> Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let tb = dir.join(self.tarball());
        let sig = dir.join(format!("{}.sig", self.tarball()));
        for (name, dst) in [(self.tarball(), &tb), (format!("{}.sig", self.tarball()), &sig)] {
            if !dst.exists() {
                let part = dst.with_extension("part");
                curl_to(&name, Some(&part))?;
                std::fs::rename(&part, dst)?;
            }
        }
        let ok = Command::new("gpgv").arg("--keyring").arg(keyring).arg(&sig).arg(&tb).status()?.success();
        if !ok {
            return msg(format!("GPG signature check failed for {}", tb.display()));
        }
        Ok(tb)
    }
}

/// The toolchain, in Rust types. Unset component versions mean "the newest
/// version this crosstool-NG release supports".
#[derive(Debug, Clone)]
pub struct Config {
    pub arch: String,
    pub vendor: String,
    /// gcc `--with-arch` default for target code, e.g. "x86-64-v2"
    pub arch_level: Option<String>,
    pub prefix: String,
    pub tarballs: String,
    pub work_dir: String,
    pub jobs: u32,
    pub static_toolchain: bool,
    pub cxx: bool,
    pub pkgversion: String,
    /// Extra raw `CT_*=...` lines, appended last.
    pub extra: Vec<String>,
}

impl Config {
    pub fn triple(&self) -> String {
        format!("{}-{}-linux-gnu", self.arch, self.vendor)
    }

    pub fn defconfig(&self, offline: bool) -> String {
        let mut s = String::new();
        let mut l = |k: &str, v: &str| {
            let _ = writeln!(s, "CT_{k}={v}");
        };
        l("CONFIG_VERSION", "\"4\"");
        l("EXPERIMENTAL", "y");
        l("LOCAL_TARBALLS_DIR", &format!("\"{}\"", self.tarballs));
        if offline {
            l("FORBID_DOWNLOAD", "y");
        } else {
            l("SAVE_TARBALLS", "y");
            l("DOWNLOAD_AGENT_CURL", "y");
            l("CONNECT_TIMEOUT", "30");
        }
        l("WORK_DIR", &format!("\"{}\"", self.work_dir));
        l("PREFIX_DIR", &format!("\"{}\"", self.prefix));
        l("RM_RF_PREFIX_DIR", "n");
        l("PREFIX_DIR_RO", "n");
        l("LOG_PROGRESS_BAR", "n");
        l("PARALLEL_JOBS", &self.jobs.to_string());
        match self.arch.as_str() {
            "x86_64" => {
                l("ARCH_X86", "y");
                l("ARCH_64", "y");
            }
            "aarch64" => {
                l("ARCH_ARM", "y");
                l("ARCH_64", "y");
            }
            _ => {}
        }
        if let Some(a) = &self.arch_level {
            l("ARCH_ARCH", &format!("\"{a}\""));
        }
        l("TARGET_VENDOR", &format!("\"{}\"", self.vendor));
        l("KERNEL_LINUX", "y");
        l("LIBC_GLIBC", "y");
        if self.cxx {
            l("CC_LANG_CXX", "y");
        }
        if self.static_toolchain {
            l("STATIC_TOOLCHAIN", "y");
        }
        l("TOOLCHAIN_PKGVERSION", &format!("\"{}\"", self.pkgversion));
        // Target runtimes (glibc, libgcc, libstdc++, ...) must not record the
        // build tree or the cross sysroot in their debug info.
        l(
            "TARGET_CFLAGS",
            &format!(
                "\"-ffile-prefix-map=/build=/usr/src/debug -ffile-prefix-map={}/{}/sysroot=/\"",
                self.prefix,
                self.triple()
            ),
        );
        for e in &self.extra {
            s.push_str(e);
            s.push('\n');
        }
        s
    }

    fn prelude(&self, release: &Release, offline: bool) -> String {
        format!(
            r#"CTNG_SRC=/build/ctng
rm -rf "$CTNG_SRC" && mkdir -p "$CTNG_SRC"
tar -xf "{tarballs}/{tb}" -C "$CTNG_SRC" --strip-components=1
cd "$CTNG_SRC"
./configure --enable-local
make -j{jobs}
mkdir -p /build/cfg && cd /build/cfg
cat > defconfig <<'CTNG_DEFCONFIG'
{defconfig}CTNG_DEFCONFIG
"$CTNG_SRC/ct-ng" defconfig
grep -E '^CT_(GCC|GLIBC|BINUTILS|LINUX|GMP|MPFR|MPC|ISL|ZLIB|ZSTD)_VERSION=' .config
"#,
            tarballs = self.tarballs,
            tb = release.tarball(),
            jobs = self.jobs,
            defconfig = self.defconfig(offline),
        )
    }

    /// Network on: ct-ng fetches every tarball into `tarballs` and checks
    /// each against the sha512 sums shipped in its release.
    pub fn source_script(&self, release: &Release) -> String {
        format!("{}\"$CTNG_SRC/ct-ng\" source\n", self.prelude(release, false))
    }

    /// Network off: build the toolchain into `prefix` from local tarballs.
    ///
    /// Resumable: after a successful build, `/build/.ctng-done` holds the
    /// sha256 of the generated `.config`. If the same config was already
    /// built in this work directory (and the compiler is there), the
    /// expensive `ct-ng build` is skipped, so a failure in a later step
    /// doesn't cost another toolchain build.
    pub fn build_script(&self, release: &Release) -> String {
        format!(
            r#"{prelude}cfg_sum=$(sha256sum .config | cut -d' ' -f1)
if [ -f /build/.ctng-done ] && [ "$(cat /build/.ctng-done)" = "$cfg_sum" ] && [ -x "{prefix}/bin/{triple}-gcc" ]; then
  echo "ct-ng: this exact config is already built here; skipping ct-ng build"
else
  rm -f /build/.ctng-done
  "$CTNG_SRC/ct-ng" build
  echo "$cfg_sum" > /build/.ctng-done
fi
"#,
            prelude = self.prelude(release, true),
            prefix = self.prefix,
            triple = self.triple()
        )
    }

    /// Move `<prefix>/<triple>/sysroot` into a usr-merged root at `dest`
    /// (lib, lib64, bin, sbin -> usr/...; etc -> usr/share/defaults/etc),
    /// drop ct-ng's logs, and leave the cross tools in `prefix`.
    ///
    /// Libraries follow the Clear Linux layout: `usr/lib64` is the only
    /// library directory. ct-ng keeps glibc and the GCC runtimes in `lib`
    /// with `lib64 -> lib`, and glibc's `libc.so` script names `/lib64/...`
    /// and `/usr/lib64/...`, so `lib`, `lib64`, `usr/lib` and `usr/lib64`
    /// all merge into `usr/lib64` (symlinked dirs are skipped). Symlinks that
    /// crossed the old directories (`usr/lib/libfoo.so -> ../../lib/...`)
    /// are rewritten to stay inside `usr/lib64`. The split fails on a
    /// dangling link or a missing `libc.so.6`. Debug sections are stripped
    /// from every shipped ELF object and archive anywhere under `usr/` (`--strip-debug`), so no
    /// build or sysroot path reaches the packages. Safe to re-run: earlier output
    /// is cleared, and the original sysroot is parked in /build/sysroot.orig.
    pub fn split_script(&self, dest: &str) -> String {
        format!(
            r#"P="{prefix}"; S="$P/{triple}/sysroot"; D="{dest}"
[ -d "$S" ] || S=/build/sysroot.orig
[ -d "$S" ] || {{ echo "no sysroot to split" >&2; exit 1; }}
chmod -R u+w "$P"
rm -f "$P"/build.log*
rm -rf "$D/usr"
mkdir -p "$D/usr/bin" "$D/usr/lib64"
for d in lib lib64 usr/lib usr/lib64; do [ -d "$S/$d" ] && [ ! -L "$S/$d" ] && cp -a "$S/$d/." "$D/usr/lib64/"; done
for d in bin sbin usr/bin usr/sbin; do [ -d "$S/$d" ] && [ ! -L "$S/$d" ] && cp -a "$S/$d/." "$D/usr/bin/"; done
if [ -d "$S/usr" ]; then
  for e in "$S/usr"/* "$S/usr"/.[!.]*; do
    [ -e "$e" ] || [ -L "$e" ] || continue
    case "$(basename "$e")" in lib|lib64|bin|sbin) continue ;; esac
    cp -a "$e" "$D/usr/"
  done
fi
for dir in lib64 bin; do
  find "$D/usr/$dir" -maxdepth 1 -type l | while read -r l; do
    t=$(readlink "$l")
    r=$(printf '%s' "$t" | sed -E 's#^(\.\./)+(usr/)?lib(64)?/##; s#^/(usr/)?lib(64)?/##')
    [ "$r" = "$t" ] && continue
    if [ "$dir" = bin ]; then ln -sfn "../lib64/$r" "$l"; else ln -sfn "$r" "$l"; fi
  done
done
bad=$(find "$D/usr/lib64" "$D/usr/bin" -xtype l)
[ -z "$bad" ] || {{ echo "dangling links after the split:" >&2; echo "$bad" >&2; exit 1; }}
[ -e "$D/usr/lib64/libc.so.6" ] || {{ echo "split: no usr/lib64/libc.so.6" >&2; exit 1; }}
ST="$P/bin/{triple}-strip"
[ -x "$ST" ] || {{ echo "split: no $ST" >&2; exit 1; }}
fails=$(find "$D/usr" -type f -exec sh -c 'for f; do m=$(head -c 4 "$f" | od -An -tx1 | tr -d " \n"); case "$m" in 7f454c46|213c6172) "$0" --strip-debug "$f" || echo "$f" ;; esac; done' "$ST" {{}} +)
[ -z "$fails" ] || {{ echo "split: strip --strip-debug failed for:" >&2; echo "$fails" >&2; exit 1; }}
if [ -d "$S/etc" ]; then mkdir -p "$D/usr/share/defaults/etc"; cp -a "$S/etc/." "$D/usr/share/defaults/etc/"; fi
rm -rf "$D/var"
if [ "$S" != /build/sysroot.orig ]; then rm -rf /build/sysroot.orig; mv "$S" /build/sysroot.orig; fi
find "$D" -type d -empty -delete
"#,
            prefix = self.prefix,
            triple = self.triple(),
            dest = dest,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_from_index_picks_newest() {
        let html = r#"<a href="crosstool-ng-1.9.3.tar.xz">x</a> crosstool-ng-1.28.0.tar.xz crosstool-ng-1.29.0.tar.xz.sig crosstool-ng-1.29.0.tar.xz crosstool-ng-1.10.0.tar.bz2"#;
        assert_eq!(Release::latest_from_index(html).unwrap().version, "1.29.0");
    }

    #[test]
    fn defconfig_has_offline_switch() {
        let c = Config {
            arch: "x86_64".into(),
            vendor: "ssincl".into(),
            arch_level: Some("x86-64-v2".into()),
            prefix: "/opt/ssincl-cross".into(),
            tarballs: "/sources".into(),
            work_dir: "/build/.build".into(),
            jobs: 8,
            static_toolchain: true,
            cxx: true,
            pkgversion: "SSINCL stage0".into(),
            extra: vec![],
        };
        assert_eq!(c.triple(), "x86_64-ssincl-linux-gnu");
        assert!(c.defconfig(true).contains("CT_FORBID_DOWNLOAD=y"));
        assert!(!c.defconfig(false).contains("FORBID_DOWNLOAD"));
        assert!(c.defconfig(true).contains("CT_TARGET_VENDOR=\"ssincl\""));
        assert!(c
            .defconfig(true)
            .contains("-ffile-prefix-map=/opt/ssincl-cross/x86_64-ssincl-linux-gnu/sysroot=/"));
        assert!(c.split_script("/out").contains("--strip-debug"));
    }
}
