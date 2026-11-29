//! Execution environment and capability seams.
//!
//! Separates the agent's high-level intent (tools, prompts, ReAct loop) from
//! physical execution (local OS, Docker sandbox, remote E2B VM, or memory mock).
use async_trait::async_trait;
use std::collections::HashMap;
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

/// Physical containment required for shell commands in an execution environment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ShellIsolation {
    /// Direct host execution. Intended for explicit embedding/test environments,
    /// never the default product runtime.
    #[default]
    Host,
    /// Minimal read-only system runtime, writable workspace bind, isolated
    /// HOME/tmp/process namespaces, and scrubbed environment. Implementations
    /// must fail closed when unavailable.
    Workspace,
}

/// Errors produced by a [`FsProvider`] implementation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsError {
    NotFound(String),
    PermissionDenied(String),
    IsADirectory(String),
    NotADirectory(String),
    AlreadyExists(String),
    Io(String),
    Other(String),
}

impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(p) => {
                if p.is_empty() {
                    write!(f, "File or directory not found")
                } else if p.starts_with("No such file") {
                    write!(f, "{p}")
                } else {
                    write!(f, "File or directory not found: {p}")
                }
            }
            Self::PermissionDenied(p) => {
                if p.is_empty() {
                    write!(f, "Permission denied")
                } else if p.starts_with("Permission denied") {
                    write!(f, "{p}")
                } else {
                    write!(f, "Permission denied: {p}")
                }
            }
            Self::IsADirectory(p) => write!(f, "'{p}' is a directory, not a file"),
            Self::NotADirectory(p) => write!(f, "'{p}' is not a directory"),
            Self::AlreadyExists(p) => {
                if p.is_empty() {
                    write!(f, "File already exists")
                } else if p.starts_with("File exists") {
                    write!(f, "{p}")
                } else {
                    write!(f, "File already exists: {p}")
                }
            }
            Self::Io(e) => write!(f, "{e}"),
            Self::Other(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for FsError {}

impl From<std::io::Error> for FsError {
    fn from(err: std::io::Error) -> Self {
        match err.kind() {
            std::io::ErrorKind::NotFound => Self::NotFound(String::new()),
            std::io::ErrorKind::PermissionDenied => Self::PermissionDenied(String::new()),
            std::io::ErrorKind::AlreadyExists => Self::AlreadyExists(String::new()),
            _ => Self::Io(err.to_string()),
        }
    }
}

/// Metadata describing a file system node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsMetadata {
    pub is_dir: bool,
    pub is_file: bool,
    pub is_symlink: bool,
    pub len: u64,
}

/// One directory entry returned by [`FsProvider::list_dir`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub is_file: bool,
    pub size_bytes: u64,
}

/// The file system capability seam.
///
/// Implementations can back onto the local OS file system, an in-memory VFS,
/// a Docker container overlay, or a remote cloud sandbox (e.g. E2B).
#[async_trait]
pub trait FsProvider: Send + Sync {
    /// Read entire file into raw bytes.
    async fn read(&self, path: &Path) -> Result<Vec<u8>, FsError>;

    /// Read entire file as UTF-8 string.
    async fn read_to_string(&self, path: &Path) -> Result<String, FsError> {
        let bytes = self.read(path).await?;
        String::from_utf8(bytes).map_err(|e| FsError::Other(format!("Invalid UTF-8: {e}")))
    }

    /// Write byte contents to a file atomically or in-place.
    async fn write(&self, path: &Path, content: &[u8]) -> Result<(), FsError>;

    /// Write text string to a file.
    async fn write_str(&self, path: &Path, content: &str) -> Result<(), FsError> {
        self.write(path, content.as_bytes()).await
    }

    /// Check if a path exists.
    async fn exists(&self, path: &Path) -> bool;

    /// Check if a path is a directory.
    async fn is_dir(&self, path: &Path) -> bool;

    /// Check if a path is a regular file.
    async fn is_file(&self, path: &Path) -> bool;

    /// Read directory entries.
    async fn list_dir(&self, path: &Path) -> Result<Vec<DirEntry>, FsError>;

    /// Create directory recursively.
    async fn create_dir_all(&self, path: &Path) -> Result<(), FsError>;

    /// Remove a file.
    async fn remove_file(&self, path: &Path) -> Result<(), FsError>;

