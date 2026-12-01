//! App-owned reconciliation passes (M1).
//!
//! The old per-frame mirror (`sync_runtime_state_to_app` hydrating `App`
//! from ~45 shared cells) is gone: the response translator produces
//! `AppMutation`s and `apply` (the sole `App` writer) lands them directly.
//! What remains here is the reconciliation that is genuinely a *loop-side
//! state machine* — mounting/dismissing sheets in reaction to request
//! queues, projecting viewed-session data, and the scroll-relevant
//! transcript-change bookkeeping — all reading and writing `App` alone.
use nuo_tool::Role;

use crate::shell::app::App;
use crate::shell::event_loop::runtime::{UiRuntime, now_epoch_ms};
use nuo_view::model::document::{TranscriptMessage, UserMessageOrigin};

/// The per-frame reconciliation over App-owned request queues and sheets.
pub(crate) fn sync_request_surfaces(app: &mut App, runtime: &UiRuntime) {
    // Publish the add-flow fact to the translator (loop → translator): the
    // OAuth add-flow surfaces the URL in the modal; the translator suppresses
    // the duplicate transcript notice while it is in flight.
    runtime.awaiting_oauth_add.store(
        app.provider_editor.awaiting_oauth_add,
        std::sync::atomic::Ordering::SeqCst,
    );

    apply_surface_lifecycle(app);

    // Only the viewed thread's requests may take the composer slot; a
    // background thread's wait shows on its tab (ADR-0288 `[INV-ASK-01]`).
    let viewed = app.ask_thread();
    let viewed = viewed.as_deref();
    sync_permission_sheet(app, viewed);
    sync_question_sheet(app, viewed);
    sync_input_sheet(app, viewed);
}

/// Mount, re-target or unmount the permission sheet for the viewed thread's
/// front permission request.
fn sync_permission_sheet(app: &mut App, viewed: Option<&str>) {
    use crate::shell::sheet::Permission;
    let previous = app.human.pending_permission.as_ref().map(|r| r.id.clone());
    app.human.pending_permission = app.human.pending_permissions.front_for(viewed).cloned();
    app.human.pending_permission_depth =
        viewed.map_or(0, |id| app.human.pending_permissions.count_for(id));
    let current = app.human.pending_permission.as_ref().map(|r| r.id.clone());

    if current.is_some() && app.active_sheet().is_none() {
        app.push_sheet_surface(Permission);
        reset_permission_view(app);
        app.park_focus_for_sheet();
    } else if current.is_none() && app.active_sheet() == Some(Permission) {
        app.dismiss_sheet();
        reset_permission_view(app);
    } else if current != previous && app.active_sheet() == Some(Permission) {
        // Another request took the mounted slot (the user moved to a thread
        // with its own pending prompt): its decision cursor, details and scroll
        // start fresh, never carried over from a different tool call.
        reset_permission_view(app);
    }
}

fn reset_permission_view(app: &mut App) {
    app.surfaces.modal_index = 0;
    app.human.permission_confirm_always = false;
    app.human.permission_scroll = 0;
    app.human.permission_max_scroll = 0;
    app.human.permission_show_details = false;
}

/// Keep the question sheet's model on the viewed thread's front question.
///
/// A model whose request is still pending — its thread was left, not answered
/// — is parked by request id with the user's in-progress answer, and comes
/// back when that thread is viewed again.
fn sync_question_sheet(app: &mut App, viewed: Option<&str>) {
    use crate::shell::sheet::Question;
    let front = app.human.pending_questions.front_for(viewed).cloned();
    // The badge reports items queued *behind* the one already mounted on the
    // sheet — not counting the mounted one itself. The permission sheet's
    // predicate is `> 1` for the same reason; the question sheet's renderer
    // uses `> 0`, so the depth must subtract the front item here.
    app.human.pending_question_depth = viewed.map_or(0, |id| {
        app.human.pending_questions.count_for(id).saturating_sub(1)
    });
    let model_matches_front = match (&app.human.question, &front) {
        (Some(m), Some(req)) => m.request().id == req.id,
        (None, None) => true,
        _ => false,
    };
    if !model_matches_front {
        if let Some(model) = app.human.question.take() {
            let id = model.request().id.clone();
            if app.human.pending_questions.contains(&id) {
                app.human.parked_questions.insert(id, model);
            }
        }
        if let Some(req) = front {
            let model = app
                .human
                .parked_questions
                .remove(&req.id)
                .unwrap_or_else(|| crate::shell::question_model::QuestionModel::open(req));
            app.human.question = Some(model);
            app.human.question_scroll = 0;
            app.human.question_modal_follow = true;
            app.surfaces.modal_index = 0;
            app.park_focus_for_sheet();
        } else if app.active_sheet() == Some(Question) {
            app.dismiss_sheet();
            app.surfaces.modal_index = 0;
        }
    }
    if app.human.question.is_some() && app.active_sheet().is_none() {
        app.push_sheet_surface(Question);
        app.surfaces.modal_index = 0;
        app.park_focus_for_sheet();
    }
}

