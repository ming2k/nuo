//! Surface, Scene, and Dialog navigation under the Stage-Scene-Overlay
//! architecture (ADR-0035).
//!
//! Dialog state lives in the encapsulated entities owned by
//! `SurfaceRouter::dialogs`; this module owns the App-side lifecycle glue:
//! opening (with precondition gating), dismissal, scene/session unwinding, and
//! the wheel-routing scroll resolution.

use super::*;
use crate::shell::surfaces::{DialogKind, OverlaySurface, SceneKind, SheetKind};

#[allow(dead_code)]
impl App {
    /// Whether the ambient session context is present for session-scoped
    /// dialogs (`[INV-SURFACE-03]`).
    pub(crate) fn has_session(&self) -> bool {
        !self.session.current_session_id.is_empty()
    }

    /// The thread whose agent requests may take the composer slot: the thread
    /// the active tab shows (ADR-0288 `[INV-ASK-01]`). A Dashboard or Settings
    /// tab shows none. A client with no tabs mounted (a bare harness) has only
    /// the viewed session to go by.
    pub(crate) fn ask_thread(&self) -> Option<String> {
        if self.surfaces.surfaces.tabs().is_empty() {
            return self
                .has_session()
                .then(|| self.session.current_session_id.clone());
        }
        self.surfaces.surfaces.active_thread_id()
    }

    /// Whether `id` may be opened in the current environment.
    pub(crate) fn dialog_available(&self, id: DialogKind) -> bool {
        if id == DialogKind::HistorySearch && !self.is_composer_focused() {
            return false;
        }
        id.is_available(self.current_scene(), self.has_session())
    }

    /// Whether the viewed session's context plan is already installed.
    ///
    /// `None` is a real answer (no request assembled yet), so the loading state
    /// is a separate fact: a dialog that rendered "loading" forever because the
    /// plan legitimately does not exist would be lying about the request.
    pub(crate) fn context_plan_pending(&self) -> bool {
        !self.threads.context_plan_loaded
    }

    /// Which interaction sheet currently occupies the composer slot, if any.
    pub(crate) fn active_sheet(&self) -> Option<crate::shell::sheet::SheetKind> {
        self.human.active_sheet
    }

    /// Mount an interaction sheet into the composer slot, replacing the draft editor.
    pub(crate) fn push_sheet_surface(&mut self, kind: crate::shell::sheet::SheetKind) {
        self.human.active_sheet = Some(kind);
    }

    /// Unmount the current sheet, handing the slot back to the draft editor.
    pub(crate) fn dismiss_sheet(&mut self) {
        self.human.active_sheet = None;
    }

    /// Park the peer focus planes while an agent-driven sheet mounts.
    ///
    /// A sheet is a context switch, so the composer takes the keyboard back
    /// (ADR-0145): the transcript plane's remembered sub-state survives, which
    /// is why parking is a plane crossing and not a destructive clear.
    pub(crate) fn park_focus_for_sheet(&mut self) {
        self.threads.focus.enter_composer();
    }

    /// The foreground thread's open workspace-trust review, if it owes one.
    ///
    /// Read from the thread instance, so the answer is per tab: a review parked
    /// by a tab switch is still here when the tab is viewed again, and a settled
    /// workspace never paints one.
    pub(crate) fn trust_review(&self) -> Option<&crate::shell::trust_review::TrustReviewState> {
        self.threads.trust_review.as_ref()
    }

    /// Whether the viewed thread's body is the workspace-trust review.
    ///
    /// This is the single predicate the render, input, and pointer paths read.
    /// It is deliberately *not* a global flag: a modal-policy boolean is what
    /// let the old interstitial outlive the tab it belonged to.
    pub(crate) fn trust_review_open(&self) -> bool {
        self.trust_review().is_some()
    }

    /// Whether the review is the surface that owns the keyboard right now.
    ///
    /// Two extra conditions, both load-bearing:
    ///
    /// - The standing scene must be a thread viewport. A pending review does not
    ///   follow the user into Dashboard / Settings / the log / the diff — those
    ///   scenes paint their own bodies — so their keys must not be swallowed by a
    ///   surface that is not on screen.
    /// - No overlay may be up. An overlay that did arrive (a server-initiated
    ///   OAuth sheet, say) renders *above* the body, and a surface that can be
    ///   covered must not keep the keyboard.
    pub(crate) fn trust_review_owns_keyboard(&self) -> bool {
        self.trust_review_open()
            && matches!(
                self.current_scene(),
                SceneKind::Thread | SceneKind::Subagent
            )
            && self.surfaces.surfaces.active_overlay().is_none()
    }

    /// Exact identity of the focused dialog, if the top overlay is a dialog.
    pub(crate) fn active_dialog(&self) -> Option<DialogKind> {
        self.surfaces.surfaces.active_dialog()
    }

    /// The root scene the user stands in.
    pub(crate) fn current_scene(&self) -> SceneKind {
        self.surfaces.surfaces.active_scene()
    }

    /// The topmost dialog in the overlay stack, even when a sheet floats
    /// above it (the picker-under-editor case).
    pub(crate) fn top_dialog(&self) -> Option<DialogKind> {
        self.surfaces.surfaces.top_dialog()
    }

    /// The active dialog's selection cursor.
    pub(crate) fn active_index(&self) -> usize {
        self.top_dialog()
            .map_or(0, |id| self.surfaces.surfaces.nav_index(id))
    }

    /// Set the active dialog's selection cursor.
    pub(crate) fn set_active_index(&mut self, value: usize) {
        if let Some(id) = self.top_dialog() {
            self.surfaces.surfaces.set_nav_index(id, value);
        }
    }

    /// Rotate the active dialog's selection cursor over `count` rows.
    pub(crate) fn rotate_active_index(&mut self, count: usize, forward: bool) {
        if count == 0 {
            self.set_active_index(0);
            return;
        }
        let cur = self.active_index();
        let next = if forward {
            (cur + 1) % count
        } else if cur == 0 {
            count - 1
        } else {
            cur - 1
        };
        self.set_active_index(next);
    }

    /// Number of selectable rows in the Tools modal.
    pub fn session_tools_len(&self) -> usize {
        self.threads
            .session_context
            .as_ref()
            .map(|s| s.tools.len())
            .unwrap_or(0)
    }

    /// Build the mutation request implied by toggling the selected tool in the
    /// Tools modal, or `None` when there is no snapshot or the selection
    /// is out of range.
    pub fn session_activate_request(&self) -> Option<nuo_protocol::AgentRequest> {
        let tool = self
            .threads
            .session_context
            .as_ref()?
            .tools
            .get(self.active_index())?;
        Some(nuo_protocol::AgentRequest::ToggleTool {
            name: tool.name.clone(),
            enabled: !tool.enabled,
        })
    }

