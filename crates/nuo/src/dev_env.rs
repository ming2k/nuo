//! Build-mode-independent development sandbox isolation (ADR-0295).
//!
//! Single source of truth for whether a `nuo` process runs inside an isolated
//! developer sandbox or against the host production instance
//! (`[INV-DEV-01]`..`[INV-DEV-05]`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use sha2::{Digest, Sha256};

/// Why a process entered the development sandbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevReason {
    /// Explicitly requested via `NUO_DEV` (truthy).
    ExplicitEnv,
    /// Compiled with debug assertions (`cfg!(debug_assertions)`).
    DebugBuild,
    /// Invoked through Cargo (`CARGO` or `CARGO_MANIFEST_DIR` present).
    CargoRun,
    /// Running a binary directly out of a Cargo `target/` build tree.
    WorkspaceTarget,
}

impl DevReason {
    /// Short human-readable label for diagnostics.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ExplicitEnv => "NUO_DEV=1",
            Self::DebugBuild => "debug build",
            Self::CargoRun => "cargo run",
            Self::WorkspaceTarget => "workspace target",
        }
    }
}

/// Process-wide resolved sandbox posture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxMode {
    /// Auto-isolated (or `NUO_DEV=1`) development sandbox.
    Dev {
        reason: DevReason,
        /// The active `NUO_HOME` root (either auto-assigned or explicitly supplied).
        home: PathBuf,
        /// Whether `NUO_HOME` was explicitly supplied by the caller.
        explicit_home: bool,
    },
    /// Non-dev process running against an explicit `NUO_HOME` sandbox.
    ExplicitHome { home: PathBuf },
    /// Standard host production instance.
    Production,
}

impl SandboxMode {
    /// Whether this process is operating in dev-sandbox mode.
    #[must_use]
    pub const fn is_dev(&self) -> bool {
        matches!(self, Self::Dev { .. })
    }

    /// The reason dev mode is active, if any.
    #[must_use]
    pub const fn reason(&self) -> Option<DevReason> {
        match self {
            Self::Dev { reason, .. } => Some(*reason),
            Self::ExplicitHome { .. } | Self::Production => None,
        }
    }

    /// Human-readable summary for `nuo status --diagnostic`.
    #[must_use]
    pub fn diagnostic_label(&self) -> String {
        match self {
            Self::Dev {
                reason,
                explicit_home: true,
                ..
            } => format!("dev ({}, explicit NUO_HOME)", reason.label()),
            Self::Dev {
                reason,
                explicit_home: false,
                ..
            } => format!("dev ({})", reason.label()),
            Self::ExplicitHome { .. } => "isolated (NUO_HOME)".to_string(),
            Self::Production => "production".to_string(),
        }
    }
}

static PROCESS_SANDBOX: OnceLock<SandboxMode> = OnceLock::new();

/// Read-only fallback posture, memoized for callers that never ran [`init`]
/// (unit tests, `scene_gallery`). Caching matters: [`is_active`] is consulted
/// once per rendered frame, and an uncached answer costs a `canonicalize` plus
/// an ancestor walk on every repaint.
static FALLBACK_SANDBOX: OnceLock<SandboxMode> = OnceLock::new();

/// Initialize the process-wide dev sandbox environment (`[INV-DEV-03]`).
///
/// MUST be called as the very first statement of `main()`, while the process
/// is strictly single-threaded and before any path, registry, tracing, or
/// Tokio runtime initialization. Subsequent calls are idempotent and return
/// the cached [`SandboxMode`].
#[allow(unsafe_code)]
pub fn init() -> &'static SandboxMode {
    PROCESS_SANDBOX.get_or_init(|| {
        let probe = EnvProbe::from_process();
        let mode = resolve_sandbox(&probe);

        if let SandboxMode::Dev {
            ref home,
            explicit_home: false,
            ..
        } = mode
        {
            let _ = std::fs::create_dir_all(home);
            // SAFETY: Called once at process startup in `main()` before any
            // background threads or Tokio runtime workers exist.
            unsafe {
                std::env::set_var("NUO_HOME", home);
            }
            let _ = nuo_host::paths::set_default(nuo_host::paths::Dirs::system());
        }

        if mode.is_dev()
            && probe.nuo_bin.is_none()
            && let Some(bin) = resolve_dev_nuo_bin(probe.current_exe.as_deref())
        {
            // SAFETY: Single-threaded process startup before worker threads exist.
            unsafe {
                std::env::set_var("NUO_BIN", bin);
            }
        }

        mode
    })
}

