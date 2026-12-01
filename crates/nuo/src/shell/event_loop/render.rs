//! The per-frame draw routine for the TUI event loop, extracted from
//! `run_app_loop`'s `if needs_draw` stage (it was a ~1000-line closure).
use crate::shell::completion::{CompletionKind, completion_anchor, resolved_slash_command_len};
use crate::shell::composer::{ComposerProps, ComposerText};
use crate::shell::overlays::provider_delete_confirm::ProviderDeleteChoice as ConfirmChoice;
use crate::shell::render;
use crate::shell::surfaces::{DialogKind, OverlaySurface, SceneKind, SheetKind};
use crate::shell::ui::UiKey;
use crate::shell::{App, ProviderDeleteChoice};
use nuo_ui_primitives::primitives::Recess;
use nuo_view::model::document::TranscriptMessage;
use nuo_view::model::layout::LayoutMap;

use super::actions::effective_reasoning_effort;
use super::transcript::display_status;

mod projection;
#[cfg(test)]
mod tests;

#[cfg(not(test))]
use projection::select_lifecycle_status;
pub(crate) use projection::{
    TRANSIENT_WAIT_HYSTERESIS, project_carousel_active, project_carousel_keys,
    project_landing_guidance, project_tab_items, select_server_lifecycle_status,
};
#[cfg(test)]
pub(crate) use projection::{has_keyed_provider, select_landing_guidance, select_lifecycle_status};
use projection::{mcp_connecting_status, tab_hover_projection};

/// Loop stage: the per-frame draw. Paints the chrome (startup picker,
/// transcript, hint bar, composer, completion popup), recesses the live
/// surface for the open modal, then draws the
/// active modal panel, persisting per-frame layout state back onto `app`.
/// Invoked through `Terminal::stage` (bottom-follow measurement pass) or
/// `Terminal::draw`; extracted verbatim from the `render_frame` closure.
pub(crate) fn render_frame(app: &mut App, f: &mut graticule::Frame<'_>, viewed_session_id: &str) {
    let mut ui = std::mem::take(&mut app.viewport.ui);
    compose_frame(app, f, viewed_session_id, &mut ui);
    app.viewport.ui = ui;
}

/// Compose one frame. The orchestrator owns only modality pre-registration
/// and the ordering of the surface families; each family below is a verbatim
/// slice of the historical single-function body, so draw order, hit-map
/// registration, and styling are unchanged.
fn compose_frame(
    app: &mut App,
    f: &mut graticule::Frame<'_>,
    viewed_session_id: &str,
    ui: &mut crate::shell::ui::ComponentTree,
) {
    ui.begin(f.area());
    // The TabBar's hover reveal is a *draw-reported* live state; clear it at the
    // start of every frame so an early-returning surface (the startup picker)
    // cannot inherit a heartbeat from the frame before it
    // (ADR-0235 `[INV-TAB-15]`).
    app.surfaces.tab_reveal_active = false;
    app.surfaces.tab_shimmer_active = false;
    // Modality is scene-owned: a modal owns keys because the
    // mounted component declares `Modal` policy, not because an app flag says
    // so. The mount here pre-registers the modal at viewport size; the modal
    // renderer places it at its drawn rect further down.
    if let Some(overlay) = app.surfaces.surfaces.active_overlay() {
        ui.mount(UiKey::Overlay(overlay), f.area());
    }
    if app.surfaces.config_dropdown.is_some() {
        ui.mount(UiKey::ConfigDropdown, f.area());
    }
    let mut layout_map = LayoutMap::new();

    if draw_startup_surface(app, f, ui, &mut layout_map) {
        return;
    }

    if !app.current_scene().is_chat_pane() {
        // A non-chat scene owns the entire terminal directly — never paint the
        // project landing or thread transcript pass underneath it, and never
        // mutate thread layout measurements (`content_lines` / `max_scroll`).
        // The predicate is the scene's own capability, not a literal set here:
        // a scene that is not the chat pane *is* its own whole viewport.
        let mut surface = draw_scene(app, f, viewed_session_id, ui, &mut layout_map);
        if let Some(overlay) = app.surfaces.surfaces.active_overlay() {
            let blocked = blocked_extent(overlay, ui, f.area());
            ui.mount(UiKey::Backdrop, blocked);
            // A fullscreen scene owns the whole terminal directly, so its overlay
            // floats on the scene's own page — never on a thread frame's lifted one.
            let scene_theme = app.surfaces.theme;
            render::recess_backdrop(f, blocked, Recess::Dim, &scene_theme);
            surface = SurfaceDraw {
                modal_rect: draw_active_overlay(
                    app,
                    f,
                    viewed_session_id,
                    ui,
                    &mut layout_map,
                    overlay,
                    None,
                    0,
                    &scene_theme,
                ),
                dashboard_list_body_height: None,
            };
        }
        draw_provider_delete_confirm(app, f, ui, &app.surfaces.theme);
        draw_toasts(app, f, &app.surfaces.theme);
        finish_frame(app, ui, &mut layout_map, surface);
        return;
    }

    let stage = draw_stage_surface(app, f, viewed_session_id, ui, &mut layout_map);
    let slot = ComposerSlot {
        paint: stage.paint,
        input_rect: stage.input_rect,
        hint_rect: stage.hint_rect,
    };

    if app.trust_review_open() {
        // The review owns the body **and** the bottom slot: there is no composer
        // behind it to fall through to, so the composer, its hint bar, the
        // interaction sheets, and the completion menu are all absent rather than
        // mounted at a zero-height rect. A draft field behind a security decision
        // is a surface the keyboard could reach — which is exactly what this
        // surface exists to prevent.
        persist_transcript_layout(app, ui, &stage);
        draw_recess_and_overlays(app, f, viewed_session_id, ui, &mut layout_map, &stage);
        return;
    }

    draw_model_bar_surface(app, f, viewed_session_id, ui, slot);
    draw_composer_surface(app, f, viewed_session_id, ui, &mut layout_map, slot);
    persist_transcript_layout(app, ui, &stage);
    draw_interaction_sheets(app, f, ui, slot);
    draw_completion_popup(app, f, ui, &mut layout_map, slot);

    draw_recess_and_overlays(app, f, viewed_session_id, ui, &mut layout_map, &stage);
}

/// Paint the recess pass, the active overlay (if any), the provider-delete
/// confirm, and the toasts — the frame tail shared by every thread-scene body.
fn draw_recess_and_overlays(
    app: &mut App,
    f: &mut graticule::Frame<'_>,
    viewed_session_id: &str,
    ui: &mut crate::shell::ui::ComponentTree,
    layout_map: &mut LayoutMap,
    stage: &render::StageRender,
) {
    let surface = draw_recessed_surface(app, f, viewed_session_id, ui, layout_map, stage);
    // The confirm sheet and the toasts are the last things on the frame, so they
    // float on its page — not the palette's base page (ADR-0145, amended).
    draw_provider_delete_confirm(app, f, ui, stage.paint.theme());
    draw_toasts(app, f, stage.paint.theme());
    finish_frame(app, ui, layout_map, surface);
}

/// The composer/hint slot resolved by the transcript pass and shared by every
/// bottom-anchored surface drawn after it.
#[derive(Clone, Copy)]
struct ComposerSlot {
    /// The frame's paint contract, resolved once by the stage. Every surface
    /// drawn into the footer slot sits on the same page as the frame around it, so
    /// it must paint through this theme (ADR-0145, amended).
    paint: render::FramePaint,
    input_rect: graticule::Rect,
    hint_rect: graticule::Rect,
}

/// Measurements a scene/overlay pass reports to the frame tail.
struct SurfaceDraw {
    modal_rect: Option<graticule::Rect>,
    dashboard_list_body_height: Option<u16>,
}

/// Startup guard: the isolated `nuo attach` sessions picker owns the whole
/// frame and suppresses chat chrome.
///
/// The workspace-trust review is deliberately *not* here: it is a thread-scene
/// body drawn beneath the head band (see [`draw_stage_surface`]), because a
/// process-level whole-frame guard is what made the tab strip and every global
/// navigation chord unreachable while a decision was pending.
///
/// Returns `true` when it painted, in which case the frame is done.
fn draw_startup_surface(
    app: &mut App,
    f: &mut graticule::Frame<'_>,
    ui: &mut crate::shell::ui::ComponentTree,
    layout_map: &mut LayoutMap,
) -> bool {
    if app.surfaces.startup_overlay == crate::shell::StartupOverlay::SessionsPicker
        && app.active_dialog() == Some(DialogKind::Threads)
    {
        // `nuo attach` (no id): initial launch opens ONLY the sessions picker
        // on a clean background. Do not open/render the chat interface, empty state,
        // composer input box, status bar, or header components until a session is selected.
        f.render_widget(
            &mut graticule::widgets::Block::default()
                .style(graticule::Style::default().bg(app.surfaces.theme.app_bg)),
            f.area(),
        );

        let spinner_phase = (app.viewport.spinner_epoch.elapsed().as_millis() / 100) as usize;
        let projected_count = crate::shell::overlays::session::project_session_rows(
            &app.session.sessions_overview,
            Some(
                &app.surfaces
                    .surfaces
                    .dlg::<crate::shell::surfaces::SessionsDialog>()
                    .expanded,
            ),
        )
        .len();
        let startup_picker =
            app.surfaces.startup_overlay == crate::shell::StartupOverlay::SessionsPicker;
        let sessions = app
            .surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::SessionsDialog>();
        let drawn_modal_rect = render::draw_sessions_modal(
            f,
            crate::shell::overlays::session::SessionsModalProps {
                sessions: &app.session.sessions_overview,
                expanded_sessions: Some(&sessions.expanded),
                selected: sessions.index.min(projected_count.saturating_sub(1)),
                scroll: &mut sessions.scroll,
                follow: sessions.follow,
                startup_picker,
                spinner_phase,
                session_info_detail: sessions.info_detail,
                session_detail: app.session.session_detail.as_ref(),
                session_info_scroll: &mut sessions.info_scroll,
                sessions_loading: sessions.loading,
                running_sessions: Some(&app.session.running_sessions),
            },
            &app.surfaces.theme,
            &app.threads.selection,
            layout_map,
        );

        ui.stage_document(std::mem::take(layout_map));
        app.viewport.modal_body_height = drawn_modal_rect.height.saturating_sub(
            nuo_ui_primitives::primitives::modal_chrome_rows(
                nuo_ui_primitives::primitives::ModalSpec {
                    width_percent: 0,
                    header: true,
                    footer: true,
                },
            ),
        );
        if let Some(overlay) = app.surfaces.surfaces.active_overlay() {
            ui.mount(UiKey::Overlay(overlay), drawn_modal_rect);
        }
        return true;
    }

    false
}