    /// Query metadata for a path.
    async fn metadata(&self, path: &Path) -> Result<FsMetadata, FsError>;
}

/// The outcome of running a subprocess command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessOutput {
    /// The process exit code, if terminated normally by exit code.
    pub exit_code: Option<i32>,
    /// Captured standard output.
    pub stdout: Vec<u8>,
    /// Captured standard error.
    pub stderr: Vec<u8>,
    /// Whether execution was terminated because of timeout.
    pub timed_out: bool,
}

impl ProcessOutput {
    /// Format stdout as lossy UTF-8 string.
    pub fn stdout_lossy(&self) -> String {
        String::from_utf8_lossy(&self.stdout).to_string()
    }

    /// Format stderr as lossy UTF-8 string.
    pub fn stderr_lossy(&self) -> String {
        String::from_utf8_lossy(&self.stderr).to_string()
    }

    /// Return combined output (stdout + stderr), preserving order where possible.
    pub fn combined_output_lossy(&self) -> String {
        let stdout = self.stdout_lossy();
        let stderr = self.stderr_lossy();
        if stderr.is_empty() {
            stdout
        } else if stdout.is_empty() {
            stderr
        } else {
            format!("{stdout}\n{stderr}")
        }
    }

    /// True if the process exited with code 0 and did not time out.
    pub fn is_success(&self) -> bool {
        !self.timed_out && self.exit_code == Some(0)
    }
}

/// The subprocess execution capability seam.
#[async_trait]
pub trait ProcessRunner: Send + Sync {
    /// Execute a shell/process command within a working directory, with optional
    /// environment overrides and a timeout deadline.
    async fn exec(
        &self,
        command: &str,
        cwd: &Path,
        env: Option<&HashMap<String, String>>,
        timeout: Duration,
    ) -> Result<ProcessOutput, String>;
}

/// A unified execution environment bundling filesystem access, process
/// execution, and a canonical workspace root.
pub trait ExecutionEnvironment: Send + Sync {
    /// The filesystem provider for this environment.
    fn fs(&self) -> &dyn FsProvider;

    /// The process runner for this environment.
    fn process(&self) -> &dyn ProcessRunner;

    /// The canonical root directory for this environment.
    fn workspace_root(&self) -> &Path;