/// Return the resolved [`SandboxMode`] for this process.
///
/// If [`init`] was called at process startup, returns the cached value.
/// Otherwise (e.g. in library unit tests), computes a read-only probe without
/// mutating process environment variables, memoized for the process lifetime.
#[must_use]
pub fn current() -> SandboxMode {
    if let Some(mode) = PROCESS_SANDBOX.get() {
        return mode.clone();
    }
    FALLBACK_SANDBOX
        .get_or_init(|| resolve_sandbox(&EnvProbe::from_process()))
        .clone()
}

/// Whether this process is running in dev-sandbox mode (`[INV-DEV-03]`).
#[must_use]
pub fn is_active() -> bool {
    if let Some(mode) = PROCESS_SANDBOX.get() {
        return mode.is_dev();
    }
    FALLBACK_SANDBOX
        .get_or_init(|| resolve_sandbox(&EnvProbe::from_process()))
        .is_dev()
}

/// Snapshot of process/environment signals used to decide sandbox mode.
#[derive(Debug, Clone)]
struct EnvProbe {
    is_debug_build: bool,
    nuo_no_dev: Option<OsString>,
    nuo_dev: Option<OsString>,
    nuo_home: Option<OsString>,
    nuo_bin: Option<OsString>,
    cargo_env: Option<OsString>,
    cargo_manifest_dir: Option<PathBuf>,
    current_exe: Option<PathBuf>,
    sandboxes_root: PathBuf,
}

impl EnvProbe {
    fn from_process() -> Self {
        Self {
            is_debug_build: cfg!(debug_assertions),
            nuo_no_dev: std::env::var_os("NUO_NO_DEV"),
            nuo_dev: std::env::var_os("NUO_DEV"),
            nuo_home: std::env::var_os("NUO_HOME").filter(|v| !v.is_empty()),
            nuo_bin: std::env::var_os("NUO_BIN").filter(|v| !v.is_empty()),
            cargo_env: std::env::var_os("CARGO").filter(|v| !v.is_empty()),
            cargo_manifest_dir: std::env::var_os("CARGO_MANIFEST_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            current_exe: std::env::current_exe().ok(),
            sandboxes_root: default_dev_sandboxes_root(),
        }
    }
}

/// Parse an optional boolean environment variable:
/// - `None` or empty -> `None` (unset)
/// - `0`, `false`, `no`, `off` (ASCII case-insensitive, trimmed) -> `Some(false)`
/// - any other non-empty value -> `Some(true)`
fn parse_env_bool(val: Option<&OsString>) -> Option<bool> {
    let raw = val?;
    let trimmed = raw.to_str().map(str::trim);
    match trimmed {
        Some("") => None,
        Some(s)
            if s.eq_ignore_ascii_case("0")
                || s.eq_ignore_ascii_case("false")
                || s.eq_ignore_ascii_case("no")
                || s.eq_ignore_ascii_case("off") =>
        {
            Some(false)
        }
        _ => Some(true),
    }
}

/// Platform-native root directory for dev sandboxes (`[INV-DEV-02]`).
///
/// Uses `StandardLayout::for_app("nuo-dev").state_dir` so dev sandboxes live
/// outside `target/` and survive `cargo clean`.
#[must_use]
pub fn default_dev_sandboxes_root() -> PathBuf {
    nuo_host::paths::StandardLayout::for_app("nuo-dev").state_dir
}

/// Core pure decision function for sandbox resolution (`[INV-DEV-01]`, `[INV-DEV-02]`, `[INV-DEV-05]`).
fn resolve_sandbox(probe: &EnvProbe) -> SandboxMode {
    let explicit_home = probe
        .nuo_home
        .as_ref()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute());