/// The activity label the stage paints: the system lifecycle first, then the
/// round's own phase (with a pending permission forcing the attention phase),
/// then the MCP bootstrap progress while the round is otherwise idle.
///
/// One function, one precedence order, so the status ring beside the body can
/// never disagree with the TabBar pill about the same session.
fn stage_status(app: &App, viewed_chrome: &crate::shell::app::SessionChrome) -> String {
    let gate_phase = app
        .human
        .pending_permission
        .is_some()
        .then_some(nuo_view::phase::Phase::AwaitingUser);
    if let Some(lifecycle) = select_lifecycle_status(
        app.link.link_down,
        &app.link.phase,
        app.link.phase_since.elapsed(),
        &app.session.server_phase,
        app.session.server_phase_since.elapsed(),
        app.session.switching_session.as_deref(),
        &app.threads.session_phase,
        app.session.thread_phase_since.elapsed(),
    ) {
        return lifecycle;
    }
    let base_status = display_status(
        app.threads.loop_status,
        gate_phase.as_ref().or(viewed_chrome.phase.as_ref()),
    );
    // Prioritize system lifecycle (e.g. MCP connecting progress) when the round
    // is idle.
    if (base_status.is_empty() || base_status == "idle")
        && gate_phase.is_none()
        && let Some(mcp_progress) = mcp_connecting_status(app)
    {
        return mcp_progress;
    }
    base_status
}