    /// Canonicalized additional roots admitted alongside the primary
    /// Empty for the default single-root environment; shell
    /// sandboxes bind each entry read-write and path confinement admits
    /// anything under them.
    ///
    /// Returns an owned snapshot rather than a borrowed slice: the admitted
    /// set is live state (trust decisions recompute it mid-session),
    /// so implementers backed by the [`super::SharedAdditionalRoots`] handle
    /// must clone under a short lock instead of exposing one.
    fn additional_roots(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    /// Whether path confinement is enforced for this environment.
    /// By default `true` (file tools are strictly confined to workspace roots).
    /// When disabled (`false`), file tools resolve any absolute path on the host,
    /// bounded only by host OS / server user permissions.
    fn is_confined(&self) -> bool {
        true
    }

    /// Required containment for shell-capable tools.
    fn shell_isolation(&self) -> ShellIsolation {
        ShellIsolation::Host
    }

    /// Resolve a model- or caller-supplied path (relative or absolute) against
    /// this environment's admitted workspace roots.
    ///
    /// Relative paths resolve against `workspace_root()`. Leading `~` is expanded
    /// to the user's home directory.
    ///
    /// This is a thin delegation to [`resolve_contained`], which owns the one
    /// containment algorithm in the workspace (`[INV-SEC-14]`). Two properties
    /// come from that delegation rather than from this default body, and both
    /// were wrong here before:
    ///
    /// - **The returned path is the checked path**, canonically resolved. This
    ///   body used to test containment on `lexical_normalize(target)` and then
    ///   return the *unnormalized* `target`, so a caller received a spelling
    ///   that the check had never seen — the classic check-then-use mismatch.
    /// - **An unconfined session still resolves symlinks** (`[INV-SEC-33]`).
    ///   Turning confinement off widens the admitted root set to the whole
    ///   host; it does not make path resolution optional.
    fn resolve_path(&self, raw: &str) -> Result<PathBuf, FsError> {
        let roots =
            AdmittedRoots::new(self.workspace_root().to_path_buf(), self.additional_roots());
        resolve_contained(raw, &roots, !self.is_confined())
            .map_err(|escape| FsError::PermissionDenied(escape.to_string()))
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

/// Expands a leading `~` or `~/` to the user's home directory if available.
///
/// If the path does not start with `~`, or if the home directory cannot be determined,
/// returns the original path unchanged.
pub fn expand_tilde(path: &Path) -> PathBuf {
    let path_str = match path.to_str() {
        Some(s) => s,
        None => return path.to_path_buf(),
    };

    if path_str == "~" {
        home_dir().unwrap_or_else(|| PathBuf::from("~"))
    } else if let Some(stripped) = path_str.strip_prefix("~/") {
        if let Some(home) = home_dir() {
            home.join(stripped)
        } else {
            path.to_path_buf()
        }
    } else if let Some(stripped) = path_str.strip_prefix("~\\") {
        if let Some(home) = home_dir() {
            home.join(stripped)
        } else {
            path.to_path_buf()
        }
    } else {
        path.to_path_buf()
    }
}

/// The platform temporary directory, admitting both spellings when they differ.
///
/// macOS reports `TMPDIR` under `/var/folders/…/T/` while the same directory is
/// canonically spelled `/private/var/folders/…/T/` (and `/tmp` vs `/private/tmp`
/// on the default install). Both spellings of each root are admitted so a
/// caller may use either the well-known name or the resolved physical path;
/// see [`admits_temp_path`] / [`temp_roots`].
pub fn temp_roots() -> Vec<std::path::PathBuf> {
    let mut roots = vec![std::env::temp_dir(), std::path::PathBuf::from("/tmp")];
    // Canonical spellings too (macOS: /tmp → /private/tmp,
    // /var/folders/… → /private/var/folders/…; Linux: usually identical, so
    // the dedup below collapses them). Best-effort — an unresolvable dir just
    // contributes its raw spelling.
    for raw in [std::env::temp_dir(), std::path::PathBuf::from("/tmp")] {
        if let Ok(canon) = std::fs::canonicalize(&raw) {
            roots.push(canon);
        }
    }
    roots.sort();
    roots.dedup();
    roots
}

/// Lexical containment check against the implicit temporary-root set.
///
/// Roots carry both the raw [`std::env::temp_dir`] / `/tmp` spellings and
/// their canonicalized forms (macOS: `/private/tmp`), so a path spelled
/// either way is admitted. Pure `starts_with` over [`lexical_normalize`] —
/// no syscalls on the caller's hot path beyond the one-time root resolution
/// inside [`temp_roots`].
pub fn admits_temp_path(path: &Path) -> bool {
    let normalized = lexical_normalize(path);
    temp_roots()
        .iter()
        .any(|root| normalized.starts_with(lexical_normalize(root)))
}

/// Global skills roots that are admitted for progressive disclosure skill reading.
pub fn global_skills_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(nuo_home) = std::env::var("NUO_HOME") {
        let base = PathBuf::from(nuo_home);
        roots.push(base.join("data").join("skills"));
        roots.push(base.join("cache").join("skills"));
    }
    if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME") {
        roots.push(PathBuf::from(xdg_data).join("nuo").join("skills"));
    }
    if let Ok(xdg_cache) = std::env::var("XDG_CACHE_HOME") {
        roots.push(PathBuf::from(xdg_cache).join("nuo").join("skills"));
    }
    if let Some(home) = home_dir() {
        roots.push(home.join(".nuo").join("skills"));
        roots.push(home.join(".local").join("share").join("nuo").join("skills"));
        roots.push(home.join(".cache").join("nuo").join("skills"));
    }
    let raw_roots = roots.clone();
    for raw in raw_roots {
        if let Ok(canon) = std::fs::canonicalize(&raw) {
            roots.push(canon);
        }
    }
    roots.sort();
    roots.dedup();
    roots
}

/// Lexical containment check against global user and remote cached skills roots.
pub fn admits_skills_path(path: &Path) -> bool {
    let normalized = lexical_normalize(path);
    global_skills_roots()
        .iter()
        .any(|root| normalized.starts_with(lexical_normalize(root)))
}

/// Normalize `.` and `..` without consulting a host filesystem.
///
/// This deliberately works in terms of `Path::components`, so prefixes and
/// root components retain their native Windows/Unix meaning.
pub fn lexical_normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() && !normalized.has_root() {
                    normalized.push(component.as_os_str());
                }
            }
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                normalized.push(component.as_os_str());
            }
        }
    }
    normalized
}

