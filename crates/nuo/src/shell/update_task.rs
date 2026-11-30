//! The TUI's `/update` and `/restart` verbs (ADR-0283, ADR-0284).
//!
//! Both are **client-local**: they never reach the server, never occupy a
//! transcript row, and never touch a durable agent fact. Keeping them in one
//! module is what makes their division of labour legible:
//!
//! - `/update` stages and installs a release **in the background**. It does not
//!   activate, because activation from inside an attached TUI would mean
//!   retiring the very server hosting this session (`[INV-UPD-06]`). The result
//!   is folded into the notice log when the task finishes, so the user is never
//!   asked to watch a progress bar they cannot cancel.
//! - `/restart` requests an in-place image replacement. The event loop only
//!   *latches* the request; the runner performs the swap after restoring the
//!   terminal and flushing the desk (`[INV-HANDOFF-03]`, `[INV-HANDOFF-05]`).

use crate::shell::App;
use crate::shell::app::notice_catalog::{ClientNotice, ClientTopic};

/// Start an update install in the background and acknowledge it immediately.
///
/// The acknowledgement is what makes this feel instant: the network work
/// happens on a task the event loop polls, so no key is ever swallowed while a
/// release downloads.
pub fn start_update(app: &mut App) {
    if app.link.update_task.is_some() {
        app.record_client_notice(ClientNotice::LocalAck {
            topic: ClientTopic::Command,
            message: "An update is already running in the background.".to_string(),
        });
        return;
    }

    let (tx, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let result = crate::update::run_without_activation(None)
            .await
            .map(|()| {
                "The new nuo release is installed. Press `/restart` to switch to it.".to_string()
            })
            .map_err(|error| error.to_string());
        let _ = tx.send(result);
    });
    app.link.update_task = Some(rx);
    app.record_client_notice(ClientNotice::LocalAck {
        topic: ClientTopic::Command,
        message: "Checking for and staging the newest nuo release in the background…".to_string(),
    });
}

/// Fold a finished background update into the notice log.
///
/// Called once per frame; a no-op unless a task is in flight. The receiver is
/// taken on completion so a result is reported exactly once.
pub fn poll_update(app: &mut App) {
    let Some(task) = app.link.update_task.as_mut() else {
        return;
    };
    let outcome = match task.try_recv() {
        Ok(outcome) => Some(outcome),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty) => None,
        Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
            Some(Err("the update task ended without reporting".to_string()))
        }
    };
    let Some(outcome) = outcome else {
        return;
    };
    app.link.update_task = None;
    match outcome {
        Ok(message) => {
            app.record_client_notice(ClientNotice::LocalAck {
                topic: ClientTopic::Command,
                message,
            });
        }
        Err(error) => {
            app.record_client_notice(ClientNotice::LocalFault {
                topic: ClientTopic::Command,
                message: format!("nuo could not update: {error}"),
            });
        }
    }
}