/// Workspace stage family: paints either the **project-level landing hero**
/// (when on `SceneKind::Thread` with no dialogue yet) or the **thread/subagent
/// transcript stream**, sharing one head-band and footer geometry contract.
fn draw_stage_surface(
    app: &mut App,
    f: &mut graticule::Frame<'_>,
    viewed_session_id: &str,
    ui: &mut crate::shell::ui::ComponentTree,
    layout_map: &mut LayoutMap,
) -> render::StageRender {
    // Borrow the height cache out of `app` for the duration of the draw:
    // `view_messages` borrows `app` immutably below, so the cache cannot
    // also be reached through `app` at the same time. It is restored once
    // `view_messages` is no longer borrowed (see below).
    let mut height_cache = std::mem::take(&mut app.threads.layout_height_cache);
    // View-scoped chrome: render the phase of whichever session the user is
    // viewing, from that session's own chrome entry. This is the per-view
    // activity-bar fix: the displayed bar tracks the *viewed* session, never a
    // global blend. A pending permission
    // sheet overrides the phase with its gate label (warning hue downstream).
    let viewed_chrome = app.viewed_chrome();
    let status = stage_status(app, &viewed_chrome);
    // Transport-setback clause: rides beside the status label (never in its
    // slot), counting down while a provider retry backs off.
    //
    // Read from the *viewed* session's chrome: the clause annotates
    // that session's phase, so a background session backing off against a
    // rate-limited upstream cannot paint a countdown onto the primary's bar.
    // Its lifetime is already over if the phase moved on — `set_phase` retires
    // it — so this needs no staleness check of its own.
    // Passed as the typed state: the renderer owns the choice between the full
    // and compact forms, and both come from this value.
    let backoff = viewed_chrome.transport_setback.as_ref();
    // Compute the displayed input text first so the transcript layout can
    // reserve the right height for a wrapping, growing input box. Only the text
    // is masked: the box's height is a function of the wrapped row count, so no
    // caret offset has to be mapped through the mask any more — the composer
    // itself draws its caret from the real buffer.
    let masked_input = if app.surfaces.surfaces.contains_sheet(SheetKind::ModelEditor)
        && app.provider_editor.editor_field == 0
    {
        // Mask the API key everywhere it could be rendered (the editor
        // field itself, and any layout pass that inspects the input).
        "•".repeat(app.composer.input.chars().count())
    } else {
        app.composer.input.clone()
    };
    let chrome_hidden = !app.current_scene().is_chat_pane();
    // When zoomed into a Subagent, render its child messages and
    // show a contextual first-row header; otherwise render the
    // root thread.
    let view_messages = app.focused_messages();
    let subagent_bar = app.threads.focus_stack.last().and_then(|current| {
        let tasks: Vec<&TranscriptMessage> = app
            .threads
            .messages
            .iter()
            .filter(|message| message.is_subagent_task())
            .collect();
        let idx = tasks
            .iter()
            .position(|message| message.tool_step_call_id() == Some(current.call_id.as_str()))?;
        Some(render::SubagentBarInfo {
            role: tasks.get(idx)?.subagent_role(),
            label: tasks.get(idx)?.subagent_description(),
            index: idx + 1,
            total: tasks.len(),
        })
    });
    let (scene_kind, scene_role, scene_context, scene_context_warn): (
        crate::shell::surfaces::SceneKind,
        Option<String>,
        Option<String>,
        bool,
    ) = if let Some(bar) = subagent_bar.as_ref() {
        let count = if bar.total > 1 {
            format!(" ({}/{})", bar.index, bar.total)
        } else {
            String::new()
        };
        (
            crate::shell::surfaces::SceneKind::Subagent,
            bar.role.clone(),
            Some(format!("{}{count}", bar.label)),
            false,
        )
    } else {
        (
            crate::shell::surfaces::SceneKind::Thread,
            None,
            app.viewed_thread_title(),
            false,
        )
    };
    let (breadcrumbs, can_back, can_forward) = if let Some(tab) = app.surfaces.surfaces.active_tab()
    {
        (Some(tab.breadcrumbs()), tab.can_back(), tab.can_forward())
    } else {
        (None, false, false)
    };
    let page_hints = render::ViewHints {
        kind: scene_kind,
        role: scene_role.as_deref(),
        context: scene_context.as_deref(),
        context_warn: scene_context_warn,
        breadcrumbs,
        can_back,
        can_forward,
    };
    let guidance = project_landing_guidance(app);
    let carousel_keys =
        project_carousel_keys(&app.surfaces.key_overrides, &app.surfaces.surface_overrides);
    let show_project_landing = app.current_scene() == SceneKind::Thread
        && view_messages.is_empty()
        && subagent_bar.is_none();
    // Suppress the hover affordance whenever a full-overlay modal is
    // open so no stale highlight bleeds through. The foreground
    // permission sheet keeps the transcript interactive, so it is
    // exempted; a coexisting modal covers it and restores the suppression.
    let chrome_interactive = app.surfaces.surfaces.active_overlay().is_none()
        && app
            .active_sheet()
            .is_none_or(|kind| kind == crate::shell::sheet::SheetKind::Permission);
    // Project the viewed session's outbox into the small view the activity
    // strip renders. Dispatch order (front pops first) is preserved, so the
    // strip previews the genuine next item to ship. The items are owned
    // snapshots so the strip/modal do not borrow `app` (which is mutated again
    // right after the draw closure).
    //
    // One outbox definition feeds the strip and the modal (see
    // `App::outbox_projection`): the preview cannot name an item the modal
    // does not list, and a pending steer (a `Steering` row) is an outbox item
    // like any other — it is simply never dispatched as a fresh round
    // (ADR-0137).
    let queue_items: Vec<render::QueueItemProps> = app
        .outbox_projection(viewed_session_id)
        .into_iter()
        .map(|item| render::QueueItemProps {
            queued_at_ms: item.queued_at_ms,
            text: item.text.clone(),
            is_steer: item.state == crate::shell::app::QueuedDispatchState::Steering,
        })
        .collect();
    // Hoisted out of the paint closure: the closure already holds a shared
    // borrow of `app` for `view_messages`, and the TabBar hover fact is a
    // single frame-stable value rather than something to re-read per widget.
    let tab_hover = tab_hover_projection(app);
    let tab_items = project_tab_items(app);
    let tab_bar_props = render::TabBarProps {
        items: &tab_items,
        active_tab: app.surfaces.surfaces.active_tab_index(),
        unread_faults: if app.has_unread_notice_fault() {
            app.unread_notices()
        } else {
            0
        },
        ..tab_hover
    };
    let thread_context_props = render::ThreadContext {
        role: app.threads.current_role.as_deref(),
        workspace: &app.threads.current_workspace,
        unattended: app.threads.unattended,
        confined: app.threads.confined,
    };
    let queue_bar_props = render::QueueBarProps {
        items: &queue_items,
        // A real condition, not a derived constant: the driver is
        // holding this session's queue.
        blocked: app.pending_count(viewed_session_id) > 0
            && app.is_queue_blocked(viewed_session_id),
        // The legend's keycap comes from the registry, never a
        // literal: the bar can only advertise a chord that fires
        expand_key: app
            .surfaces
            .key_overrides
            .effective_binding(crate::shell::keymap::CommandId::OpenQueue),
    };
    let tasks_bar_props = render::TasksBarProps {
        tasks: &app.threads.background_tasks,
    };
    let interrupt_key = app
        .surfaces
        .key_overrides
        .effective_binding(crate::shell::keymap::CommandId::CancelOrBack);
    let spinner_phase = (app.viewport.spinner_epoch.elapsed().as_millis() / 100) as usize;
    let focus_plane = if app.threads.focus.is_transcript() {
        render::FocusPlane::Transcript
    } else {
        render::FocusPlane::Composer
    };
    // The shared stage chrome, built once. A body renderer says only what it
    // paints between the head band and the footer; the chrome itself is not the
    // body's business.
    let stage_props = render::StageProps {
        activity: &status,
        backoff,
        // A pending permission request forces the activity bar on (and tints it
        // warning) so it stays the visible anchor above the permission sheet
        // even if the loop has gone idle.
        awaiting_permission: app.human.pending_permission.is_some(),
        // ~100ms per phase keeps one breathing cycle near 1.2s
        // (SPINNER_PHASES steps); `breathing_color` wraps modulo.
        spinner_phase,
        input: &masked_input,
        chrome_hidden,
        queue_bar: queue_bar_props,
        tasks_bar: tasks_bar_props,
        // The armed interrupt repeats the *resolved* chord, so remapping
        // `CancelOrBack` moves the keycap rather than leaving a stale one.
        interrupt_key,
        page_hints: Some(page_hints),
        tab_bar: Some(tab_bar_props),
        thread_context: Some(thread_context_props),
        // View-scoped: the elapsed-timer origin belongs to the viewed session's
        // round (a background view times its own round, not the primary's).
        round_started_at: viewed_chrome.round_started_at,
        focus_plane,
        theme: &app.surfaces.theme,
    };
    // Three bodies share this one pass, and the review wins while it is mounted:
    // it replaces the transcript *and* the landing hero, and it paints beneath the
    // same head band. Read by reference so the closure's borrows of `app` stay
    // unambiguous.
    let review = app.threads.trust_review.as_ref();
    let mut review_body = None;
    let transcript_render = ui.paint(f, UiKey::Root, |f| match review {
        Some(review) => {
            let (render, body) = render::draw_trust_review_body(f, &stage_props, review);
            review_body = Some(body);
            render
        }
        None if show_project_landing => render::draw_project_landing(
            f,
            render::ProjectLandingProps {
                stage: stage_props,
                logo: app.surfaces.logo.as_deref(),
                guidance,
                carousel_index: nuo_view::landing::carousel_page_for(
                    app.viewport.carousel_epoch.elapsed().as_millis(),
                    &carousel_keys,
                ),
                carousel_keys: &carousel_keys,
            },
        ),
        None => render::draw_transcript(
            f,
            layout_map,
            render::TranscriptProps {
                stage: stage_props,
                messages: view_messages,
                scroll: app.threads.scroll,
                selection: &app.threads.selection,
                cell_selection: app.viewport.drag.cell_info.as_ref(),
                subagent_bar,
                hovered_step: chrome_interactive
                    .then_some(app.viewport.hovered_step)
                    .flatten(),
                focused_entry: chrome_interactive
                    .then_some(app.threads.focus.entry())
                    .flatten(),
                layout: app.viewport.transcript_layout,
                height_cache: Some(&mut height_cache),
            },
        ),
    });
    if let Some(body) = review_body {
        // The pointer barrier covers the whole body, not just the card: the
        // transcript's blank margins are still where a click would otherwise
        // land, and a click is not an answer.
        ui.mount(UiKey::TrustReview, body);
    }
    // The transcript draw is the only consumer of the height cache; restore
    // it immediately so the rest of the frame sees the refreshed entries.
    app.threads.layout_height_cache = height_cache;
    if app.threads.search.active && transcript_render.input_rect.y > 0 {
        // The find bar replaces the hint line's row, so it too must sit on the
        // frame's page rather than the palette's base page.
        let theme = transcript_render.paint.theme();
        let bar_rect = graticule::layout::Rect::new(
            transcript_render.input_rect.x,
            transcript_render.input_rect.y.saturating_sub(1),
            transcript_render.input_rect.width,
            1,
        );
        let match_info = if app.threads.search.query.trim().is_empty() {
            String::new()
        } else if app.threads.search.matches.is_empty() {
            "  [0 matches]".to_string()
        } else {
            format!(
                "  [{}/{}]",
                app.threads.search.current + 1,
                app.threads.search.matches.len()
            )
        };
        let line = graticule::Line::from(vec![
            graticule::Span::styled(
                " Find: ",
                graticule::Style::default()
                    .fg(theme.affordance_fg)
                    .add_modifier(graticule::Modifier::BOLD),
            ),
            graticule::Span::styled(
                format!("{}█", app.threads.search.query),
                graticule::Style::default().fg(theme.user_fg),
            ),
            graticule::Span::styled(match_info, graticule::Style::default().fg(theme.muted())),
            graticule::Span::styled(
                "   Enter next  Shift-Enter prev  Esc close",
                graticule::Style::default().fg(theme.muted()),
            ),
        ]);
        f.render_widget(
            &mut graticule::Paragraph::new(line)
                .style(graticule::Style::default().bg(theme.panel())),
            bar_rect,
        );
    }
    for (key, rect) in &transcript_render.footer.rows {
        let key = match key {
            render::FooterRowId::TopGap => continue,
            render::FooterRowId::ActivityStrip => UiKey::Activity,
            render::FooterRowId::Composer => UiKey::Composer,
            render::FooterRowId::ModelBar => UiKey::ModelBar,
        };
        ui.mount(key, *rect);
    }
    if let Some(rect) = transcript_render.tab_bar_rect {
        ui.mount(UiKey::TabBar, rect);
    }
    for (idx, tab_rect) in &transcript_render.tab_rects {
        ui.mount(UiKey::TabBarItem(*idx), *tab_rect);
    }
    mount_tab_lifecycle_rects(
        ui,
        &transcript_render.tab_close_rects,
        transcript_render.tab_add_rect,
    );
    if let Some(rect) = transcript_render.tab_prev_rect {
        ui.mount(UiKey::TabBarPrev, rect);
    }
    if let Some(rect) = transcript_render.tab_next_rect {
        ui.mount(UiKey::TabBarNext, rect);
    }
    if let Some(rect) = transcript_render.tab_overflow_rect {
        ui.mount(UiKey::TabBarOverview, rect);
    }
    if let Some(rect) = transcript_render.tab_notices_rect {
        ui.mount(UiKey::NoticesBadge, rect);
    }
    if let Some(rect) = transcript_render.tab_help_rect {
        ui.mount(UiKey::TabBarHelp, rect);
    }
    if let Some(rect) = transcript_render.scene_bar_rect {
        ui.mount(UiKey::SceneBar, rect);
    }
    if let Some(rect) = transcript_render.scene_nav_rects.back {
        ui.mount(UiKey::SceneHistoryBack, rect);
    }
    if let Some(rect) = transcript_render.scene_nav_rects.forward {
        ui.mount(UiKey::SceneHistoryForward, rect);
    }
    for (idx, crumb_rect) in &transcript_render.scene_nav_rects.crumbs {
        ui.mount(UiKey::SceneBreadcrumb(*idx), *crumb_rect);
    }
    if let Some(rect) = layout_map.transcript_content_rect() {
        ui.mount(UiKey::Transcript, rect);
    }

    transcript_render
}

/// Mount the TabBar's two lifecycle affordances: the hovered pill's close mark
/// and the trailing add-tab button (ADR-0235).
///
/// They are mounted **after** the pills — same layer, later declaration — so the
/// close mark wins the hit test on its own column while the rest of the pill
/// stays a tab-switch target. Only the rects the draw actually painted are
/// mounted: an affordance that is not on screen is not clickable, and a hit
/// target with nothing painted is the phantom click region ADR-0219 deleted.
fn mount_tab_lifecycle_rects(
    ui: &mut crate::shell::ui::ComponentTree,
    close_rects: &[(usize, graticule::Rect)],
    add_rect: Option<graticule::Rect>,
) {
    for (idx, rect) in close_rects {
        ui.mount(UiKey::TabBarClose(*idx), *rect);
    }
    if let Some(rect) = add_rect {
        ui.mount(UiKey::TabBarAdd, rect);
    }
}

