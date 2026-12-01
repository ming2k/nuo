//! Human-in-the-loop and subagent event handling.

use nuo_protocol::RoundEvent;
use nuo_view::phase::Phase;

use super::{E, M, TranslatorState};

impl TranslatorState {
    /// Human-in-the-loop requests and nested subagent events.
    pub(super) async fn handle_interaction_event(&mut self, session_id: String, event: RoundEvent) {
        match event {
            RoundEvent::SubagentStep {
                parent_call_id,
                event,
            } => {
                // Full-duplex (ADR-0029): a subagent's permission
                // broker or `ask_user` request bubbles up nested
                // under this `parent_call_id`; the reply is tagged
                // for down-routing into the child.
                match &event {
                    nuo_tool::SubagentEvent::PermissionRequest(req) => {
                        self.mutations
                            .send(M::QueuePermission {
                                thread_id: session_id.clone(),
                                request: req.clone(),
                                parent_call_id: Some(parent_call_id.clone()),
                            })
                            .await;

                        self.chrome(
                            &session_id,
                            crate::shell::event_loop::mutations::ChromeEdit::ActivityFolded(
                                Phase::AwaitingUser,
                            ),
                        )
                        .await;
                    }
                    nuo_tool::SubagentEvent::UserQuestionRequest(req) => {
                        self.mutations
                            .send(M::QueueQuestion {
                                thread_id: session_id.clone(),
                                request: req.clone(),
                                parent_call_id: Some(parent_call_id.clone()),
                            })
                            .await;

                        self.chrome(
                            &session_id,
                            crate::shell::event_loop::mutations::ChromeEdit::ActivityFolded(
                                Phase::AwaitingUser,
                            ),
                        )
                        .await;
                    }
                    _ => {}
                }
                self.transcript(
                    &session_id,
                    E::SubagentEvent {
                        parent_call_id,
                        event,
                    },
                )
                .await;
            }
            RoundEvent::PermissionRequest(request) => {
                // Bound to the thread that asked: the sheet surfaces in that
                // thread's tab, and a background thread's request marks its
                // tab instead of taking the foreground (ADR-0288 `[INV-ASK-01]`).
                self.mutations
                    .send(M::QueuePermission {
                        thread_id: session_id.clone(),
                        request,
                        parent_call_id: None,
                    })
                    .await;

                self.chrome(
                    &session_id,
                    crate::shell::event_loop::mutations::ChromeEdit::ActivityFolded(
                        Phase::AwaitingUser,
                    ),
                )
                .await;
            }
            RoundEvent::UserQuestionRequest(request) => {
                self.mutations
                    .send(M::QueueQuestion {
                        thread_id: session_id.clone(),
                        request,
                        parent_call_id: None,
                    })
                    .await;

                self.chrome(
                    &session_id,
                    crate::shell::event_loop::mutations::ChromeEdit::ActivityFolded(
                        Phase::AwaitingUser,
                    ),
                )
                .await;
            }
            RoundEvent::StdinRequest(request) => {
                self.mutations
                    .send(M::QueueInput {
                        thread_id: session_id.clone(),
                        request,
                    })
                    .await;

                self.chrome(
                    &session_id,
                    crate::shell::event_loop::mutations::ChromeEdit::ActivityFolded(
                        Phase::AwaitingUser,
                    ),
                )
                .await;
            }
            _ => {}
        }
    }
}
