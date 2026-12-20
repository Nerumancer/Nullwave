//! In-app update from the GitHub repository.
//!
//! On Linux x86_64 the app reads `install.sh` from the `main` branch of
//! <https://github.com/Nerumancer/Nullwave>, learns the file name and SHA-256
//! of the prebuilt binary, downloads that file with `curl`, checks the hash
//! and then swaps the binary in for the running program. A download with a
//! wrong hash is never installed. Nothing else is touched.

use std::path::Path;

use sha2::{Digest, Sha256};

/// Where the update reads the file name and hash from.
pub const INSTALL_URL: &str =
    "https://raw.githubusercontent.com/Nerumancer/Nullwave/main/install.sh";
/// Folder that holds the prebuilt binaries on the `main` branch.
pub const BINARY_BASE: &str = "https://raw.githubusercontent.com/Nerumancer/Nullwave/main/dist/";
/// Version of the running program.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const NAME_PREFIX: &str = "nullwave-";
const PLATFORM_SUFFIX: &str = "-linux-x86_64";

/// The build that `install.sh` on GitHub points to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// File name of the binary, e.g. `nullwave-0.2.0-linux-x86_64`.
    pub name: String,
    /// Version read from that file name.
    pub version: String,
    /// Lower-case hex SHA-256 from `install.sh`.
    pub sha256: String,
}

/// Result of one update try.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// GitHub has no newer build for this system.
    UpToDate { version: String },
    /// The new binary is in place. It starts with the next launch.
    Updated { from: String, to: String },
    /// Nothing was changed.
    Failed(String),
}

/// Read `BINARY_NAME` and `BINARY_SHA256` out of the text of `install.sh`.
pub fn parse_install_script(text: &str) -> Result<Release, String> {
    let name = find_value(text, "BINARY_NAME")
        .ok_or_else(|| "install.sh on GitHub has no BINARY_NAME".to_string())?;
    if name.len() > 64
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.' || b == b'_')
    {
        return Err(format!(
            "install.sh on GitHub has an odd BINARY_NAME ({name})"
        ));
    }
    let sha256 = find_value(text, "BINARY_SHA256")
        .ok_or_else(|| "install.sh on GitHub has no BINARY_SHA256".to_string())?
        .to_ascii_lowercase();
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("install.sh on GitHub has a bad BINARY_SHA256".into());
    }
    let version = version_from_name(&name)
        .ok_or_else(|| format!("cannot read a version from {name} in install.sh"))?;
    Ok(Release {
        name,
        version,
        sha256,
    })
}

fn find_value(text: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}=\"");
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix(&prefix) {
            if let Some(end) = rest.find('"') {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

fn version_from_name(name: &str) -> Option<String> {
    let version = name
        .strip_prefix(NAME_PREFIX)?
        .strip_suffix(PLATFORM_SUFFIX)?;
    if version.is_empty() || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    version_parts(version)?;
    Some(version.to_string())
}

fn version_parts(version: &str) -> Option<Vec<u64>> {
    version
        .split('.')
        .map(|part| part.parse::<u64>().ok())
        .collect()
}

/// True when `remote` is a newer `x.y.z` version than `current`.
pub fn is_newer(remote: &str, current: &str) -> bool {
    let (Some(a), Some(b)) = (version_parts(remote), version_parts(current)) else {
        return false;
    };
    let len = a.len().max(b.len());
    for index in 0..len {
        let left = a.get(index).copied().unwrap_or(0);
        let right = b.get(index).copied().unwrap_or(0);
        if left != right {
            return left > right;
        }
    }
    false
}

/// Check downloaded bytes against the hex SHA-256 from `install.sh`.
pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> Result<(), String> {
    let digest = Sha256::digest(bytes);
    let mut got = String::with_capacity(64);
    for byte in digest {
        got.push_str(&format!("{byte:02x}"));
    }
    if got.eq_ignore_ascii_case(expected_hex.trim()) {
        Ok(())
    } else {
        Err("the downloaded file does not match the hash in install.sh".into())
    }
}

/// Swap the binary at `exe` for `bytes` without a half-written file: write a
/// temporary file next to it, make it executable, then rename it into place.
/// The running process keeps its old copy until it exits.
pub fn replace_binary(exe: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = exe
        .parent()
        .ok_or_else(|| format!("cannot find the folder of {}", exe.display()))?;
    let file_name = exe
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("cannot use the name of {}", exe.display()))?;
    let temp = dir.join(format!(".{file_name}.new"));
    let written = (|| -> std::io::Result<()> {
        std::fs::write(&temp, bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o755))?;
        }
        std::fs::rename(&temp, exe)?;
        Ok(())
    })();
    match written {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&temp);
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                Err(format!(
                    "cannot write to {}: permission denied. run install.sh again instead.",
                    exe.display()
                ))
            } else {
                Err(format!("cannot replace {}: {e}", exe.display()))
            }
        }
    }
}

