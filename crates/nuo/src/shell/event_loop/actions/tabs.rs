//! Tab management handlers (activation, close, create).
use super::ActionFlow;
use super::navigation::enter_scene;
use crate::shell::App;
use crate::shell::event_loop::runtime::UiRuntime;
use nuo_view::model::selection::SelectionState;
use std::sync::atomic::Ordering;

pub(crate) fn activate_tab_at_index(
    app: &mut App,
    index: usize,
    runtime: &UiRuntime,
    viewed_session_id: &str,
) -> ActionFlow {
    let current_idx = app.surfaces.surfaces.active_tab_index();
    if index == current_idx {
        // [INV-TAB-11] Idempotent container gesture: Re-selecting the already active tab
        // is an inert container operation that preserves the active scene context.
        //
        // It still *repaints*. A tab click resolves against the presented
        // (hit-test) scene, and `active_tab_index()` is live state: if the two
        // ever drift — anything that moves the surface selection without
        // publishing a frame — the click lands on the tab the user sees as
        // inactive while app state already considers it active. Returning
        // without a repaint would then leave the stale highlight on screen and
        // swallow every further click on that tab, i.e. a permanently dead
        // tab. Painting on the idempotent path re-synchronises the two.
        runtime.dirty.store(true, Ordering::SeqCst);
        runtime.dirty_notify.notify_waiters();
        return ActionFlow::Handled;
    }

    if let Some(target_tab) = app.surfaces.surfaces.tabs().get(index).cloned() {
        app.park_current_thread_draft();

        let was_in_thread = app.current_scene() == crate::shell::surfaces::SceneKind::Thread;
        app.surfaces.surfaces.select_tab(index);
        match &target_tab.kind {
            crate::shell::surfaces::TabKind::Thread(id) => {
                // ADR-0251 / ADR-0253: switch resident threads in O(1) over the
                // multiplexed connection without tearing down `App` or reconnecting.
                if !was_in_thread {
                    enter_scene(app, crate::shell::surfaces::SceneKind::Thread, runtime);
                }
                if id != viewed_session_id {
                    app.activate_thread_workspace(id);
                } else {
                    app.acknowledge_thread_outcome(id);
                    app.hand_composer_to_current_thread();
                }
                app.threads.selection = SelectionState::None;
            }
            crate::shell::surfaces::TabKind::Dashboard => {
                enter_scene(app, crate::shell::surfaces::SceneKind::Dashboard, runtime);
            }
            crate::shell::surfaces::TabKind::Settings => {
                enter_scene(app, crate::shell::surfaces::SceneKind::Settings, runtime);
            }
            crate::shell::surfaces::TabKind::Help => {
                enter_scene(app, crate::shell::surfaces::SceneKind::Help, runtime);
            }
        }
    }

    runtime.dirty.store(true, Ordering::SeqCst);
    runtime.dirty_notify.notify_waiters();

    ActionFlow::Handled
}

