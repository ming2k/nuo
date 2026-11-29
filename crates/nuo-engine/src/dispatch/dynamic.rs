//! Wiring for the dynamic-catalog pattern — the background refresh loop that
//! drives every [`DynamicCatalog`] implementation.
//!
//! Each catalog (remote skills, MCP tools, …) implements
//! [`DynamicCatalog`]; this module provides the single [`spawn_refresh`] that
//! runs one on a schedule, bound to a session/server [`CancellationToken`] so
//! teardown releases the catalog handle cleanly (ADR-0278 `[INV-WATCH-03]`).

use std::time::Duration;

use nuo_protocol::DynamicCatalog;
use tokio_util::sync::CancellationToken;

/// Spawn a background task that refreshes a [`DynamicCatalog`] on its declared
/// cadence until `cancel` fires.
///
/// The first tick fires **immediately** (so a catalog that was not refreshed
/// eagerly at startup gets its first refresh within seconds); subsequent ticks
/// drive periodic refresh. Errors are logged and swallowed — a failed refresh
/// never kills the loop. When `cancel` fires, the task exits promptly and drops
/// `catalog`.
pub fn spawn_refresh(
    catalog: impl DynamicCatalog + 'static,
    cancel: CancellationToken,
) -> Option<tokio::task::JoinHandle<()>> {
    let id = catalog.id();
    let period = catalog.refresh_period();
    if period == Duration::ZERO {
        tracing::debug!(catalog = id, "periodic refresh disabled (period is zero)");
        return None;
    }
    Some(tokio::spawn(async move {
        // Fire an immediate first refresh so the catalog is populated without
        // blocking the startup path, then settle into the periodic cadence.
        let mut consecutive_failures = 0u32;
        let initial = tokio::select! {
            biased;
            () = cancel.cancelled() => return,
            res = catalog.refresh() => res,
        };
        if let Err(error) = initial {
            consecutive_failures = 1;
            tracing::warn!(catalog = id, %error, "initial background refresh failed");
        }
        loop {
            // Apply exponential backoff when consecutive failures occur, capping at 4x period or 60s.
            let next_delay = if consecutive_failures > 0 {
                let multiplier = 1u32.checked_shl(consecutive_failures.min(3)).unwrap_or(8);
                period
                    .saturating_mul(multiplier)
                    .min(Duration::from_secs(60))
            } else {
                period
            };
            tokio::select! {
                biased;
                () = cancel.cancelled() => break,
                () = tokio::time::sleep(next_delay) => {}
            }

            let res = tokio::select! {
                biased;
                () = cancel.cancelled() => break,
                res = catalog.refresh() => res,
            };
            match res {
                Ok(()) => {
                    if consecutive_failures > 0 {
                        tracing::info!(catalog = id, "periodic catalog refresh recovered");
                        consecutive_failures = 0;
                    }
                }
                Err(error) => {
                    consecutive_failures = consecutive_failures.saturating_add(1);
                    tracing::warn!(
                        catalog = id,
                        %error,
                        consecutive_failures,
                        "periodic refresh failed, backing off"
                    );
                }
            }
        }
    }))
}