/// Keep the input-injection sheet on the viewed thread's front stdin request.
///
/// The sheet borrows the composer buffer for the typed stdin (the user's
/// draft is stashed while it is up). A request that was **answered** hands the
/// buffer back; one that is still pending was left with its thread, and the
/// tab hand-off has already parked that thread's draft and installed the
/// arriving thread's — restoring the stash then would overwrite it.
fn sync_input_sheet(app: &mut App, viewed: Option<&str>) {
    use crate::shell::sheet::InputInjection;
    let front = app.human.pending_inputs.front_for(viewed).cloned();
    let matches_front = match (&app.human.pending_input, &front) {
        (Some(cur), Some(req)) => cur.id == req.id,
        (None, None) => true,
        _ => false,
    };
    if !matches_front {
        let previous = app.human.pending_input.take();
        if app.active_sheet() == Some(InputInjection) {
            let left_with_its_thread =
                previous.is_some_and(|req| app.human.pending_inputs.contains(&req.id));
            if !left_with_its_thread {
                app.restore_input_draft();
            }
            app.dismiss_sheet();
            app.surfaces.modal_index = 0;
        }
        if let Some(req) = front {
            app.human.pending_input = Some(req);
            app.surfaces.modal_index = 0;
            app.park_focus_for_sheet();
        }
    }
    if app.human.pending_input.is_some() && app.active_sheet().is_none() {
        app.park_input_draft();
        app.push_sheet_surface(InputInjection);
        app.surfaces.modal_index = 0;
        app.park_focus_for_sheet();
    }
}

/// Run the effects of thread dialogs that left or re-entered the screen with
/// their thread (ADR-0288 `[INV-SURFACE-12]`).
///
/// Parking is structural and happens inside the router, on whichever path
/// changed the tab; the effects a dialog holds only while shown are the App's,
/// so they are settled here, in the order the router recorded them — a
/// concealed queue editor releases its hold before a revealed one takes its
/// own.
fn apply_surface_lifecycle(app: &mut App) {
    use crate::shell::surfaces::{DialogKind, SurfaceLifecycle};
    for change in app.surfaces.surfaces.take_lifecycle() {
        match change {
            SurfaceLifecycle::Concealed(DialogKind::Queue) => app.release_queue_editor_hold(),
            SurfaceLifecycle::Concealed(_) => {}
            SurfaceLifecycle::Revealed { kind, thread_id } => {
                if kind == DialogKind::Queue {
                    app.hold_queue_for_editor(&thread_id);
                }
                // Addressed to the restored thread itself, not to whichever
                // thread the connection currently calls current.
                if let Some(request) = app.thread_dialog_refresh(kind, &thread_id)
                    && !app.send_intent_to(thread_id.clone(), request)
                {
                    show_local_toast(
                        app,
                        format!("Could not refresh {}: backend disconnected.", kind.label()),
                        true,
                        std::time::Duration::from_millis(3200),
                    );
                }
            }
        }
    }
}

pub(crate) fn tick_toast_timers(app: &mut App) -> bool {
    let mut changed = false;
    if let Some(until) = app.surfaces.copy_toast_until
        && std::time::Instant::now() >= until
    {
        app.surfaces.copy_toast_until = None;
        changed = true;
    }

    if let Some(until) = app.surfaces.notice_toast_until
        && std::time::Instant::now() >= until
    {
        app.surfaces.notice_toast_until = None;
        changed = true;
    }

    let before_esc = app.esc_armed();
    app.tick_esc_arm();
    if before_esc != app.esc_armed() {
        changed = true;
    }

    changed
}

/// Show a local toast.
///
/// A **failed** local toast is diagnostic content: it goes through the notice
/// funnel first (`App::record_local_fault`), which retains it in the log and
/// paints the fault bubble. A successful one is an acknowledgement of an action
/// the user can repeat, so it is retained silently in the log at `Info` (because
/// "what did that say?" is asked a minute later) and painted solely through the
/// caller's short-lived copy-toast bubble.
pub(crate) fn show_local_toast(
    app: &mut App,
    message: impl Into<String>,
    failed: bool,
    duration: std::time::Duration,
) {
    let message = message.into();
    if failed {
        app.record_local_fault(
            crate::shell::app::notice_catalog::ClientTopic::Client,
            message,
        );
        return;
    }
    // Retain in the notice log without raising a second 4 s notice bubble
    // behind the copy toast, so the caller's own duration governs the bubble.
    // Supersede any stale non-fault notice bubble so an older ack cannot
    // resurface once this copy toast expires, while preserving any live fault
    // bubble so its WCAG dwell budget stays intact.
    app.retain_local_ack(
        crate::shell::app::notice_catalog::ClientTopic::Client,
        message.clone(),
    );
    if !app.surfaces.notice_toast_severity.is_fault() {
        app.surfaces.notice_toast_until = None;
    }
    app.surfaces.copy_toast_message = message;
    app.surfaces.copy_toast_failed = false;
    app.surfaces.copy_toast_until = Some(std::time::Instant::now() + duration);
}