/// Footer hint family: the input-action hint line, with model, provider,
/// reasoning-effort, and context-window metadata on the right.
fn draw_model_bar_surface(
    app: &App,
    f: &mut graticule::Frame<'_>,
    viewed_session_id: &str,
    ui: &mut crate::shell::ui::ComponentTree,
    slot: ComposerSlot,
) {
    let hint_rect = slot.hint_rect;
    // The bar is the last row of the frame, so it sits on the frame's page — not on
    // the palette's base page. Painting it from `app.surfaces.theme` while the
    // transcript plane owns the keyboard would draw an unlifted strip along the
    // bottom edge, which is a hard edge with nothing to explain it.
    let theme = slot.paint.theme();
    let viewed_chrome = app.viewed_chrome();
    let chrome_hidden = !app.current_scene().is_chat_pane();
    // The input-action hint bar (with model/context metadata on
    // the right) lives directly below the input box. It is drawn
    // before the composer because it borrows `view_messages` (an
    // immutable borrow of `app`) while `draw_composer` needs a
    // mutable borrow of `app.composer.input_scroll`.
    // The permission sheet takes over the hint line as well as the
    // input box, so suppress the hint bar while it is open.
    if !chrome_hidden
        && hint_rect.height > 0
        && app.active_sheet() != Some(crate::shell::sheet::SheetKind::Permission)
    {
        // Resolve the active thread's effective reasoning effort for the hint
        // bar's `◆ {effort}` tag from the thread's own server-projected
        // `(current_effort, current_thinking)` (ADR-0277 `[INV-THREAD-TUNING-03]`).
        // Never derived from the global `/models` picker so concurrent threads
        // sharing the same model stay visually independent.
        let active_provider_row = app
            .surfaces
            .provider_picker
            .rows
            .iter()
            .find(|row| row.id == app.threads.current_provider);
        // The `@<instance>` suffix after the model name — the
        // instance's display name, so identical models served by
        // different instances stay attributable.
        let hint_instance = active_provider_row.map(|row| row.name.as_str());
        // The catalog resolved this route's label once (ADR-0081); the bar
        // draws it name-first and falls back to the wire id. Projections never
        // re-derive typography — a namespaced relay id like
        // `deepseek/deepseek-v4.1-flash` must read `DeepSeek V4.1 Flash` here
        // exactly as it does in the picker.
        let hint_label = app
            .active_model_info()
            .and_then(|info| info.name.as_deref())
            .filter(|label| !label.is_empty());
        let hint_reasoning = effective_reasoning_effort(app);
        let active_info = app.active_model_info();
        let in_models = active_provider_row
            .is_none_or(|row| row.models.iter().any(|m| m == &app.threads.current_model));
        let model_usable = active_info
            .and_then(|info| info.availability.as_ref())
            .is_none_or(|avail| avail.usable);
        let model_available = in_models && model_usable;
        let busy = app.session.running_sessions.contains(viewed_session_id);
        let _ = busy; // keys-row input; consumed by the composer draw below
        // `/retry` affordance: offered exactly while the viewed
        // session has a stopped round parked for retry — mirrored from the
        // session-scoped harness snapshot into `SessionChrome`, never
        // re-derived by scanning the transcript (an error notice can follow
        // a completed round, and a compaction can drop the notice entirely).
        let can_retry = !busy && viewed_chrome.can_retry;
        let _ = can_retry; // retry affordance now renders on the composer keys row
        let model_bar_rects = ui.paint(f, UiKey::ModelBar, |f| {
            render::draw_model_bar(
                f,
                hint_rect,
                render::ModelBarProps {
                    current_model: &app.threads.current_model,
                    model_label: hint_label,
                    model_available,
                    provider_name: hint_instance,
                    reasoning_effort: hint_reasoning,
                    context_tokens: app.telemetry.context_tokens.map(|snapshot| snapshot.tokens),
                    context_window: app.active_model_context_window(),
                    cost_nano_usd: Some(app.viewed_chrome().session_cost_nano_usd),
                },
                theme,
                render::ModelBarKeys {
                    telemetry: app
                        .surfaces
                        .key_overrides
                        .effective_binding(crate::shell::keymap::CommandId::OpenThreadStats),
                    connection: app.surfaces.key_overrides.effective_binding(
                        crate::shell::keymap::CommandId::OpenActiveConnectionDetail,
                    ),
                },
            )
        });
        for (key, rect) in [
            (UiKey::Context, model_bar_rects.context),
            (UiKey::Connection, model_bar_rects.connection),
        ] {
            if let Some(rect) = rect {
                ui.mount(key, rect);
            }
        }
    }
}

/// Composer family: the inline permission sheet that replaces the composer
/// slot, or the live composer (resolved-command highlighting, ghost text,
/// hints, images, and pastes).
fn draw_composer_surface(
    app: &mut App,
    f: &mut graticule::Frame<'_>,
    viewed_session_id: &str,
    ui: &mut crate::shell::ui::ComponentTree,
    layout_map: &mut LayoutMap,
    slot: ComposerSlot,
) {
    let input_rect = slot.input_rect;
    let hint_rect = slot.hint_rect;
    // The composer panel, the permission sheet, and the interaction sheets all
    // occupy the footer slot of the same frame, so they paint on its page. The
    // panel's active/inactive pair is defined *relative to the page*; drawing it
    // from the base palette would put the recessed (inactive) panel above the lifted
    // page — the exact inversion this amendment removes.
    let theme = slot.paint.theme();
    let viewed_chrome = app.viewed_chrome();
    let has_overlay = app.surfaces.surfaces.active_overlay().is_some();
    let chrome_hidden = !app.current_scene().is_chat_pane();
    let scene_owns_caret =
        app.caret_visible() && app.caret_owner() == crate::shell::CaretOwner::Composer;
    // The input box is only shown when no overlay modal is open. The
    // `focused` flag drops the panel to its dim "blurred" palette and
    // hides the caret whenever keyboard focus is on the thread
    // stream (Browse zone), so the user can see at a glance which
    // surface the next keypress will land on. A pending permission
    // request replaces the composer with the inline permission sheet.
    if !chrome_hidden {
        if app.active_sheet() == Some(crate::shell::sheet::SheetKind::Permission) {
            if let Some(request) = app.human.pending_permission.as_ref() {
                // Extend the slot down by the composer/hint gap plus
                // the hint-line height so the sheet also covers
                // (replaces) the bar below the input.
                let permission_rect = graticule::Rect::new(
                    input_rect.x,
                    input_rect.y,
                    input_rect.width,
                    input_rect.height
                        + nuo_ui_primitives::design::COMPOSER_HINT_GAP_ROWS
                        + hint_rect.height,
                );
                let max_scroll = render::draw_permission_sheet(
                    f,
                    ui,
                    request,
                    app.surfaces.modal_index,
                    app.human.permission_confirm_always,
                    app.human.permission_show_details,
                    app.human.permission_scroll,
                    app.human.pending_permission_depth,
                    permission_rect,
                    // The sheet replaces the composer *in the footer slot of this
                    // frame*, so it paints on the frame's page. Handing it the base
                    // palette would draw one unlifted panel inside a lifted frame —
                    // the same seam, one surface smaller.
                    theme,
                    &app.threads.selection,
                    layout_map,
                );
                app.human.permission_max_scroll = max_scroll;
                app.human.permission_scroll = app
                    .human
                    .permission_scroll
                    .min(app.human.permission_max_scroll);
            }
        } else if matches!(
            app.active_dialog(),
            Some(DialogKind::Connections | DialogKind::Models)
        ) || app.surfaces.surfaces.contains_sheet(SheetKind::ModelEditor)
            || app
                .surfaces
                .surfaces
                .contains_sheet(SheetKind::CustomProvider)
        {
            // These modals borrow the input line as their own field
            // (filter / key+model / history-query), so the composer
            // underneath would only duplicate the same `app.composer.input` the
            // modal already shows — and, since both are bound to the
            // one buffer, would read as a second live input field
            // accepting the same keystrokes. Its rect stays mounted
            // (so the footer layout is stable) but is left as recessed
            // surface — the dim pass darkens it like the rest of the
            // background. For the editor's key field the composer would
            // also panic: the masked key's byte cursor is computed
            // against the unmasked string.
        } else if !app.in_subagent_view() {
            // The composer stays mounted for the dim-recess modals
            // (Help / Session /
            // Activity) so the footer layout doesn't shift when the
            // overlay opens or closes; the recess pass darkens it in
            // place with the rest of the surface. When a transcript
            // pane holds the keyboard (Shift-Tab), the composer drops
            // to its dim "blurred" palette and hides the caret so the
            // user can see at a glance that the next keypress targets
            // the transcript. A composer-plane act (Shift-Tab back, a click into
            // the box) re-brightens it immediately.
            //
            // `show_caret` comes straight from the single source of
            // truth (`App::caret_visible`): in this branch the composer
            // is the only possible caret surface (the caret-owning
            // modals are handled by the `skip` branch above, and subagent
            // zoom is excluded by the `!in_subagent_view` gate), so
            // `caret_visible` reduces to "no step focus, no selection"
            // — exactly the old hand-rolled condition, without the risk
            // of drifting from the hide/show state machine.
            // Both transcript sub-states (a highlighted entry, browse
            // attention after a click) dim the composer panel, because both
            // mean the same thing to the keyboard: the transcript owns it
            // (ADR-0145).
            let active_extension = app.active_composer_extension();
            // One question, one answer: does the transcript plane own the
            // keyboard? Project landing has no transcript stream, so empty
            // messages always keep composer focus lit and live.
            let transcript_owns_keyboard =
                !app.focused_messages().is_empty() && app.threads.focus.is_transcript();
            let show_caret = scene_owns_caret && !transcript_owns_keyboard;
            let composer_focused = !transcript_owns_keyboard
                && (!has_overlay || scene_owns_caret || active_extension.is_some());
            // A fully-typed known `/command` is painted in bold +
            // accent color so it reads as a resolved command
            // rather than prose; an unmatched `/`-prefix keeps
            // the normal text color.
            let slash_len =
                resolved_slash_command_len(&app.composer.input, &app.composer.command_catalog);
            let byte_cursor = app.byte_cursor();
            let image_count = app.composer.pending_images.len();
            let paste_count = app.composer.pending_text_pastes.len();
            // Compose-target derivation happens while `&app` borrows are
            // still immutable; the result is an owned value the composer can
            // consume after taking its mutable borrows.
            let busy = app.session.running_sessions.contains(viewed_session_id);
            let history_active =
                app.active_dialog() == Some(crate::shell::surfaces::DialogKind::HistorySearch);
            let (display_input, display_cursor, recall_draft_saved) = if history_active {
                let q = &app
                    .surfaces
                    .surfaces
                    .dlg::<crate::shell::surfaces::HistorySearchDialog>()
                    .query;
                let has_draft = !app.composer.input.is_empty()
                    || !app.composer.pending_images.is_empty()
                    || !app.composer.pending_text_pastes.is_empty();
                (q.text.clone(), q.cursor.min(q.text.len()), has_draft)
            } else {
                (
                    app.composer.input.clone(),
                    byte_cursor,
                    !app.composer.stashed_draft.is_empty(),
                )
            };
            let composer_hints = {
                use crate::shell::composer_hints::{ComposerHints, compose_target_for_extension};
                ComposerHints {
                    compose_target: compose_target_for_extension(
                        busy,
                        Some(app.composer.composer_send_mode),
                        slash_len.is_some() || app.composer.input.starts_with('/'),
                        active_extension,
                        app.composer.history_index.is_some(),
                    ),
                    can_retry: !busy && viewed_chrome.can_retry,
                    history_recall: app.history_recall_badge(),
                    recall_draft_saved,
                    toggle_mode_key: app
                        .surfaces
                        .surface_overrides
                        .effective_binding(crate::shell::keymap::SurfaceVerb::ToggleSendMode),
                    focused_entry: app.focused_entry_kind(),
                }
            };
            let history_ghost: Option<String> = if history_active {
                let ranked = app.history_rows();
                let idx = app
                    .surfaces
                    .surfaces
                    .dlg::<crate::shell::surfaces::HistorySearchDialog>()
                    .index;
                let pick = ranked.get(idx).or_else(|| ranked.first());
                pick.and_then(|(orig_idx, _)| app.composer.input_history.get(*orig_idx))
                    .map(|e| e.text.clone())
            } else {
                None
            };
            let composer_options = render::ComposerDrawOptions {
                focused: composer_focused,
                show_caret,
                follow_caret: app.composer.input_scroll_follow_cursor,
                record: true,
                image_count,
                paste_count,
                hints: composer_hints,
                ghost_text: history_ghost.as_deref(),
            };
            let composer_text = ComposerText {
                input: &display_input,
                byte_cursor: display_cursor,
            };
            match slash_len {
                Some(len) if !history_active => render::draw_composer_highlighted(
                    ComposerProps {
                        frame: f,
                        input_rect,
                        theme,
                        layout_map,
                        input_scroll: &mut app.composer.input_scroll,
                        selection: &app.threads.selection,
                    },
                    composer_text,
                    composer_options,
                    len,
                ),
                _ if app.composer.input_scroll_follow_cursor => render::draw_composer(
                    ComposerProps {
                        frame: f,
                        input_rect,
                        theme,
                        layout_map,
                        input_scroll: &mut app.composer.input_scroll,
                        selection: &app.threads.selection,
                    },
                    composer_text,
                    composer_focused,
                    show_caret,
                    true,
                    image_count,
                    paste_count,
                    composer_options.hints,
                ),
                _ => render::draw_composer_with_options(
                    ComposerProps {
                        frame: f,
                        input_rect,
                        theme,
                        layout_map,
                        input_scroll: &mut app.composer.input_scroll,
                        selection: &app.threads.selection,
                    },
                    composer_text,
                    composer_options,
                ),
            }
        }
    }
}

