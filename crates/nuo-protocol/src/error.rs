//! Typed failures crossing provider, tool, and harness boundaries.
//!
//! The vocabulary is protocol-owned so lightweight layers (persistence, UI,
//! guardrails) can name a provider failure without compiling the transport
//! stack. The netune-backed diagnostic is mirrored as pure data: the numeric
//! code is converted to its stable symbol at the transport boundary, so
//! `nuo-protocol` never links `netune-trace`.

use serde::{Deserialize, Serialize};

/// A source-compatible mirror of the transport's retry verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetryVerdict {
    /// A fresh attempt may succeed.
    Retryable,
    /// The same attempt would fail the same way.
    #[default]
    Terminal,
    /// Safe only under a caller's replay policy.
    Conditional,
}

/// Pure failure evidence attached to an outbound transport error.
///
/// `code` is the stable netune symbol (`NET-E-TCP-FAILED`), captured at the
/// boundary where the real diagnostic exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransportDiagnostic {
    /// The stable netune code symbol.
    #[serde(deserialize_with = "deserialize_code")]
    pub code: String,
    /// Where in the transport the failure was raised (snake-case phase name).
    pub phase: String,
    /// Whether another attempt may succeed.
    #[serde(default)]
    pub retry: RetryVerdict,
    /// The bounded, producer-supplied account of the failure.
    pub message: String,
    /// The correlation id shared with the full trace, when one was captured.
    #[serde(default)]
    pub trace_id: String,
    /// Events evicted from the trace before the failure.
    #[serde(default)]
    pub dropped_events: u32,
    /// Diagnostics evicted from the side table before the failure.
    #[serde(default)]
    pub dropped_diagnostics: u32,
}

impl TransportDiagnostic {
    /// The stable, greppable code (`NET-E-TCP-FAILED`).
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The transport phase that produced the failure.
    pub fn phase(&self) -> &str {
        &self.phase
    }

    /// The producer's bounded account.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The trace id that joins this error to the full attempt trace.
    pub fn trace_id(&self) -> &str {
        &self.trace_id
    }

    /// Whether the producer judged a fresh attempt safe.
    pub fn is_retryable(&self) -> bool {
        matches!(self.retry, RetryVerdict::Retryable)
    }
}

/// Accept both the current symbol form and the numeric form written by older
/// persisted errors.
fn deserialize_code<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Number(u64),
        Text(String),
    }
    Ok(match Raw::deserialize(deserializer)? {
        Raw::Number(number) => number.to_string(),
        Raw::Text(text) => text,
    })
}
/// Stable classification of a provider failure.
///
/// This enum is transport-independent so provider adapters can expose HTTP,
/// local-model, and future out-of-process failures through the same contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum ProviderErrorKind {
    Transport,
    /// Host or network reachability failure (DNS lookup failure or OS routing
    /// unreachability). Remains retryable, but bounded by the short offline
    /// fast-fail budget rather than the 30-attempt transient budget (ADR-0224).
    Unreachable,
    Timeout,
    RateLimited,
    QuotaExhausted,
    Authentication,
    InvalidRequest,
    ContextOverflow,
    /// The request was refused because its **serialized body** exceeded the
    /// edge's byte limit (`413`, `request_too_large`).
    ///
    /// Deliberately distinct from [`Self::ContextOverflow`]: that is a
    /// token-window verdict answered by folding history, while this is a
    /// transport-byte verdict answered by removing attachments from the
    /// projection. Conflating them sent a 55 MB image payload down the
    /// vision-capability probe, which withheld every image and then reported
    /// the refusal as unrelated to images.
    PayloadTooLarge,
    Upstream,
    Decode,
    Protocol,
    Unavailable,
    Other,
}

/// Whether and when a provider request may be attempted again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum RetryDisposition {
    #[default]
    Never,
    Retry {
        retry_after_ms: Option<u64>,
    },
}

/// Declarative retry-sensitivity profile for a provider surface.
///
/// The retry *algorithm* (exponential backoff, jitter, `Retry-After` honoring,
/// pool flushing, and per-error-kind budgeting) is universal and owned by the
/// engine. Providers declare only *which sensitivity tier* their surface
/// belongs to so anti-abuse-sensitive consumer OAuth channels do not hammer
/// rate limits like an enterprise API-key endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetryProfile {
    /// Standard direct API-key provider (OpenAI, Anthropic, Google AI Studio,
    /// DeepSeek, xAI, Kimi, GLM, Qianwen, user-declared custom endpoints).
    #[default]
    Standard,
    /// Anti-abuse-sensitive consumer OAuth or strict rolling-window
    /// subscription surface (Antigravity, ChatGPT Plan, GitHub Copilot, Qoder,
    /// CodeBuddy, OpenCode Go). Strictly limits `429 RateLimited` retries and
    /// enforces a higher minimum backoff floor to avoid account risk control.
    Conservative,
    /// Multi-provider aggregation gateway / relay (OpenRouter, CommandCode
    /// Goat, OpenCode Zen, OpenDesign Go). Upstream 5xx failovers are slightly
    /// more frequent while `429 RateLimited` remains tightly bounded.
    Relay,
}