/// Close the tab at `index` and automatically activate the next tab according to
/// MRU history, re-attaching or refreshing the focused scene.
///
/// `index` is stated by the caller rather than assumed to be the active tab: the
/// TabBar's hover close mark (ADR-0235) names the pill it belongs to, and a
/// pointer affordance that closes "whatever happens to be active" would close
/// the wrong workspace whenever the strip and the selection disagree — which is
/// exactly the frame in which a user clicks a mark they can see.
pub(crate) fn handle_close_tab_at(
    app: &mut App,
    index: usize,
    runtime: &UiRuntime,
    viewed_session_id: &str,
) -> ActionFlow {
    // An index the strip no longer paints (a click racing a close) is a no-op,
    // never a panic and never a close of a different tab.
    if index >= app.surfaces.surfaces.tabs().len() {
        return ActionFlow::Handled;
    }
    let closed_tab = app.close_tab(index);
    if let Some(crate::shell::surfaces::ClientTab {
        kind: crate::shell::surfaces::TabKind::Thread(closed_id),
        ..
    }) = closed_tab
    {
        // ADR-0251: release the closed tab's resident workspace and
        // unsubscribe it on the multiplexed connection.
        app.close_thread_workspace(&closed_id);
    }
    if app.surfaces.surfaces.tabs().is_empty() {
        tracing::info!(reason = "close_last_tab", "client detaching");
        return ActionFlow::Exit;
    }

    if let Some(target_tab) = app.surfaces.surfaces.active_tab().cloned() {
        match &target_tab.kind {
            crate::shell::surfaces::TabKind::Thread(id) => {
                enter_scene(app, crate::shell::surfaces::SceneKind::Thread, runtime);
                if id != viewed_session_id {
                    app.activate_thread_workspace(id);
                } else {
                    app.acknowledge_thread_outcome(id);
                    app.hand_composer_to_current_thread();
                }
                app.threads.selection = SelectionState::None;
            }
            crate::shell::surfaces::TabKind::Dashboard => {
                enter_scene(app, crate::shell::surfaces::SceneKind::Dashboard, runtime);
            }
            crate::shell::surfaces::TabKind::Settings => {
                enter_scene(app, crate::shell::surfaces::SceneKind::Settings, runtime);
            }
            crate::shell::surfaces::TabKind::Help => {
                enter_scene(app, crate::shell::surfaces::SceneKind::Help, runtime);
            }
        }
    }

    runtime.dirty.store(true, Ordering::SeqCst);
    runtime.dirty_notify.notify_waiters();

    ActionFlow::Handled
}

/// Close the active tab (the keyboard and palette path).
pub(crate) fn handle_close_tab(
    app: &mut App,
    runtime: &UiRuntime,
    viewed_session_id: &str,
) -> ActionFlow {
    let active_idx = app.surfaces.surfaces.active_tab_index();
    handle_close_tab_at(app, active_idx, runtime, viewed_session_id)
}

/// Single canonical client entry point for bare `thread.start_fresh`
/// (`[INV-VERB-02]`, ADR-0252 §5; ADR-0286 §4).
///
/// Every zero-argument "create a thread" trigger (`TabBar +`, `Alt-t`, Palette
/// `NewThread`, Help portal `NewThread`) funnels here so they cannot diverge. The
/// composer used to be a fourth trigger; ADR-0286 retired its spelling.
///
/// One mechanism, not two: the fresh thread is always mounted as a resident tab over the
/// live multiplexed connection (ADR-0251), and an **empty** foreground thread is *recycled*
/// rather than left behind (ADR-0253 §5). The recycle is the client's job now — the server
/// no longer offers a bare "reset in place" (`/role <id> --new` is the one survivor, and
/// there the reset is a consequence of re-staffing) — so the empty id is parked on
/// [`App::session.replace_empty_thread`](crate::shell::app::state::SessionState) and consumed
/// when the server confirms the subscription. Deleting it first would risk a refused
/// subscribe leaving the operator with no thread at all.
pub(crate) fn start_fresh_thread_bare(app: &mut App) {
    app.surfaces.startup_overlay = crate::shell::StartupOverlay::None;
    app.dismiss_active_dialog();
    app.session.replace_empty_thread =
        if app.is_current_thread_empty() && !app.session.current_session_id.is_empty() {
            Some(app.session.current_session_id.clone())
        } else {
            None
        };
    let cwd = app.session.cwd.clone();
    let sent = app.subscribe_thread(nuo_protocol::ThreadTarget::New { options: None }, Some(cwd));
    if !sent {
        // Nothing is in flight, so nothing will replace the empty thread: keep it.
        app.session.replace_empty_thread = None;
    }
}

/// The strip's own creation verb: open a brand-new thread tab (ADR-0235).
pub(crate) fn handle_add_tab(
    app: &mut App,
    runtime: &UiRuntime,
    viewed_session_id: &str,
) -> ActionFlow {
    let _ = (runtime, viewed_session_id);
    start_fresh_thread_bare(app);
    ActionFlow::Handled
}