/// Persist the transcript pass's frame measurements back onto `app` for the
/// next iteration and click routing, and mount the sticky header target.
fn persist_transcript_layout(
    app: &mut App,
    ui: &mut crate::shell::ui::ComponentTree,
    transcript: &render::StageRender,
) {
    app.threads.content_lines = transcript.content_lines;
    app.viewport.view_height = transcript.view_height;
    app.threads.max_scroll = transcript
        .content_lines
        .saturating_sub(transcript.view_height as usize);
    // The draw reports whether a TabBar hover reveal is mid-pass; the loop folds
    // it into `animating` so the pass finishes and then stops costing frames
    // (ADR-0235 `[INV-TAB-15]`). A full-screen scene's own draw overwrites this
    // below, because its TabBar is the one on screen.
    app.surfaces.tab_reveal_active = transcript.tab_reveal_active;
    app.surfaces.tab_shimmer_active = transcript.tab_shimmer_active;
    // Hit-test rects for the footer bars, resolved from the one registry the
    // renderer placed this frame (`TranscriptRender::footer`) — one source
    // of truth instead of per-bar plumbing.
    // The composer panel's own rect, for the spatial mouse router (wheel
    // ticks and selection edge-autoscroll inside the box drive the input's
    // viewport, not the transcript). Zero-height / absent rows resolve to
    // `None` — a collapsed or hidden composer owns no pointer cell.
    match &transcript.sticky {
        Some(info) => {
            app.threads.sticky_step = Some(info.message_idx);
            ui.mount(UiKey::Sticky, info.rect);
            app.threads.sticky_summary_line = Some(info.summary_line);
        }
        None => {
            app.threads.sticky_step = None;
            app.threads.sticky_summary_line = None;
        }
    }
}

/// Interaction sheets family: the AI-initiated question and input-injection
/// sheets sit in the composer slot while the transcript stays live.
fn draw_interaction_sheets(
    app: &App,
    f: &mut graticule::Frame<'_>,
    ui: &mut crate::shell::ui::ComponentTree,
    slot: ComposerSlot,
) {
    let input_rect = slot.input_rect;
    let hint_rect = slot.hint_rect;
    // The interaction sheets replace the composer in the same slot, on the same
    // page as the frame around them.
    let theme = slot.paint.theme();
    let chrome_hidden = !app.current_scene().is_chat_pane();
    let overlay_owns_caret =
        app.caret_visible() && app.caret_owner() == crate::shell::CaretOwner::Overlay;
    // Interaction sheets: the AI-initiated sheets occupy the
    // composer slot — the same bottom edge, extended over the hint bar —
    // while the transcript behind them stays live. The question and
    // input-injection sheets paint their own panel over the composer's
    // slot; the permission sheet replaced the slot entirely above.
    if !chrome_hidden {
        match app.active_sheet() {
            Some(crate::shell::sheet::SheetKind::Question) => {
                if let Some(ref qmodel) = app.human.question {
                    let question_rect = graticule::Rect::new(
                        input_rect.x,
                        input_rect.y,
                        input_rect.width,
                        input_rect.height
                            + nuo_ui_primitives::design::COMPOSER_HINT_GAP_ROWS
                            + hint_rect.height,
                    );
                    let props = crate::shell::overlays::ask_user::AskUserProps {
                        request: qmodel.request().clone(),
                        queue_depth: app.human.pending_question_depth,
                        follow_highlight: app.human.question_modal_follow,
                        show_caret: overlay_owns_caret,
                    };
                    let state = crate::shell::overlays::ask_user::AskUserState {
                        model: qmodel.clone(),
                        scroll: app.human.question_scroll,
                    };
                    crate::shell::overlays::ask_user::AskUser::render_with_tree(
                        &props,
                        &state,
                        f,
                        ui,
                        question_rect,
                        theme,
                    );
                }
            }
            Some(crate::shell::sheet::SheetKind::InputInjection) => {
                if let Some(ref req) = app.human.pending_input {
                    ui.mount(
                        UiKey::Sheet(crate::shell::sheet::SheetKind::InputInjection),
                        input_rect,
                    );
                    render::draw_input_injection(
                        f,
                        req,
                        &app.human.stdin_input,
                        app.human.stdin_cursor,
                        input_rect,
                        theme,
                    );
                }
            }
            _ => {}
        }
    }
}

/// Completion family: the slash-command / `@path` mention popup anchored to
/// the active trigger token.
fn draw_completion_popup(
    app: &mut App,
    f: &mut graticule::Frame<'_>,
    mut ui: &mut crate::shell::ui::ComponentTree,
    layout_map: &mut LayoutMap,
    slot: ComposerSlot,
) {
    let input_rect = slot.input_rect;
    // Completion menu: slash commands or `@path` file mentions.
    // Honors `completion_dismissed` so Esc / Enter-commit keep the
    // popup hidden until the next edit clears the latch. Also
    // suppressed for a fully-typed command whose exact match is the
    // text already in the box — that is a *resolved* state (the
    // composer paints it bold + accent), the popup has nothing left
    // to offer, and ↑/↓ keep walking history instead of cycling a
    // single pinned row.
    if app.surfaces.surfaces.active_overlay().is_none()
        && app.active_sheet().is_none()
        && !app.composer.completion_dismissed
        && app.completion_kind() != CompletionKind::None
    {
        let completions = app.completions();
        // Anchor pass (the frame-side twin of the event loop's pre-compute):
        // any state change that bypassed a keystroke — a paste, an async
        // project-scan landing, a modal teardown — still lands here, so this
        // is the last line of defense keeping "popup visible ⇒ one row
        // highlighted" true. A freshly opened menu starts at its first
        // candidate; a stale index clamps; nothing visible clears.
        app.anchor_completion_selection(&completions);
        let exact_match = completions.iter().any(|c| {
            c.replace_start == 0
                && c.replace_end == app.composer.input.len()
                && c.label == app.composer.input
        });
        if !completions.is_empty() && !exact_match {
            // Anchor the popup relative to the active trigger token
            // (e.g. the `@` in a mention or `/` command) in both X and Y,
            // tracking the cursor's wrapped row and scroll offset so the menu
            // hovers immediately above the line being typed.
            let anchor = completion_anchor(
                &app.composer.input,
                app.byte_cursor(),
                input_rect,
                app.composer.input_scroll,
                app.completion_kind(),
            );
            render::draw_completion_menu(
                f,
                layout_map,
                Some(&mut ui),
                &completions,
                app.composer.suggestion_index,
                anchor,
                slot.paint.theme(),
            );
        }
    }
}

