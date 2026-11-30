//! Protocol and product version negotiation, compatibility checks, and mismatch diagnostics.

use crate::PROTOCOL_VERSION;
use crate::discovery::Discovery;

/// Stable machine-readable error codes.
pub const ERR_PROTOCOL_MISMATCH: &str = "protocol_mismatch";
pub const ERR_VERSION_MISMATCH: &str = "version_mismatch";
/// The attach target no longer exists: no hosted session holds the id and no
/// durable binding records it. This is a *recoverable, expected* outcome — a
/// client tab can outlive the session behind it (an empty never-persisted
/// session is reclaimed by the idle reaper, ADR-0018), so the frontend must
/// retire the stale tab instead of aborting.
pub const ERR_SESSION_GONE: &str = "session_gone";
/// The attach target exists durably but could not be assembled (bootstrap,
/// manifest, or provider failure). The session is *not* gone — retrying may
/// work, and the client should surface the failure without discarding the tab.
pub const ERR_SESSION_UNRESUMABLE: &str = "session_unresumable";
/// The server is still completing local initialization (`ServerPhase::Initializing`)
/// and is not yet admitting thread subscriptions (ADR-0260 `[INV-SRVPHASE-03]`).
pub const ERR_SERVER_NOT_READY: &str = "server_not_ready";
/// The server is gracefully draining (`ServerPhase::Draining`) and refuses new
/// thread subscriptions (ADR-0260 `[INV-SRVPHASE-03]`).
pub const ERR_SERVER_DRAINING: &str = "server_draining";
/// The server entered a fatal failure state (`ServerPhase::Failed`) and cannot
/// serve requests (ADR-0260 `[INV-SRVPHASE-03]`).
pub const ERR_SERVER_FAILED: &str = "server_failed";

/// Check whether the peer's declared wire protocol number matches [`PROTOCOL_VERSION`].
pub const fn protocol_accepts(client: u32) -> bool {
    client == PROTOCOL_VERSION
}

/// Directional relation between client version and server version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VersionRelation {
    Equal,
    ClientNewer,
    ClientOlder,
    Unknown,
}

/// Compare client and server version strings using SemVer.
fn compare_versions(client: &str, server: &str) -> VersionRelation {
    if client == server {
        return VersionRelation::Equal;
    }
    match (
        semver::Version::parse(client),
        semver::Version::parse(server),
    ) {
        (Ok(c), Ok(d)) => {
            if c > d {
                VersionRelation::ClientNewer
            } else if c < d {
                VersionRelation::ClientOlder
            } else {
                VersionRelation::Equal
            }
        }
        _ => VersionRelation::Unknown,
    }
}

/// The actionable error for a discovered-but-incompatible server,
/// preferring the wire-protocol explanation when the record declares a
/// protocol number outside this client's window, then the
/// dev-drift explanation (same version, replaced binary), and falling
/// back to the product-version message for legacy records.
///
/// `server_image_is_current` is supplied by the client because deciding it
/// requires reading the executable image (ADR-0021), which belongs to the
/// host layer rather than this zero-I/O contract crate.
pub fn incompatibility_error(info: &Discovery, server_image_is_current: bool) -> String {
    if info.protocol.is_some_and(|p| !protocol_accepts(p)) {
        protocol_mismatch(info)
    } else if info.version.as_deref() == Some(env!("CARGO_PKG_VERSION")) && !server_image_is_current
    {
        format!(
            "client/server binary mismatch: running server (pid {}, version {}) executable differs from the installed nuo core image (rebuilt binary). \
             Stop it with `nuo server stop` and rerun — the server restarts on demand.",
            info.pid,
            env!("CARGO_PKG_VERSION")
        )
    } else {
        version_mismatch(info)
    }
}