fn user_prompt_tail(messages: &[TranscriptMessage]) -> Vec<(String, bool, u64)> {
    messages
        .iter()
        .filter(|m| m.role == Role::User)
        .map(|m| {
            (
                m.raw.clone(),
                m.origin == UserMessageOrigin::Chat,
                m.sent_at_ms.unwrap_or(0),
            )
        })
        .collect()
}

/// How often the live composer is mirrored into the parked-draft ledger.
///
/// The ledger is write-through, not synchronous-with-every-keystroke: a draft
/// one second stale is a second of typing lost to a crash, which is the right
/// trade against fsyncing on every character. Every *transition* (send, clear,
/// tab switch, detach) parks synchronously; this tick only covers the "the
/// process died mid-sentence" case.
const DRAFT_AUTOSAVE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

/// The per-frame session/view reconciliation (M1): project the
/// viewed session's state, publish the routing fact to the translator,
/// autosave the composer draft, and run the history backfill. Returns whether
/// the *displayed* transcript changed shape (bottom-follow staging) and the
/// viewed session id.
pub(crate) async fn sync_transcripts_and_session(
    app: &mut App,
    runtime: &UiRuntime,
) -> (bool, String) {
    let transcript_changed = std::mem::take(&mut app.threads.transcript_changed_pending);
    let displayed_transcript_changed = transcript_changed;

    let viewed_session_id = app.session.live_session_id.clone();

    if app.session.current_session_id != viewed_session_id {
        app.session.current_session_id = viewed_session_id.clone();
        app.on_viewed_session_changed();
        app.session.switching_session = None;
    }

    autosave_draft(app);
    app.surfaces.drafts.flush();

    let backfill_from = app.composer.session_history_backfill_cursor;
    let viewed_len = app.threads.messages.len();
    if backfill_from < viewed_len {
        let tail: Vec<(String, bool, u64)> =
            user_prompt_tail(&app.threads.messages[backfill_from..]);
        app.composer.session_history_backfill_cursor = viewed_len;
        app.backfill_session_history(&tail, now_epoch_ms());
    }

    // Publish the routing fact to the translator (loop → translator).
    *runtime.viewed_session_id.lock().await = Some(viewed_session_id.clone());

    if app.threads.current_workspace.is_empty() && app.threads.current_role.is_none() {
        app.threads.current_workspace = nuo_view::chrome::tilde_home(&app.session.cwd);
    }

    app.telemetry.context_tokens = app
        .telemetry
        .context_tokens_by_session
        .get(&viewed_session_id)
        .copied();

    (displayed_transcript_changed, viewed_session_id)
}

/// Mirror the live composer into the parked-draft ledger on the autosave
/// cadence. A no-op when the draft is unchanged (the ledger compares a content
/// signal and never copies the attachments).
fn autosave_draft(app: &mut App) {
    if app.session.current_session_id.is_empty() {
        return;
    }
    if app.composer.draft_autosave_at.elapsed() < DRAFT_AUTOSAVE_INTERVAL {
        return;
    }
    app.composer.draft_autosave_at = std::time::Instant::now();
    app.park_live_draft();
}

/// Consume the one-shot backend navigation signals the applier latched
/// (M1: formerly `AtomicBool` swaps on shared cells).
pub(crate) fn consume_navigation_signals(app: &mut App, runtime: &UiRuntime) -> (bool, bool) {
    let can_apply_backend_navigation = app.can_accept_navigation_signal();
    let open_sessions =
        can_apply_backend_navigation && std::mem::take(&mut app.link.open_sessions_signal);
    let open_tree = can_apply_backend_navigation && std::mem::take(&mut app.link.open_tree_signal);
    if !can_apply_backend_navigation {
        // Drop the signals anyway: a navigation the surface cannot accept
        // right now must not silently queue behind the next frame forever.
        app.link.open_sessions_signal = false;
        app.link.open_tree_signal = false;
    }
    let _ = runtime;
    (open_sessions, open_tree)
}

/// Consume the backend completion round-trip the applier latched.
pub(crate) fn consume_completion_signal(app: &mut App) -> bool {
    if let Some(signal) = app.composer.backend_completion_signal.take() {
        app.apply_backend_completions(signal.request_id, signal.input, signal.cursor, signal.items);
        true
    } else {
        false
    }
}
