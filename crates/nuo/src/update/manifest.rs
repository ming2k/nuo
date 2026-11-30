//! Release manifest: what a newer Nuo looks like, and where its bytes live
//! (ADR-0284).
//!
//! The manifest is one JSON document published per release, addressed by a
//! stable URL so `nuo update` never has to parse a web page or trust a
//! redirect:
//!
//! ```json
//! {
//!   "version": "0.0.109",
//!   "artifacts": {
//!     "x86_64-unknown-linux-gnu": {
//!       "url": "https://github.com/ming2k/nuo/releases/download/v0.0.109/nuo-x86_64-unknown-linux-gnu",
//!       "sha256": "<64 hex chars>"
//!     }
//!   }
//! }
//! ```
//!
//! Two decisions are load-bearing here:
//!
//! - **The digest is required, per artifact, and non-empty.** A manifest that
//!   cannot state a digest is not a manifest this client will install from
//!   (`[INV-UPD-01]`). There is no "unsigned" fallback path to enable later.
//! - **The server never chooses the target.** This client resolves its own
//!   target triple and looks it up; a manifest listing a platform the client
//!   does not run on is simply not applicable.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The environment variable that overrides the manifest URL (mirrors, tests,
/// air-gapped installs).
pub const MANIFEST_URL_ENV: &str = "NUO_UPDATE_MANIFEST_URL";

/// The default manifest location: the `latest` release asset of the project's
/// own repository. The release pipeline is responsible for publishing
/// [`MANIFEST_ASSET`] there (ADR-0284).
pub const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/ming2k/nuo/releases/latest/download/nuo-release-manifest.json";

/// The release asset name the default manifest URL resolves to.
pub const MANIFEST_ASSET: &str = "nuo-release-manifest.json";

/// A cell of the manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseArtifact {
    /// Absolute `https` URL of the binary for this target.
    pub url: String,
    /// Lowercase or uppercase hex SHA-256 of the artifact's bytes.
    pub sha256: String,
}

/// A published release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseManifest {
    /// The release's SemVer product version, with or without a leading `v`.
    pub version: String,
    /// Per-target artifacts, keyed by Rust target triple.
    #[serde(default)]
    pub artifacts: BTreeMap<String, ReleaseArtifact>,
}

impl ReleaseManifest {
    /// The version with any leading `v` removed.
    pub fn version_trimmed(&self) -> &str {
        self.version.trim().trim_start_matches('v')
    }

    /// The artifact for `target`, if this release ships one.
    pub fn artifact_for(&self, target: &str) -> Option<&ReleaseArtifact> {
        self.artifacts.get(target)
    }

    /// Parse and validate a manifest body.
    ///
    /// Validation is deliberately strict: every listed artifact must carry a
    /// 64-hex-character digest and an `http(s)` URL. A malformed manifest is a
    /// release-pipeline bug, and installing from it would be a silent
    /// supply-chain downgrade.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let manifest: Self = serde_json::from_slice(bytes)
            .map_err(|error| format!("invalid release manifest: {error}"))?;
        manifest.validate()?;
        Ok(manifest)
    }

    fn validate(&self) -> Result<(), String> {
        if self.version_trimmed().is_empty() {
            return Err("release manifest carries no version".into());
        }
        if self.artifacts.is_empty() {
            return Err(format!(
                "release manifest for {} lists no artifacts",
                self.version_trimmed()
            ));
        }
        for (target, artifact) in &self.artifacts {
            if !is_sha256_hex(&artifact.sha256) {
                return Err(format!(
                    "release manifest artifact '{target}' has no 64-hex SHA-256 digest"
                ));
            }
            if !(artifact.url.starts_with("https://") || artifact.url.starts_with("http://")) {
                return Err(format!(
                    "release manifest artifact '{target}' URL is not http(s): {}",
                    artifact.url
                ));
            }
        }
        Ok(())
    }

    /// The manifest URL this process should consult.
    pub fn endpoint() -> String {
        std::env::var(MANIFEST_URL_ENV)
            .ok()
            .map(|raw| raw.trim().to_string())
            .filter(|raw| !raw.is_empty())
            .unwrap_or_else(|| DEFAULT_MANIFEST_URL.to_string())
    }
}