/// What `overlay` blocks, and therefore what recedes behind it (ADR-0288
/// `[INV-SURFACE-11]`): the whole frame for an app surface; for a thread or
/// scene surface, the tab body beneath the tab strip mounted this frame, so the
/// strip stays at full contrast exactly where it stays live.
fn blocked_extent(
    overlay: OverlaySurface,
    ui: &crate::shell::ui::ComponentTree,
    frame: graticule::Rect,
) -> graticule::Rect {
    if overlay.scope().is_app_modal() {
        return frame;
    }
    // This frame's strip (the pending scene), not the last presented one.
    render::tab_body(frame, ui.clip_of(UiKey::TabBar))
}

/// Recess the live stage surface and dispatch to the active overlay.
fn draw_recessed_surface(
    app: &mut App,
    f: &mut graticule::Frame<'_>,
    viewed_session_id: &str,
    ui: &mut crate::shell::ui::ComponentTree,
    layout_map: &mut LayoutMap,
    transcript: &render::StageRender,
) -> SurfaceDraw {
    let overlay = app.surfaces.surfaces.active_overlay();
    let recess = match overlay {
        None | Some(OverlaySurface::Dialog(DialogKind::HistorySearch)) => Recess::None,
        Some(_) => Recess::Dim,
    };
    let blocked = overlay.map_or(f.area(), |o| blocked_extent(o, ui, f.area()));
    ui.mount(UiKey::Backdrop, blocked);
    // The recess pass operates on the frame that is already painted, so it takes the
    // frame's own contract: on a lifted frame the dim factor is unchanged (it is not a
    // colour) but a takeover fills with the lifted backdrop, so the two never disagree
    // about which page level the modal replaced.
    render::recess_backdrop(f, blocked, recess, transcript.paint.theme());

    if let Some(overlay) = app.surfaces.surfaces.active_overlay() {
        let activity_height =
            render::footer_rect(&transcript.footer, render::FooterRowId::ActivityStrip)
                .map_or(0, |r| r.height);
        SurfaceDraw {
            modal_rect: draw_active_overlay(
                app,
                f,
                viewed_session_id,
                ui,
                layout_map,
                overlay,
                Some(transcript.input_rect),
                activity_height,
                transcript.paint.theme(),
            ),
            dashboard_list_body_height: None,
        }
    } else {
        SurfaceDraw {
            modal_rect: None,
            dashboard_list_body_height: None,
        }
    }
}

/// Overlay family: dialogs (the `?` keys view or the entity's own view) and
/// provider sheets. Returns the panel rect the renderer painted, used for
/// modal-body sizing and backdrop hit-testing.
#[allow(clippy::too_many_arguments)]
fn draw_active_overlay(
    app: &mut App,
    f: &mut graticule::Frame<'_>,
    viewed_session_id: &str,
    mut ui: &mut crate::shell::ui::ComponentTree,
    layout_map: &mut LayoutMap,
    overlay: OverlaySurface,
    input_rect: Option<graticule::Rect>,
    activity_height: u16,
    theme: &render::Theme,
) -> Option<graticule::Rect> {
    let overlay_owns_caret =
        app.caret_visible() && app.caret_owner() == crate::shell::CaretOwner::Overlay;
    let spinner_phase = (app.viewport.spinner_epoch.elapsed().as_millis() / 100) as usize;

    match overlay {
        OverlaySurface::Dialog(d) if app.dialog_keys() => {
            let app_ctx = crate::shell::palette::PaletteContext::capture(app);
            Some(render::draw_dialog_keys(
                f,
                d,
                app.surfaces.surfaces.dialogs.keys_scroll_mut(d),
                &app_ctx,
                theme,
                &app.threads.selection,
                layout_map,
            ))
        }
        OverlaySurface::Dialog(_) => {
            // Route through the encapsulated entity's `DialogView::render`
            // (ADR-0035 §1). The entity is taken out of its stack entry so
            // it can render against a disjoint `&App` borrow, then put back.
            if let Some(mut ent) = app.surfaces.surfaces.take_active_view() {
                let startup_picker =
                    app.surfaces.startup_overlay == crate::shell::StartupOverlay::SessionsPicker;
                let available = render::tab_body(f.area(), ui.clip_of(UiKey::TabBar));
                let rect = {
                    let mut ctx = crate::shell::surfaces::DialogRenderCtx {
                        app,
                        layout_map,
                        selection: &app.threads.selection,
                        theme,
                        spinner_phase,
                        viewed_session_id,
                        startup_picker,
                        input_rect,
                        activity_height,
                        overlay_owns_caret,
                    };
                    ent.render(f, available, &mut ctx)
                };
                app.surfaces.surfaces.put_active_view(ent);
                rect
            } else {
                None
            }
        }
        OverlaySurface::Sheet(s) => match s {
            SheetKind::ModelEditor => {
                if let Some(target) = app.provider_editor.editor_target.as_deref()
                    && (target.starts_with("web_credential:")
                        || target.starts_with("web_endpoint:"))
                {
                    let endpoint = target.starts_with("web_endpoint:");
                    Some(render::draw_web_value_editor(
                        f,
                        &format!("Configure {}", app.provider_editor.editor_model),
                        if endpoint { "Endpoint" } else { "API token" },
                        &app.composer.input,
                        app.composer.cursor_position,
                        !endpoint,
                        overlay_owns_caret,
                        theme,
                    ))
                } else {
                    let title = if app.provider_editor.editor_model_settings_only {
                        app.provider_editor.editor_model.clone()
                    } else {
                        app.provider_editor
                            .editor_target
                            .as_deref()
                            .and_then(|id| {
                                app.surfaces
                                    .provider_picker
                                    .rows
                                    .iter()
                                    .find(|r| r.id == id)
                            })
                            .map(|r| r.name.clone())
                            .unwrap_or_else(|| "model".to_string())
                    };
                    let effort = app
                        .provider_editor
                        .editor_model_settings_only
                        .then_some(app.provider_editor.editor_effort.as_str());
                    // The ladder captured from the snapshot when the editor
                    // opened. Deliberately NOT re-derived with
                    // `resolve_model`: this binary does not link
                    // `nuo-providers`, so the provider baseline tables are
                    // absent and a client-side resolve returns an empty
                    // ladder — which collapsed the node slider to the
                    // value-only row. Empty stays empty (a route with no
                    // effort knob keeps the value-only fallback).
                    let effort_levels: Vec<String> =
                        if app.provider_editor.editor_model_settings_only {
                            app.provider_editor.editor_effort_levels.clone()
                        } else {
                            Vec::new()
                        };
                    let thinking = app
                        .provider_editor
                        .editor_model_settings_only
                        .then_some(app.provider_editor.editor_thinking)
                        .filter(|_| app.provider_editor.editor_thinking_available);
                    let overrides = app.provider_editor.editor_model_settings_only.then_some((
                        app.provider_editor.editor_vision_override,
                        app.provider_editor.editor_tool_override,
                    ));
                    Some(render::draw_model_editor(
                        f,
                        &title,
                        &app.composer.input,
                        app.composer.cursor_position,
                        !app.provider_editor.editor_model_settings_only,
                        app.provider_editor.editor_field,
                        overlay_owns_caret,
                        effort,
                        &effort_levels,
                        thinking,
                        overrides,
                        theme,
                    ))
                }
            }
            SheetKind::ProviderPreset => Some(render::draw_preset_chooser(
                app.provider_editor.preset_choice,
                f,
                theme,
                &mut app.provider_editor.preset_scroll,
            )),
            SheetKind::OAuthPending => {
                let title: &'static str = match &app.provider_editor.custom_auth {
                    nuo_protocol::ConnectionAuth::Negotiated { provider } => {
                        match provider.as_ref() {
                            "chatgpt" => "ChatGPT Subscription",
                            "copilot" => "Copilot",
                            "xai" => "xAI",
                            "google-antigravity" => "Google Antigravity",
                            "qoder" => "Qoder",
                            _ => "Subscription",
                        }
                    }
                    nuo_protocol::ConnectionAuth::Static => "OAuth",
                };
                Some(render::draw_oauth_pending(
                    title,
                    &app.provider_editor.oauth_pending_message,
                    &app.provider_editor.oauth_pending_url,
                    &app.provider_editor.oauth_pending_user_code,
                    app.provider_editor.oauth_pending_error.as_deref(),
                    app.provider_editor.oauth_selected_item,
                    f,
                    theme,
                    &mut app.provider_editor.oauth_scroll,
                    Some(&mut ui),
                    &app.threads.selection,
                    layout_map,
                ))
            }
            SheetKind::CustomProvider => {
                let editing = app.custom_is_editing();
                let title = if editing {
                    format!("Edit — {}", app.provider_editor.custom_name)
                } else {
                    crate::provider_label_for(app.provider_editor.custom_provider_id.as_deref())
                };
                let protocol_display = app
                    .provider_editor
                    .custom_protocol_wire
                    .parse::<nuo_protocol::WireProtocol>()
                    .map(|p| p.display_name())
                    .unwrap_or(&app.provider_editor.custom_protocol_wire);
                let budget_display = match &app.provider_editor.custom_budget {
                    nuo_protocol::ConnectionBudget::Remote => "Remote (Upstream)".to_string(),
                    nuo_protocol::ConnectionBudget::Local { limit, period, .. } => {
                        format!("Local ({}, {})", limit.format_usd(), period.label())
                    }
                };
                Some(render::draw_custom_provider_editor(
                    render::CustomEditorProps {
                        fields: &app.provider_editor.custom_fields,
                        field: app.provider_editor.custom_field,
                        editing,
                        custom: app.provider_editor.custom_provider_id.as_deref()
                            == Some(nuo_view::providers::CUSTOM_TEMPLATE.id),
                        title: &title,
                        name_buf: &app.provider_editor.custom_name,
                        base_url_buf: &app.provider_editor.custom_base_url,
                        token_buf: &app.provider_editor.custom_token,
                        model_buf: &app.provider_editor.custom_model,
                        protocol_display,
                        budget_display: &budget_display,
                        url_hint: &app.provider_editor.custom_url_hint,
                        input: &app.composer.input,
                        cursor_position: app.composer.cursor_position,
                    },
                    f,
                    theme,
                    &mut app.provider_editor.custom_scroll,
                    overlay_owns_caret,
                ))
            }
            _ => None,
        },
    }
}

