//! Universal exponential-backoff, jitter, and per-error-class retry policy primitives.
//!
//! Leaf module (`[INV-HARNESS-04]`, ADR-0101): pure functions over protocol types
//! and numbers, so the principal round loop (`orchestration`), the subagent retry
//! loop (`cognition`), and the client relink loop (`nuo`) share one backoff and
//! budgeting definition without a layering cycle.

use nuo_protocol::{ProviderErrorKind, RetryProfile};

/// Maximum total attempts for consecutive local/routing network unreachability
/// (`ProviderErrorKind::Unreachable`) before fast-failing and parking a durable
/// `/retry` point (ADR-0224 `[INV-RESILIENCE-01]`).
///
/// Offline runs must not burn the transient upstream budget: 3 attempts absorb
/// a momentary Wi-Fi/VPN handoff (~3 s on immediate `ENETUNREACH`, ~23 s on a
/// blackhole) and then return control to the operator with a parked `RetryPoint`.
pub const UNREACHABLE_MAX_ATTEMPTS: usize = 3;

/// Maximum server-directed `Retry-After` wait we will sleep automatically on
/// `Standard` and `Relay` surfaces before fast-failing and handing control back
/// to the operator.
pub const STANDARD_MAX_RETRY_AFTER_MS: u64 = 60_000;

/// Maximum server-directed `Retry-After` wait we will sleep automatically on
/// anti-abuse-sensitive `Conservative` (consumer OAuth / subscription) surfaces.
pub const CONSERVATIVE_MAX_RETRY_AFTER_MS: u64 = 30_000;

/// Whether a retryable failure warrants flushing the shared provider connection
/// pools before the next attempt dials (ADR-0224 `[INV-RESILIENCE-02]`).
///
/// Transport, reachability, and timeout failures may leave half-open sockets
/// behind after a Wi-Fi or VPN switch; HTTP 429/5xx arrived cleanly over a
/// healthy socket, so flushing the pool there would only waste TLS handshakes.
pub const fn should_flush_pools(kind: ProviderErrorKind) -> bool {
    matches!(
        kind,
        ProviderErrorKind::Transport
            | ProviderErrorKind::Unreachable
            | ProviderErrorKind::Timeout
    )
}

/// Per-error-kind total attempt ceiling for a given [`RetryProfile`].
///
/// The initial request counts as attempt 1, so a ceiling of `1` permits zero
/// retries, `2` permits 1 retry, `4` permits 3 retries, etc.
pub const fn profile_attempt_cap(profile: RetryProfile, kind: ProviderErrorKind) -> usize {
    match kind {
        // Hard terminal / billing / client-shape faults must never retry.
        ProviderErrorKind::QuotaExhausted
        | ProviderErrorKind::Authentication
        | ProviderErrorKind::InvalidRequest
        | ProviderErrorKind::ContextOverflow
        | ProviderErrorKind::PayloadTooLarge
        | ProviderErrorKind::Decode => 1,
        // Local/routing unreachability always uses the short offline budget (ADR-0224).
        ProviderErrorKind::Unreachable => UNREACHABLE_MAX_ATTEMPTS,
        // HTTP 429 transient rate limits: tightly bounded to prevent risk control.
        ProviderErrorKind::RateLimited => match profile {
            RetryProfile::Standard => 4,
            RetryProfile::Conservative => 2,
            RetryProfile::Relay => 3,
        },
        // Connection / timeout faults.
        ProviderErrorKind::Timeout | ProviderErrorKind::Transport => match profile {
            RetryProfile::Standard => 5,
            RetryProfile::Conservative => 4,
            RetryProfile::Relay => 5,
        },
        // Upstream 5xx / 529 overloaded faults: relays tolerate slightly more
        // backend failover blips than single-origin consumer OAuth channels.
        ProviderErrorKind::Upstream | ProviderErrorKind::Unavailable => match profile {
            RetryProfile::Standard => 6,
            RetryProfile::Conservative => 4,
            RetryProfile::Relay => 8,
        },
        // Any other retryable fault.
        ProviderErrorKind::Protocol | ProviderErrorKind::Other => match profile {
            RetryProfile::Standard => 4,
            RetryProfile::Conservative => 3,
            RetryProfile::Relay => 4,
        },
        // Non-exhaustive future variants default conservatively.
        _ => 3,
    }
}

