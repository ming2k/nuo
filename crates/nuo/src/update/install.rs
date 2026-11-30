//! Installing an artifact: classification, verification, and the atomic swap
//! (ADR-0284).
//!
//! # Three phases, named once
//!
//! - [`Phase::Staged`] — the bytes are downloaded into a temporary sibling of
//!   the target, and their SHA-256 has been checked. Nothing on disk that
//!   anyone executes has changed yet.
//! - [`Phase::Installed`] — the directory entry at the target path now names
//!   the new image. Every already-running process still holds its own old
//!   inode and is completely unaffected.
//! - [`Phase::Activated`] — a new image is actually running. That is decided by
//!   [`super::run`], never here, because it needs to know whether the server is
//!   busy.
//!
//! # Why the staging file lives beside the target
//!
//! `rename(2)` is atomic only within one filesystem. Staging in `$TMPDIR` and
//! renaming into `~/.local/bin` would degrade to a copy — a window in which the
//! target path names a half-written file. Staging beside the target makes the
//! swap a single atomic directory-entry replacement (`[INV-UPD-03]`).
//!
//! # Why package-manager-owned copies are refused rather than overwritten
//!
//! Overwriting a Homebrew, Cargo, Nix, or OS-package file leaves the manager's
//! own metadata describing a binary it no longer owns: the next `brew upgrade`
//! reinstalls the old version, `brew doctor` reports a modified keg, and the
//! user's reproducible environment silently diverges from its declaration. The
//! correct action is to name the manager's own upgrade command
//! (`[INV-UPD-05]`).

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::manifest::ReleaseArtifact;

/// The three upgrade phases (ADR-0284).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Downloaded and checksum-verified, not yet at the target path.
    Staged,
    /// Atomically replaced at the target path; running processes unaffected.
    Installed,
    /// A new image is running.
    Activated,
}

impl Phase {
    /// The wire/CLI spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Staged => "staged",
            Self::Installed => "installed",
            Self::Activated => "activated",
        }
    }
}

/// Who owns the installed copy, which decides whether it may be replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallOwner {
    /// A standalone binary in a user-writable directory: `nuo update` owns it.
    SelfManaged,
    /// Homebrew's keg.
    Homebrew,
    /// A cargo-installed binary.
    Cargo,
    /// A Nix store path.
    Nix,
    /// WinGet or Scoop.
    WindowsPackageManager,
    /// A system/OS package location this user cannot write to.
    SystemPackage,
    /// A build under `target/` in a source checkout.
    DevBuild,
}

impl InstallOwner {
    /// Whether `nuo update` may replace the binary in place.
    pub fn is_self_managed(self) -> bool {
        matches!(self, Self::SelfManaged)
    }

    /// The human name of the owner.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SelfManaged => "self-managed",
            Self::Homebrew => "Homebrew",
            Self::Cargo => "Cargo",
            Self::Nix => "Nix",
            Self::WindowsPackageManager => "WinGet/Scoop",
            Self::SystemPackage => "system package manager",
            Self::DevBuild => "local development build",
        }
    }

    /// The exact command a user should run instead of `nuo update`.
    pub fn upgrade_hint(self) -> String {
        match self {
            Self::SelfManaged => "nuo update".to_string(),
            Self::Homebrew => "brew upgrade nuo".to_string(),
            Self::Cargo => "cargo install nuo --locked".to_string(),
            Self::Nix => "nix profile upgrade nuo".to_string(),
            Self::WindowsPackageManager => "winget upgrade nuo".to_string(),
            Self::SystemPackage => {
                "upgrade nuo with your distribution's package manager".to_string()
            }
            Self::DevBuild => "git pull && cargo build --release".to_string(),
        }
    }
}

/// Classify who owns the binary at `exe_path`.
///
/// Vendor layouts are recognised by their own well-known path segments first,
/// because those are unambiguous. Only then does a writability probe decide
/// between a self-managed install and a system location: that single probe is
/// what keeps this list from having to enumerate every distribution's `/usr`
/// layout, and it is what makes `~/.local/bin` (writable) behave differently
/// from `/usr/bin` (not writable) without naming either.
pub fn classify_install(exe_path: &Path) -> InstallOwner {
    let canonical = std::fs::canonicalize(exe_path).unwrap_or_else(|_| exe_path.to_path_buf());
    // Case-folded: Windows vendor trees spell their own names (`WinGet`,
    // `Scoop`), and a path segment match must not depend on that spelling.
    let display = canonical
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase();

    if display.contains("/nix/store/") {
        return InstallOwner::Nix;
    }
    if display.contains("/cellar/")
        || display.contains("/homebrew/")
        || display.contains("/linuxbrew/")
    {
        return InstallOwner::Homebrew;
    }
    if display.contains("/.cargo/bin/") || display.contains("/cargo/bin/") {
        return InstallOwner::Cargo;
    }
    if display.contains("/winget/") || display.contains("/scoop/") {
        return InstallOwner::WindowsPackageManager;
    }
    if display.contains("/target/debug/") || display.contains("/target/release/") {
        return InstallOwner::DevBuild;
    }
    if directory_is_writable(canonical.parent().unwrap_or(Path::new("."))) {
        InstallOwner::SelfManaged
    } else {
        InstallOwner::SystemPackage
    }
}