/// Full-screen scene family: dashboard/host list, settings, and the command
/// log. The dashboard additionally reports its true list-body height.
fn draw_scene(
    app: &mut App,
    f: &mut graticule::Frame<'_>,
    viewed_session_id: &str,
    ui: &mut crate::shell::ui::ComponentTree,
    layout_map: &mut LayoutMap,
) -> SurfaceDraw {
    let scene_unread_faults = if app.has_unread_notice_fault() {
        app.unread_notices()
    } else {
        0
    };
    // Hoisted before the per-scene draws below: several of them take a mutable
    // borrow of `app` (the diff viewer's state, the composer), and the hover
    // fact is one frame-stable value shared by every page renderer.
    let tab_hover = tab_hover_projection(app);
    let tab_items = project_tab_items(app);
    let server_lifecycle = select_server_lifecycle_status(
        app.link.link_down,
        &app.link.phase,
        app.link.phase_since.elapsed(),
        &app.session.server_phase,
        app.session.server_phase_since.elapsed(),
    );
    let scene_prompt_owns_caret =
        app.caret_visible() && app.caret_owner() == crate::shell::CaretOwner::Scene;
    let mut dashboard_list_body_height: Option<u16> = None;
    let modal_rect = match app.current_scene() {
        SceneKind::Dashboard => {
            let rects = render::draw_dashboard(
                f,
                crate::shell::overlays::dashboard::DashboardProps {
                    rows: &app.session.host_sessions,
                    selected: app
                        .surfaces
                        .modal_index
                        .min(app.session.host_sessions.len().saturating_sub(1)),
                    focus: app.surfaces.host_focus,
                    list_scroll: &mut app.surfaces.host_scroll,
                    list_follow: app.surfaces.host_modal_follow,
                    detail_scroll: &mut app.surfaces.host_detail_scroll,
                    log: &app.viewport.host_console_log,
                    prompting: app.surfaces.host_prompting,
                    prompt_create_new: app.surfaces.host_prompt_new,
                    prompt_text: &app.composer.input,
                    cursor_position: app.composer.cursor_position,
                    current_session_id: viewed_session_id,
                    show_caret: scene_prompt_owns_caret,
                    tab_bar: Some(render::TabBarProps {
                        items: &tab_items,
                        active_tab: app.surfaces.surfaces.active_tab_index(),
                        unread_faults: scene_unread_faults,
                        ..tab_hover
                    }),
                    filter: &app.surfaces.dashboard_filter,
                    filtering: app.surfaces.dashboard_filtering,
                    view_usage: app.surfaces.dashboard_view_usage,
                    usage_report: app.telemetry.usage_stats.as_ref(),
                    usage_loading: app.telemetry.usage_loading,
                    usage_scroll: app.telemetry.usage_scroll,
                    lifecycle_status: server_lifecycle.as_deref(),
                },
                &app.surfaces.theme,
            );
            dashboard_list_body_height = Some(rects.list_body.height);
            if let Some(rect) = rects.tab_bar_rect {
                ui.mount(UiKey::TabBar, rect);
            }
            for (idx, tab_rect) in &rects.tab_rects {
                ui.mount(UiKey::TabBarItem(*idx), *tab_rect);
            }
            mount_tab_lifecycle_rects(ui, &rects.tab_close_rects, rects.tab_add_rect);
            if let Some(rect) = rects.tab_prev_rect {
                ui.mount(UiKey::TabBarPrev, rect);
            }
            if let Some(rect) = rects.tab_next_rect {
                ui.mount(UiKey::TabBarNext, rect);
            }
            if let Some(rect) = rects.tab_overflow_rect {
                ui.mount(UiKey::TabBarOverview, rect);
            }
            if let Some(rect) = rects.tab_notices_rect {
                ui.mount(UiKey::NoticesBadge, rect);
            }
            if let Some(rect) = rects.tab_help_rect {
                ui.mount(UiKey::TabBarHelp, rect);
            }
            app.surfaces.tab_reveal_active = rects.tab_reveal_active;
            app.surfaces.tab_shimmer_active = rects.tab_shimmer_active;
            if let Some(preview_id) = &app.surfaces.host_preview {
                let row = app
                    .session
                    .host_sessions
                    .iter()
                    .find(|r| &r.id == preview_id);
                render::draw_session_preview(
                    f,
                    row,
                    &mut app.surfaces.host_preview_scroll,
                    &app.surfaces.theme,
                );
            }
            Some(rects.area)
        }
        SceneKind::Settings => {
            let breadcrumbs_str = if app.in_subagent_view() {
                "Main › Subagent › Settings"
            } else {
                "Main › Settings"
            };
            let rects = render::draw_settings_view(
                f,
                render::SettingsProps {
                    category_index: app.surfaces.config_category,
                    detail_index: app.surfaces.config_detail_index,
                    hover_index: app.surfaces.config_hover_index,
                    focus: app.surfaces.config_focus,
                    color_scheme: &app.surfaces.color_scheme,
                    custom_color_scheme: &app.surfaces.custom_color_scheme,
                    websearch: app.surfaces.websearch_config.as_ref(),
                    workspace: &app.threads.current_workspace,
                    theme_files: &app.surfaces.theme_files,
                    category_scroll: &mut app.surfaces.config_scroll,
                    detail_scroll: &mut app.surfaces.config_detail_scroll,
                    breadcrumbs: Some(breadcrumbs_str),
                    theme: &app.surfaces.theme,
                    profile: &app.surfaces.profile,
                    tui_config: &app.session.tui_config,
                    tab_bar: Some(render::TabBarProps {
                        items: &tab_items,
                        active_tab: app.surfaces.surfaces.active_tab_index(),
                        unread_faults: scene_unread_faults,
                        ..tab_hover
                    }),
                    lifecycle_status: server_lifecycle.as_deref(),
                },
            );
            app.surfaces.config_selected_rect = rects.selected_row_rect;
            if let Some(rect) = rects.tab_bar_rect {
                ui.mount(UiKey::TabBar, rect);
            }
            for (idx, tab_rect) in &rects.tab_rects {
                ui.mount(UiKey::TabBarItem(*idx), *tab_rect);
            }
            mount_tab_lifecycle_rects(ui, &rects.tab_close_rects, rects.tab_add_rect);
            if let Some(rect) = rects.tab_prev_rect {
                ui.mount(UiKey::TabBarPrev, rect);
            }
            if let Some(rect) = rects.tab_next_rect {
                ui.mount(UiKey::TabBarNext, rect);
            }
            if let Some(rect) = rects.tab_overflow_rect {
                ui.mount(UiKey::TabBarOverview, rect);
            }
            if let Some(rect) = rects.tab_notices_rect {
                ui.mount(UiKey::NoticesBadge, rect);
            }
            if let Some(rect) = rects.tab_help_rect {
                ui.mount(UiKey::TabBarHelp, rect);
            }
            app.surfaces.tab_reveal_active = rects.tab_reveal_active;
            app.surfaces.tab_shimmer_active = rects.tab_shimmer_active;
            for (index, cat_rect) in rects.category_rects {
                ui.mount(UiKey::SettingsCategory(index), cat_rect);
            }
            if let Some(row_rect) = rects.selected_row_rect {
                ui.mount(
                    UiKey::SettingsOption(app.surfaces.config_detail_index),
                    row_rect,
                );
            }
            // Full-block pointer targets for every visible row, so the row
            // under the mouse (label *or* description line) lights up. Mounted
            // after the cursor's own target so the taller block wins the hit
            // test; both resolve to the same row index, so the choice is moot.
            for (index, row_rect) in rects.row_rects {
                ui.mount(UiKey::SettingsRow(index), row_rect);
            }
            if let Some((ref mut state, ref mut anchor)) = app.surfaces.config_dropdown {
                if let Some(target_rect) = app.surfaces.config_selected_rect
                    && anchor.placement
                        != nuo_ui_primitives::components::dropdown::DropdownPlacement::CenterScreen
                {
                    anchor.target_rect = target_rect;
                }
                let popup_area = nuo_ui_primitives::components::dropdown::draw_dropdown(
                    f,
                    state,
                    anchor,
                    &app.surfaces.theme,
                    f.area(),
                );
                ui.mount(UiKey::ConfigDropdown, popup_area);
            }
            Some(rects.area)
        }
        SceneKind::CommandLog => {
            // The log reads one step's payload; a log whose step vanished
            // (transcript rebuild) is a stated empty state, not a panic and
            // not a silently blank page.
            let rects = render::draw_command_log_scene(
                f,
                render::LogSceneProps {
                    log: app.threads.command_log.as_ref(),
                    scroll: &mut app.surfaces.command_log_scroll,
                    tab_bar: Some(render::TabBarProps {
                        items: &tab_items,
                        active_tab: app.surfaces.surfaces.active_tab_index(),
                        unread_faults: scene_unread_faults,
                        ..tab_hover
                    }),
                    lifecycle_status: server_lifecycle.as_deref(),
                },
                layout_map,
                &app.surfaces.theme,
            );
            if let Some(rect) = rects.tab_bar_rect {
                ui.mount(UiKey::TabBar, rect);
            }
            for (idx, tab_rect) in &rects.tab_rects {
                ui.mount(UiKey::TabBarItem(*idx), *tab_rect);
            }
            mount_tab_lifecycle_rects(ui, &rects.tab_close_rects, rects.tab_add_rect);
            if let Some(rect) = rects.tab_prev_rect {
                ui.mount(UiKey::TabBarPrev, rect);
            }
            if let Some(rect) = rects.tab_next_rect {
                ui.mount(UiKey::TabBarNext, rect);
            }
            if let Some(rect) = rects.tab_overflow_rect {
                ui.mount(UiKey::TabBarOverview, rect);
            }
            if let Some(rect) = rects.tab_notices_rect {
                ui.mount(UiKey::NoticesBadge, rect);
            }
            if let Some(rect) = rects.tab_help_rect {
                ui.mount(UiKey::TabBarHelp, rect);
            }
            app.surfaces.tab_reveal_active = rects.tab_reveal_active;
            app.surfaces.tab_shimmer_active = rects.tab_shimmer_active;
            // The dashboard's list-body slot stays unset: this scene's scroll
            // is its own field and its page step is derived from the body
            // rect the renderer just clamped against.
            Some(rects.area)
        }
        SceneKind::Diff => {
            let rects = render::draw_diff_scene(
                f,
                render::DiffSceneProps {
                    state: app.threads.diff_viewer.as_mut(),
                    tab_bar: Some(render::TabBarProps {
                        items: &tab_items,
                        active_tab: app.surfaces.surfaces.active_tab_index(),
                        unread_faults: scene_unread_faults,
                        ..tab_hover
                    }),
                    lifecycle_status: server_lifecycle.as_deref(),
                },
                &app.surfaces.theme,
            );
            if let Some(rect) = rects.tab_bar_rect {
                ui.mount(UiKey::TabBar, rect);
            }
            for (idx, tab_rect) in &rects.tab_rects {
                ui.mount(UiKey::TabBarItem(*idx), *tab_rect);
            }
            mount_tab_lifecycle_rects(ui, &rects.tab_close_rects, rects.tab_add_rect);
            if let Some(rect) = rects.tab_prev_rect {
                ui.mount(UiKey::TabBarPrev, rect);
            }
            if let Some(rect) = rects.tab_next_rect {
                ui.mount(UiKey::TabBarNext, rect);
            }
            if let Some(rect) = rects.tab_overflow_rect {
                ui.mount(UiKey::TabBarOverview, rect);
            }
            if let Some(rect) = rects.tab_notices_rect {
                ui.mount(UiKey::NoticesBadge, rect);
            }
            if let Some(rect) = rects.tab_help_rect {
                ui.mount(UiKey::TabBarHelp, rect);
            }
            app.surfaces.tab_reveal_active = rects.tab_reveal_active;
            app.surfaces.tab_shimmer_active = rects.tab_shimmer_active;
            Some(rects.area)
        }
        SceneKind::Help => {
            let rects = crate::shell::overlays::help_scene::draw_help_scene(
                f,
                crate::shell::overlays::help_scene::HelpSceneProps {
                    state: &mut app.surfaces.help_reference,
                    tab_bar: Some(render::TabBarProps {
                        items: &tab_items,
                        active_tab: app.surfaces.surfaces.active_tab_index(),
                        unread_faults: scene_unread_faults,
                        ..tab_hover
                    }),
                    lifecycle_status: server_lifecycle.as_deref(),
                },
                &app.surfaces.theme,
            );
            if let Some(rect) = rects.tab_bar_rect {
                ui.mount(UiKey::TabBar, rect);
            }
            for (idx, tab_rect) in &rects.tab_rects {
                ui.mount(UiKey::TabBarItem(*idx), *tab_rect);
            }
            mount_tab_lifecycle_rects(ui, &rects.tab_close_rects, rects.tab_add_rect);
            if let Some(rect) = rects.tab_prev_rect {
                ui.mount(UiKey::TabBarPrev, rect);
            }
            if let Some(rect) = rects.tab_next_rect {
                ui.mount(UiKey::TabBarNext, rect);
            }
            if let Some(rect) = rects.tab_overflow_rect {
                ui.mount(UiKey::TabBarOverview, rect);
            }
            if let Some(rect) = rects.tab_notices_rect {
                ui.mount(UiKey::NoticesBadge, rect);
            }
            if let Some(rect) = rects.tab_help_rect {
                ui.mount(UiKey::TabBarHelp, rect);
            }
            app.surfaces.tab_reveal_active = rects.tab_reveal_active;
            app.surfaces.tab_shimmer_active = rects.tab_shimmer_active;
            Some(rects.area)
        }
        SceneKind::Thread | SceneKind::Subagent => None,
    };

    SurfaceDraw {
        modal_rect,
        dashboard_list_body_height,
    }
}