/// Check GitHub and, when there is a newer build for Linux x86_64, install it
/// for `exe`. `fetch` downloads one URL; tests pass a fake one.
pub fn update_from<F>(fetch: &F, exe: &Path) -> Outcome
where
    F: Fn(&str) -> Result<Vec<u8>, String>,
{
    if !cfg!(target_os = "linux") || std::env::consts::ARCH != "x86_64" {
        return Outcome::Failed(
            "updating inside the app works on Linux x86_64 only. on Windows, get the newest zip from the Releases page; on macOS, run ./macos-app.sh in the source folder."
                .into(),
        );
    }
    update_core(fetch, exe)
}

/// The platform-independent part of an update. `fetch` downloads one URL.
pub fn update_core<F>(fetch: &F, exe: &Path) -> Outcome
where
    F: Fn(&str) -> Result<Vec<u8>, String>,
{
    let script = match fetch(INSTALL_URL) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) => return Outcome::Failed(e),
    };
    let release = match parse_install_script(&script) {
        Ok(release) => release,
        Err(e) => return Outcome::Failed(e),
    };
    if !is_newer(&release.version, CURRENT_VERSION) {
        return Outcome::UpToDate {
            version: CURRENT_VERSION.into(),
        };
    }
    let url = format!("{BINARY_BASE}{}", release.name);
    let bytes = match fetch(&url) {
        Ok(bytes) => bytes,
        Err(e) => return Outcome::Failed(format!("{e}. nothing was changed.")),
    };
    if let Err(e) = verify_sha256(&bytes, &release.sha256) {
        return Outcome::Failed(format!("{e}. nothing was changed."));
    }
    if let Err(e) = replace_binary(exe, &bytes) {
        return Outcome::Failed(e);
    }
    Outcome::Updated {
        from: CURRENT_VERSION.into(),
        to: release.version,
    }
}

/// Real update check for the running program.
pub fn run() -> Outcome {
    let exe = match std::env::current_exe() {
        Ok(path) => path,
        Err(e) => return Outcome::Failed(format!("cannot find the running program: {e}")),
    };
    update_from(&fetch, &exe)
}