/// Whether this process can create a file in `dir`.
///
/// A real probe rather than a permission-bit reading: ACLs, read-only mounts,
/// and container user mappings all make the mode bits answer the wrong
/// question.
pub fn directory_is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(
        ".nuo-write-probe-{}-{:x}",
        std::process::id(),
        fastrand::u32(..)
    ));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// The lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Verify `bytes` against `artifact`'s digest (`[INV-UPD-01]`).
///
/// Comparison is case-insensitive because release pipelines differ on hex case,
/// but an empty or malformed expected digest is a failure, never a pass.
pub fn verify(artifact: &ReleaseArtifact, bytes: &[u8]) -> Result<(), String> {
    let expected = artifact.sha256.trim();
    if expected.len() != 64 {
        return Err(format!(
            "release artifact has no usable SHA-256 digest (got {} chars)",
            expected.len()
        ));
    }
    let actual = sha256_hex(bytes);
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(format!(
            "checksum mismatch: expected {expected}, downloaded {actual}"
        ))
    }
}

/// A downloaded artifact that has been verified but not yet installed.
#[derive(Debug)]
pub struct Staged {
    /// The temporary sibling of the target path, already holding the new bytes.
    pub path: PathBuf,
    /// The target path this staging will replace.
    pub target: PathBuf,
    /// The release version being installed.
    pub version: String,
}

/// Write verified bytes to a staging file beside `target` (`[INV-UPD-03]`).
///
/// The staging name is unique per process and attempt, so two updaters (or a
/// retry after a crash) never share a file. Executable permissions are applied
/// before the swap, so the target is never briefly non-executable.
pub fn stage(target: &Path, version: &str, bytes: &[u8]) -> Result<Staged, String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("target {} has no parent directory", target.display()))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("could not create {}: {error}", parent.display()))?;

    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("nuo");
    let staged = parent.join(format!(
        ".{file_name}.staged-{}-{:08x}",
        std::process::id(),
        fastrand::u32(..)
    ));

    if let Err(error) = std::fs::write(&staged, bytes) {
        let _ = std::fs::remove_file(&staged);
        return Err(format!("could not write {}: {error}", staged.display()));
    }
    if let Err(error) = set_executable(&staged) {
        let _ = std::fs::remove_file(&staged);
        return Err(error);
    }

    Ok(Staged {
        path: staged,
        target: target.to_path_buf(),
        version: version.to_string(),
    })
}

/// Atomically move a staging file onto its target (`Phase::Installed`).
///
/// Unix replaces the directory entry in one `rename`. Windows forbids unlinking
/// a running image but permits renaming it, so the live file is moved aside
/// first; if the second rename fails the first is rolled back, leaving the
/// original in place rather than a half-installed tree.
pub fn commit(staged: &Staged) -> Result<(), String> {
    #[cfg(unix)]
    {
        std::fs::rename(&staged.path, &staged.target).map_err(|error| {
            let _ = std::fs::remove_file(&staged.path);
            format!(
                "could not replace {} atomically: {error}",
                staged.target.display()
            )
        })
    }

    #[cfg(not(unix))]
    {
        let file_name = staged
            .target
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("nuo");
        let old = staged
            .target
            .with_file_name(format!(".{file_name}.old.{}", std::process::id()));
        let had_previous = staged.target.exists();
        if had_previous {
            std::fs::rename(&staged.target, &old).map_err(|error| {
                let _ = std::fs::remove_file(&staged.path);
                format!("could not move the running image aside: {error}")
            })?;
        }
        match std::fs::rename(&staged.path, &staged.target) {
            Ok(()) => Ok(()),
            Err(error) => {
                if had_previous {
                    // Roll back: an old binary in place beats no binary at all.
                    let _ = std::fs::rename(&old, &staged.target);
                }
                let _ = std::fs::remove_file(&staged.path);
                Err(format!(
                    "could not install {}: {error}",
                    staged.target.display()
                ))
            }
        }
    }
}

/// Remove `<image>.old.<pid>` siblings left by a Windows swap whose process is
/// gone. A no-op elsewhere.
pub fn sweep_old_images(target: &Path) {
    let Some(parent) = target.parent() else {
        return;
    };
    let Some(name) = target.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    let prefix = format!(".{name}.old.");
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(file_name) = file_name.to_str() else {
            continue;
        };
        if !file_name.starts_with(&prefix) {
            continue;
        }
        let Some(pid) = file_name[prefix.len()..].parse::<u32>().ok() else {
            continue;
        };
        if pid == std::process::id() {
            continue;
        }
        if !process_alive(pid) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn process_alive(pid: u32) -> bool {
    nuo_host::process::process_identity(pid).is_ok()
}

#[cfg(unix)]
fn set_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)
        .map_err(|error| format!("could not stat {}: {error}", path.display()))?
        .permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions)
        .map_err(|error| format!("could not mark {} executable: {error}", path.display()))
}

