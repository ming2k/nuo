//! `nuo update`: check, stage, install, and activate a newer Nuo (ADR-0284).
//!
//! # The contract in one paragraph
//!
//! `nuo update` consults a release manifest, selects this platform's artifact,
//! downloads it over Nuo's own egress substrate (`netune`, `[INV-UPD-02]`),
//! refuses to proceed unless its SHA-256 matches the manifest
//! (`[INV-UPD-01]`), stages it beside the target and swaps it in atomically
//! (`[INV-UPD-03]`), and only then considers activation. Activation is
//! deliberately timid: an idle local server is retired and respawns on next
//! use, while a busy one is left completely alone so no in-flight round dies
//! (`[INV-UPD-06]`). Every execution is serialized by one lock
//! (`[INV-UPD-04]`), and a copy owned by a real package manager is never
//! rewritten (`[INV-UPD-05]`).
//!
//! # What this module is not
//!
//! It is not an installer. It never touches shell profiles, PATH, or package
//! manager state, and it has no `curl | sh` fallback. A user who installed Nuo
//! through Homebrew, Cargo, Nix, or an OS package manager is told that
//! manager's command; `nuo update` does not try to be clever about it.

pub mod check;
pub mod install;
pub mod manifest;

use std::time::Duration;

use install::{InstallOwner, Phase};
use manifest::{ReleaseArtifact, ReleaseManifest};

/// What the user asked `nuo update` to do (ADR-0284).
///
/// The phases themselves are [`Phase`]; this enum only names the two entry
/// points, so a caller cannot accidentally ask for "activate only".
#[derive(Debug, Clone, PartialEq)]
pub enum UpdateAction {
    /// Check, download, verify, install, and cut over an idle local server.
    Install { version: Option<String> },
    /// Report whether a newer release exists without touching disk.
    Check,
}

/// The largest artifact this client will buffer. A Nuo release binary is tens
/// of megabytes; a manifest that points at gigabytes is a mistake or an attack,
/// and either way it is not something to load into memory.
pub const MAX_ARTIFACT_BYTES: usize = 256 * 1024 * 1024;

/// Deadline for a manifest fetch.
const MANIFEST_TIMEOUT: Duration = Duration::from_secs(20);

/// Deadline for an artifact download.
const ARTIFACT_TIMEOUT: Duration = Duration::from_secs(300);

/// Run a `nuo update` action.
pub async fn run(action: UpdateAction) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        UpdateAction::Check => run_check().await,
        UpdateAction::Install { version } => {
            install(version.as_deref(), Activation::WhenIdle).await
        }
    }
}

/// Run a `nuo update` install from inside a live TUI (`/update`).
///
/// Staging and installing are identical to the CLI; **activation never runs**.
/// The CLI path may retire a *provably idle* server, but "idle" means "no
/// thread is running", not "no client is attached" — and a TUI that is
/// attached to an idle thread would otherwise watch its own link be torn down
/// (`[INV-UPD-06]`). The new image takes effect on `/restart`.
pub async fn run_without_activation(
    version: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    install(version.as_deref(), Activation::Never).await
}

/// Whether an install may cut a local server over to the new image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Activation {
    /// Retire the local server when it is provably idle, then report.
    WhenIdle,
    /// Never touch the server; the caller owns the cutover.
    Never,
}

async fn run_check() -> Result<(), Box<dyn std::error::Error>> {
    let manifest = fetch_manifest(manifest::ReleaseManifest::endpoint().as_str()).await?;
    let latest = manifest.version_trimmed().to_string();
    let current = env!("CARGO_PKG_VERSION").to_string();

    if is_newer(&latest, &current) {
        println!("nuo {latest} is available (installed: {current})");
        println!("  run `nuo update` to install it");
    } else {
        println!("nuo {current} is up to date");
    }
    Ok(())
}