/// The roots a containment decision is made against.
///
/// One value, constructed once per environment, so a decision cannot be
/// assembled from a different root set than the one the caller thought it was
/// using — the failure shape `[INV-SEC-14]` (one path authority) exists to
/// prevent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmittedRoots {
    primary: PathBuf,
    additional: Vec<PathBuf>,
}

impl AdmittedRoots {
    #[must_use]
    pub fn new(primary: impl Into<PathBuf>, additional: Vec<PathBuf>) -> Self {
        Self {
            primary: primary.into(),
            additional,
        }
    }

    #[must_use]
    pub fn primary(&self) -> &Path {
        &self.primary
    }

    #[must_use]
    pub fn additional(&self) -> &[PathBuf] {
        &self.additional
    }

    /// Lexical containment against the declared roots plus the implicit
    /// platform scratch and global-skill roots.
    ///
    /// A miss is not a denial on its own: the caller may still canonicalize and
    /// re-test, which is what closes a symlink that points outward.
    #[must_use]
    pub fn lexically_admits(&self, path: &Path) -> bool {
        let normalized = lexical_normalize(path);
        normalized.starts_with(lexical_normalize(&self.primary))
            || self
                .additional
                .iter()
                .any(|root| normalized.starts_with(lexical_normalize(root)))
            || admits_temp_path(&normalized)
            || admits_skills_path(&normalized)
    }

    /// Canonical containment. Both sides are canonicalized, so a symlink inside
    /// an admitted root that points outside it is refused.
    #[must_use]
    pub fn canonically_admits(&self, canonical: &Path) -> bool {
        canonical.starts_with(canonical_or_self(&self.primary))
            || self
                .additional
                .iter()
                .any(|root| canonical.starts_with(canonical_or_self(root)))
            || admits_temp_path(canonical)
            || admits_skills_path(canonical)
    }
}