/// Whether `value` is exactly 64 hexadecimal characters.
pub fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit())
}

/// The Rust target triple this binary was built for.
///
/// Resolved from the compiler's own `cfg` values rather than a runtime probe:
/// an artifact is linked for one ABI, and asking the OS what it is can disagree
/// with what the binary is (Rosetta, WSL, a container).
pub fn host_target_triple() -> Result<&'static str, String> {
    let triple = match (std::env::consts::ARCH, std::env::consts::OS) {
        ("x86_64", "linux") => "x86_64-unknown-linux-gnu",
        ("aarch64", "linux") => "aarch64-unknown-linux-gnu",
        ("x86_64", "macos") => "x86_64-apple-darwin",
        ("aarch64", "macos") => "aarch64-apple-darwin",
        ("x86_64", "windows") => "x86_64-pc-windows-msvc",
        ("aarch64", "windows") => "aarch64-pc-windows-msvc",
        (arch, os) => {
            return Err(format!(
                "no prebuilt nuo release for this platform ({arch}-{os}); \
                 build from source instead"
            ));
        }
    };
    Ok(triple)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest() -> String {
        "a".repeat(64)
    }

    fn manifest_json(version: &str, digest: &str) -> String {
        format!(
            r#"{{"version":"{version}","artifacts":{{"x86_64-unknown-linux-gnu":{{"url":"https://example.test/nuo","sha256":"{digest}"}}}}}}"#
        )
    }

    #[test]
    fn a_well_formed_manifest_parses_and_answers_per_target() {
        let manifest =
            ReleaseManifest::parse(manifest_json("v0.0.109", &digest()).as_bytes()).unwrap();
        assert_eq!(manifest.version_trimmed(), "0.0.109");
        assert!(manifest.artifact_for("x86_64-unknown-linux-gnu").is_some());
        assert!(manifest.artifact_for("aarch64-apple-darwin").is_none());
    }

    #[test]
    fn a_manifest_without_a_digest_is_refused() {
        let err = ReleaseManifest::parse(manifest_json("0.0.109", "not-a-digest").as_bytes())
            .unwrap_err();
        assert!(err.contains("SHA-256"), "got: {err}");
    }

    #[test]
    fn a_manifest_with_no_artifacts_or_version_is_refused() {
        assert!(ReleaseManifest::parse(br#"{"version":"1.0.0","artifacts":{}}"#).is_err());
        assert!(
            ReleaseManifest::parse(
                format!(
                    r#"{{"version":"  ","artifacts":{{"t":{{"url":"https://x","sha256":"{}"}}}}}}"#,
                    digest()
                )
                .as_bytes()
            )
            .is_err()
        );
    }

    #[test]
    fn a_non_http_url_is_refused() {
        let body = format!(
            r#"{{"version":"1.0.0","artifacts":{{"t":{{"url":"file:///etc/passwd","sha256":"{}"}}}}}}"#,
            digest()
        );
        assert!(ReleaseManifest::parse(body.as_bytes()).is_err());
    }

    #[test]
    fn digests_must_be_exactly_64_hex_characters() {
        assert!(is_sha256_hex(&"0".repeat(64)));
        assert!(is_sha256_hex(&"aB".repeat(32)));
        assert!(!is_sha256_hex(&"0".repeat(63)));
        assert!(!is_sha256_hex(&"0".repeat(65)));
        assert!(!is_sha256_hex(&"g".repeat(64)));
    }

    #[test]
    fn the_host_triple_resolves_on_supported_platforms() {
        let triple = host_target_triple().expect("supported test platform");
        assert!(triple.contains(std::env::consts::ARCH));
    }
}