    let no_dev = parse_env_bool(probe.nuo_no_dev.as_ref());
    let dev_flag = parse_env_bool(probe.nuo_dev.as_ref());

    // 1. Explicit opt-out always wins (`[INV-DEV-05]`).
    if no_dev == Some(true) || dev_flag == Some(false) {
        return match explicit_home {
            Some(home) => SandboxMode::ExplicitHome { home },
            None => SandboxMode::Production,
        };
    }

    // 2. Determine whether dev mode is active and why (`[INV-DEV-01]`).
    let target_workspace = probe
        .current_exe
        .as_deref()
        .and_then(detect_cargo_target_workspace);

    let dev_reason = if dev_flag == Some(true) {
        Some(DevReason::ExplicitEnv)
    } else if probe.cargo_env.is_some() || probe.cargo_manifest_dir.is_some() {
        Some(DevReason::CargoRun)
    } else if target_workspace.is_some() {
        Some(DevReason::WorkspaceTarget)
    } else if probe.is_debug_build {
        Some(DevReason::DebugBuild)
    } else {
        None
    };

    let Some(reason) = dev_reason else {
        return match explicit_home {
            Some(home) => SandboxMode::ExplicitHome { home },
            None => SandboxMode::Production,
        };
    };

    // 3. Resolve sandbox home: explicit NUO_HOME always wins (`[INV-DEV-05]`);
    //    otherwise derive a checkout-scoped directory under the state root (`[INV-DEV-02]`).
    if let Some(home) = explicit_home {
        return SandboxMode::Dev {
            reason,
            home,
            explicit_home: true,
        };
    }

    let anchor = resolve_checkout_anchor(
        probe.cargo_manifest_dir.as_deref(),
        target_workspace.as_deref(),
        probe.current_exe.as_deref(),
    );
    let key = match anchor.as_deref() {
        Some(path) => checkout_sandbox_key(path),
        None => "default".to_string(),
    };
    let home = probe.sandboxes_root.join(key);

    SandboxMode::Dev {
        reason,
        home,
        explicit_home: false,
    }
}

/// Detect whether `exe` (or its canonical symlink target) resides inside a
/// Cargo `target/` build directory.
///
/// Returns `Some(workspace_root)` when an ancestor directory is a Cargo target
/// directory (identified by a `CACHEDIR.TAG` marker, or a directory named
/// `target` whose parent contains `Cargo.toml`). Returns `None` for installed
/// release binaries (e.g. `~/.cargo/bin/nuo`, `/usr/local/bin/nuo`).
fn detect_cargo_target_workspace(exe: &Path) -> Option<PathBuf> {
    let resolved = std::fs::canonicalize(exe).unwrap_or_else(|_| exe.to_path_buf());
    let mut cursor = resolved.parent()?;
    for _ in 0..5 {
        let is_target_name = cursor.file_name().is_some_and(|n| n == "target");
        let has_cachedir_tag = cursor.join("CACHEDIR.TAG").is_file();
        let parent_has_manifest = cursor
            .parent()
            .is_some_and(|parent| parent.join("Cargo.toml").is_file());

        if has_cachedir_tag || (is_target_name && parent_has_manifest) {
            if let Some(parent) = cursor.parent()
                && parent_has_manifest
            {
                return Some(find_topmost_cargo_root(parent));
            }
            return Some(cursor.to_path_buf());
        }
        cursor = cursor.parent()?;
    }
    None
}