    /// Whether the topmost model/provider picker is in search mode.
    pub(crate) fn picker_search(&self) -> bool {
        match self.top_dialog() {
            Some(DialogKind::Models) => {
                self.surfaces
                    .surfaces
                    .dlg::<crate::shell::surfaces::ModelsDialog>()
                    .search
            }
            Some(DialogKind::Connections) => {
                self.surfaces
                    .surfaces
                    .dlg::<crate::shell::surfaces::ConnectionsDialog>()
                    .search
            }
            _ => false,
        }
    }

    /// Toggle the topmost model/provider picker's search mode.
    pub(crate) fn set_picker_search(&mut self, value: bool) {
        match self.top_dialog() {
            Some(DialogKind::Models) => {
                self.surfaces
                    .surfaces
                    .dlg_mut::<crate::shell::surfaces::ModelsDialog>()
                    .search = value
            }
            Some(DialogKind::Connections) => {
                self.surfaces
                    .surfaces
                    .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
                    .search = value
            }
            _ => {}
        }
    }

    /// Reset the topmost picker's cursor, scroll, and follow to first-open.
    pub(crate) fn reset_picker_nav(&mut self) {
        match self.top_dialog() {
            Some(DialogKind::Models) => {
                let first_usable = self
                    .models_flat_filtered()
                    .iter()
                    .position(|r| r.usable)
                    .unwrap_or(0);
                let m = &mut self
                    .surfaces
                    .surfaces
                    .dlg_mut::<crate::shell::surfaces::ModelsDialog>();
                m.index = first_usable;
                m.scroll = 0;
                m.follow = true;
            }
            Some(DialogKind::Connections) => {
                let c = &mut self
                    .surfaces
                    .surfaces
                    .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>();
                c.index = 0;
                c.scroll = 0;
                c.follow = true;
            }
            _ => {}
        }
    }

    /// The foreground thread's workspace-security snapshot.
    ///
    /// The client already holds it (the harness publishes one on every boundary), so the
    /// trust manager renders without a query and re-renders from the next snapshot after each
    /// decision (ADR-0290).
    pub(crate) fn current_workspace_security(&self) -> nuo_protocol::WorkspaceSecuritySnapshot {
        self.threads.workspace_security.clone()
    }

    /// Set the active dialog's body-follow flag.
    pub(crate) fn set_active_follow(&mut self, follow: bool) {
        if let Some(id) = self.top_dialog() {
            match id {
                DialogKind::Models => {
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ModelsDialog>()
                        .follow = follow
                }
                DialogKind::Connections => {
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
                        .follow = follow
                }
                DialogKind::Tools => {
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ToolsDialog>()
                        .follow = follow
                }
                DialogKind::Mcp => {
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::McpDialog>()
                        .follow = follow
                }
                DialogKind::Skills => {
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::SkillsDialog>()
                        .follow = follow
                }
                DialogKind::Threads => {
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ThreadsDialog>()
                        .follow = follow
                }
                DialogKind::HistorySearch => {
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::HistorySearchDialog>()
                        .follow = follow
                }
                DialogKind::SessionTree => {
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::SessionTreeDialog>()
                        .follow = follow
                }
                DialogKind::Queue => {
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::QueueDialog>()
                        .follow = follow
                }
                DialogKind::Notices => {
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::NoticesDialog>()
                        .follow = follow
                }
                DialogKind::ContextPlan => {
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ContextPlanDialog>()
                        .follow = follow
                }
                DialogKind::WorkspaceTrust
                | DialogKind::Permissions
                | DialogKind::UsageStats
                | DialogKind::Quotas
                | DialogKind::ThreadStats
                | DialogKind::SessionTrace
                | DialogKind::PortShare
                | DialogKind::Palette
                | DialogKind::Help => {}
            }
        }
    }

    /// Whether the in-dialog key-reference sub-layer is open on the active
    /// dialog.
    pub(crate) fn dialog_keys(&self) -> bool {
        self.surfaces
            .surfaces
            .active_view()
            .is_some_and(|v| v.keys_open())
    }

    /// Toggle the active dialog's key-reference sub-layer.
    pub(crate) fn set_dialog_keys(&mut self, open: bool) {
        if let Some(v) = self.surfaces.surfaces.active_view_mut() {
            v.set_keys_open(open);
        }
    }

    /// The active dialog's key-reference body scroll offset.
    pub(crate) fn dialog_keys_scroll(&mut self) -> Option<&mut usize> {
        self.surfaces
            .surfaces
            .active_view_mut()
            .map(|v| v.keys_scroll_mut())
    }

    /// Run the App-side teardown a sheet owns when it leaves the overlay stack
    /// (the sheet equivalent of [`DialogView::on_dismiss`], `[INV-SURFACE-04]`).
    pub(crate) fn on_sheet_dismissed(&mut self, kind: SheetKind) {
        match kind {
            SheetKind::ModelEditor => {
                self.provider_editor.editor_target = None;
                self.provider_editor.editor_model_settings_only = false;
                self.composer.input.clear();
                self.set_cursor(0);
            }
            SheetKind::CustomProvider => {
                self.provider_editor.custom_field = 0;
                self.provider_editor.custom_edit_id = None;
            }
            SheetKind::ProviderPreset => {
                self.provider_editor.preset_choice = 0;
                self.provider_editor.preset_scroll = 0;
            }
            SheetKind::OAuthPending => {
                self.provider_editor.oauth_scroll = 0;
            }
            SheetKind::ProviderDeleteConfirm => {
                self.cancel_provider_delete();
            }
            SheetKind::Permission | SheetKind::Question | SheetKind::InputInjection => {}
        }
    }

    /// Navigate to a root scene, running each dropped sheet's teardown.
    ///
    /// [INV-TAB-10]: If navigating to a workspace scene (Dashboard, Settings),
    /// this cleanly allocates or focuses the respective sovereign Tab container.
    pub(crate) fn switch_scene(&mut self, scene: SceneKind) {
        match scene {
            SceneKind::Dashboard => {
                self.open_tab(crate::shell::surfaces::ClientTab::dashboard());
            }
            SceneKind::Settings => {
                self.refresh_theme_files();
                self.open_tab(crate::shell::surfaces::ClientTab::settings());
            }
            // A log belongs to the thread tab it was read from, so it takes the
            // router's own scene-push path (like `Subagent`), never a workspace
            // tab allocation.
            _ => {
                let sheets = self.surfaces.surfaces.take_sheets();
                self.surfaces.surfaces.switch_scene(scene);
                for s in sheets {
                    self.on_sheet_dismissed(s);
                }
            }
        }
    }