/// A machine-readable provider failure with a user-facing message.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProviderError {
    provider: String,
    kind: ProviderErrorKind,
    status: Option<u16>,
    retry: RetryDisposition,
    message: String,
    /// The netune failure evidence, when this error crossed the transport
    /// boundary. Optional so old persisted errors decode unchanged; boxed so
    /// the common error path stays small.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    diagnostic: Option<Box<crate::error::TransportDiagnostic>>,
}

impl ProviderError {
    pub fn new(
        provider: impl Into<String>,
        kind: ProviderErrorKind,
        message: impl Into<String>,
    ) -> Self {
        Self {
            provider: provider.into(),
            kind,
            status: None,
            retry: RetryDisposition::Never,
            message: message.into(),
            diagnostic: None,
        }
    }

    pub fn retryable(mut self, retry_after_ms: Option<u64>) -> Self {
        self.retry = RetryDisposition::Retry { retry_after_ms };
        self
    }

    pub fn non_retryable(mut self) -> Self {
        self.retry = RetryDisposition::Never;
        self
    }

    pub fn with_kind(mut self, kind: ProviderErrorKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn quota_exhausted(provider: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(provider, ProviderErrorKind::QuotaExhausted, message)
    }

    pub fn authentication(provider: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(provider, ProviderErrorKind::Authentication, message)
    }

    pub fn invalid_request(provider: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(provider, ProviderErrorKind::InvalidRequest, message)
    }

    pub fn protocol(provider: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(provider, ProviderErrorKind::Protocol, message)
    }

    pub fn context_overflow(provider: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(provider, ProviderErrorKind::ContextOverflow, message)
    }

    pub fn with_status(mut self, status: u16) -> Self {
        self.status = Some(status);
        self
    }

    pub fn map_message(mut self, f: impl FnOnce(String) -> String) -> Self {
        self.message = f(self.message);
        self
    }

    pub fn with_retry_after_if_absent(mut self, retry_after_ms: Option<u64>) -> Self {
        if let RetryDisposition::Retry {
            retry_after_ms: ref mut existing,
        } = self.retry
            && existing.is_none()
        {
            *existing = retry_after_ms;
        }
        self
    }

    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub const fn kind(&self) -> ProviderErrorKind {
        self.kind
    }

    pub const fn status(&self) -> Option<u16> {
        self.status
    }

    pub const fn retry_disposition(&self) -> RetryDisposition {
        self.retry
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    /// Attach the netune diagnosis that produced this failure.
    pub fn with_diagnostic(mut self, diagnostic: crate::error::TransportDiagnostic) -> Self {
        self.diagnostic = Some(Box::new(diagnostic));
        self
    }

    /// The netune diagnosis carried by this failure, when one was recorded.
    ///
    /// `kind()` stays Nuo's provider-level classification; the diagnostic's
    /// `code()` is netune's stable transport-level contract. A caller that
    /// needs to explain *where* the request stopped reads the latter.
    pub fn diagnostic(&self) -> Option<&crate::error::TransportDiagnostic> {
        self.diagnostic.as_deref()
    }

    pub const fn is_context_overflow(&self) -> bool {
        matches!(self.kind, ProviderErrorKind::ContextOverflow)
    }

    /// Whether this failure says the request was **too large to deliver**.
    ///
    /// The remedy is not compaction and not the image-capability probe: the
    /// request must lose bytes, which on an attachment-heavy session means
    /// offloading the oldest media from the projection. The status is accepted
    /// as evidence too, so a route that answers `413` without a recognizable
    /// code is still classified by what the number means.
    pub const fn is_payload_too_large(&self) -> bool {
        matches!(self.kind, ProviderErrorKind::PayloadTooLarge) || matches!(self.status, Some(413))
    }

    /// Whether this failure indicates local/routing network unreachability
    /// (DNS failure or OS no-route/network-down) rather than a remote peer
    /// fault (ADR-0224).
    pub const fn is_unreachable(&self) -> bool {
        matches!(self.kind, ProviderErrorKind::Unreachable)
    }

    /// Whether this failure is a **deterministic refusal of the request we just
    /// sent** — the only kind of failure from which the image-cause probe can
    /// draw a valid inference.
    ///
    /// The probe reasons: *re-send the same request with the attachments
    /// withheld; if that succeeds, the attachments were the cause.* That
    /// inference is only sound when **re-sending the identical bytes would have
    /// failed identically**. Two properties are therefore required, and the
    /// status codes below are chosen to satisfy both:
    ///
    /// 1. **Deterministic.** A transient failure breaks the inference outright,
    ///    because a re-send tends to succeed *regardless of what changed* — so
    ///    "succeeded after stripping" would be evidence of nothing, while the
    ///    harness would latch it as proof that the route rejects images. That is
    ///    why `408`, `429`, `5xx`, and transport/timeout failures are excluded
    ///    even though they are common. (They are also already retried with
    ///    backoff by the transport layer; the probe would race that recovery.)
    /// 2. **Caused by the payload.** An endpoint, method, or conflict failure is
    ///    deterministic but says nothing about the body, so probing it wastes a
    ///    round trip before the real error surfaces — which is why `404`, `405`,
    ///    `409`, and `410` are excluded despite arriving as
    ///    [`ProviderErrorKind::InvalidRequest`].
    ///
    /// What remains is the "this payload is unacceptable" family: `400` and
    /// `422` (validation) and `415` (unsupported media type, the canonical image
    /// rejection).
    ///
    /// [`ProviderErrorKind::ContextOverflow`] is excluded on purpose: a
    /// too-long prompt has its own recovery (compaction), and letting it also
    /// arm the probe would withhold images to fix a problem that is not about
    /// them. [`ProviderErrorKind::PayloadTooLarge`] is excluded for the same
    /// reason on the byte axis: `413` means the **request body** was too big,
    /// and its own recovery ([`Self::is_payload_too_large`]) removes the oldest
    /// attachments proportionally. Arming the capability probe there withheld
    /// *every* image and then latched nothing, because the retry succeeded but
    /// the next turn re-sent the same 55 MB body — the refusal surfaced as if
    /// images had been ruled out, and the session repeated it.
    ///
    /// An in-band refusal (HTTP 2xx carrying an `error` object) has no status to
    /// read, so the kinds only a request-shape refusal produces are accepted
    /// there. This is the *only* classification the image recovery consults, and
    /// it reads none of the vendor's prose.
    pub const fn is_request_refusal(&self) -> bool {
        if matches!(
            self.kind,
            ProviderErrorKind::ContextOverflow | ProviderErrorKind::PayloadTooLarge
        ) {
            return false;
        }
        match self.status {
            Some(status) => matches!(status, 400 | 415 | 422),
            None => matches!(
                self.kind,
                ProviderErrorKind::InvalidRequest
                    | ProviderErrorKind::Protocol
                    | ProviderErrorKind::Other
            ),
        }
    }

    // Deliberately absent: any predicate that decides "was this refusal about
    // images?" from the vendor's *text* — an `is_image_rejection` reading
    // `error.message`, a marker list, an upstream code table. Every vendor
    // formats its error envelope differently and its prose drifts, so such a
    // predicate is a permanent maintenance liability whose failure modes are
    // both bad: a false negative re-bricks a session, a false positive withholds
    // a capability that works. The harness answers the question from an
    // **outcome differential** instead — retry the identical turn with the
    // attachments withheld and observe whether the refusal goes away
    // — which needs to understand no vendor format at all. The only
    // classification kept here is [`Self::is_request_refusal`], which derives
    // from the HTTP status the transport already mapped and reads none of the
    // vendor's prose.
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)?;
        // The code is the stable, greppable part of the failure; the message is
        // review context. Surface it so a transcript or log names the netune
        // phase without requiring the reader to parse the prose.
        if let Some(diagnostic) = &self.diagnostic {
            write!(f, " [{}]", diagnostic.code())?;
        }
        Ok(())
    }
}