/// Walk upward from `dir` to find the topmost ancestor containing `Cargo.toml`.
///
/// Normalizes `<workspace>/crates/nuo` (from `CARGO_MANIFEST_DIR`) and
/// `<workspace>` (from `<workspace>/target/...`) to the same workspace root so
/// `cargo run -p nuo` and `./target/release/nuo` share one sandbox.
fn find_topmost_cargo_root(dir: &Path) -> PathBuf {
    let mut best = dir.to_path_buf();
    let mut cursor = dir;
    while let Some(parent) = cursor.parent() {
        if parent.join("Cargo.toml").is_file() {
            best = parent.to_path_buf();
        }
        cursor = parent;
    }
    best
}

fn resolve_checkout_anchor(
    cargo_manifest_dir: Option<&Path>,
    target_workspace: Option<&Path>,
    current_exe: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(manifest_dir) = cargo_manifest_dir {
        return Some(find_topmost_cargo_root(manifest_dir));
    }
    if let Some(ws) = target_workspace {
        return Some(ws.to_path_buf());
    }
    current_exe.and_then(Path::parent).map(Path::to_path_buf)
}

/// Build a readable, collision-free directory key `<slug>-<sha256_8>` for a
/// checkout path (`[INV-DEV-02]`).
#[must_use]
pub fn checkout_sandbox_key(anchor: &Path) -> String {
    let canonical = std::fs::canonicalize(anchor).unwrap_or_else(|_| anchor.to_path_buf());
    let raw_name = canonical
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace");
    let slug: String = raw_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let slug = if slug.is_empty() {
        "workspace".to_string()
    } else {
        slug
    };

    let mut hasher = Sha256::new();
    hasher.update(canonical.to_string_lossy().as_bytes());
    let digest = hasher.finalize();
    let short_hex = format!(
        "{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3]
    );

    format!("{slug}-{short_hex}")
}