    /// Whether opening the Help reference tab is safe: no sheet, no trust
    /// review, and no dialog other than the Palette or the Help card is in
    /// front (ADR-0293). Opening a tab takes sheets and would otherwise discard
    /// a pending decision.
    pub(crate) fn can_open_help_reference(&self) -> bool {
        !self.surfaces.surfaces.overlay_stack().iter().any(|entry| {
            !matches!(
                entry.overlay,
                crate::shell::surfaces::OverlaySurface::Dialog(
                    crate::shell::surfaces::DialogKind::Palette
                ) | crate::shell::surfaces::OverlaySurface::Dialog(
                    crate::shell::surfaces::DialogKind::Help
                )
            )
        }) && self.surfaces.surfaces.active_sheet().is_none()
            && !self.trust_review_open()
    }

    /// Open or focus the Help reference tab, capturing the frame the reader
    /// came from (ADR-0293). Returns `false` when a pending interaction would
    /// be discarded; the caller explains why.
    pub(crate) fn open_help_reference(&mut self) -> bool {
        if !self.can_open_help_reference() {
            return false;
        }
        self.surfaces.help_reference.snapshot =
            Some(crate::shell::palette::PaletteContext::capture(self));
        self.surfaces.help_reference.query.clear();
        self.surfaces.help_reference.facet = crate::shell::app::state::HelpFacet::All;
        self.surfaces.help_reference.scroll = 0;
        self.surfaces.help_reference.filtering = false;
        self.surfaces.help_reference.selected = 0;
        self.surfaces.help_reference.expanded = false;
        self.surfaces.help_reference.row_count = 0;
        self.surfaces.help_reference.follow_selection = true;
        self.open_tab(crate::shell::surfaces::ClientTab::help());
        true
    }

    /// Open or focus a client tab, running each dropped sheet's teardown (ADR-0041 [INV-TAB-07]).
    pub(crate) fn open_tab(&mut self, tab: crate::shell::surfaces::ClientTab) -> usize {
        self.park_current_thread_draft();
        let departing_thread_id = self
            .surfaces
            .surfaces
            .active_tab()
            .and_then(|t| t.thread_id())
            .map(str::to_string);
        if let Some(ref prev_id) = departing_thread_id {
            self.threads.sync_foreground_id(prev_id);
        }
        let target_thread_id = tab.thread_id().map(str::to_string);
        let sheets = self.surfaces.surfaces.take_sheets();
        let idx = self.surfaces.surfaces.open_tab(tab);
        for s in sheets {
            self.on_sheet_dismissed(s);
        }
        if let Some(ref tid) = target_thread_id {
            self.acknowledge_thread_outcome(tid);
            if departing_thread_id.as_deref() != Some(tid.as_str()) {
                self.threads.activate(tid);
            }
        }
        self.hand_composer_to_current_thread();
        idx
    }

    /// Replace a client tab at index, running each dropped sheet's teardown.
    pub(crate) fn replace_tab(
        &mut self,
        index: usize,
        tab: crate::shell::surfaces::ClientTab,
    ) -> bool {
        let is_active = index == self.surfaces.surfaces.active_tab_index();
        if is_active {
            // The departing thread keeps its draft even though its *view* is
            // being replaced (ADR-0247).
            self.park_current_thread_draft();
        }
        let sheets = self.surfaces.surfaces.take_sheets();
        let ok = self.surfaces.surfaces.replace_tab(index, tab);
        for s in sheets {
            self.on_sheet_dismissed(s);
        }
        if is_active && ok {
            self.hand_composer_to_current_thread();
        }
        ok
    }

    /// Whether the currently active tab is a thread that is completely empty
    /// (no turns, no messages), meaning it can be overwritten and discarded.
    ///
    /// "Empty" is a fact about the **thread**, and the composer's unsent draft
    /// is not part of it: text a user typed but has not sent lives in the
    /// parked-draft ledger, keyed by this very thread id, so discarding the
    /// thread would destroy work the user can still see. A thread with a parked
    /// draft is therefore *not* empty and is never recycled in place or
    /// `DeleteThread`-ed — the draft is the user's answer to "is this thread
    /// worth keeping?".
    pub fn is_current_thread_empty(&self) -> bool {
        let is_thread_tab = self
            .surfaces
            .surfaces
            .active_tab()
            .is_some_and(|t| matches!(t.kind, crate::shell::surfaces::TabKind::Thread(_)));
        let parked_draft = self
            .surfaces
            .surfaces
            .active_tab()
            .and_then(|tab| tab.thread_id())
            .is_some_and(|id| self.surfaces.drafts.has_stored(id));
        is_thread_tab
            && !parked_draft
            && self.threads.is_dialogue_empty()
            && self.composer.input.is_empty()
            && self.composer.pending_images.is_empty()
            && self.composer.pending_text_pastes.is_empty()
            && self.composer.stashed_draft.is_empty()
    }

    /// Dynamically update the authentic title of a thread tab (ADR-0050 [INV-TAB-08]).
    pub(crate) fn update_tab_title(&mut self, thread_id: &str, title: impl Into<String>) -> bool {
        self.surfaces.surfaces.update_tab_title(thread_id, title)
    }