/// Download one https URL with `curl`, the same tool `install.sh` uses.
fn fetch(url: &str) -> Result<Vec<u8>, String> {
    use std::process::Command;
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "120",
            url,
        ])
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "curl is not installed. install curl (for example `sudo dnf install curl`), then try again."
                    .to_string()
            } else {
                format!("could not run curl: {e}")
            }
        })?;
    if !output.status.success() {
        let reason = match output.status.code() {
            Some(6) => "no network, or the name does not resolve".to_string(),
            Some(7) => "could not connect to GitHub".to_string(),
            Some(22) => "GitHub returned an error".to_string(),
            Some(28) => "the download took too long".to_string(),
            Some(code) => format!("curl exit code {code}"),
            None => "curl was stopped".to_string(),
        };
        return Err(format!("download failed: {reason}"));
    }
    if output.stdout.len() > 32 * 1024 * 1024 {
        return Err("the download is too large".into());
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD_SHA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn install_text(name: &str, sha: &str) -> String {
        format!(
            "#!/bin/sh\n# installer\nBINARY_NAME=\"{name}\"\nBINARY_SHA256=\"{sha}\"\nDEFAULT_BINARY_URL=\"https://example/dist/$BINARY_NAME\"\n"
        )
    }

    fn temp_exe(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nullwave-update-test-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("nullwave");
        std::fs::write(&path, b"old binary").unwrap();
        path
    }

    #[test]
    fn install_script_gives_name_version_and_hash() {
        let text = install_text("nullwave-0.3.1-linux-x86_64", &GOOD_SHA.to_uppercase());
        let release = parse_install_script(&text).unwrap();
        assert_eq!(release.name, "nullwave-0.3.1-linux-x86_64");
        assert_eq!(release.version, "0.3.1");
        assert_eq!(release.sha256, GOOD_SHA);
    }

    #[test]
    fn bad_install_scripts_are_rejected() {
        assert!(parse_install_script("").is_err());
        assert!(parse_install_script(&install_text("nullwave-0.3.1-linux-x86_64", "abc")).is_err());
        assert!(parse_install_script(&install_text("other-0.3.1-linux-x86_64", GOOD_SHA)).is_err());
        assert!(
            parse_install_script(&install_text("nullwave-next-linux-x86_64", GOOD_SHA)).is_err()
        );
        assert!(parse_install_script(&install_text("../../etc/passwd", GOOD_SHA)).is_err());
    }

    #[test]
    fn version_order_is_numeric() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
        assert!(!is_newer("1.0", "1.0.0"));
        assert!(!is_newer("next", "0.1.0"));
    }

    #[test]
    fn sha256_check_accepts_only_the_same_bytes() {
        assert!(verify_sha256(b"abc", GOOD_SHA).is_ok());
        assert!(verify_sha256(b"abc", &GOOD_SHA.to_uppercase()).is_ok());
        assert!(verify_sha256(b"abd", GOOD_SHA).is_err());
        assert!(verify_sha256(b"abc", "").is_err());
    }

    #[test]
    fn replace_binary_swaps_the_file_and_keeps_the_mode() {
        let exe = temp_exe("swap");
        replace_binary(&exe, b"new binary").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new binary");
        let temp = exe.parent().unwrap().join(".nullwave.new");
        assert!(!temp.exists(), "the temporary file is gone after the swap");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o755);
        }
        let _ = std::fs::remove_dir_all(exe.parent().unwrap());
    }

    #[test]
    fn update_reports_up_to_date_without_downloading() {
        let exe = temp_exe("uptodate");
        let name = format!("nullwave-{CURRENT_VERSION}-linux-x86_64");
        let fetched = std::cell::RefCell::new(Vec::new());
        let fetch = |url: &str| -> Result<Vec<u8>, String> {
            fetched.borrow_mut().push(url.to_string());
            Ok(install_text(&name, GOOD_SHA).into_bytes())
        };
        let outcome = update_core(&fetch, &exe);
        assert_eq!(
            outcome,
            Outcome::UpToDate {
                version: CURRENT_VERSION.into()
            }
        );
        assert_eq!(fetched.borrow().len(), 1, "only install.sh is fetched");
        assert_eq!(std::fs::read(&exe).unwrap(), b"old binary");
        let _ = std::fs::remove_dir_all(exe.parent().unwrap());
    }

    #[test]
    fn update_installs_a_newer_verified_build() {
        // Pretend the running build is old so a fake release looks newer.
        let exe = temp_exe("install");
        let new_bytes = b"abc";
        let name = "nullwave-99.0.0-linux-x86_64";
        let fetch = |url: &str| -> Result<Vec<u8>, String> {
            if url == INSTALL_URL {
                Ok(install_text(name, GOOD_SHA).into_bytes())
            } else if url == format!("{BINARY_BASE}{name}") {
                Ok(new_bytes.to_vec())
            } else {
                Err(format!("unexpected url {url}"))
            }
        };
        let outcome = update_core(&fetch, &exe);
        assert_eq!(
            outcome,
            Outcome::Updated {
                from: CURRENT_VERSION.into(),
                to: "99.0.0".into()
            }
        );
        assert_eq!(std::fs::read(&exe).unwrap(), new_bytes);
        let _ = std::fs::remove_dir_all(exe.parent().unwrap());
    }

    #[test]
    fn update_rejects_a_bad_hash_and_leaves_the_old_binary() {
        let exe = temp_exe("badhash");
        let name = "nullwave-99.0.0-linux-x86_64";
        let fetch = |url: &str| -> Result<Vec<u8>, String> {
            if url == INSTALL_URL {
                Ok(install_text(name, GOOD_SHA).into_bytes())
            } else {
                Ok(b"tampered".to_vec())
            }
        };
        let outcome = update_core(&fetch, &exe);
        match outcome {
            Outcome::Failed(reason) => {
                assert!(
                    reason.contains("does not match the hash"),
                    "reason: {reason}"
                );
                assert!(reason.contains("nothing was changed"), "reason: {reason}");
            }
            other => panic!("expected failure, got {other:?}"),
        }
        assert_eq!(std::fs::read(&exe).unwrap(), b"old binary");
        let _ = std::fs::remove_dir_all(exe.parent().unwrap());
    }

    #[test]
    fn update_fails_cleanly_when_github_is_not_reachable() {
        let exe = temp_exe("offline");
        let fetch = |_url: &str| -> Result<Vec<u8>, String> {
            Err("download failed: could not connect to GitHub".into())
        };
        let outcome = update_core(&fetch, &exe);
        match outcome {
            Outcome::Failed(reason) => assert!(reason.contains("could not connect to GitHub")),
            other => panic!("expected failure, got {other:?}"),
        }
        assert_eq!(std::fs::read(&exe).unwrap(), b"old binary");
        let _ = std::fs::remove_dir_all(exe.parent().unwrap());
    }
}