/// Resolve the local `nuo` binary to pin into `NUO_BIN` in dev mode.
///
/// Never spawns `cargo build` (`[INV-DEV-03]`). Returns `current_exe` when it
/// is the `nuo` binary, or an existing sibling `nuo` executable.
fn resolve_dev_nuo_bin(current_exe: Option<&Path>) -> Option<PathBuf> {
    let exe = current_exe?;
    let expected_name = format!("nuo{}", std::env::consts::EXE_SUFFIX);
    if exe
        .file_name()
        .is_some_and(|name| name == expected_name.as_str())
        && exe.is_file()
    {
        return Some(exe.to_path_buf());
    }
    let sibling = exe.with_file_name(&expected_name);
    sibling.is_file().then_some(sibling)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_probe(sandboxes_root: PathBuf) -> EnvProbe {
        EnvProbe {
            is_debug_build: false,
            nuo_no_dev: None,
            nuo_dev: None,
            nuo_home: None,
            nuo_bin: None,
            cargo_env: None,
            cargo_manifest_dir: None,
            current_exe: None,
            sandboxes_root,
        }
    }

    #[test]
    fn installed_release_binary_targets_production() {
        let tmp = tempfile::tempdir().unwrap();
        let mut probe = base_probe(tmp.path().join("sandboxes"));
        probe.current_exe = Some(PathBuf::from("/usr/local/bin/nuo"));

        let mode = resolve_sandbox(&probe);
        assert_eq!(mode, SandboxMode::Production);
        assert!(!mode.is_dev());
        assert_eq!(mode.diagnostic_label(), "production");
    }

    #[test]
    fn cargo_run_release_auto_isolates_without_debug_cliff() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = tmp.path().join("my-nuo-ws");
        let crate_dir = ws.join("crates").join("nuo");
        std::fs::create_dir_all(&crate_dir).unwrap();
        std::fs::write(ws.join("Cargo.toml"), "[workspace]\n").unwrap();
        std::fs::write(crate_dir.join("Cargo.toml"), "[package]\nname = \"nuo\"\n").unwrap();

        let mut probe = base_probe(tmp.path().join("sandboxes"));
        probe.is_debug_build = false;
        probe.cargo_env = Some(OsString::from("/usr/bin/cargo"));
        probe.cargo_manifest_dir = Some(crate_dir);

        let mode = resolve_sandbox(&probe);
        assert!(mode.is_dev());
        assert_eq!(mode.reason(), Some(DevReason::CargoRun));
        match &mode {
            SandboxMode::Dev {
                home,
                explicit_home,
                ..
            } => {
                assert!(!explicit_home);
                assert!(home.starts_with(tmp.path().join("sandboxes")));
                let key = home.file_name().unwrap().to_string_lossy();
                assert!(key.starts_with("my-nuo-ws-"), "unexpected key: {key}");
            }
            other => panic!("expected dev sandbox, got {other:?}"),
        }
    }

    #[test]
    fn direct_target_release_binary_auto_isolates_and_shares_key_with_cargo_run() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = tmp.path().join("nuo-checkout");
        let crate_dir = ws.join("crates").join("nuo");
        let release_dir = ws.join("target").join("release");
        std::fs::create_dir_all(&crate_dir).unwrap();
        std::fs::create_dir_all(&release_dir).unwrap();
        std::fs::write(ws.join("Cargo.toml"), "[workspace]\n").unwrap();
        std::fs::write(crate_dir.join("Cargo.toml"), "[package]\nname = \"nuo\"\n").unwrap();
        let exe = release_dir.join("nuo");
        std::fs::write(&exe, b"bin").unwrap();

        let sandboxes = tmp.path().join("sandboxes");

        let mut via_cargo = base_probe(sandboxes.clone());
        via_cargo.cargo_manifest_dir = Some(crate_dir);
        let mode_cargo = resolve_sandbox(&via_cargo);

        let mut via_exe = base_probe(sandboxes);
        via_exe.current_exe = Some(exe);
        let mode_exe = resolve_sandbox(&via_exe);

        assert_eq!(mode_exe.reason(), Some(DevReason::WorkspaceTarget));
        let (SandboxMode::Dev { home: h1, .. }, SandboxMode::Dev { home: h2, .. }) =
            (&mode_cargo, &mode_exe)
        else {
            panic!("both should be dev sandboxes");
        };
        assert_eq!(
            h1, h2,
            "cargo run and ./target/release/nuo must resolve the exact same checkout sandbox"
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlink_to_target_release_binary_still_auto_isolates() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = tmp.path().join("nuo-sym");
        let release_dir = ws.join("target").join("release");
        std::fs::create_dir_all(&release_dir).unwrap();
        std::fs::write(ws.join("Cargo.toml"), "[workspace]\n").unwrap();
        let real_exe = release_dir.join("nuo");
        std::fs::write(&real_exe, b"bin").unwrap();

        let link_exe = tmp.path().join("nuo-link");
        std::os::unix::fs::symlink(&real_exe, &link_exe).unwrap();

        let mut probe = base_probe(tmp.path().join("sandboxes"));
        probe.current_exe = Some(link_exe);

        let mode = resolve_sandbox(&probe);
        assert_eq!(mode.reason(), Some(DevReason::WorkspaceTarget));
    }

    #[test]
    fn two_worktrees_sharing_target_dir_get_distinct_sandboxes() {
        let tmp = tempfile::tempdir().unwrap();
        let ws_a = tmp.path().join("nuo");
        let ws_b = tmp.path().join("nuo-dev");
        std::fs::create_dir_all(ws_a.join("crates/nuo")).unwrap();
        std::fs::create_dir_all(ws_b.join("crates/nuo")).unwrap();
        std::fs::write(ws_a.join("Cargo.toml"), "[workspace]\n").unwrap();
        std::fs::write(ws_b.join("Cargo.toml"), "[workspace]\n").unwrap();

        let sandboxes = tmp.path().join("sandboxes");

        let mut probe_a = base_probe(sandboxes.clone());
        probe_a.cargo_manifest_dir = Some(ws_a.join("crates/nuo"));
        let mut probe_b = base_probe(sandboxes);
        probe_b.cargo_manifest_dir = Some(ws_b.join("crates/nuo"));

        let SandboxMode::Dev { home: home_a, .. } = resolve_sandbox(&probe_a) else {
            panic!("expected dev");
        };
        let SandboxMode::Dev { home: home_b, .. } = resolve_sandbox(&probe_b) else {
            panic!("expected dev");
        };
        assert_ne!(home_a, home_b);
    }

    #[test]
    fn boolean_env_flags_handle_false_no_off_and_zero_cleanly() {
        let tmp = tempfile::tempdir().unwrap();

        for falsy in ["0", "false", "FALSE", "no", "off", " false "] {
            let mut probe = base_probe(tmp.path().join("sandboxes"));
            probe.is_debug_build = true;
            probe.nuo_dev = Some(OsString::from(falsy));
            assert_eq!(
                resolve_sandbox(&probe),
                SandboxMode::Production,
                "NUO_DEV={falsy:?} must disable dev sandbox"
            );

            // NUO_NO_DEV=false must NOT opt out of debug isolation.
            let mut probe_no_dev = base_probe(tmp.path().join("sandboxes"));
            probe_no_dev.is_debug_build = true;
            probe_no_dev.nuo_no_dev = Some(OsString::from(falsy));
            assert!(
                resolve_sandbox(&probe_no_dev).is_dev(),
                "NUO_NO_DEV={falsy:?} must not opt out"
            );
        }

        for truthy in ["1", "true", "yes", "on"] {
            let mut probe = base_probe(tmp.path().join("sandboxes"));
            probe.is_debug_build = true;
            probe.nuo_no_dev = Some(OsString::from(truthy));
            assert_eq!(
                resolve_sandbox(&probe),
                SandboxMode::Production,
                "NUO_NO_DEV={truthy:?} must opt out"
            );
        }
    }

    #[test]
    fn explicit_nuo_home_wins_over_auto_dev_path() {
        let tmp = tempfile::tempdir().unwrap();
        let custom = tmp.path().join("custom-home");
        let mut probe = base_probe(tmp.path().join("sandboxes"));
        probe.is_debug_build = true;
        probe.nuo_home = Some(custom.as_os_str().to_os_string());

        let mode = resolve_sandbox(&probe);
        assert_eq!(
            mode,
            SandboxMode::Dev {
                reason: DevReason::DebugBuild,
                home: custom,
                explicit_home: true,
            }
        );
        assert_eq!(
            mode.diagnostic_label(),
            "dev (debug build, explicit NUO_HOME)"
        );
    }

    #[test]
    fn explicit_nuo_dev_forces_sandbox_on_installed_release() {
        let tmp = tempfile::tempdir().unwrap();
        let mut probe = base_probe(tmp.path().join("sandboxes"));
        probe.current_exe = Some(PathBuf::from("/usr/local/bin/nuo"));
        probe.nuo_dev = Some(OsString::from("1"));

        let mode = resolve_sandbox(&probe);
        assert!(mode.is_dev());
        assert_eq!(mode.reason(), Some(DevReason::ExplicitEnv));
        assert_eq!(mode.diagnostic_label(), "dev (NUO_DEV=1)");
    }

    #[test]
    fn resolve_dev_nuo_bin_prefers_current_nuo_or_existing_sibling() {
        let tmp = tempfile::tempdir().unwrap();
        let bin_name = format!("nuo{}", std::env::consts::EXE_SUFFIX);
        let nuo_path = tmp.path().join(&bin_name);
        std::fs::write(&nuo_path, b"bin").unwrap();

        assert_eq!(resolve_dev_nuo_bin(Some(&nuo_path)), Some(nuo_path.clone()));

        let helper = tmp.path().join("other-bin");
        std::fs::write(&helper, b"bin").unwrap();
        assert_eq!(resolve_dev_nuo_bin(Some(&helper)), Some(nuo_path));
    }
}