/// Effective total attempt ceiling combining the provider surface's
/// [`RetryProfile`], the failure's [`ProviderErrorKind`], and the operator's
/// configured `[resilience] retry_max_attempts` ceiling.
pub fn effective_attempt_limit(
    profile: RetryProfile,
    kind: ProviderErrorKind,
    configured_limit: usize,
) -> usize {
    configured_limit
        .clamp(1, 60)
        .min(profile_attempt_cap(profile, kind))
}

/// Maximum server-requested `Retry-After` duration (ms) that will be awaited
/// automatically before fast-failing and parking a `/retry` point.
pub const fn max_retry_after_ms(profile: RetryProfile) -> u64 {
    match profile {
        RetryProfile::Conservative => CONSERVATIVE_MAX_RETRY_AFTER_MS,
        RetryProfile::Standard | RetryProfile::Relay => STANDARD_MAX_RETRY_AFTER_MS,
    }
}

/// Minimum client-side backoff floor (ms) when retrying without a server
/// `Retry-After` header. Prevents rapid hammering on `429 RateLimited`.
pub const fn min_backoff_ms(profile: RetryProfile, kind: ProviderErrorKind) -> u64 {
    match (profile, kind) {
        (RetryProfile::Conservative, ProviderErrorKind::RateLimited) => 3_000,
        (RetryProfile::Standard | RetryProfile::Relay, ProviderErrorKind::RateLimited) => 2_000,
        _ => 0,
    }
}

/// Error returned when an upstream `Retry-After` / `RetryInfo.retryDelay`
/// exceeds the profile's automatic-wait ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryAfterTooLong {
    pub requested_ms: u64,
    pub ceiling_ms: u64,
}

impl RetryAfterTooLong {
    /// Human-readable representation of `requested_ms` (e.g. `"5m 00s"`, `"90s"`).
    pub fn format_requested(&self) -> String {
        format_duration_human(self.requested_ms)
    }

    /// Human-readable representation of `ceiling_ms`.
    pub fn format_ceiling(&self) -> String {
        format_duration_human(self.ceiling_ms)
    }
}

fn format_duration_human(ms: u64) -> String {
    let seconds = ms.div_ceil(1_000);
    if seconds >= 3600 {
        format!("{}h {:02}m", seconds / 3600, (seconds % 3600) / 60)
    } else if seconds >= 60 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds}s")
    }
}

/// Truncated exponential backoff delay (`base_ms * 2^(attempt - 1)`), capped at
/// `max_ms`.
pub fn retry_delay_ms(
    attempt: usize,
    retry_after_ms: Option<u64>,
    base_ms: u64,
    max_ms: u64,
) -> u64 {
    let exp_shift = attempt.saturating_sub(1).min(10) as u32;
    let multiplier = 1u64.checked_shl(exp_shift).unwrap_or(u64::MAX);
    let exp_backoff = base_ms.saturating_mul(multiplier);
    let cap = max_ms.max(1);
    match retry_after_ms {
        Some(ms) => ms.max(base_ms).min(cap),
        None => exp_backoff.min(cap),
    }
}