#[cfg(not(unix))]
fn set_executable(_path: &Path) -> Result<(), String> {
    // Windows executability follows the file extension, not a mode bit.
    Ok(())
}

/// The path of the running binary, canonicalized where possible.
pub fn current_image() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("could not resolve the running binary: {error}"))?;
    Ok(std::fs::canonicalize(&exe).unwrap_or(exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artifact(digest: &str) -> ReleaseArtifact {
        ReleaseArtifact {
            url: "https://example.test/nuo".into(),
            sha256: digest.into(),
        }
    }

    #[test]
    fn verification_accepts_only_the_exact_digest() {
        let bytes = b"the new image";
        let digest = sha256_hex(bytes);
        assert!(verify(&artifact(&digest), bytes).is_ok());
        assert!(
            verify(&artifact(&digest.to_uppercase()), bytes).is_ok(),
            "hex case is not a security property"
        );
        assert!(verify(&artifact(&"0".repeat(64)), bytes).is_err());
        assert!(
            verify(&artifact("short"), bytes).is_err(),
            "a malformed digest must fail closed, never pass"
        );
    }

    #[test]
    fn staging_writes_beside_the_target_and_commit_replaces_it() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("nuo");
        std::fs::write(&target, b"old image").unwrap();

        let bytes = b"new image";
        let staged = stage(&target, "0.0.109", bytes).unwrap();
        assert_eq!(staged.path.parent(), Some(dir.path()), "same filesystem");
        assert_eq!(
            std::fs::read(&target).unwrap(),
            b"old image",
            "staging must not touch the live target"
        );

        commit(&staged).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), bytes);
        assert!(!staged.path.exists(), "the staging file is consumed");
    }

    #[test]
    fn committing_leaves_no_staging_file_when_the_target_is_unwritable() {
        let dir = tempfile::tempdir().unwrap();
        // Target whose parent is a file, not a directory: rename must fail.
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, b"x").unwrap();
        let target = blocker.join("nuo");

        // `stage` itself fails first here (parent is not a directory); the
        // contract is simply that nothing is left behind.
        assert!(stage(&target, "0.0.109", b"new").is_err());
        assert_eq!(std::fs::read(&blocker).unwrap(), b"x");
    }

    #[test]
    fn vendor_layouts_are_classified_without_a_writability_probe() {
        assert_eq!(
            classify_install(Path::new("/nix/store/abc-nuo-0.0.1/bin/nuo")),
            InstallOwner::Nix
        );
        assert_eq!(
            classify_install(Path::new("/opt/homebrew/Cellar/nuo/0.0.1/bin/nuo")),
            InstallOwner::Homebrew
        );
        assert_eq!(
            classify_install(Path::new("/home/u/.cargo/bin/nuo")),
            InstallOwner::Cargo
        );
        assert_eq!(
            classify_install(Path::new(
                "C:/Users/u/AppData/Local/Microsoft/WinGet/Packages/nuo.exe"
            )),
            InstallOwner::WindowsPackageManager
        );
        assert_eq!(
            classify_install(Path::new("/src/nuo/target/release/nuo")),
            InstallOwner::DevBuild
        );
    }

    #[test]
    fn an_unmanaged_binary_in_a_writable_directory_is_self_managed() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("nuo");
        std::fs::write(&target, b"image").unwrap();
        assert_eq!(classify_install(&target), InstallOwner::SelfManaged);
        assert!(!classify_install(&target).upgrade_hint().is_empty());
        assert_eq!(
            InstallOwner::SelfManaged.upgrade_hint(),
            "nuo update",
            "a self-managed copy upgrades through this very command"
        );
    }

    #[test]
    fn every_refused_owner_names_a_real_upgrade_command() {
        for owner in [
            InstallOwner::Homebrew,
            InstallOwner::Cargo,
            InstallOwner::Nix,
            InstallOwner::WindowsPackageManager,
            InstallOwner::SystemPackage,
            InstallOwner::DevBuild,
        ] {
            assert!(!owner.is_self_managed());
            assert!(
                !owner.upgrade_hint().is_empty(),
                "{owner:?} must name a remediation"
            );
        }
    }

    #[test]
    fn old_image_sweeping_ignores_live_and_unrelated_files() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("nuo");
        std::fs::write(&target, b"current").unwrap();

        // A sibling belonging to a process that no longer exists.
        let dead = dir.path().join(".nuo.old.4000000000");
        std::fs::write(&dead, b"old").unwrap();
        // A sibling belonging to this (alive) process.
        let live = dir.path().join(format!(".nuo.old.{}", std::process::id()));
        std::fs::write(&live, b"old").unwrap();
        // An unrelated file that merely shares a prefix.
        let unrelated = dir.path().join("nuo.notes");
        std::fs::write(&unrelated, b"keep").unwrap();

        sweep_old_images(&target);
        assert!(!dead.exists(), "a dead process's image is swept");
        assert!(live.exists(), "a live process's image is kept");
        assert!(unrelated.exists(), "unrelated files are untouched");
    }
}
