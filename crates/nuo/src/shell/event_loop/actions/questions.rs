//! User interaction interstitials: question sheets, input injection, and permission gates.
use super::modals::{handle_permission_submit, question_effects};
use crate::shell::App;
use crate::shell::event_loop::runtime::UiRuntime;
use crate::shell::input::InputAction;
use nuo_protocol::{AgentRequest, PermissionDecision};
use nuo_tool::PermissionRequest;

pub(super) async fn handle_question_action(
    app: &mut App,
    runtime: &UiRuntime,
    action: InputAction,
) {
    match action {
        InputAction::QuestionUp => {
            if app.active_sheet() == Some(crate::shell::sheet::SheetKind::Question)
                && let Some(qm) = app.human.question.take()
            {
                app.human.question = Some(
                    qm.update(crate::shell::question_model::QuestionAction::Up)
                        .0,
                );
                // Moving the highlight re-enables follow so the body
                // scrolls to keep the cursor visible.
                app.human.question_modal_follow = true;
            }
        }
        InputAction::QuestionDown => {
            if app.active_sheet() == Some(crate::shell::sheet::SheetKind::Question)
                && let Some(qm) = app.human.question.take()
            {
                app.human.question = Some(
                    qm.update(crate::shell::question_model::QuestionAction::Down)
                        .0,
                );
                app.human.question_modal_follow = true;
            }
        }
        InputAction::QuestionToggle => {
            if app.active_sheet() == Some(crate::shell::sheet::SheetKind::Question)
                && let Some(qm) = app.human.question.take()
            {
                app.human.question = Some(
                    qm.update(crate::shell::question_model::QuestionAction::Toggle)
                        .0,
                );
            }
        }
        InputAction::QuestionSelect(n) => {
            if app.active_sheet() == Some(crate::shell::sheet::SheetKind::Question)
                && let Some(qm) = app.human.question.take()
            {
                app.human.question = Some(
                    qm.update(crate::shell::question_model::QuestionAction::Select(n))
                        .0,
                );
                // A digit jump moves the highlight, so follow it.
                app.human.question_modal_follow = true;
            }
        }
        InputAction::QuestionSubmit => {
            if app.active_sheet() == Some(crate::shell::sheet::SheetKind::Question)
                && let Some(qm) = app.human.question.take()
            {
                let (qm, effects) = qm.update(crate::shell::question_model::QuestionAction::Submit);
                // Keep the model until the per-frame queue sync clears
                // it; the Closed effect drives the channel reply + drain.
                app.human.question = Some(qm);
                question_effects::apply(&effects, app, runtime).await;
                app.human.question_scroll = 0;
                app.human.question_modal_follow = true;
            }
        }
        InputAction::QuestionPrevious => {
            if app.active_sheet() == Some(crate::shell::sheet::SheetKind::Question)
                && let Some(qm) = app.human.question.take()
            {
                app.human.question = Some(
                    qm.update(crate::shell::question_model::QuestionAction::Previous)
                        .0,
                );
                app.human.question_scroll = 0;
                app.human.question_modal_follow = true;
            }
        }
        InputAction::QuestionNext => {
            if app.active_sheet() == Some(crate::shell::sheet::SheetKind::Question)
                && let Some(qm) = app.human.question.take()
            {
                app.human.question = Some(
                    qm.update(crate::shell::question_model::QuestionAction::Next)
                        .0,
                );
                app.human.question_scroll = 0;
                app.human.question_modal_follow = true;
            }
        }
        InputAction::QuestionCancel => {
            if app.active_sheet() == Some(crate::shell::sheet::SheetKind::Question)
                && let Some(qm) = app.human.question.take()
            {
                let (_qm, effects) =
                    qm.update(crate::shell::question_model::QuestionAction::Cancel);
                // Cancel discards the model immediately; the Closed
                // effect drives the (empty-answers) reply + drain.
                question_effects::apply(&effects, app, runtime).await;
            }
        }
        InputAction::InputSubmit => {
            if app.active_sheet() == Some(crate::shell::sheet::SheetKind::InputInjection) {
                let text = std::mem::take(&mut app.composer.input);
                if let Some(req) = app.human.pending_input.take() {
                    // Drain the answered request so the per-frame sync
                    // closes the modal and restores the composer draft.
                    app.human.pending_inputs.remove(&req.id);
                    let parent_call_id = app.human.subagent_question_parent.remove(&req.id);
                    app.send_intent(AgentRequest::StdinReply {
                        request_id: req.id.clone(),
                        text,
                        parent_call_id,
                    });
                }
                let viewed = app.ask_thread();
                let next = app
                    .human
                    .pending_inputs
                    .front_for(viewed.as_deref())
                    .cloned();
                if let Some(next) = next {
                    app.human.pending_input = Some(next);
                    app.composer.input.clear();
                    app.set_cursor(0);
                } else {
                    app.restore_input_draft();
                    app.dismiss_sheet();
                }
            }
        }
        InputAction::InputCancel => {
            if app.active_sheet() == Some(crate::shell::sheet::SheetKind::InputInjection)
                && let Some(req) = app.human.pending_input.take()
            {
                // Empty reply = cancel → the command runs with closed
                // stdin and fails fast with a non-interactive remedy.
                app.human.pending_inputs.remove(&req.id);
                let viewed = app.ask_thread();
                let next = app
                    .human
                    .pending_inputs
                    .front_for(viewed.as_deref())
                    .cloned();
                let parent_call_id = app.human.subagent_question_parent.remove(&req.id);
                app.send_intent(AgentRequest::StdinReply {
                    request_id: req.id.clone(),
                    text: String::new(),
                    parent_call_id,
                });
                if let Some(next) = next {
                    app.human.pending_input = Some(next);
                    app.composer.input.clear();
                    app.set_cursor(0);
                } else {
                    app.restore_input_draft();
                    app.dismiss_sheet();
                }
            }
        }
        InputAction::QuestionInsertChar(c) => {
            if app.active_sheet() == Some(crate::shell::sheet::SheetKind::Question)
                && let Some(qm) = app.human.question.take()
            {
                app.human.question = Some(
                    qm.update(crate::shell::question_model::QuestionAction::InsertChar(c))
                        .0,
                );
                // Typing into the "Other" field may grow it onto a new
                // wrapped line, pushing the caret below the viewport.
                // Re-arm follow so the body scrolls to track the
                // caret (not just the "Other" label row).
                app.human.question_modal_follow = true;
            }
        }
        InputAction::QuestionBackspace => {
            if app.active_sheet() == Some(crate::shell::sheet::SheetKind::Question)
                && let Some(qm) = app.human.question.take()
            {
                app.human.question = Some(
                    qm.update(crate::shell::question_model::QuestionAction::Backspace)
                        .0,
                );
                // Backspace can collapse the field back up a line;
                // re-arm follow so the caret stays on screen.
                app.human.question_modal_follow = true;
            }
        }
        InputAction::PermissionPrevOption => {
            if app.active_sheet() == Some(crate::shell::sheet::SheetKind::Permission) {
                let (one_off, has_suggested) = app
                    .human
                    .pending_permission
                    .as_ref()
                    .map_or((false, false), |r| (r.one_off, r.suggested_scope.is_some()));
                let total = crate::shell::overlays::permission_action_count(
                    app.human.permission_confirm_always,
                    one_off,
                    has_suggested,
                );
                if total > 0 {
                    app.surfaces.modal_index = if app.surfaces.modal_index == 0 {
                        total - 1
                    } else {
                        app.surfaces.modal_index - 1
                    };
                }
            }
        }
        InputAction::PermissionNextOption => {
            if app.active_sheet() == Some(crate::shell::sheet::SheetKind::Permission) {
                let (one_off, has_suggested) = app
                    .human
                    .pending_permission
                    .as_ref()
                    .map_or((false, false), |r| (r.one_off, r.suggested_scope.is_some()));
                let total = crate::shell::overlays::permission_action_count(
                    app.human.permission_confirm_always,
                    one_off,
                    has_suggested,
                );
                if total > 0 {
                    app.surfaces.modal_index = (app.surfaces.modal_index + 1) % total;
                }
            }
        }
        InputAction::PermissionSubmit => {
            handle_permission_submit(app, runtime).await;
        }
        InputAction::PermissionReject => {
            // Rejecting settles the viewed thread's concurrent permission
            // batch; resolve each of its queued requests so their tool futures
            // finish. Other threads' requests are theirs to answer
            // (ADR-0288 `[INV-ASK-01]`).
            let viewed = app.ask_thread();
            let queued: Vec<PermissionRequest> = viewed
                .map(|thread| app.human.pending_permissions.drain_thread(&thread))
                .unwrap_or_default();
            app.human.pending_permission = None;
            app.dismiss_sheet();
            app.surfaces.modal_index = 0;
            app.human.permission_confirm_always = false;
            app.human.permission_show_details = false;
            for pending in queued {
                let parent_call_id = app.human.subagent_permission_parent.remove(&pending.id);
                app.send_intent(AgentRequest::PermissionReply {
                    request_id: pending.id,
                    decision: PermissionDecision::Reject,
                    parent_call_id,
                });
            }
        }
        InputAction::PermissionBack => {
            app.human.permission_confirm_always = false;
            app.surfaces.modal_index = 1;
        }
        _ => {}
    }
}