/// The actionable version-skew error, naming both builds
/// and the directional fix (server behind -> stop/restart server; client behind -> update client).
pub fn version_mismatch(info: &Discovery) -> String {
    let client_ver = env!("CARGO_PKG_VERSION");
    let Some(server_ver) = info.version.as_deref() else {
        return format!(
            "client/server version mismatch: this client is {client_ver} but the running server (pid {}) is unknown (older than 0.24). \
             Stop it with `nuo server stop` and rerun — the server restarts on demand at the new version.",
            info.pid
        );
    };

    match compare_versions(client_ver, server_ver) {
        VersionRelation::ClientNewer => format!(
            "client/server version mismatch: running server (pid {}, version {server_ver}) is older than this client ({client_ver}). \
             Stop it with `nuo server stop` and rerun — the server restarts on demand at the new version.",
            info.pid
        ),
        VersionRelation::ClientOlder => format!(
            "client/server version mismatch: this client ({client_ver}) is older than the running server (pid {}, version {server_ver}). \
             Please update your nuo client to {server_ver} or newer.",
            info.pid
        ),
        VersionRelation::Equal => format!(
            "client/server version mismatch: client {client_ver} vs server {server_ver}. \
             Stop the server and let it restart on demand: `nuo server stop`, then rerun \
             this command (or `nuo server start` to bring it up explicitly)."
        ),
        VersionRelation::Unknown => format!(
            "client/server version mismatch: client {client_ver} vs server {server_ver}. \
             Stop the server and let it restart on demand: `nuo server stop`, then rerun \
             this command (or `nuo server start` to bring it up explicitly)."
        ),
    }
}

/// The actionable protocol-mismatch error.
pub fn protocol_mismatch(info: &Discovery) -> String {
    let client_proto = PROTOCOL_VERSION;
    let Some(server_proto) = info.protocol else {
        return format!(
            "protocol mismatch: this client speaks protocol {client_proto} but the running server (pid {}) declares no protocol. \
             Stop it with `nuo server stop` and rerun — the server restarts on demand.",
            info.pid
        );
    };

    if server_proto < client_proto {
        format!(
            "protocol mismatch: running server (pid {}, protocol {server_proto}) is older than this client (protocol {client_proto}). \
             Stop it with `nuo server stop` and rerun — the server restarts on demand.",
            info.pid
        )
    } else {
        format!(
            "protocol mismatch: this client (protocol {client_proto}) is older than the running server (pid {}, protocol {server_proto}). \
             Please update your nuo client to match.",
            info.pid
        )
    }
}

/// Check if a running server is compatible with this client.
///
/// `server_image_is_current` is the client's ADR-0021 verdict: the running
/// server's executable must still be the image this client would spawn. The
/// caller computes it from the discovery record and the installed binary; this
/// crate only combines that verdict with the protocol/version signals.
///
/// Retained as the narrow boolean view over [`compatibility`] for the call
/// sites that only need "may this client talk to this server at all". A
/// `SoftDrift` server **is** connectable (ADR-0283 `[INV-HANDOFF-01]`), so
/// this is `true` for both `Current` and `SoftDrift`.
pub fn versions_compatible(info: &Discovery, server_image_is_current: bool) -> bool {
    compatibility(info, server_image_is_current).is_connectable()
}

/// Why a connectable server is not running the installed image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriftReason {
    /// Same product version, different executable content: a local rebuild
    /// replaced the binary under a live server (ADR-0021 dev loop).
    RebuiltImage,
    /// Different product version inside one wire-protocol window: an upgrade
    /// installed a new binary but the running server has not retired yet.
    VersionSkew,
}

/// The three-valued verdict on a discovered server (ADR-0283).
///
/// Collapsing wire incompatibility and image drift into one boolean is what
/// made every upgrade an outage: a client that speaks the same frames as a
/// busy server has no reason to refuse it merely because the server's
/// executable is one build older. Only a genuine protocol break is fatal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerCompatibility {
    /// Wire protocol matches and the running image is the installed one.
    Current,
    /// Wire protocol matches (frames are fully interoperable) but the running
    /// server is not the installed image. Connectable; the shell surfaces a
    /// non-intrusive "update ready" affordance instead of refusing.
    SoftDrift { reason: DriftReason },
    /// Wire protocol is outside this client's accepted window; frames cannot be
    /// exchanged safely.
    ProtocolIncompatible { server_protocol: Option<u32> },
}

