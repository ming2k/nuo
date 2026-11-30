//! `EntryKey`: which door the user walked through (ADR-0282).
//!
//! The key answers exactly one question — *which bench should a cold start
//! restore?* — and it answers it from the launch arguments plus the working
//! directory alone (`[INV-CONT-02]`). No server round-trip, no thread model, and
//! no workspace grant is consulted, because those describe what an agent may
//! *touch*, not where a user was *looking*.

use std::path::Path;

use nuo_protocol::MainAgentRole;

/// The launch context a client resolved, before bucketing.
///
/// The caller picks the variant; this module owns only the pure mapping to an
/// [`EntryKey`]. Keeping the decision at the call site is what lets the shell
/// report the required precedence (`Remote > unbound role > project`) in exactly
/// one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchContext<'a> {
    /// `--remote <endpoint>`: isolated by canonicalized endpoint, never by cwd.
    Remote(&'a str),
    /// `--role <id>` resolving to a workspace-free preset: portable across
    /// directories, so `nuo --role philosophist` from anywhere returns to the
    /// same bench.
    UnboundRole(&'a str),
    /// The default local launch: bucketed by the normalized project root.
    Project(&'a Path),
}

/// The bucket a client's viewport state belongs to (ADR-0282).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EntryKey {
    /// A remote server endpoint, bucketed by its canonical form.
    Remote { bucket: String },
    /// A workspace-free role, bucketed by its canonical id.
    Role { role: String },
    /// A local project root, bucketed by [`nuo_host::paths::project_bucket_name`].
    Project { bucket: String },
}

impl EntryKey {
    /// Derive the key for a launch context (`[INV-CONT-02]`).
    pub fn derive(context: LaunchContext<'_>) -> Self {
        match context {
            LaunchContext::Remote(endpoint) => Self::Remote {
                bucket: bucket_of(&normalize_endpoint(endpoint)),
            },
            LaunchContext::UnboundRole(role) => Self::Role {
                role: canonical_role(role),
            },
            LaunchContext::Project(dir) => Self::Project {
                bucket: nuo_host::paths::project_bucket_name(&nuo_host::paths::find_project_root(
                    dir,
                )),
            },
        }
    }

    /// The stable, filesystem-safe encoding used for the bench file name and the
    /// active-window lock name.
    ///
    /// Every variant is `"<kind>:<safe-token>"` so the on-disk layout is
    /// human-legible while remaining collision-free across kinds: a role named
    /// `project` can never be mistaken for a project bucket.
    pub fn encode(&self) -> String {
        match self {
            Self::Remote { bucket } => format!("remote:{bucket}"),
            Self::Role { role } => format!("role:{role}"),
            Self::Project { bucket } => format!("project:{bucket}"),
        }
    }

    /// Parse an encoded key. Used by tests and by anything reading a persisted
    /// handoff ticket, which must name the entry it belongs to.
    pub fn parse(encoded: &str) -> Option<Self> {
        let (kind, token) = encoded.split_once(':')?;
        if token.is_empty() {
            return None;
        }
        match kind {
            "remote" => Some(Self::Remote {
                bucket: token.to_string(),
            }),
            "role" => Some(Self::Role {
                role: token.to_string(),
            }),
            "project" => Some(Self::Project {
                bucket: token.to_string(),
            }),
            _ => None,
        }
    }

    /// Whether a role id names a workspace-free preset.
    ///
    /// The single source of that classification is the protocol's own role
    /// vocabulary: `philosophist` and `ops` are documented as workspace-free
    /// (ADR-0254), every other role is workspace-bound. A user-defined role is
    /// therefore workspace-bound by default — the conservative direction, since
    /// a project-scoped bench is never *wrong*, only narrower.
    pub fn is_unbound_role(role: &str) -> bool {
        matches!(
            MainAgentRole::parse(role),
            Some(MainAgentRole::Philosophist | MainAgentRole::Ops)
        )
    }
}

/// Canonicalize a role id through the protocol registry, preserving custom ids.
fn canonical_role(role: &str) -> String {
    match MainAgentRole::parse(role) {
        Some(known) => known.as_str().to_string(),
        None => role.trim().to_ascii_lowercase(),
    }
}

/// Normalize a remote endpoint so cosmetic differences do not split a bench.
fn normalize_endpoint(endpoint: &str) -> String {
    endpoint.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// A stable bucket for an arbitrary token.
fn bucket_of(token: &str) -> String {
    nuo_host::paths::bucket_name(token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn project_keys_collapse_subdirectories_onto_the_project_root() {
        let root = std::env::temp_dir().join("nuo-entry-key-tests").join("repo");
        let nested = root.join("crates").join("nuo").join("src");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(root.join("Cargo.toml"), "[workspace]\n").unwrap();

        let from_root = EntryKey::derive(LaunchContext::Project(&root));
        let from_nested = EntryKey::derive(LaunchContext::Project(&nested));
        assert_eq!(
            from_root, from_nested,
            "a subdirectory must collapse onto its project root, or the desk \
             fragments every time the user changes directory"
        );
        assert!(matches!(from_root, EntryKey::Project { .. }));
    }

    #[test]
    fn unbound_roles_are_directory_independent_and_canonicalized() {
        let here = EntryKey::derive(LaunchContext::UnboundRole("philosopher"));
        assert_eq!(
            here,
            EntryKey::Role {
                role: "philosophist".to_string()
            },
            "aliases must fold onto one canonical id so the same role is one desk"
        );

        // The classification is the protocol's, not a local list.
        assert!(EntryKey::is_unbound_role("ops"));
        assert!(EntryKey::is_unbound_role("sre"));
        assert!(EntryKey::is_unbound_role("philosopher"));
        // Workspace-bound roles keep a project bucket.
        assert!(!EntryKey::is_unbound_role("developer"));
        assert!(!EntryKey::is_unbound_role("code-reviewer"));
    }

    #[test]
    fn remote_keys_ignore_cosmetic_endpoint_differences() {
        let a = EntryKey::derive(LaunchContext::Remote("https://Example.COM:8443/"));
        let b = EntryKey::derive(LaunchContext::Remote("  https://example.com:8443 "));
        assert_eq!(a, b);
        assert!(matches!(a, EntryKey::Remote { .. }));
    }

    #[test]
    fn encoded_keys_round_trip_and_never_collide_across_kinds() {
        let keys = [
            EntryKey::Remote {
                bucket: "0123456789abcdef".into(),
            },
            EntryKey::Role {
                role: "ops".into(),
            },
            EntryKey::Project {
                bucket: "fedcba9876543210".into(),
            },
        ];
        for key in keys {
            assert_eq!(EntryKey::parse(&key.encode()).as_ref(), Some(&key));
        }

        // A role literally named `project` cannot be read as a project bucket.
        let role_named_project = EntryKey::Role {
            role: "project".into(),
        };
        assert_ne!(
            role_named_project.encode(),
            EntryKey::Project {
                bucket: "project".into()
            }
            .encode()
        );
        assert_eq!(
            EntryKey::parse(&role_named_project.encode()),
            Some(role_named_project)
        );

        assert_eq!(EntryKey::parse("nonsense:value"), None);
        assert_eq!(EntryKey::parse("project:"), None);
        assert_eq!(EntryKey::parse("project"), None);
    }

    #[test]
    fn project_bucket_is_stable_across_repeated_derivation() {
        let dir = PathBuf::from("/tmp/nuo-entry-stability");
        let once = EntryKey::derive(LaunchContext::Project(&dir));
        let twice = EntryKey::derive(LaunchContext::Project(&dir));
        assert_eq!(once, twice);
        // The bucket is a digest, never the path: state must not leak a cwd.
        let encoded = once.encode();
        assert!(!encoded.contains("nuo-entry-stability"));
    }
}
