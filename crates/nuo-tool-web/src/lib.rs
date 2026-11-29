//! Web intelligence, search federation, HTTP retrieval, reader and SSRF-safe scraper domain for Nuo.

// Unit tests assert by panicking: a failed `unwrap`/`expect`/`panic!` *is* the
// test result. `cfg_attr(test, ..)` scopes that exemption to the test build only,
// so the shipped graph stays under the workspace `deny` for these lints.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod client;
pub mod html;
pub mod http;
pub mod reader;
pub mod reader_tool;
mod readiness;
mod rest;
pub mod search;
pub mod search_tool;
pub mod snapshot;
pub mod ssrf;

#[cfg(test)]
mod tests;

pub use html::{extract_html_title, html_to_text};
pub use reader_tool::{WEB_READER_MAX_TOKENS, WebReaderTool};
pub use search_tool::WebSearchTool;
pub use snapshot::{WebPageSnapshot, WebSnapshotResult};
pub use ssrf::{assert_public_url, extract_host, is_fake_ip, is_public_ip};

/// The largest per-request budget a hand-edited `agent.toml` can ask for.
///
/// The settings panel clamps to this value; the clamp lives here as well so a
/// hand-edited file cannot pin a connection for an hour, and so the tool budget
/// below and the transport budget ([`http`]) cannot disagree about the bound.
pub const MAX_REQUEST_TIMEOUT_SECS: u64 = 120;

/// The per-request budget derived from `[web] timeout_secs`.
///
/// `timeout_secs` is user input from a hand-editable file, so both the transport
/// and the tool deadline derive from this one clamp instead of restating it.
pub fn request_timeout(config: &nuo_protocol::WebConfig) -> std::time::Duration {
    std::time::Duration::from_secs(config.timeout_secs.clamp(1, MAX_REQUEST_TIMEOUT_SECS))
}

/// Ceiling for one web tool call, in seconds.
///
/// The `[web] timeout_secs` setting bounds one *vendor request* (connect, head,
/// and body, ADR-0224). The tool dispatcher enforces its own wall-clock budget
/// around the whole call, and those are different scopes: a backend that retries
/// once, or a reader that paginates, can legitimately spend more than one
/// request. A dispatcher deadline equal to the request budget would kill a
/// healthy retry and report "timed out" for work the transport was still allowed
/// to do, so the tool budget is the request budget plus a fixed grace. This is
/// latency policy, not a per-vendor fact, so it lives in one place rather than
/// in each tool.
pub fn tool_timeout(config: &nuo_protocol::WebConfig) -> std::time::Duration {
    const GRACE_SECS: u64 = 30;
    request_timeout(config) + std::time::Duration::from_secs(GRACE_SECS)
}

#[cfg(test)]
mod timeout_tests {
    use super::*;

    /// `timeout_secs` is hand-editable; the panel clamps it but a file need not
    /// be disciplined. Both budgets derive from one clamp, and the tool budget
    /// is always strictly larger than the transport budget so a retry can
    /// finish instead of being reported as a timeout.
    #[test]
    fn both_budgets_derive_from_one_bounded_clamp() {
        for (configured, request) in [(0, 1), (1, 1), (20, 20), (120, 120), (9_999, 120)] {
            let config = nuo_protocol::WebConfig {
                timeout_secs: configured,
                ..nuo_protocol::WebConfig::default()
            };
            assert_eq!(
                request_timeout(&config),
                std::time::Duration::from_secs(request),
                "timeout_secs = {configured}"
            );
            assert_eq!(
                tool_timeout(&config),
                std::time::Duration::from_secs(request + 30),
                "the tool budget keeps a fixed grace over the request budget"
            );
        }
    }
}

nuo_protocol::register_tool!(WebReaderFactory => |ctx| {
    ctx.get::<nuo_protocol::SharedWebConfig>()
        .cloned()
        .map(WebReaderTool::with_shared_config)
        .unwrap_or_else(|| {
            WebReaderTool::with_config(
                ctx.get::<nuo_protocol::WebRuntimeConfig>()
                    .cloned()
                    .unwrap_or_default(),
            )
        })
});

nuo_protocol::register_tool!(WebSearchFactory => |ctx| {
    ctx.get::<nuo_protocol::SharedWebConfig>()
        .cloned()
        .map(WebSearchTool::with_shared_config)
        .unwrap_or_else(|| {
            WebSearchTool::with_config(
                ctx.get::<nuo_protocol::WebRuntimeConfig>()
                    .cloned()
                    .unwrap_or_default(),
            )
        })
});