impl ServerCompatibility {
    /// Whether a client may attach at all. Both `Current` and `SoftDrift` may.
    pub fn is_connectable(&self) -> bool {
        !matches!(self, Self::ProtocolIncompatible { .. })
    }

    /// The drift detail, when the server is connectable but stale.
    pub fn drift(&self) -> Option<DriftReason> {
        match self {
            Self::SoftDrift { reason } => Some(*reason),
            _ => None,
        }
    }
}

/// Decide the full three-valued compatibility verdict for a discovered server.
///
/// Precedence is fixed: a wire-protocol break is fatal regardless of image
/// state, because a matching image cannot make incompatible frames decodable.
/// Everything else is connectable; image drift is *reported*, never fatal.
pub fn compatibility(info: &Discovery, server_image_is_current: bool) -> ServerCompatibility {
    if let Some(protocol) = info.protocol {
        if !protocol_accepts(protocol) {
            return ServerCompatibility::ProtocolIncompatible {
                server_protocol: Some(protocol),
            };
        }
        if !server_image_is_current {
            return ServerCompatibility::SoftDrift {
                reason: drift_reason(info.version.as_deref()),
            };
        }
        return ServerCompatibility::Current;
    }

    // A pre-protocol record offers only its product version. Equality is the
    // one claim that can be checked, and a replaced image invalidates even
    // that: the process is not the file this client would spawn.
    if !server_image_is_current || info.version.as_deref() != Some(env!("CARGO_PKG_VERSION")) {
        return ServerCompatibility::SoftDrift {
            reason: drift_reason(info.version.as_deref()),
        };
    }
    ServerCompatibility::Current
}