impl std::error::Error for ProviderError {}

/// A typed harness error.
///
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HarnessError {
    Provider(ProviderError),
    /// The active round was cancelled by the user.
    Interrupted,
    /// Any other terminal failure; the message is user-facing.
    Other(String),
}

impl std::fmt::Display for HarnessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Provider(error) => error.fmt(f),
            Self::Other(message) => f.write_str(message),
            Self::Interrupted => write!(f, "Interrupted"),
        }
    }
}

impl std::error::Error for HarnessError {}

impl From<String> for HarnessError {
    fn from(error: String) -> Self {
        Self::Other(error)
    }
}

impl From<ProviderError> for HarnessError {
    fn from(error: ProviderError) -> Self {
        Self::Provider(error)
    }
}

#[cfg(test)]
mod request_refusal_tests {
    use super::*;

    /// A status-mapped failure, the shape the transport produces.
    fn http(status: u16, kind: ProviderErrorKind) -> ProviderError {
        ProviderError::new("mock", kind, "message").with_status(status)
    }

    #[test]
    fn payload_rejections_may_arm_the_image_probe() {
        // The "this payload is unacceptable" family: deterministic AND
        // body-caused, so the probe's inference is sound. `413` is *not* in this
        // family any more: it is a byte verdict with its own proportional
        // recovery, and probing it withheld every attachment.
        for status in [400, 415, 422] {
            assert!(
                http(status, ProviderErrorKind::InvalidRequest).is_request_refusal(),
                "{status} must be probeable"
            );
        }
    }