fn canonical_or_self(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The one containment algorithm, shared by every caller that admits a
/// string into a filesystem path (`[INV-SEC-14]`).
///
/// Two passes, in this order, and neither is optional:
///
/// 1. **lexical** — normalize `.`/`..` and test against the roots. This is the
///    only pass that can decide a path that does not exist yet (a write), so it
///    runs first and alone for that case.
/// 2. **canonical** — resolve the longest existing prefix and re-test. This is
///    the pass that closes a symlink pointing out of an admitted root.
///
/// **`unconfined` widens the root set; it does not skip a pass.** That sentence
/// is the whole of `[INV-SEC-33]`: an unconfined session used to short-circuit
/// *before* the canonical pass, so a symlink escape was admitted whenever
/// confinement was off. Turning confinement off means "anywhere on the host is
/// an admitted root", which is a statement about roots — not a licence to stop
/// resolving links.
///
/// Returns the canonical spelling when the longest existing prefix resolved, and
/// the lexically normalized spelling otherwise (a write into a directory that
/// does not exist yet). Canonicalizing collapses `..` and already-resolved
/// symlink parents, so the returned path cannot re-interpret a different lexical
/// route at the I/O call.
pub fn resolve_contained(
    raw: &str,
    roots: &AdmittedRoots,
    unconfined: bool,
) -> Result<PathBuf, PathEscape> {
    let supplied = expand_tilde(Path::new(raw));
    let target = if supplied.is_absolute() {
        supplied
    } else {
        roots.primary().join(supplied)
    };
    let normalized = lexical_normalize(&target);

    if !unconfined && !roots.lexically_admits(&normalized) {
        return Err(PathEscape::OutsideRoots {
            normalized: normalized.clone(),
        });
    }

    match resolve_existing_ancestor(&normalized) {
        // `unconfined` says every host location is admitted, so the canonical
        // pass has nothing left to refuse *for containment*. It still runs,
        // because it is also what collapses a symlink parent into the spelling
        // the I/O call uses; skipping it was `[INV-SEC-33]`.
        Ancestor::Resolved(canonical) if unconfined || roots.canonically_admits(&canonical) => {
            Ok(canonical)
        }
        Ancestor::Resolved(_) => Err(PathEscape::SymlinkEscape {
            normalized: normalized.clone(),
        }),
        // Nothing along the path exists. A lexical admission is the only answer
        // available, and it is enough for a write whose parents will be created.
        Ancestor::Absent if unconfined || roots.lexically_admits(&normalized) => Ok(normalized),
        // A component exists but cannot be resolved: a dangling symlink, or a
        // parent we cannot read. Containment cannot be proven, so fail closed —
        // admitting it on the lexical spelling is exactly how a dangling link
        // becomes an escape.
        Ancestor::Absent | Ancestor::Unresolvable => Err(PathEscape::EscapeUnverifiable {
            normalized: normalized.clone(),
        }),
    }
}

/// The outcome of resolving the longest existing prefix of a path.
enum Ancestor {
    /// The longest existing prefix resolved; the suffix was re-appended
    /// lexically. Containment can be tested against the real spelling.
    Resolved(PathBuf),
    /// No component of the path exists, so there is nothing to canonicalize.
    /// A write into a directory tree that will be created lands here, and the
    /// lexical admission is the whole answer.
    Absent,
    /// A component exists but cannot be canonicalized — a dangling symlink, or
    /// a permission error on a parent. Containment cannot be proven, so the
    /// caller must fail closed.
    Unresolvable,
}

/// Resolve the longest existing prefix of `path` **without** letting a dangling
/// link look like an absent path.
///
/// `Path::exists` follows symlinks, so a dangling link reads as "nothing here"
/// and a write would then be admitted on the strength of its lexical spelling
/// while the kernel follows the link somewhere else. `symlink_metadata`
/// recognizes the directory entry itself, which is what lets a dangling link be
/// reported as [`Ancestor::Unresolvable`] instead of [`Ancestor::Absent`].
fn resolve_existing_ancestor(path: &Path) -> Ancestor {
    let mut cursor = path;
    let mut suffix = Vec::new();
    loop {
        match std::fs::symlink_metadata(cursor) {
            Ok(_) => break,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // `file_name()` is `None` at a root, so the walk is exhausted.
                let Some(name) = cursor.file_name() else {
                    return Ancestor::Absent;
                };
                suffix.push(name.to_os_string());
                let Some(parent) = cursor.parent() else {
                    return Ancestor::Absent;
                };
                cursor = parent;
            }
            // An unreadable parent is not an absent one: we cannot prove where
            // this path lands, so say so rather than guessing.
            Err(_) => return Ancestor::Unresolvable,
        }
    }
    let Ok(mut resolved) = std::fs::canonicalize(cursor) else {
        return Ancestor::Unresolvable;
    };
    for component in suffix.into_iter().rev() {
        resolved.push(component);
    }
    Ancestor::Resolved(resolved)
}

/// Why a path was refused.
///
/// Typed rather than a formatted string because the reason decides the
/// remedy: an escape through a symlink is fixed by spelling the real path, an
/// unverifiable escape is fixed by making the directory exist, and a caller
/// that only receives `"...is outside the admitted workspace roots"` cannot
/// tell the two apart (`[INV-SEC-13]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathEscape {
    /// The lexical spelling is not under any admitted root.
    OutsideRoots { normalized: PathBuf },
    /// The spelling is under an admitted root, but a symlink inside it points
    /// outside.
    SymlinkEscape { normalized: PathBuf },
    /// The longest existing prefix could not be canonicalized, so containment
    /// cannot be proven. Fails closed.
    EscapeUnverifiable { normalized: PathBuf },
}

impl PathEscape {
    /// The path the caller asked for, in the spelling containment was tested on.
    #[must_use]
    pub fn normalized(&self) -> &Path {
        match self {
            Self::OutsideRoots { normalized }
            | Self::SymlinkEscape { normalized }
            | Self::EscapeUnverifiable { normalized } => normalized,
        }
    }
}

impl std::fmt::Display for PathEscape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OutsideRoots { normalized } => write!(
                f,
                "'{}' is outside the admitted workspace roots",
                normalized.display()
            ),
            Self::SymlinkEscape { normalized } => write!(
                f,
                "'{}' resolves outside the admitted workspace roots through a symlink",
                normalized.display()
            ),
            Self::EscapeUnverifiable { normalized } => write!(
                f,
                "'{}' cannot be verified to be inside the admitted workspace roots",
                normalized.display()
            ),
        }
    }
}