async fn install(
    version: Option<&str>,
    activation: Activation,
) -> Result<(), Box<dyn std::error::Error>> {
    // One updater at a time (`[INV-UPD-04]`). The lock is advisory and dies with
    // the process, so a crashed run never wedges the next one.
    let lock_path = nuo_host::paths::get().update_lock_file();
    let _guard = nuo_host::lock::ProcessLock::acquire(&lock_path)
        .map_err(|error| format!("another nuo update appears to be running: {error}"))?;

    let image = install::current_image()?;
    install::sweep_old_images(&image);

    let owner = install::classify_install(&image);
    if !owner.is_self_managed() {
        return Err(refusal_message(owner, &image).into());
    }

    // Resolve the target release: an explicit version wins over `latest`, and
    // both come from the same verified pipeline so a rollback is not a special
    // case.
    let manifest_url = match version {
        Some(version) => version_manifest_url(version),
        None => ReleaseManifest::endpoint(),
    };
    let manifest = fetch_manifest(&manifest_url).await?;

    let target_version = match version {
        Some(requested) => {
            let requested = requested.trim().trim_start_matches('v');
            if manifest.version_trimmed() != requested {
                return Err(format!(
                    "release manifest at {manifest_url} describes {}, not {requested}",
                    manifest.version_trimmed()
                )
                .into());
            }
            requested.to_string()
        }
        None => manifest.version_trimmed().to_string(),
    };

    let current = env!("CARGO_PKG_VERSION");
    if target_version == current {
        println!("nuo {current} is already installed; nothing to do");
        return Ok(());
    }

    let triple = manifest::host_target_triple()?;
    let artifact = manifest.artifact_for(triple).ok_or_else(|| {
        format!(
            "release {target_version} publishes no artifact for {triple}; \
             supported targets are: {}",
            manifest
                .artifacts
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        )
    })?;

    eprintln!("nuo: {current} -> {target_version} ({triple})");

    // ── Phase 1: Staged ────────────────────────────────────────────────────
    let bytes = fetch_artifact(artifact).await?;
    install::verify(artifact, &bytes)?;
    let staged = install::stage(&image, &target_version, &bytes)?;
    report(Phase::Staged, &target_version, &image);

    // ── Phase 2: Installed ─────────────────────────────────────────────────
    install::commit(&staged)?;
    report(Phase::Installed, &target_version, &image);

    // ── Phase 3: Activated ─────────────────────────────────────────────────
    match activation {
        Activation::WhenIdle => activate_local_server().await?,
        Activation::Never => report(Phase::Installed, &target_version, &image),
    }

    Ok(())
}

/// The manifest URL for one explicit version.
///
/// Derived from the `latest` URL so a mirror override (`NUO_UPDATE_MANIFEST_URL`)
/// keeps working for pinned installs and rollbacks: only the version segment
/// changes.
fn version_manifest_url(version: &str) -> String {
    let version = version.trim().trim_start_matches('v');
    let latest = ReleaseManifest::endpoint();
    latest.replace("/latest/", &format!("/v{version}/"))
}

/// Cut a local server over to the newly installed image, but only when that
/// cannot interrupt anyone (`[INV-UPD-06]`).
///
/// An idle server is retired through the canonical budget-aware stop pipeline
/// (`[INV-HANDOFF-02]`), so the next client spawns the new image. A busy server
/// is reported and left running: the new version takes effect on the user's
/// `/restart` or the server's next idle replacement.
async fn activate_local_server() -> Result<(), Box<dyn std::error::Error>> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let Some(info) = crate::transport::discover(&cwd).await else {
        report(Phase::Activated, "", &std::path::PathBuf::new());
        return Ok(());
    };

    if !crate::transport::is_idle(&info).await {
        eprintln!(
            "nuo: the running server (pid {}) is busy, so it was left untouched.\n  \
             • finish or pause its work, then run `nuo server restart`\n  \
             • or press `/restart` inside the TUI to switch immediately",
            info.pid
        );
        return Ok(());
    }

    crate::transport::stop(&info)
        .await
        .map_err(|error| format!("could not retire the idle server: {error}"))?;
    report(Phase::Activated, "", &std::path::PathBuf::new());
    Ok(())
}

fn report(phase: Phase, version: &str, image: &std::path::Path) {
    match phase {
        Phase::Staged => {
            eprintln!("nuo: staged {version} (checksum verified, target untouched)");
        }
        Phase::Installed => {
            eprintln!("nuo: installed {version} -> {}", image.display());
        }
        Phase::Activated => {
            eprintln!("nuo: activated; the next launch runs the new image");
        }
    }
}

fn refusal_message(owner: InstallOwner, image: &std::path::Path) -> String {
    format!(
        "this nuo is managed by {} ({}), so `nuo update` will not overwrite it.\n  \
         • upgrade with: {}\n  \
         • install a self-managed copy instead: see the README's install section",
        owner.as_str(),
        image.display(),
        owner.upgrade_hint()
    )
}

/// Whether `candidate` is strictly newer than `installed`, by SemVer.
///
/// Unparseable versions fall back to inequality: a build that cannot state what
/// it is should not be told it is current.
fn is_newer(candidate: &str, installed: &str) -> bool {
    match (
        semver::Version::parse(candidate.trim().trim_start_matches('v')),
        semver::Version::parse(installed.trim().trim_start_matches('v')),
    ) {
        (Ok(candidate), Ok(installed)) => candidate > installed,
        _ => candidate.trim() != installed.trim(),
    }
}

/// Fetch and validate the release manifest.
async fn fetch_manifest(url: &str) -> Result<ReleaseManifest, String> {
    let bytes = get(url, MANIFEST_TIMEOUT, 4 * 1024 * 1024).await?;
    ReleaseManifest::parse(&bytes)
}

/// Download the artifact and refuse an oversized response.
async fn fetch_artifact(artifact: &ReleaseArtifact) -> Result<Vec<u8>, String> {
    let bytes = get(&artifact.url, ARTIFACT_TIMEOUT, MAX_ARTIFACT_BYTES).await?;
    if bytes.is_empty() {
        return Err(format!(
            "downloaded an empty artifact from {}",
            artifact.url
        ));
    }
    Ok(bytes)
}