    #[test]
    fn a_body_too_large_refusal_belongs_to_payload_relief() {
        // `413` says the request exceeded the edge's byte cap. The remedy is to
        // remove the oldest attachments from the projection — not to conclude
        // the route cannot see images, and not to fold the transcript.
        for kind in [
            ProviderErrorKind::PayloadTooLarge,
            ProviderErrorKind::InvalidRequest,
        ] {
            let error = http(413, kind);
            assert!(
                !error.is_request_refusal(),
                "413 must not arm the vision-capability probe"
            );
            assert!(
                error.is_payload_too_large(),
                "413 is payload pressure whatever the parsed code says"
            );
        }
        assert!(
            ProviderError::new("mock", ProviderErrorKind::PayloadTooLarge, "body too large")
                .is_payload_too_large(),
            "a status-less payload verdict is still payload pressure"
        );
        assert!(
            !ProviderError::new("mock", ProviderErrorKind::ContextOverflow, "too long")
                .is_payload_too_large(),
            "a token overflow is compaction's, not payload relief's"
        );
    }

    #[test]
    fn transient_failures_are_never_probed_because_the_inference_would_be_invalid() {
        // THE decisive exclusion. These are not merely uninformative: a re-send
        // tends to succeed regardless of what changed, so "succeeded after
        // stripping the images" would prove nothing — yet the harness would latch
        // it as evidence that the route rejects images, permanently disabling a
        // working capability for the session.
        for (status, kind) in [
            (500, ProviderErrorKind::Upstream),
            (502, ProviderErrorKind::Upstream),
            (503, ProviderErrorKind::Upstream),
            (504, ProviderErrorKind::Upstream),
            (429, ProviderErrorKind::RateLimited),
            (408, ProviderErrorKind::Timeout),
            (503, ProviderErrorKind::Unavailable),
        ] {
            assert!(
                !http(status, kind).is_request_refusal(),
                "{status} is transient and must not arm the probe"
            );
        }
    }

    #[test]
    fn endpoint_and_auth_failures_are_deterministic_but_not_about_the_payload() {
        // These WOULD be safe (they recur, so the probe self-disproves and
        // latches nothing) but useless: probing them makes the user wait an
        // extra round trip — e.g. before seeing "model not found" after a typo.
        // Note they arrive as `InvalidRequest`, so a kind-based test would have
        // swept them in.
        for status in [404, 405, 409, 410] {
            assert!(
                !http(status, ProviderErrorKind::InvalidRequest).is_request_refusal(),
                "{status} is not caused by the request body"
            );
        }
        for status in [401, 403] {
            assert!(
                !http(status, ProviderErrorKind::Authentication).is_request_refusal(),
                "{status} is an authorization failure"
            );
        }
    }

    #[test]
    fn context_overflow_is_left_to_its_own_recovery() {
        // A too-long prompt is recovered by compaction. Arming the image probe
        // here would withhold images to fix a problem that is not about them —
        // and it arrives as 400/413/422, i.e. inside the probeable range.
        for status in [400, 413, 422] {
            assert!(
                !http(status, ProviderErrorKind::ContextOverflow).is_request_refusal(),
                "{status} with an overflow payload belongs to compaction"
            );
        }
    }

    #[test]
    fn in_band_refusals_fall_back_to_their_kind() {
        // A vendor that reports a refusal inside a 2xx body leaves no status to
        // read, so the kinds only a request-shape refusal produces are accepted.
        for kind in [
            ProviderErrorKind::InvalidRequest,
            ProviderErrorKind::Protocol,
            ProviderErrorKind::Other,
        ] {
            assert!(
                ProviderError::new("mock", kind, "in-band").is_request_refusal(),
                "{kind:?} without a status is an in-band refusal"
            );
        }
        // ...while a statusless transient kind still is not.
        for kind in [
            ProviderErrorKind::Transport,
            ProviderErrorKind::Unreachable,
            ProviderErrorKind::Timeout,
            ProviderErrorKind::RateLimited,
            ProviderErrorKind::Authentication,
            ProviderErrorKind::ContextOverflow,
            ProviderErrorKind::Upstream,
            ProviderErrorKind::Decode,
            ProviderErrorKind::Unavailable,
        ] {
            assert!(
                !ProviderError::new("mock", kind, "in-band").is_request_refusal(),
                "{kind:?} must never arm the probe"
            );
        }
    }
}