/// Classify an image mismatch by product version: equal versions mean a
/// rebuild replaced the binary; different versions mean an upgrade is pending
/// retirement of the running server.
fn drift_reason(server_version: Option<&str>) -> DriftReason {
    if server_version == Some(env!("CARGO_PKG_VERSION")) {
        DriftReason::RebuiltImage
    } else {
        DriftReason::VersionSkew
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compare_versions() {
        assert_eq!(compare_versions("0.25.0", "0.25.0"), VersionRelation::Equal);
        assert_eq!(
            compare_versions("0.26.0", "0.25.0"),
            VersionRelation::ClientNewer
        );
        assert_eq!(
            compare_versions("0.24.0", "0.25.0"),
            VersionRelation::ClientOlder
        );
        assert_eq!(
            compare_versions("1.0.0", "0.25.0"),
            VersionRelation::ClientNewer
        );
        assert_eq!(
            compare_versions("not-a-semver", "0.25.0"),
            VersionRelation::Unknown
        );
    }

    /// ADR-0283: three-valued compatibility — protocol breaks are fatal, image
    /// drift is connectable and merely reported.
    ///
    /// ADR-0136's lesson survives intact: the protocol window alone cannot
    /// certify that a server emits frames this client can model. The difference
    /// is that a drifted image is now *reported* (`SoftDrift`) and repaired by
    /// retirement, not turned into a connection outage.
    #[test]
    fn compatibility_separates_protocol_breaks_from_image_drift() {
        let me = env!("CARGO_PKG_VERSION");

        // A replaced/rebuilding binary with a matching protocol is connectable
        // and classifies as a rebuild (same product version, different bytes).
        assert_eq!(
            compatibility(
                &record(Some(PROTOCOL_VERSION), Some(me)),
                false,
            ),
            ServerCompatibility::SoftDrift {
                reason: DriftReason::RebuiltImage
            }
        );
        // Same image, same protocol: current.
        assert_eq!(
            compatibility(&record(Some(PROTOCOL_VERSION), Some(me)), true),
            ServerCompatibility::Current
        );
        // Newer/older product behind a matching protocol is an upgrade skew.
        assert_eq!(
            compatibility(
                &record(Some(PROTOCOL_VERSION), Some("0.0.1-much-older")),
                false,
            ),
            ServerCompatibility::SoftDrift {
                reason: DriftReason::VersionSkew
            }
        );
        // Outside the window is fatal on the number alone, whatever the image.
        assert_eq!(
            compatibility(&record(Some(PROTOCOL_VERSION + 1), Some(me)), true),
            ServerCompatibility::ProtocolIncompatible {
                server_protocol: Some(PROTOCOL_VERSION + 1)
            }
        );
        assert_eq!(
            compatibility(&record(Some(0), Some("0.0.1")), true),
            ServerCompatibility::ProtocolIncompatible {
                server_protocol: Some(0)
            }
        );
        // A pre-protocol record offers only its product version.
        assert_eq!(
            compatibility(&record(None, Some(me)), true),
            ServerCompatibility::Current
        );
        assert_eq!(
            compatibility(&record(None, Some("0.0.0")), true),
            ServerCompatibility::SoftDrift {
                reason: DriftReason::VersionSkew
            }
        );
        assert_eq!(
            compatibility(&record(None, None), true),
            ServerCompatibility::SoftDrift {
                reason: DriftReason::VersionSkew
            }
        );
        // Zero evidence of drift with no product version is not a claim of
        // "current": absent evidence never becomes a refusal either, so the
        // pre-protocol pair with a current image and equal version passes.
        assert!(compatibility(&record(None, Some(me)), true).is_connectable());
        // Drift never blocks an attach; only a protocol break does.
        assert!(ServerCompatibility::SoftDrift {
            reason: DriftReason::RebuiltImage
        }
        .is_connectable());
        assert!(
            !ServerCompatibility::ProtocolIncompatible {
                server_protocol: Some(0)
            }
            .is_connectable()
        );
    }

    /// A discovery record carrying only the fields this decision reads.
    fn record(protocol: Option<u32>, version: Option<&str>) -> Discovery {
        Discovery {
            protocol,
            version: version.map(str::to_string),
            ..Discovery::default()
        }
    }

    #[test]
    fn test_version_mismatch_messages() {
        let server_older = Discovery {
            pid: 1234,
            process_birth_token: None,
            port: 9800,
            token: None,
            project_root: String::new(),
            started_at: 0,
            uds_path: None,
            local_endpoint: None,
            version: Some("0.0.0".to_string()),
            grace_secs: None,
            protocol: None,
            image_digest: None,
            image_len: None,
        };
        let msg = version_mismatch(&server_older);
        assert!(msg.contains("is older than this client"));
        assert!(msg.contains("nuo server stop"));

        let server_newer = Discovery {
            pid: 1234,
            process_birth_token: None,
            port: 9800,
            token: None,
            project_root: String::new(),
            started_at: 0,
            uds_path: None,
            local_endpoint: None,
            version: Some("99.0.0".to_string()),
            grace_secs: None,
            protocol: None,
            image_digest: None,
            image_len: None,
        };
        let msg = version_mismatch(&server_newer);
        assert!(msg.contains("older than the running server"));
        assert!(msg.contains("update your nuo client"));

        let server_none = Discovery {
            pid: 1234,
            version: None,
            process_birth_token: None,
            port: 9800,
            token: None,
            project_root: String::new(),
            started_at: 0,
            uds_path: None,
            local_endpoint: None,
            grace_secs: None,
            protocol: None,
            image_digest: None,
            image_len: None,
        };
        let msg = version_mismatch(&server_none);
        assert!(msg.contains("unknown (older than 0.24)"));
        assert!(msg.contains("nuo server stop"));
    }

    #[test]
    fn incompatibility_error_prefers_protocol_then_image_drift() {
        let record = |protocol: Option<u32>, version: Option<&str>| Discovery {
            pid: 1234,
            protocol,
            version: version.map(str::to_string),
            ..Discovery::default()
        };
        let same = record(Some(PROTOCOL_VERSION), Some(env!("CARGO_PKG_VERSION")));

        // Same version, stale image: the dev-drift message wins.
        assert!(incompatibility_error(&same, false).contains("binary mismatch"));
        // Same version, current image: no drift claim.
        assert!(!incompatibility_error(&same, true).contains("binary mismatch"));

        // An out-of-window protocol is reported as skew even with a stale image.
        let skew = record(Some(PROTOCOL_VERSION + 1), Some(env!("CARGO_PKG_VERSION")));
        assert!(incompatibility_error(&skew, false).contains("protocol mismatch"));
    }
}