/// Provider-delete confirmation family: painted on top of the Connections
/// list only while a deletion is staged from `Shift+D`.
fn draw_provider_delete_confirm(
    app: &App,
    f: &mut graticule::Frame<'_>,
    ui: &mut crate::shell::ui::ComponentTree,
    theme: &render::Theme,
) {
    if app.active_dialog() == Some(DialogKind::Connections)
        && let Some(ref pending_id) = app.surfaces.pending_provider_delete
    {
        let provider_name = app
            .surfaces
            .provider_picker
            .rows
            .iter()
            .find(|r| &r.id == pending_id)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| pending_id.clone());
        let rect = render::draw_provider_delete_confirm(
            f,
            &provider_name,
            match app.surfaces.provider_delete_focus {
                ProviderDeleteChoice::Cancel => ConfirmChoice::Cancel,
                ProviderDeleteChoice::Delete => ConfirmChoice::Delete,
            },
            theme,
        );
        ui.mount(UiKey::ProviderDelete, rect);
    }
}

/// Toast family: urgent confirmation toasts take precedence over
/// informational toasts, since they share one top-right slot.
///
/// They float on top of the frame that is already painted, so they take that
/// frame's paint contract: a lifted frame with an unlifted toast would leave one
/// card of the old page level in the corner.
fn draw_toasts(app: &App, f: &mut graticule::Frame<'_>, theme: &render::Theme) {
    if app.esc_armed() {
        render::draw_armed_toast(f, "Esc again interrupts", theme);
    } else if app.ctrl_c_armed() {
        render::draw_armed_toast(f, "press Ctrl-c again to detach", theme);
    } else if app.surfaces.copy_toast_until.is_some() {
        render::draw_copy_toast(
            f,
            &app.surfaces.copy_toast_message,
            app.surfaces.copy_toast_failed,
            theme,
        );
    } else if app.surfaces.notice_toast_until.is_some() {
        // A fault bubble, or a command acknowledgment. Rendered only when no
        // higher-priority toast is showing, since they share the same top-right
        // slot. The hint row names the viewer: a bubble is a pointer to the
        // record, never the record itself.
        let hint = app.notice_bubble_hint();
        render::draw_notice_toast(
            f,
            &app.surfaces.notice_toast_message,
            app.surfaces.notice_toast_severity,
            theme,
            hint.as_deref(),
        );
    }
}

/// Frame tail: stage the hit-test document, record the open modal's body
/// height for page-step sizing, and mount the painted panel rect so a click
/// on the backdrop outside it can dismiss.
fn finish_frame(
    app: &mut App,
    ui: &mut crate::shell::ui::ComponentTree,
    layout_map: &mut LayoutMap,
    surface: SurfaceDraw,
) {
    ui.stage_document(std::mem::take(layout_map));

    // Capture the open modal's body height for page-scroll step
    // sizing. The renderer returns the full panel rect; the body is
    // that rect minus the header/footer/padding chrome. All
    // centered modals that paint a scrollable body use the same
    // `modal_frame(header, footer)` chrome, so the row count is the
    // shared `modal_chrome_rows` for a header+footer spec. Stays 0
    // for modals that return no rect (Permission sheet, which
    // scrolls the transcript behind it via `view_height` instead),
    // so the page step falls back to the transcript height there.
    app.viewport.modal_body_height = match surface.dashboard_list_body_height {
        // The dashboard's scroll body is its list pane, whose height
        // was reported directly by the renderer.
        Some(h) => h,
        None => surface
            .modal_rect
            .map(|r| {
                r.height
                    .saturating_sub(nuo_ui_primitives::primitives::modal_chrome_rows(
                        nuo_ui_primitives::primitives::ModalSpec {
                            width_percent: 0,
                            header: true,
                            footer: true,
                        },
                    ))
            })
            .unwrap_or(0),
    };

    // Record the open modal's actual panel rect (when one is
    // dismissable) so a click on the backdrop outside it can close it.
    // The rect comes from the renderer that just painted the panel, so
    // dynamic-height modals and click hit-tests cannot drift apart.
    if let (Some(rect), Some(overlay)) =
        (surface.modal_rect, app.surfaces.surfaces.active_overlay())
    {
        ui.mount(UiKey::Overlay(overlay), rect);
    }
}