impl std::error::Error for PathEscape {}

#[cfg(test)]
mod containment_tests {
    use super::*;

    /// A scratch tree with an admitted root, a stranger directory outside it,
    /// and a symlink from inside the root pointing at the stranger.
    ///
    /// Deliberately **not** a temp directory: the implicit platform temp roots
    /// are admitted by design, so a `tempfile::tempdir()` fixture would make
    /// every escape assertion pass for the wrong reason. This lives under the
    /// repository's gitignored `target/` area for the same reason
    /// `crates/nuo-engine/src/runtime/execution/local.rs` does.
    fn scratch(tag: &str) -> PathBuf {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .expect("manifest has a workspace-root ancestor")
            .join("target/test-scratch/containment")
            .join(format!("{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create scratch");
        base
    }

    #[test]
    fn an_inside_path_is_admitted_and_returned_canonical() {
        let base = scratch("inside");
        let root = base.join("ws");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
        let roots = AdmittedRoots::new(&root, Vec::new());

        let resolved = resolve_contained("src/main.rs", &roots, false).unwrap();
        assert_eq!(
            resolved,
            std::fs::canonicalize(root.join("src/main.rs")).unwrap()
        );
        // `.`/`..` collapse to the same canonical spelling.
        assert_eq!(
            resolve_contained("./src/../src/main.rs", &roots, false).unwrap(),
            resolved
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn lexical_and_symlink_escapes_are_refused_with_distinct_reasons() {
        let base = scratch("escapes");
        let root = base.join("ws");
        let stranger = base.join("stranger");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&stranger).unwrap();
        std::fs::write(stranger.join("secret"), "secret").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&stranger, root.join("escape")).unwrap();
        let roots = AdmittedRoots::new(&root, Vec::new());

        assert_eq!(
            resolve_contained("../stranger/secret", &roots, false),
            Err(PathEscape::OutsideRoots {
                normalized: lexical_normalize(&base.join("stranger/secret"))
            })
        );
        #[cfg(unix)]
        assert_eq!(
            resolve_contained("escape/secret", &roots, false),
            Err(PathEscape::SymlinkEscape {
                normalized: lexical_normalize(&root.join("escape/secret"))
            })
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// `[INV-SEC-33]`. An unconfined session widens the admitted roots to "the
    /// whole host"; it must not stop resolving links. Before this test, the
    /// unconfined branch returned before the canonical pass, so this assertion
    /// failed: the symlink was admitted on the strength of its *lexical*
    /// position alone.
    #[test]
    #[cfg(unix)]
    fn unconfined_widens_roots_but_still_resolves_symlinks() {
        let base = scratch("unconfined");
        let root = base.join("ws");
        let stranger = base.join("stranger");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&stranger).unwrap();
        std::fs::write(stranger.join("secret"), "secret").unwrap();
        std::os::unix::fs::symlink(&stranger, root.join("escape")).unwrap();
        let roots = AdmittedRoots::new(&root, Vec::new());

        // Confined: refused, for the symlink reason.
        assert!(matches!(
            resolve_contained("escape/secret", &roots, false),
            Err(PathEscape::SymlinkEscape { .. })
        ));
        // Unconfined: the *root* test is gone, but the path is still resolved
        // through the link rather than handed back in its lexical spelling, so
        // the caller operates on the real file — not on a path that a later
        // component could reinterpret.
        let unconfined = resolve_contained("escape/secret", &roots, true).unwrap();
        assert_eq!(
            unconfined,
            std::fs::canonicalize(stranger.join("secret")).unwrap(),
            "an unconfined resolve must still canonicalize the symlink"
        );
        // And an arbitrary absolute host path is admitted, which is what
        // `--unconfined` actually promises.
        assert_eq!(
            resolve_contained("/etc/hosts", &roots, true).unwrap(),
            std::fs::canonicalize("/etc/hosts").unwrap()
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_dangling_symlink_is_refused_rather_than_rebuilt_lexically() {
        let base = scratch("dangling");
        let root = base.join("ws");
        std::fs::create_dir_all(&root).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("does-not-exist"), root.join("dangling")).unwrap();
        let roots = AdmittedRoots::new(&root, Vec::new());

        #[cfg(unix)]
        assert_eq!(
            resolve_contained("dangling/file.txt", &roots, false),
            Err(PathEscape::EscapeUnverifiable {
                normalized: lexical_normalize(&root.join("dangling/file.txt"))
            })
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_write_into_a_new_directory_is_admitted_by_the_lexical_pass() {
        let base = scratch("newdir");
        let root = base.join("ws");
        std::fs::create_dir_all(&root).unwrap();
        let roots = AdmittedRoots::new(&root, Vec::new());

        // Neither the directory nor the file exists; the canonical pass has
        // nothing to resolve, so the lexical admission is the whole answer.
        let resolved = resolve_contained("brand/new/file.txt", &roots, false).unwrap();
        assert_eq!(
            resolved,
            lexical_normalize(&root.join("brand/new/file.txt"))
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn additional_roots_widen_admission_without_widening_the_primary() {
        let base = scratch("additional");
        let primary = base.join("primary");
        let sibling = base.join("sibling");
        std::fs::create_dir_all(&primary).unwrap();
        std::fs::create_dir_all(&sibling).unwrap();
        std::fs::write(sibling.join("api.rs"), "// api").unwrap();
        let roots = AdmittedRoots::new(&primary, vec![sibling.clone()]);

        // Relative resolution stays bound to the primary root.
        assert_eq!(
            resolve_contained("note.md", &roots, false).unwrap(),
            lexical_normalize(&primary.join("note.md"))
        );
        // The admitted sibling is reachable by absolute path...
        assert!(resolve_contained(sibling.join("api.rs").to_str().unwrap(), &roots, false).is_ok());
        // ...and an unadmitted third location still fails closed.
        assert!(matches!(
            resolve_contained(
                base.join("stranger/secret").to_str().unwrap(),
                &roots,
                false
            ),
            Err(PathEscape::OutsideRoots { .. })
        ));
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockEnv {
        root: PathBuf,
        additional: Vec<PathBuf>,
        confined: bool,
    }

    struct MockFs;
    #[async_trait]
    impl FsProvider for MockFs {
        async fn read(&self, _path: &Path) -> Result<Vec<u8>, FsError> {
            Ok(Vec::new())
        }
        async fn write(&self, _path: &Path, _content: &[u8]) -> Result<(), FsError> {
            Ok(())
        }
        async fn exists(&self, _path: &Path) -> bool {
            true
        }
        async fn is_dir(&self, _path: &Path) -> bool {
            true
        }
        async fn is_file(&self, _path: &Path) -> bool {
            false
        }
        async fn list_dir(&self, _path: &Path) -> Result<Vec<DirEntry>, FsError> {
            Ok(Vec::new())
        }
        async fn create_dir_all(&self, _path: &Path) -> Result<(), FsError> {
            Ok(())
        }
        async fn remove_file(&self, _path: &Path) -> Result<(), FsError> {
            Ok(())
        }
        async fn metadata(&self, _path: &Path) -> Result<FsMetadata, FsError> {
            Ok(FsMetadata {
                is_dir: true,
                is_file: false,
                is_symlink: false,
                len: 0,
            })
        }
    }

    struct MockProcess;
    #[async_trait]
    impl ProcessRunner for MockProcess {
        async fn exec(
            &self,
            _command: &str,
            _cwd: &Path,
            _env: Option<&HashMap<String, String>>,
            _timeout: Duration,
        ) -> Result<ProcessOutput, String> {
            Ok(ProcessOutput {
                exit_code: Some(0),
                stdout: Vec::new(),
                stderr: Vec::new(),
                timed_out: false,
            })
        }
    }

    impl ExecutionEnvironment for MockEnv {
        fn fs(&self) -> &dyn FsProvider {
            &MockFs
        }
        fn process(&self) -> &dyn ProcessRunner {
            &MockProcess
        }
        fn workspace_root(&self) -> &Path {
            &self.root
        }
        fn additional_roots(&self) -> Vec<PathBuf> {
            self.additional.clone()
        }
        fn is_confined(&self) -> bool {
            self.confined
        }
    }

    #[test]
    fn test_lexical_normalize() {
        assert_eq!(
            lexical_normalize(Path::new("/workspace/src/../target")),
            PathBuf::from("/workspace/target")
        );
        assert_eq!(
            lexical_normalize(Path::new("/workspace/../optics")),
            PathBuf::from("/optics")
        );
        assert_eq!(
            lexical_normalize(Path::new("/workspace/./src/./main.rs")),
            PathBuf::from("/workspace/src/main.rs")
        );
    }

    #[test]
    fn test_resolve_path_admitted_roots() {
        let env = MockEnv {
            root: PathBuf::from("/home/user/project"),
            additional: vec![PathBuf::from("/home/user/optics")],
            confined: true,
        };

        // Relative path inside primary root
        assert_eq!(
            env.resolve_path("src/main.rs").unwrap(),
            PathBuf::from("/home/user/project/src/main.rs")
        );

        // Relative path into an additional root.
        //
        // The expectation is the **normalized** spelling: containment is tested
        // on `lexical_normalize(target)`, and the contract (RFC-0007 §8.1 step 7,
        // `[INV-SEC-14]`) is that the caller receives the path that was checked,
        // not the spelling it supplied. Returning `project/../optics/...` here —
        // the pre-`[INV-SEC-33]` behaviour — handed the caller a route the
        // containment test had never seen.
        assert_eq!(
            env.resolve_path("../optics/Cargo.toml").unwrap(),
            PathBuf::from("/home/user/optics/Cargo.toml")
        );

        // Absolute path into additional root
        assert_eq!(
            env.resolve_path("/home/user/optics/Cargo.toml").unwrap(),
            PathBuf::from("/home/user/optics/Cargo.toml")
        );

        // Escape attempts rejected
        assert!(env.resolve_path("../../etc/passwd").is_err());
        assert!(env.resolve_path("/etc/shadow").is_err());
        assert!(env.resolve_path("../other_unadmitted").is_err());
    }

    #[test]
    fn test_resolve_path_confinement_disabled() {
        let env = MockEnv {
            root: PathBuf::from("/home/user/project"),
            additional: Vec::new(),
            confined: false,
        };

        // Any absolute path is admitted when confinement is disabled
        assert_eq!(
            env.resolve_path("/etc/hosts").unwrap(),
            PathBuf::from("/etc/hosts")
        );
        assert_eq!(
            env.resolve_path("/var/log/syslog").unwrap(),
            PathBuf::from("/var/log/syslog")
        );
    }

    #[test]
    fn temp_roots_admit_platform_scratch_dirs() {
        let roots = temp_roots();
        // The process temp dir (whatever it is) is always admitted, as is
        // the well-known /tmp spelling on Unix. On Linux both spellings
        // usually collapse to one entry.
        assert!(roots.iter().any(|r| r == &std::env::temp_dir()));
        if cfg!(unix) {
            assert!(roots.iter().any(|r| r == Path::new("/tmp")));
        }

        // Containment: anything under temp is admitted, everything else is not.
        let probe = std::env::temp_dir().join("nuo-probe/scratch.txt");
        assert!(admits_temp_path(&probe));
        assert!(admits_temp_path(Path::new("/tmp/anything")));
        assert!(!admits_temp_path(Path::new("/etc/passwd")));
        assert!(!admits_temp_path(Path::new(
            "/home/user/project/src/main.rs"
        )));
        // Traversal cannot escape a temp root.
        assert!(!admits_temp_path(Path::new("/tmp/../etc/passwd")));
    }

    #[test]
    fn resolve_path_admits_temp_paths() {
        let env = MockEnv {
            root: PathBuf::from("/home/user/project"),
            additional: Vec::new(),
            confined: true,
        };
        let tmp = std::env::temp_dir().join("nuo-resolve-probe/build.log");
        env.resolve_path(tmp.to_str().unwrap()).unwrap();
        env.resolve_path("/tmp/scratch.txt").unwrap();
        // Non-temp absolute paths stay denied.
        assert!(env.resolve_path("/etc/shadow").is_err());
    }

    #[test]
    fn test_expand_tilde() {
        if let Some(home) = home_dir() {
            assert_eq!(expand_tilde(Path::new("~")), home);
            assert_eq!(
                expand_tilde(Path::new("~/.local/state/nuo/auth.toml")),
                home.join(".local/state/nuo/auth.toml")
            );
        }
        assert_eq!(
            expand_tilde(Path::new("/var/log")),
            PathBuf::from("/var/log")
        );
        assert_eq!(
            expand_tilde(Path::new("src/main.rs")),
            PathBuf::from("src/main.rs")
        );
    }
}