/// Apply "equal jitter" to a client-side backoff delay: half the delay is fixed,
/// the other half is randomised.
///
/// Unlike "full jitter" (`[0, base]`) it never collapses to a near-zero delay;
/// unlike "no jitter" it de-synchronises clients that fail in unison. The result
/// is always in `[base/2, base]`.
///
/// `roll` takes `span = base - base/2` and must return a value in `0..=span`
/// (e.g. `|span| fastrand::u64(0..=span)`). A `base` of 0 passes through
/// unchanged.
pub fn apply_jitter_ms(base: u64, roll: impl Fn(u64) -> u64) -> u64 {
    if base == 0 {
        return 0;
    }
    let half = base / 2;
    let span = base - half;
    half + roll(span).min(span)
}

/// Apply **positive additive jitter** to a server-directed `Retry-After` delay.
///
/// Clients must never fire *earlier* than the server's `Retry-After` deadline
/// (doing so risks immediate re-rejection or anti-abuse penalties), yet adding
/// a small positive spread (`0..=min(retry_after / 5, 2_000)` ms) prevents a
/// thundering herd when many clients wake at the exact same second.
pub fn apply_retry_after_jitter_ms(retry_after_ms: u64, roll: impl Fn(u64) -> u64) -> u64 {
    if retry_after_ms == 0 {
        return 0;
    }
    let spread = (retry_after_ms / 5).min(2_000);
    if spread == 0 {
        return retry_after_ms;
    }
    retry_after_ms.saturating_add(roll(spread).min(spread))
}

/// Compute the concrete sleep delay for one retry attempt, honoring server
/// `Retry-After` (with positive jitter and fast-fail ceiling) or falling back
/// to truncated exponential backoff with equal jitter.
pub fn plan_retry_delay_ms(
    profile: RetryProfile,
    kind: ProviderErrorKind,
    attempt: usize,
    retry_after_ms: Option<u64>,
    base_ms: u64,
    max_ms: u64,
    roll: impl Fn(u64) -> u64,
) -> Result<u64, RetryAfterTooLong> {
    if let Some(server_ms) = retry_after_ms {
        let ceiling = max_retry_after_ms(profile);
        if server_ms > ceiling {
            return Err(RetryAfterTooLong {
                requested_ms: server_ms,
                ceiling_ms: ceiling,
            });
        }
        return Ok(apply_retry_after_jitter_ms(server_ms.max(base_ms), roll));
    }
    let cap = max_ms.max(1);
    let floor = min_backoff_ms(profile, kind).min(cap);
    let effective_base = base_ms.max(floor);
    let raw = retry_delay_ms(attempt, None, effective_base, cap);
    Ok(apply_jitter_ms(raw, roll))
}