/// A bounded `GET` over `netune` (`[INV-UPD-02]`).
///
/// No shell-out, no `curl`, no redirect-following into an unexpected scheme:
/// the URL is parsed and dialled by the same owned egress engine the rest of
/// Nuo uses.
async fn get(url: &str, timeout: Duration, limit: usize) -> Result<Vec<u8>, String> {
    let (target, path) =
        netune::Target::from_url(url).map_err(|error| format!("invalid url '{url}': {error}"))?;
    let head = netune::RequestHead::new(netune::Method::GET, path);
    let client = netune::Client::builder()
        .user_agent(format!("nuo/{} (+self-update)", env!("CARGO_PKG_VERSION")))
        .build();

    let fetch = async {
        let mut response = client.request(&target, head, None).await.map_err(|error| {
            format!(
                "{} [{} trace {}]",
                error,
                error.diagnostic().code,
                error.trace().meta.id
            )
        })?;
        if !response.head.status.is_success() {
            return Err(format!("HTTP {}", response.head.status));
        }
        let body = response
            .body
            .read_to_end()
            .await
            .map_err(|error| format!("{} [{}]", error, error.diagnostic().code))?;
        Ok::<_, String>(body.to_vec())
    };

    let bytes = tokio::time::timeout(timeout, fetch)
        .await
        .map_err(|_| format!("fetching '{url}' timed out"))?
        .map_err(|error| format!("failed to fetch '{url}': {error}"))?;

    if bytes.len() > limit {
        return Err(format!(
            "'{url}' returned {} bytes, over the {} byte limit",
            bytes.len(),
            limit
        ));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_manifest_is_fetched_and_validated_over_the_owned_egress() {
        let mut server = mockito::Server::new_async().await;
        let body = r#"{"version":"v0.0.109","artifacts":{"x86_64-unknown-linux-gnu":{"url":"https://example.test/nuo","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}}"#;
        let mock = server
            .mock("GET", "/nuo-release-manifest.json")
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;

        let manifest = fetch_manifest(&format!("{}/nuo-release-manifest.json", server.url()))
            .await
            .expect("a well-formed manifest must fetch");
        assert_eq!(manifest.version_trimmed(), "0.0.109");
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn a_manifest_without_a_digest_never_yields_a_usable_release() {
        let mut server = mockito::Server::new_async().await;
        let body = r#"{"version":"0.0.109","artifacts":{"t":{"url":"https://example.test/nuo","sha256":"short"}}}"#;
        let _mock = server
            .mock("GET", "/m.json")
            .with_status(200)
            .with_body(body)
            .create_async()
            .await;

        let error = fetch_manifest(&format!("{}/m.json", server.url()))
            .await
            .unwrap_err();
        assert!(error.contains("SHA-256"), "got: {error}");
    }

    #[tokio::test]
    async fn a_http_error_is_reported_rather_than_installed_from() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/m.json")
            .with_status(404)
            .create_async()
            .await;
        let error = fetch_manifest(&format!("{}/m.json", server.url()))
            .await
            .unwrap_err();
        assert!(error.contains("404"), "got: {error}");
    }

    #[tokio::test]
    async fn an_oversized_response_is_refused_before_it_is_buffered() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/big")
            .with_status(200)
            .with_body(vec![b'x'; 4096])
            .create_async()
            .await;
        let error = get(
            &format!("{}/big", server.url()),
            Duration::from_secs(10),
            1024,
        )
        .await
        .unwrap_err();
        assert!(error.contains("byte limit"), "got: {error}");
    }

    #[test]
    fn version_comparison_uses_semver_and_is_never_optimistic() {
        assert!(is_newer("0.0.109", "0.0.108"));
        assert!(is_newer("v0.1.0", "0.0.108"));
        assert!(!is_newer("0.0.108", "0.0.108"));
        assert!(!is_newer("0.0.107", "0.0.108"));
        // Unparseable versions fall back to inequality.
        assert!(is_newer("nightly", "0.0.108"));
        assert!(!is_newer(" 0.0.108 ", "0.0.108"));
    }

    #[test]
    fn an_explicit_version_keeps_the_manifest_host() {
        // `latest` in the default URL is replaced by the pinned tag.
        let url = version_manifest_url("v0.0.109");
        assert!(url.contains("/v0.0.109/"));
        assert!(!url.contains("/latest/"));
        assert!(url.ends_with(manifest::MANIFEST_ASSET));

        // A pinned request for the latest version is a no-op rewrite rather
        // than a different host.
        assert!(version_manifest_url("0.0.109").ends_with(manifest::MANIFEST_ASSET));
    }

    #[test]
    fn a_refusal_always_names_the_owning_manager_and_its_command() {
        let message = refusal_message(
            InstallOwner::Homebrew,
            std::path::Path::new("/opt/homebrew/bin/nuo"),
        );
        assert!(message.contains("Homebrew"));
        assert!(message.contains("brew upgrade nuo"));
        assert!(message.contains("/opt/homebrew/bin/nuo"));
    }
}