    /// Return the authentic title of the currently viewed thread, if one exists (ADR-0050 [INV-TITLE-01]).
    pub(crate) fn viewed_thread_title(&self) -> Option<String> {
        let viewed_id = &self.session.current_session_id;
        // 1. Check active tab title
        if let Some(tab) = self.surfaces.surfaces.active_tab()
            && let Some(tab_id) = tab.thread_id()
            && tab_id == viewed_id
            && let Some(title) = tab.display_title()
        {
            return Some(title.to_string());
        }
        // 2. Check host_sessions for authentic title
        if let Some(row) = self
            .session
            .host_sessions
            .iter()
            .find(|r| &r.id == viewed_id)
            && let Some(ref t) = row.title
        {
            let trimmed = t.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        // 3. Check session_detail if matching viewed session
        if let Some(ref detail) = self.session.session_detail
            && &detail.id == viewed_id
            && let Some(ref t) = detail.title
        {
            let trimmed = t.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        None
    }

    /// Close a client tab at `index` (ADR-0039 [INV-TAB-04]), running teardown hooks
    /// if the active tab is being closed.
    pub(crate) fn close_tab(&mut self, index: usize) -> Option<crate::shell::surfaces::ClientTab> {
        let is_active = index == self.surfaces.surfaces.active_tab_index();
        if is_active {
            let leaving = self.current_scene();
            let sheets = self.surfaces.surfaces.take_sheets();
            for s in sheets {
                self.on_sheet_dismissed(s);
            }
            if leaving == SceneKind::Subagent {
                self.threads.focus_stack.clear();
                self.reset_view_state();
            }
            self.deactivate_scene(leaving);
            self.surfaces.surfaces.unwind_scene(leaving);
        }
        let closed = self.surfaces.surfaces.close_tab(index);
        // Closing the active tab moves the user somewhere else: the composer
        // follows the new foreground (ADR-0247). A closed tab's *thread* keeps
        // its draft — closing a view is not deleting a thread.
        if is_active {
            self.hand_composer_to_current_thread();
        }
        closed
    }

    /// Hard reset to Thread home scene: unwind all overlays and history.
    pub(crate) fn reset_to_thread(&mut self) {
        let sheets = self.surfaces.surfaces.take_sheets();
        self.surfaces.surfaces.reset_to_thread();
        for s in sheets {
            self.on_sheet_dismissed(s);
        }
    }

    /// Pop one overlay and restore the underlying surface.
    pub(crate) fn pop_transient_surface(&mut self) {
        self.surfaces.surfaces.pop_overlay();
    }

    pub(crate) fn modal_scroll_field(&mut self) -> Option<(&mut usize, Option<&mut bool>)> {
        if self.dialog_keys() {
            return self.dialog_keys_scroll().map(|s| (s, None));
        }
        if self.active_sheet() == Some(crate::shell::sheet::SheetKind::Question)
            && self.surfaces.surfaces.active_overlay().is_none()
        {
            return Some((
                &mut self.human.question_scroll,
                Some(&mut self.human.question_modal_follow),
            ));
        }
        if let Some(overlay) = self.surfaces.surfaces.active_overlay() {
            match overlay {
                OverlaySurface::Sheet(s) => match s {
                    SheetKind::OAuthPending => Some((&mut self.provider_editor.oauth_scroll, None)),
                    SheetKind::ProviderPreset => {
                        Some((&mut self.provider_editor.preset_scroll, None))
                    }
                    SheetKind::CustomProvider => {
                        Some((&mut self.provider_editor.custom_scroll, None))
                    }
                    _ => None,
                },
                OverlaySurface::Dialog(_) => None,
            }
        } else {
            match self.current_scene() {
                SceneKind::Settings => match self.surfaces.config_focus {
                    crate::shell::overlays::ConfigFocus::Categories => {
                        Some((&mut self.surfaces.config_scroll, None))
                    }
                    crate::shell::overlays::ConfigFocus::Detail => {
                        Some((&mut self.surfaces.config_detail_scroll, None))
                    }
                },
                // The log scene scrolls its own body: routing it through the
                // transcript's scroll would move a transcript the user cannot
                // see and leave the visible page frozen.
                SceneKind::CommandLog => Some((&mut self.surfaces.command_log_scroll, None)),
                SceneKind::Diff => self
                    .threads
                    .diff_viewer
                    .as_mut()
                    .map(|diff| (&mut diff.scroll, None)),
                SceneKind::Dashboard => {
                    if self.surfaces.host_preview.is_some() {
                        Some((&mut self.surfaces.host_preview_scroll, None))
                    } else {
                        match self.surfaces.host_focus {
                            crate::shell::overlays::DashboardFocus::List => Some((
                                &mut self.surfaces.host_scroll,
                                Some(&mut self.surfaces.host_modal_follow),
                            )),
                            crate::shell::overlays::DashboardFocus::Detail => {
                                Some((&mut self.surfaces.host_detail_scroll, None))
                            }
                        }
                    }
                }
                _ => None,
            }
        }
    }

    /// Deleting a thread deletes its unsent draft with it: the draft is the
    /// thread's, and a file left behind under a deleted id can only ever be
    /// restored into a thread that no longer exists (ADR-0247).
    pub(crate) fn forget_thread_draft(&mut self, thread_id: &str) {
        self.surfaces.drafts.forget(thread_id);
    }

    /// The viewed thread changed: rebase session-scoped projections and hand the
    /// composer the **incoming** thread's parked draft (ADR-0247).
    ///
    /// The previous shape blanked the composer here, which was the root cause of
    /// the cross-thread tab-switch loss: a thread→thread tab switch re-attaches,
    /// so a *new* `App` boots with the preserved tabs and the first
    /// per-frame sync runs this hook — overwriting the very draft
    /// `hand_composer_to_current_thread` had just installed. Draft state is keyed by
    /// thread id now, so the correct action at this boundary is not "clear" but
    /// "load the draft of the thread we arrived in".
    pub fn on_viewed_session_changed(&mut self) {
        // Hand the composer over **first**: the departing thread's draft has to
        // reach the ledger before any of the transition's own state clearing
        // runs, and a borrow (`↑`/`↓` recall, Ctrl-R search) is only resolvable
        // through the stash while that borrow is still in place.
        self.hand_composer_to_current_thread();
        // Switching sessions while the queue editor is up ends it, so the pause
        // its open set must be released — otherwise the departed session's
        // queue never drains (`[INV-OUTBOX-04]`).
        self.release_queue_editor_hold();
        if self.composer.input_history_persist {
            self.send_intent(nuo_protocol::AgentRequest::QueryInputHistory);
        }
        // The thread in view changed identity under its tab: its dialogs show
        // projections of a thread that is gone, so they end, and the rest of the
        // transition is isolated to the thread domain (`[INV-SURFACE-05]`):
        // archive the outgoing session's dialog state, reinstate the incoming
        // one's, and leave app dialogs — open or not — untouched.
        self.surfaces.surfaces.unwind_thread();
        let incoming = self.session.current_session_id.clone();
        self.surfaces.surfaces.dialogs.switch_session(&incoming);
        self.surfaces
            .surfaces
            .retain_available(self.current_scene(), self.has_session());
        self.threads.session_context = None;
        self.surfaces.esc_armed_until = None;
        self.composer.input_drag_scroll = None;
        self.composer.suggestion_index = None;
        self.composer.completion_dismissed = true;
        self.composer.session_history_backfill.clear();
        self.composer.session_history_backfill_cursor = 0;
    }

    pub(crate) fn can_open_palette(&self) -> bool {
        self.can_accept_navigation_signal()
    }

    /// Whether asynchronous presentation intent may replace the foreground.
    pub(crate) fn can_accept_navigation_signal(&self) -> bool {
        let no_transient_sheet = self.surfaces.surfaces.active_sheet().is_none();
        let active_dialog = self.active_dialog();
        let scene = self.current_scene();
        no_transient_sheet
            && !(scene == SceneKind::Dashboard
                && (self.surfaces.host_prompting || self.surfaces.host_preview.is_some()))
            && !(active_dialog == Some(DialogKind::Threads)
                && self
                    .surfaces
                    .surfaces
                    .dlg::<crate::shell::surfaces::ThreadsDialog>()
                    .info_detail)
            && !(active_dialog == Some(DialogKind::Tools)
                && self
                    .surfaces
                    .surfaces
                    .dlg::<crate::shell::surfaces::ToolsDialog>()
                    .info_detail)
            && !(active_dialog == Some(DialogKind::SessionTrace)
                && self
                    .surfaces
                    .surfaces
                    .dlg::<crate::shell::surfaces::SessionTraceDialog>()
                    .view
                    != crate::shell::surfaces::TraceView::Rounds)
            && !(scene == SceneKind::Settings
                && (self.surfaces.config_dropdown.is_some()
                    || self.surfaces.config_focus == crate::shell::overlays::ConfigFocus::Detail))
    }

    /// Test-only: put an interaction sheet in the composer slot.
    #[cfg(test)]
    pub(crate) fn set_active_sheet_for_test(&mut self, kind: crate::shell::sheet::SheetKind) {
        self.human.active_sheet = Some(kind);
    }

    /// Pause `thread_id`'s queue while its editor is on screen.
    ///
    /// M4: the editing-safety auto-pause is mirrored to the server queue
    /// authority. Ownership is recorded so the release undoes *only* this
    /// pause: a queue the user had already paused needs no release, because
    /// that pause is not ours to undo (`[INV-OUTBOX-04]`).
    pub(crate) fn hold_queue_for_editor(&mut self, thread_id: &str) {
        let was_paused = self.is_queue_blocked(thread_id);
        self.set_queue_blocked(thread_id, true);
        if !was_paused {
            self.send_intent(AgentRequest::QueuePaused {
                thread_id: thread_id.to_string(),
                paused: true,
            });
        }
        self.session.queue_exit_session = Some((
            thread_id.to_string(),
            if was_paused {
                QueuePauseOrigin::UserOwned
            } else {
                QueuePauseOrigin::ModalAutoPause
            },
        ));
    }

    /// Release the hold [`Self::hold_queue_for_editor`] took, if the editor
    /// took one.
    ///
    /// The symmetric half of the open path — *only* when that auto-pause is
    /// still the one in effect (`[INV-OUTBOX-04]`). Clearing only the local
    /// latch used to leave the server paused forever: every later follow-up
    /// queued up and never shipped, and the strip said "not blocked" the whole
    /// time. Resuming unconditionally is the opposite defect: the user pauses
    /// with `Ctrl+P`, closes the panel, and their pause is undone. Every way the
    /// editor leaves the screen comes here — closed, its session replaced, or
    /// parked with its thread (ADR-0288 `[INV-SURFACE-12]`).
    pub(crate) fn release_queue_editor_hold(&mut self) {
        if let Some((sid, origin)) = self.session.queue_exit_session.take()
            && origin == QueuePauseOrigin::ModalAutoPause
        {
            self.resume_queue(&sid);
            self.send_intent(AgentRequest::QueuePaused {
                thread_id: sid,
                paused: false,
            });
        }
    }

    /// The request that refreshes a thread dialog's projection for
    /// `thread_id`, or `None` when it reads state the App already holds.
    ///
    /// Shared by opening a thread dialog and by restoring a parked one: the
    /// App's per-thread caches follow the foreground, so a dialog coming back
    /// with its thread is exactly as stale as one opened fresh
    /// (ADR-0288 `[INV-SURFACE-12]`).
    pub(crate) fn thread_dialog_refresh(
        &mut self,
        id: DialogKind,
        thread_id: &str,
    ) -> Option<AgentRequest> {
        match id {
            DialogKind::Permissions | DialogKind::Tools | DialogKind::Mcp | DialogKind::Skills => {
                Some(AgentRequest::QueryThreadContext)
            }
            DialogKind::ThreadStats | DialogKind::SessionTrace
                if self.telemetry.token_ledger.is_none() && self.threads.token_report.is_none() =>
            {
                Some(AgentRequest::QueryTokenUsage {
                    thread_id: thread_id.to_string(),
                })
            }
            DialogKind::SessionTree => Some(AgentRequest::QueryThreadTree),
            // The plan is live process state, so it is fetched on every open
            // rather than cached: a plan measured before the last request would
            // answer a question about a prompt that no longer exists (ADR-0220 §3).
            DialogKind::ContextPlan => {
                self.threads.context_plan = None;
                self.threads.context_plan_loaded = false;
                Some(AgentRequest::QueryContextPlan)
            }
            _ => None,
        }
    }

    /// Focus a browse dialog. Returns `true` on first open, and refuses to open
    /// a dialog whose preconditions are unsatisfied (`[INV-SURFACE-03]`).
    pub(crate) fn open_dialog(&mut self, id: DialogKind) -> bool {
        if !self.dialog_available(id) {
            return false;
        }
        if let Some(current) = self.active_dialog()
            && current != id
        {
            self.deactivate_dialog(current);
        }
        if id == DialogKind::HistorySearch {
            if self.composer.stashed_draft.is_empty()
                && (!self.composer.input.is_empty()
                    || !self.composer.pending_images.is_empty()
                    || !self.composer.pending_text_pastes.is_empty())
            {
                self.stash_draft();
            }
            if self.composer.input_history_persist {
                self.send_intent(nuo_protocol::AgentRequest::QueryInputHistory);
            }
        }
        let first = !self.surfaces.surface_store.is_open(id);
        self.surfaces.surface_store.open(id);
        self.surfaces.surfaces.present_dialog(id);
        first
    }

    /// Open the **command log scene** for the tool step at `mi`.
    ///
    /// The log is derived once, here, from the step's own payload — the scene
    /// reads a snapshot rather than re-deriving per frame, so a scroll step can
    /// never be measured against a body that changed shape underneath it.
    ///
    /// Opening is a *navigation*, not an overlay: the scene pushes onto the
    /// active tab's history stack, so `Alt+[` / breadcrumbs / `Esc` all return to
    /// the transcript through the paths they already use. A step that is not a
    /// command (or no longer exists) opens nothing and says why, because a reader
    /// who pressed `v` deserves to know the step is not there rather than
    /// be dropped into an empty page.
    pub(crate) fn open_command_log_scene(&mut self, mi: usize) {
        use nuo_view::model::command_log::{CommandLog, LogScope};
        use nuo_view::model::document::MessageKind;
        use nuo_view::tools::shell_output::{ShellOutput, command_invocation, is_command_body};

        let derived = {
            let Some(message) = self.focused_messages().get(mi) else {
                return;
            };
            match &message.kind {
                MessageKind::ToolStep {
                    name,
                    arguments,
                    output,
                    structured,
                    ..
                } if is_command_body(name, structured.as_deref()) => {
                    let output = output.as_deref().unwrap_or("");
                    let fold = ShellOutput::derive(output, structured.as_deref()).fold();
                    let mut log =
                        CommandLog::derive(mi, arguments, output, structured.as_deref(), fold);
                    if log.command.is_empty() {
                        log.command = command_invocation(structured.as_deref(), arguments);
                    }
                    log
                }
                MessageKind::ToolStep {
                    name,
                    arguments,
                    output,
                    ..
                } => {
                    let body = output.as_deref().unwrap_or("(no output)");
                    let mut rows: Vec<String> = body.lines().map(ToString::to_string).collect();
                    if rows.is_empty() {
                        rows.push("(empty output)".to_string());
                    }
                    let summary_arg = arguments.trim();
                    let command = if summary_arg.is_empty() || summary_arg == "{}" {
                        name.clone()
                    } else {
                        format!("{name} {summary_arg}")
                    };
                    CommandLog {
                        message_idx: mi,
                        command,
                        rows,
                        scope: LogScope::Full,
                        ..Default::default()
                    }
                }
                _ => {
                    let mut rows: Vec<String> =
                        message.raw.lines().map(ToString::to_string).collect();
                    if rows.is_empty() {
                        rows.push("(empty message)".to_string());
                    }
                    CommandLog {
                        message_idx: mi,
                        command: format!("{:?} message #{}", message.role, mi + 1).to_lowercase(),
                        rows,
                        scope: LogScope::Full,
                        ..Default::default()
                    }
                }
            }
        };

        self.threads.command_log = Some(derived);
        self.surfaces.command_log_scroll = 0;
        self.switch_scene(crate::shell::surfaces::SceneKind::CommandLog);
        self.threads.focus.enter_composer();
        self.threads.selection = SelectionState::None;
        self.viewport.drag.cancel();
    }

    /// Leave the command log scene, dropping the derived snapshot.
    ///
    /// The snapshot is dropped rather than retained: a transcript rebuild can
    /// change the step it came from, and a kept snapshot would then be a reading
    /// of a log that no longer exists. Re-opening re-derives.
    pub(crate) fn close_command_log_scene(&mut self) -> bool {
        if self.current_scene() != crate::shell::surfaces::SceneKind::CommandLog {
            return false;
        }
        self.threads.command_log = None;
        self.surfaces.command_log_scroll = 0;
        self.leave_scene();
        true
    }

    /// Open the fullscreen diff viewer (`SceneKind::Diff`) for file patches
    /// recorded in the focused transcript.
    pub(crate) fn open_diff_scene(&mut self) {
        use crate::shell::overlays::{DiffFileEntry, DiffViewerState, build_diff_lines};
        use nuo_tool::{PatchOp, ToolOutput};
        use nuo_view::model::document::MessageKind;

        let mut files = Vec::new();
        for message in self.focused_messages() {
            if let MessageKind::ToolStep {
                structured: Some(out),
                ..
            } = &message.kind
                && let ToolOutput::Patch {
                    path, op, old, new, ..
                } = out.as_ref()
            {
                let op_label = match op {
                    PatchOp::Create => "A",
                    PatchOp::Edit => "M",
                    PatchOp::Delete => "D",
                };
                let (lines, additions, deletions) = build_diff_lines(old, new);
                files.push(DiffFileEntry {
                    path: path.clone(),
                    op_label,
                    additions,
                    deletions,
                    reviewed: false,
                    lines,
                });
            }
        }

        self.threads.diff_viewer = Some(DiffViewerState {
            files,
            selected_file: 0,
            scroll: 0,
        });
        self.switch_scene(crate::shell::surfaces::SceneKind::Diff);
        self.threads.focus.enter_composer();
        self.threads.selection = SelectionState::None;
        self.viewport.drag.cancel();
    }

    /// Reload custom theme files from the user themes directory.
    pub(crate) fn refresh_theme_files(&mut self) {
        self.surfaces.theme_files = crate::shell::config::load_all_theme_files();
    }

    /// Persist current TUI presentation preferences into `$XDG_CONFIG_HOME/nuo/terminal.toml` (ADR-0031).
    pub fn save_tui_config(&self) {
        let mut cfg = crate::shell::config::load_tui_config();
        cfg.color_scheme = self.surfaces.color_scheme.clone();
        cfg.custom_color_scheme = self.surfaces.custom_color_scheme.clone();
        cfg.click_outside_dismiss = self.surfaces.click_outside_dismiss;
        cfg.expand_auto_scroll = self.viewport.expand_auto_scroll;
        cfg.default_expanded = self.session.tui_config.default_expanded.clone();
        let _ = crate::shell::config::save_tui_config(&cfg);
    }

    /// Exit hook for a root scene.
    pub(crate) fn leave_scene_for_navigation(&mut self, scene: SceneKind) {
        self.deactivate_scene(scene)
    }

    pub(crate) fn deactivate_scene(&mut self, scene: SceneKind) {
        // A scene's sub-modes end with it, through their own close paths —
        // before the router unwinds what is left (ADR-0288).
        self.end_scene_surfaces();
        match scene {
            SceneKind::Dashboard => {
                self.surfaces.host_prompting = false;
                self.surfaces.host_prompt_new = false;
                self.surfaces.host_preview = None;
                self.surfaces.host_preview_scroll = 0;
            }
            SceneKind::Settings => {
                self.surfaces.config_dropdown = None;
            }
            // The log view holds no interactive state of its own: its scroll
            // and scope live on the scene state the router keeps, so leaving it
            // has nothing to tear down.
            SceneKind::CommandLog | SceneKind::Diff | SceneKind::Help => {}
            SceneKind::Thread | SceneKind::Subagent => {}
        }
    }

    /// End every scene-bound overlay through its own close path.
    ///
    /// The one scene surface, Ctrl-R history search, borrows the composer
    /// line: the buffer holds its query and the user's draft waits in the
    /// stash. Its close path hands the stash back. Ending it any other way —
    /// structurally, from the router — leaves the query in the buffer, where
    /// the next park or autosave takes it for the thread's draft. So the
    /// scene's exit and the composer hand-off both end it here, *before* any
    /// draft is parked (ADR-0288).
    pub(crate) fn end_scene_surfaces(&mut self) {
        for scene in SceneKind::ALL {
            for kind in self.surfaces.surfaces.scene_dialogs(scene) {
                self.deactivate_dialog(kind);
                self.surfaces.surfaces.dismiss_dialog(kind);
            }
        }
    }

    /// Run the App-side exit hook for one exact dialog. The dialog entity's own
    /// dismissal hook runs in `SurfaceRouter::pop_overlay`.
    pub(crate) fn deactivate_dialog(&mut self, id: DialogKind) {
        self.set_dialog_keys(false);
        if id == DialogKind::Tools {
            self.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::ToolsDialog>()
                .info_detail = false;
            self.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::ToolsDialog>()
                .info_scroll = 0;
        }
        if id == DialogKind::Threads {
            self.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::ThreadsDialog>()
                .loading = false;
            self.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::ThreadsDialog>()
                .info_detail = false;
            self.session.session_detail = None;
            self.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::ThreadsDialog>()
                .info_scroll = 0;
        }
        if id == DialogKind::Models {
            self.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::ModelsDialog>()
                .info_detail = false;
            self.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::ModelsDialog>()
                .info_scroll = 0;
        }
        if id == DialogKind::Connections {
            self.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
                .info_detail = false;
            self.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
                .info_standalone = false;
            self.surfaces.connection_detail = None;
            self.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
                .info_scroll = 0;
        }
        if id == DialogKind::SessionTrace {
            let dlg = self
                .surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::SessionTraceDialog>();
            dlg.view = crate::shell::surfaces::TraceView::Rounds;
            dlg.turn_cursor = 0;
            dlg.info_scroll = 0;
        }
        if id == DialogKind::ContextPlan {
            // The body disclosure belongs to this open, not to the next one: a
            // dismissed inspector that remembered an expanded block would show a
            // sub-view the operator never asked for (ADR-0220 §6).
            self.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::ContextPlanDialog>()
                .body_open = false;
        }
        if id == DialogKind::Queue {
            self.release_queue_editor_hold();
        }
        if id == DialogKind::HistorySearch {
            self.restore_stashed_draft();
            self.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::HistorySearchDialog>()
                .index = 0;
            self.surfaces
                .surfaces
                .dlg_mut::<crate::shell::surfaces::HistorySearchDialog>()
                .scroll = 0;
        }
    }

    /// Dismiss the active dialog overlay, restoring the dialog underneath (if
    /// any). Strictly **overlay-scoped**: it never leaves the Scene.
    pub(crate) fn dismiss_active_dialog(&mut self) -> bool {
        if let Some(id) = self.active_dialog() {
            self.deactivate_dialog(id);
            self.surfaces.surfaces.pop_overlay();
            true
        } else {
            false
        }
    }

    /// Leave a root scene back to the scene it came from.
    pub(crate) fn leave_scene(&mut self) -> bool {
        let leaving = self.current_scene();
        if leaving == SceneKind::Thread {
            return false;
        }
        let sheets = self.surfaces.surfaces.take_sheets();
        self.surfaces.surfaces.back_scene();
        for s in sheets {
            self.on_sheet_dismissed(s);
        }
        if leaving == SceneKind::Subagent {
            self.threads.focus_stack.clear();
            self.reset_view_state();
        }
        self.deactivate_scene(leaving);
        true
    }

    /// Actively leave the current surface: close active tab, or leave scene if no tabs exist.
    pub(crate) fn close_scene(&mut self) -> bool {
        let active_idx = self.surfaces.surfaces.active_tab_index();
        if self.surfaces.surfaces.tabs().get(active_idx).is_some() {
            self.close_tab(active_idx).is_some()
        } else {
            self.leave_scene()
        }
    }

    /// Step back in active tab's navigation stack (Alt+[, ADR-0092 [INV-NAV-03]).
    pub(crate) fn tab_history_back(&mut self) -> bool {
        if self.in_subagent_view() {
            return self.exit_subagent();
        }
        let leaving = self.current_scene();
        if self.surfaces.surfaces.tab_history_back() {
            self.deactivate_scene(leaving);
            self.surfaces.surfaces.unwind_scene(leaving);
            self.reset_view_state();
            true
        } else {
            false
        }
    }

    /// Step forward in active tab's navigation stack (Alt+], ADR-0092 [INV-NAV-03]).
    pub(crate) fn tab_history_forward(&mut self) -> bool {
        let leaving = self.current_scene();
        if self.surfaces.surfaces.tab_history_forward() {
            self.deactivate_scene(leaving);
            self.surfaces.surfaces.unwind_scene(leaving);
            self.reset_view_state();
            true
        } else {
            false
        }
    }

    /// Step back one level **inside** the active Scene.
    pub(crate) fn scene_back(&mut self) {
        // The log scene has no sub-layer: `Esc` at this depth means "back to the
        // transcript", so it pops the scene itself rather than being spent. That
        // is what the reading surface's own footer promises.
        if self.close_command_log_scene() {
            return;
        }
        if self.current_scene() == SceneKind::Settings {
            if self.surfaces.config_dropdown.is_some() {
                self.surfaces.config_dropdown = None;
                return;
            }
            if self.surfaces.config_focus == crate::shell::overlays::ConfigFocus::Detail {
                if crate::shell::overlays::ConfigCategory::from_index(self.surfaces.config_category)
                    == crate::shell::overlays::ConfigCategory::Appearance
                {
                    self.surfaces.theme = crate::shell::config::resolve_theme_with_profile(
                        &self.surfaces.color_scheme,
                        &self.surfaces.custom_color_scheme,
                        &self.surfaces.profile,
                    );
                    self.surfaces.config_detail_index =
                        crate::shell::config::color_scheme_index(&self.surfaces.color_scheme);
                }
                self.surfaces.config_focus = crate::shell::overlays::ConfigFocus::Categories;
            }
            return;
        }
        if self.current_scene() == SceneKind::Dashboard {
            if self.surfaces.host_preview.is_some() {
                self.surfaces.host_preview = None;
                self.surfaces.host_preview_scroll = 0;
                return;
            }
            if self.surfaces.host_prompting {
                self.surfaces.host_prompting = false;
                self.surfaces.host_prompt_new = false;
                self.composer.input.clear();
                self.set_cursor(0);
            }
        }
    }

    /// Explicitly close a retained dialog, dropping both its state and UI payload.
    pub(crate) fn close_dialog(&mut self, id: DialogKind) {
        if self.active_dialog() == Some(id) {
            self.deactivate_dialog(id);
            self.surfaces.surfaces.pop_overlay();
        }
        self.surfaces.surface_store.close(id);
        self.surfaces.surfaces.dialogs.reset(id);
    }

    /// Pop the deepest sub-layer of a view or dialog.
    pub(crate) fn pop_sublayer(&mut self) -> bool {
        if self.active_dialog() == Some(DialogKind::Notices) {
            let detail = self
                .surfaces
                .surfaces
                .dlg::<crate::shell::surfaces::NoticesDialog>()
                .detail;
            if detail {
                self.surfaces
                    .surfaces
                    .dlg_mut::<crate::shell::surfaces::NoticesDialog>()
                    .detail = false;
                return true;
            }
            self.close_notice_viewer();
            return true;
        }
        if self.surfaces.surfaces.active_sheet().is_some() {
            return false;
        }
        if self.dialog_keys() {
            self.set_dialog_keys(false);
            return true;
        }
        if self.current_scene() == SceneKind::Settings {
            if self.surfaces.config_dropdown.is_some() {
                self.surfaces.config_dropdown = None;
                return true;
            }
            if self.surfaces.config_focus == crate::shell::overlays::ConfigFocus::Detail {
                self.surfaces.config_focus = crate::shell::overlays::ConfigFocus::Categories;
                return true;
            }
        }
        if self.current_scene() == SceneKind::Dashboard {
            if self.surfaces.host_preview.is_some() {
                self.surfaces.host_preview = None;
                self.surfaces.host_preview_scroll = 0;
                return true;
            }
            if self.surfaces.host_prompting {
                self.surfaces.host_prompting = false;
                self.surfaces.host_prompt_new = false;
                self.composer.input.clear();
                self.set_cursor(0);
                return true;
            }
        }
        if let Some(dialog) = self.active_dialog() {
            match dialog {
                DialogKind::SessionTrace => {
                    let t = &mut self
                        .surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::SessionTraceDialog>();
                    match t.view {
                        crate::shell::surfaces::TraceView::AttemptInfo(_) => {
                            t.view = crate::shell::surfaces::TraceView::Turns;
                            t.info_scroll = 0;
                            return true;
                        }
                        crate::shell::surfaces::TraceView::Turns => {
                            t.view = crate::shell::surfaces::TraceView::Rounds;
                            t.turn_cursor = 0;
                            t.scroll = 0;
                            return true;
                        }
                        crate::shell::surfaces::TraceView::RoundInfo => {
                            t.view = crate::shell::surfaces::TraceView::Rounds;
                            t.info_scroll = 0;
                            return true;
                        }
                        crate::shell::surfaces::TraceView::Rounds => {}
                    }
                }
                DialogKind::ContextPlan
                    if self
                        .surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ContextPlanDialog>()
                        .body_open =>
                {
                    // A sub-view collapses before the dialog does: Esc on an
                    // expanded body returns the reader to the plan, not to the
                    // transcript (ADR-0220 §6).
                    let e = self
                        .surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ContextPlanDialog>();
                    e.body_open = false;
                    e.scroll = 0;
                    return true;
                }
                DialogKind::Threads
                    if self
                        .surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ThreadsDialog>()
                        .info_detail =>
                {
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ThreadsDialog>()
                        .info_detail = false;
                    self.session.session_detail = None;
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ThreadsDialog>()
                        .info_scroll = 0;
                    return true;
                }
                DialogKind::Tools
                    if self
                        .surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ToolsDialog>()
                        .info_detail =>
                {
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ToolsDialog>()
                        .info_detail = false;
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ToolsDialog>()
                        .info_scroll = 0;
                    return true;
                }
                DialogKind::Models
                    if self
                        .surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ModelsDialog>()
                        .info_detail =>
                {
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ModelsDialog>()
                        .info_detail = false;
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ModelsDialog>()
                        .info_scroll = 0;
                    return true;
                }
                DialogKind::Connections
                    if self
                        .surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
                        .info_detail =>
                {
                    let standalone = self
                        .surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
                        .info_standalone;
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
                        .info_detail = false;
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
                        .info_standalone = false;
                    self.surfaces.connection_detail = None;
                    self.surfaces
                        .surfaces
                        .dlg_mut::<crate::shell::surfaces::ConnectionsDialog>()
                        .info_scroll = 0;
                    return !standalone;
                }
                _ => {}
            }
        }
        false
    }

    /// The dispatcher-facing dismiss verb.
    pub(crate) fn dismiss_surface(&mut self) -> bool {
        if self.active_dialog() == Some(DialogKind::Palette) {
            self.pop_transient_surface();
            return true;
        }
        self.dismiss_active_dialog()
    }

    pub(crate) fn reset_view_state(&mut self) {
        self.threads.scroll = 0;
        self.threads.follow_bottom = true;
        self.threads.selection = SelectionState::None;
        self.viewport.drag.cancel();
        self.threads.sticky_step = None;
        self.threads.sticky_summary_line = None;
        self.threads.pin_summary_line = None;
        self.threads.scroll_settle_pending = false;
        self.threads.focus.enter_composer();
    }

    pub fn viewed_chrome(&self) -> SessionChrome {
        self.threads.chrome_snapshot()
    }

    /// Write the foreground thread's activity phase, retiring its
    /// transport-setback clause by the same rule as
    /// [`workspaces::ThreadInstance::set_phase`].
    pub fn set_phase(&mut self, phase: Option<nuo_view::phase::Phase>) {
        self.threads.set_phase(phase);
    }

    /// Whether any resident thread currently carries a live transport setback.
    pub fn has_live_transport_setback(&self) -> bool {
        self.threads.has_live_transport_setback()
    }

    pub fn clear_responding(&mut self) {
        self.threads.set_phase(None);
        self.threads.round_started_at = None;
        self.threads.loop_status = nuo_protocol::LoopStatus::Idle;
        if !self.session.current_session_id.is_empty() {
            self.session
                .running_sessions
                .remove(&self.session.current_session_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::shell::surfaces::ClientTab;

    #[test]
    fn open_tab_checkpoints_departing_context_and_restores_target_context() {
        let mut app = crate::shell::tests::new_app_for_relay_tests();
        app.surfaces
            .surfaces
            .open_tab(ClientTab::thread("s1", Some("Thread 1")));
        app.surfaces.surfaces.select_tab(0);

        // Mutate Tab 0 context
        app.threads
            .focus
            .enter_transcript(crate::shell::focus::TranscriptFocus::Browse);
        app.threads.scroll = 15;
        app.composer.input = "draft for thread 1".to_string();
        app.composer.cursor_position = 4;
        app.composer.input_scroll = 2;

        // Open/switch to Tab 1 (Thread 2)
        let idx = app.open_tab(ClientTab::thread("s2", Some("Thread 2")));
        assert_eq!(idx, 1);
        assert_eq!(app.surfaces.surfaces.active_tab_index(), 1);

        // Tab 1 starts with default context
        assert!(app.threads.focus.is_composer());
        assert_eq!(app.threads.scroll, 0);
        assert_eq!(app.composer.input, "");
        assert_eq!(app.composer.cursor_position, 0);

        // Mutate Tab 1 context
        app.composer.input = "draft for thread 2".to_string();
        app.composer.cursor_position = 8;

        // Open/focus back to existing Tab 0 (Thread 1)
        let idx0 = app.open_tab(ClientTab::thread("s1", Some("Thread 1")));
        assert_eq!(idx0, 0);
        assert_eq!(app.surfaces.surfaces.active_tab_index(), 0);

        // Tab 0 context is completely restored
        assert!(app.threads.focus.is_transcript());
        assert_eq!(app.threads.scroll, 15);
        assert_eq!(app.composer.input, "draft for thread 1");
        assert_eq!(app.composer.cursor_position, 4);
        assert_eq!(app.composer.input_scroll, 2);

        // Open/focus back to Tab 1 (Thread 2)
        let idx1 = app.open_tab(ClientTab::thread("s2", Some("Thread 2")));
        assert_eq!(idx1, 1);
        assert_eq!(app.composer.input, "draft for thread 2");
        assert_eq!(app.composer.cursor_position, 8);
    }
}