/// The one-line, user-facing form of a provider error for a retry notice.
pub fn public_retry_reason(message: &str) -> String {
    let first = message
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("transient provider error");
    const MAX_CHARS: usize = 96;
    if first.chars().count() <= MAX_CHARS {
        first.to_string()
    } else {
        let mut compact: String = first.chars().take(MAX_CHARS.saturating_sub(1)).collect();
        compact.push('…');
        compact
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuo_protocol::{ProviderErrorKind, RetryProfile};

    #[test]
    fn unreachable_budget_and_pool_flush_policy() {
        assert_eq!(UNREACHABLE_MAX_ATTEMPTS, 3);
        assert!(should_flush_pools(ProviderErrorKind::Transport));
        assert!(should_flush_pools(ProviderErrorKind::Unreachable));
        assert!(should_flush_pools(ProviderErrorKind::Timeout));
        // HTTP 429 / 5xx arrived cleanly over a healthy socket; keep the pool.
        assert!(!should_flush_pools(ProviderErrorKind::RateLimited));
        assert!(!should_flush_pools(ProviderErrorKind::Upstream));
        assert!(!should_flush_pools(ProviderErrorKind::Authentication));
    }

    #[test]
    fn exponential_backoff_advances_on_1_based_attempts() {
        assert_eq!(retry_delay_ms(1, None, 1_000, 30_000), 1_000);
        assert_eq!(retry_delay_ms(2, None, 1_000, 30_000), 2_000);
        assert_eq!(retry_delay_ms(3, None, 1_000, 30_000), 4_000);
        assert_eq!(retry_delay_ms(4, None, 1_000, 30_000), 8_000);
        assert_eq!(retry_delay_ms(5, None, 1_000, 30_000), 16_000);
        assert_eq!(retry_delay_ms(6, None, 1_000, 30_000), 30_000);
    }

    #[test]
    fn profile_attempt_caps_differentiate_error_classes_and_surfaces() {
        // Hard terminal / quota errors never retry under any profile.
        for profile in [
            RetryProfile::Standard,
            RetryProfile::Conservative,
            RetryProfile::Relay,
        ] {
            assert_eq!(
                profile_attempt_cap(profile, ProviderErrorKind::QuotaExhausted),
                1
            );
            assert_eq!(
                profile_attempt_cap(profile, ProviderErrorKind::Authentication),
                1
            );
            assert_eq!(
                profile_attempt_cap(profile, ProviderErrorKind::Unreachable),
                UNREACHABLE_MAX_ATTEMPTS
            );
        }
        // Conservative OAuth surfaces strictly bound 429 retries.
        assert_eq!(
            profile_attempt_cap(RetryProfile::Conservative, ProviderErrorKind::RateLimited),
            2
        );
        assert_eq!(
            profile_attempt_cap(RetryProfile::Standard, ProviderErrorKind::RateLimited),
            4
        );
        // Relays tolerate slightly more 5xx failover blips than Conservative.
        assert!(
            profile_attempt_cap(RetryProfile::Relay, ProviderErrorKind::Upstream)
                > profile_attempt_cap(RetryProfile::Conservative, ProviderErrorKind::Upstream)
        );
    }

    #[test]
    fn plan_retry_delay_honors_retry_after_with_positive_jitter_and_fast_fails_when_too_long() {
        // Server Retry-After of 45s is NOT clamped to max_ms=30s; it is honored
        // with positive additive jitter (never firing earlier than 45s).
        let min_delay = plan_retry_delay_ms(
            RetryProfile::Standard,
            ProviderErrorKind::RateLimited,
            1,
            Some(45_000),
            1_000,
            30_000,
            |_| 0,
        )
        .expect("45s is within Standard 60s ceiling");
        assert_eq!(min_delay, 45_000);

        let max_delay = plan_retry_delay_ms(
            RetryProfile::Standard,
            ProviderErrorKind::RateLimited,
            1,
            Some(45_000),
            1_000,
            30_000,
            |span| span,
        )
        .expect("45s is within Standard 60s ceiling");
        assert_eq!(max_delay, 47_000);

        // Conservative 30s ceiling fast-fails a 45s Retry-After.
        let err = plan_retry_delay_ms(
            RetryProfile::Conservative,
            ProviderErrorKind::RateLimited,
            1,
            Some(45_000),
            1_000,
            30_000,
            |_| 0,
        )
        .unwrap_err();
        assert_eq!(err.requested_ms, 45_000);
        assert_eq!(err.ceiling_ms, CONSERVATIVE_MAX_RETRY_AFTER_MS);
        assert_eq!(err.format_requested(), "45s");

        // Standard 60s ceiling fast-fails a 5-minute Retry-After.
        let err = plan_retry_delay_ms(
            RetryProfile::Standard,
            ProviderErrorKind::RateLimited,
            1,
            Some(300_000),
            1_000,
            30_000,
            |_| 0,
        )
        .unwrap_err();
        assert_eq!(err.format_requested(), "5m 00s");
    }

    #[test]
    fn conservative_rate_limit_enforces_minimum_backoff_floor() {
        let delay = plan_retry_delay_ms(
            RetryProfile::Conservative,
            ProviderErrorKind::RateLimited,
            1,
            None,
            1_000,
            30_000,
            |span| span,
        )
        .unwrap();
        assert_eq!(delay, 3_000);
    }
}
