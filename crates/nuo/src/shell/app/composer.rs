//! Composer input state: caret ownership, selection adoption/deletion, draft parking/restoring, Esc and Ctrl-C arming, token reporting.
use super::*;

impl App {
    /// The double-press confirmation policy for *time-windowed* gestures:
    /// the first press arms a wall-clock window, and a second press inside
    /// it fires (a later press starts a fresh window instead). Two gestures
    /// use this shape — Ctrl+C ×2 quit (`Self::CTRL_C_ARM_WINDOW`) and
    /// Esc ×2 interrupt (`Self::ESC_ARM_WINDOW`) — both frequent, reversible
    /// intents where a lapsed window must silently re-arm rather than trap.
    /// The rarer, destructive confirms (Ctrl+X → `y` history wipe, the
    /// dashboard's `k` kill) use the complementary *keystroke-armed* policy
    /// instead: the armed state lives exactly one keystroke, no timeout —
    /// a stray `y` an hour later must never wipe history.
    pub const CTRL_C_ARM_WINDOW: std::time::Duration = std::time::Duration::from_secs(2);
    /// The Esc interrupt double-press window — see
    /// `Self::CTRL_C_ARM_WINDOW` for the shared confirmation policy.
    pub const ESC_ARM_WINDOW: std::time::Duration = std::time::Duration::from_secs(2);
    /// Record an input-history entry with the on-disk cap mirrored in memory:
    /// `HISTORY_CAP` bounds the persisted union, so an unbounded in-memory
    /// `Vec` would grow past it over a long-lived TUI (each entry is small,
    /// but a multi-day session with heavy prompt reuse is unbounded anyway).
    /// Evicts from the oldest end.
    pub(super) fn push_history(&mut self, entry: nuo_protocol::HistoryEntry) {
        self.composer.input_history.push(entry);
        if self.composer.input_history.len() > nuo_protocol::history::HISTORY_CAP {
            let overflow = self.composer.input_history.len() - nuo_protocol::history::HISTORY_CAP;
            self.composer.input_history.drain(..overflow);
        }
    }

    /// The token-source report for one session, from whichever source this
    /// frontend has: the shared in-process ledger (standalone path) or the
    /// on-demand harness snapshot (attach path). `None` in attach mode while
    /// the `QueryTokenUsage` round-trip is still in flight.
    pub fn token_source_report(&self, session_id: &str) -> Option<nuo_protocol::TokenSourceReport> {
        if let Some(ledger) = &self.telemetry.token_ledger {
            Some(ledger.snapshot_for_session(session_id))
        } else {
            self.threads.token_report.clone()
        }
    }

    /// Whether the Ctrl+C quit window is currently armed (a second Ctrl+C
    /// before the deadline quits). Wall-clock based; an elapsed deadline
    /// reads as disarmed.
    pub fn ctrl_c_armed(&self) -> bool {
        self.surfaces
            .ctrl_c_armed_until
            .is_some_and(|until| std::time::Instant::now() < until)
    }

    /// Arm the Ctrl+C quit window until the given deadline, or disarm it
    /// entirely when called with `None`.
    pub fn arm_ctrl_c(&mut self, until: Option<std::time::Instant>) {
        self.surfaces.ctrl_c_armed_until = until;
    }

    /// Whether the Esc interrupt window is currently armed (a second Esc
    /// before the deadline interrupts the viewed session's running round).
    /// Wall-clock based; an elapsed deadline reads as disarmed.
    pub fn esc_armed(&self) -> bool {
        self.surfaces
            .esc_armed_until
            .is_some_and(|until| std::time::Instant::now() < until)
    }

    /// Arm the Esc interrupt window until the given deadline, or disarm it
    /// entirely when called with `None`.
    pub fn arm_esc(&mut self, until: Option<std::time::Instant>) {
        self.surfaces.esc_armed_until = until;
    }

    /// Register one Esc press in the interrupt-confirmation flow: the first
    /// press arms the window (returns `false`), a second press inside it
    /// fires (returns `true` and disarms), and a press after the window has
    /// lapsed starts a fresh window instead of firing a stale confirmation.
    pub fn esc_press(&mut self) -> bool {
        if self.esc_armed() {
            self.surfaces.esc_armed_until = None;
            true
        } else {
            self.surfaces.esc_armed_until = Some(std::time::Instant::now() + Self::ESC_ARM_WINDOW);
            false
        }
    }

    /// Per-frame bookkeeping for the Esc interrupt window: lapse it once
    /// the wall-clock deadline passes, or immediately when the *scene-scoped*
    /// interrupt target no longer has a running round — there is nothing left
    /// to interrupt, so keeping the toast up would mislead. The target is the
    /// one the scene's Esc resolves to (scene scope): the viewed
    /// session on the chat scenes (`running_sessions`), or the
    /// focused child's own liveness on the Subagent scene. Never the runtime's
    /// global primary-only `is_responding` flag: a background view armed from its
    /// own running round must survive the primary being idle, and a subagent
    /// arm must lapse the moment *that child* settles even while the parent
    /// keeps running.
    pub fn tick_esc_arm(&mut self) {
        if let Some(until) = self.surfaces.esc_armed_until
            && std::time::Instant::now() >= until
        {
            self.surfaces.esc_armed_until = None;
        }
        if !self.esc_armed() {
            return;
        }
        let target_running = if self.current_scene() == crate::shell::surfaces::SceneKind::Subagent
        {
            self.focused_subagent_running()
        } else {
            self.session
                .running_sessions
                .contains(self.session.current_session_id.as_str())
        };
        if !target_running {
            self.surfaces.esc_armed_until = None;
        }
    }

    pub fn byte_cursor(&self) -> usize {
        self.composer.cursor_position.min(self.composer.input.len())
    }

    /// The composer caret in **wire units**: a Unicode scalar (char) index into
    /// `input`.
    ///
    /// `cursor_position` is a *byte* offset — the editor motions
    /// (`crate::shell::input::readline`), the render grid
    /// ([`crate::shell::composer_grid`]), and the `@`-mention scanner all index
    /// by bytes. The control-plane contract is different:
    /// [`nuo_protocol::AgentRequest::CompleteComposer`] and
    /// [`nuo_tool::InputCompletion`]'s `replace_start`/`replace_end` are
    /// **Unicode scalar indices** (`nuo-server`'s completion engine converts
    /// them with `char_to_byte`). Sending bytes where the backend reads chars
    /// silently dead-ends every completion whose prefix is not pure ASCII: the
    /// backend cannot resolve the offset, returns no items, and a mention typed
    /// mid-paragraph in (say) Chinese never opens its menu. Convert here, at the
    /// one boundary where local byte offsets meet the wire contract.
    pub fn wire_cursor(&self) -> usize {
        let mut byte = self.composer.cursor_position.min(self.composer.input.len());
        while byte > 0 && !self.composer.input.is_char_boundary(byte) {
            byte -= 1;
        }
        self.composer.input[..byte].chars().count()
    }

    /// The width the composer lays its text out at, or `0` before the first
    /// frame has published a composer rect.
    ///
    /// Caret ↑/↓ walk the *wrapped* rows, so the resolver needs the geometry
    /// the panel is actually drawn at. `0` is the "not measured yet" sentinel:
    /// the grid then falls back to [`TextGrid::unwrapped`], one row per
    /// logical line, instead of guessing a width.
    pub fn composer_grid_width(&self) -> usize {
        self.viewport
            .ui
            .bounds(crate::shell::ui::UiKey::Composer)
            .map_or(0, |rect| {
                crate::shell::composer::composer_text_width(rect.width as usize)
            })
    }

    /// The composer's visual text grid at the last drawn geometry. Every
    /// caller (caret motion, selection extension, scroll bookkeeping) resolves
    /// its rows here, so none of them can disagree with the renderer.
    pub fn composer_grid(&self) -> TextGrid {
        match self.composer_grid_width() {
            0 => TextGrid::unwrapped(&self.composer.input),
            width => TextGrid::new(&self.composer.input, width),
        }
    }

    /// Highest scroll offset the input viewport supports at the last drawn
    /// size: wrapped rows minus visible rows. `None` when no composer rect
    /// is known (nothing drawn yet, or an overlay owns the surface).
    pub fn input_scroll_max(&self) -> Option<usize> {
        let rect = self.viewport.ui.bounds(crate::shell::ui::UiKey::Composer)?;
        let text_width = crate::shell::composer::composer_text_width(rect.width as usize);
        let rows = TextGrid::new(&self.composer.input, text_width).row_count();
        let visible = (rect.height as usize)
            .saturating_sub(nuo_ui_primitives::design::COMPOSER_VERTICAL_CHROME_ROWS as usize)
            .max(1);
        Some(rows.saturating_sub(visible))
    }

    /// Step the input viewport by `lines` wrapped rows (wheel ticks pass 4,
    /// matching the transcript's wheel cadence). Returns the new offset, or
    /// `None` when the box isn't scrollable. Manual scrolling is a *reading
    /// excursion*: the caret-follow clamp in `cursor_screen_pos` does not
    /// chase the caret until the next caret-moving key, so browsing the draft
    /// never yanks the view back.
    pub fn step_input_scroll(&mut self, up: bool, lines: usize) -> Option<usize> {
        let max = self.input_scroll_max()?;
        if max == 0 {
            return None;
        }
        let target = if up {
            self.composer.input_scroll.saturating_sub(lines)
        } else {
            (self.composer.input_scroll + lines).min(max)
        };
        if target != self.composer.input_scroll {
            self.composer.input_scroll = target;
            self.composer.input_scroll_follow_cursor = false;
        }
        Some(self.composer.input_scroll)
    }

    /// Whether a selection-drag pointer at row `y` should arm composer
    /// edge-autoscroll: the drag must be active with its anchor in the input
    /// box, the box must be on screen with hidden rows on the side being
    /// crossed, and the pointer must sit beyond the input's text rows — above
    /// the first text row, or at/below the last one (the panel's own chrome
    /// rows and the area clean outside the box both count as "past the edge",
    /// exactly like every GUI text surface). Returns the direction (`true` =
    /// up) or `None` when the pointer is back inside the text rows and the
    /// drag should follow it normally.
    pub fn input_drag_scroll_edge(&self, y: u16) -> Option<bool> {
        let anchored_in_input = self
            .viewport
            .drag
            .anchor
            .as_ref()
            .is_some_and(|a| a.message_idx == crate::shell::render::INPUT_MSG_IDX);
        if !(self.viewport.drag.active && anchored_in_input) {
            return None;
        }
        let rect = self.viewport.ui.bounds(crate::shell::ui::UiKey::Composer)?;
        let max = self.input_scroll_max()?;
        if max == 0 {
            return None; // every wrapped row is visible; nothing to scroll to
        }
        let text_top = rect.y + nuo_ui_primitives::design::COMPOSER_TEXT_ROW_OFFSET;
        let text_bottom_exclusive = rect.y
            + rect
                .height
                .saturating_sub(nuo_ui_primitives::design::COMPOSER_VERTICAL_CHROME_ROWS);
        if y < text_top && self.composer.input_scroll > 0 {
            Some(true)
        } else if y >= text_bottom_exclusive && self.composer.input_scroll < max {
            Some(false)
        } else {
            None
        }
    }

    /// Advance an armed edge-autoscroll by one wrapped row, extending the
    /// selection head to the viewport edge the scroll just exposed. Returns
    /// whether anything moved (the caller redraws only then). Called from
    /// both the pointer's move events (immediate feedback) and the event
    /// loop's heartbeat tick (so holding the pointer still at the edge keeps
    /// scrolling); lazily disarms itself if the drag is no longer active.
    pub fn step_input_drag_scroll(&mut self) -> bool {
        let Some(up) = self.composer.input_drag_scroll else {
            return false;
        };
        if !self.viewport.drag.active {
            self.composer.input_drag_scroll = None;
            return false;
        }
        let Some(max) = self.input_scroll_max() else {
            return false;
        };
        let target = if up {
            self.composer.input_scroll.saturating_sub(1)
        } else {
            (self.composer.input_scroll + 1).min(max)
        };
        if target == self.composer.input_scroll {
            return false;
        }
        self.composer.input_scroll = target;
        self.composer.input_scroll_follow_cursor = false;

        // Resolve the newly-exposed viewport edge through the same wrap the
        // renderer uses, and pin the selection head to its byte — hidden rows
        // are not in the layout map, so the head cannot be resolved from the
        // pointer; the edge *is* the pointer as far as the selection cares.
        let Some(rect) = self.viewport.ui.bounds(crate::shell::ui::UiKey::Composer) else {
            return false;
        };
        let text_width = crate::shell::composer::composer_text_width(rect.width as usize);
        let visible = (rect.height as usize)
            .saturating_sub(nuo_ui_primitives::design::COMPOSER_VERTICAL_CHROME_ROWS as usize)
            .max(1);
        let grid = TextGrid::new(&self.composer.input, text_width);
        let wrapped = grid.rows();
        if wrapped.is_empty() {
            return false;
        }
        let edge_row = if up {
            target.min(wrapped.len() - 1)
        } else {
            (target + visible - 1).min(wrapped.len() - 1)
        };
        let byte = if up {
            wrapped[edge_row].start_byte
        } else {
            wrapped[edge_row].end_byte.min(self.composer.input.len())
        };
        self.viewport.drag.update_to_cursor(
            &mut self.threads.selection,
            nuo_view::model::layout::SemanticCursor::new(
                crate::shell::render::INPUT_MSG_IDX,
                0,
                byte,
            ),
        );
        if target == 0 || target == max {
            // The pointer is still held, but no hidden row remains in this
            // direction. Stop the animation heartbeat now; a later mouse-drag
            // report will re-arm it if geometry or direction changes.
            self.composer.input_drag_scroll = None;
        }
        true
    }

    /// Set the logical input caret position. Physical cursor placement has one
    /// writer only: the next frame's terminal commit transaction.
    pub fn set_cursor(&mut self, pos: usize) {
        self.composer.cursor_position = pos;
        self.composer.input_scroll_follow_cursor = true;
    }

    /// Set the input caret to the end of `self.composer.input` (common case after a
    /// programmatic input replacement: history navigation, modal restore,
    /// paste). Equivalent to `set_cursor(self.composer.input.chars().count())` but
    /// reads as intent at the call site.
    pub fn set_cursor_end(&mut self) {
        let end = self.composer.input.len();
        self.set_cursor(end);
    }

    /// Whether the active selection covers a piece of the composer's text —
    /// the precondition for the caret-relay and delete-selection behaviours.
    /// Supports whole-input selections (`Block` on `INPUT_MSG_IDX`) and
    /// drag-selected ranges (`Range` on `INPUT_MSG_IDX`).
    pub fn has_input_selection(&self) -> bool {
        if !self.threads.selection.is_active() {
            return false;
        }
        match &self.threads.selection {
            SelectionState::Block { message_idx, .. } => {
                *message_idx == crate::shell::render::INPUT_MSG_IDX
            }
            SelectionState::TableCell { message_idx, .. } => {
                *message_idx == crate::shell::render::INPUT_MSG_IDX
            }
            SelectionState::Range { anchor, head } => {
                anchor.message_idx == crate::shell::render::INPUT_MSG_IDX
                    && head.message_idx == crate::shell::render::INPUT_MSG_IDX
            }
            SelectionState::InputRange {
                anchor_byte,
                head_byte,
            } => anchor_byte != head_byte,
            SelectionState::None => false,
        }
    }

    /// Adopt the caret to the given edge of the input selection and drop
    /// the selection, restoring the (previously hidden) caret at that edge.
    /// `Head` is the release point where the mouse drag finished, while `Tail`
    /// is the anchor point where the drag began.
    ///
    /// No-op (returns `false`) unless `Self::has_input_selection`.
    pub fn adopt_caret_from_input_selection(&mut self, edge: SelectionEdge) -> bool {
        if !self.has_input_selection() {
            return false;
        }
        let pos = match &self.threads.selection {
            SelectionState::Block { .. } => match edge {
                SelectionEdge::Tail => 0,
                SelectionEdge::Head => self.composer.input.len(),
            },
            SelectionState::InputRange {
                anchor_byte,
                head_byte,
            } => {
                let byte = match edge {
                    SelectionEdge::Tail => *anchor_byte,
                    SelectionEdge::Head => *head_byte,
                };
                nuo_view::model::selection::floor_grapheme_boundary(&self.composer.input, byte)
                    .min(self.composer.input.len())
            }
            SelectionState::Range { anchor, head } => {
                let cursor = match edge {
                    SelectionEdge::Tail => *anchor,
                    SelectionEdge::Head => *head,
                };
                nuo_view::model::selection::floor_grapheme_boundary(
                    &self.composer.input,
                    cursor.byte_offset,
                )
                .min(self.composer.input.len())
            }
            _ => match edge {
                SelectionEdge::Tail => 0,
                SelectionEdge::Head => self.composer.cursor_position,
            },
        };
        self.threads.selection = SelectionState::None;
        self.viewport.drag.cancel();
        self.set_cursor(pos.min(self.composer.input.len()));
        true
    }

    /// Whether the next direction-key press should relay from the hidden
    /// caret position instead of acting on the *visible* (stale) caret:
    /// `true` while a whole-input selection is active on the composer and
    /// the composer owns the caret. Callers run this check *after* the
    /// direction key has been mapped through `route_event` but before its
    /// cursor mutation takes effect for the user — see the event loop's key
    /// relay for the exact sequencing.
    pub fn input_selection_relays_arrows(&self) -> bool {
        self.has_input_selection() && self.is_composer_focused()
    }

    /// Delete the composer text the active input selection covers (the standard
    /// editor behaviour: Backspace/Del over a selection replaces it).
    /// No-op (returns `false`) unless `Self::has_input_selection`.
    pub fn delete_input_selection(&mut self) -> bool {
        if !self.has_input_selection() {
            return false;
        }
        match &self.threads.selection {
            SelectionState::Block { message_idx, .. }
                if *message_idx == crate::shell::render::INPUT_MSG_IDX =>
            {
                self.composer.input.clear();
                self.threads.selection = SelectionState::None;
                self.viewport.drag.cancel();
                self.set_cursor(0);
                true
            }
            SelectionState::InputRange {
                anchor_byte,
                head_byte,
            } => {
                let start = (*anchor_byte)
                    .min(*head_byte)
                    .min(self.composer.input.len());
                let end = (*anchor_byte)
                    .max(*head_byte)
                    .min(self.composer.input.len());
                if start < end {
                    self.composer.input.replace_range(start..end, "");
                }
                let new_cursor = start;
                self.threads.selection = SelectionState::None;
                self.viewport.drag.cancel();
                self.set_cursor(new_cursor);
                true
            }
            SelectionState::Range { .. } => {
                if let Some((start, end)) = self.threads.selection.active_normalized_range() {
                    let start_byte = nuo_view::model::selection::floor_grapheme_boundary(
                        &self.composer.input,
                        start.byte_offset,
                    )
                    .min(self.composer.input.len());
                    let end_byte = nuo_view::model::selection::inclusive_grapheme_end(
                        &self.composer.input,
                        end.byte_offset,
                    )
                    .min(self.composer.input.len());
                    if start_byte < end_byte {
                        self.composer.input.replace_range(start_byte..end_byte, "");
                    }
                    let new_cursor = start_byte;
                    self.threads.selection = SelectionState::None;
                    self.viewport.drag.cancel();
                    self.set_cursor(new_cursor);
                    true
                } else {
                    self.threads.selection = SelectionState::None;
                    self.viewport.drag.cancel();
                    false
                }
            }
            _ => {
                self.threads.selection = SelectionState::None;
                self.viewport.drag.cancel();
                false
            }
        }
    }

    /// The single source of truth for which surface owns the terminal cursor
    /// this frame. See [`CaretOwner`].
    ///
    /// This is a pure function of active surface and edit mode — never of the
    /// selection, which is folded in separately by `Self::caret_visible`.
    /// Authoritative Stage-Scene-Overlay caret ownership.
    ///
    /// The input hierarchy strictly dictates which surface owns the physical cursor:
    /// 1. If an Overlay (Dialog/Sheet) is mounted in the overlay stack:
    ///    - If it accepts text input (Palette, search bar, editor form), it owns `CaretOwner::Overlay`.
    ///    - If it delegates to the composer (`HistorySearch`), it owns `CaretOwner::Composer`.
    ///    - Otherwise (browse dialogs, list navigation, delete confirmation), cursor is suppressed (`CaretOwner::None`).
    /// 2. If no overlay is mounted, the active root Scene owns the terminal:
    ///    - In `ThreadScene`, the composer and the transcript are **peer
    ///      planes** (ADR-0145): the composer owns `CaretOwner::Composer` while
    ///      its plane holds the keyboard, and the transcript plane owns none.
    ///    - Non-thread scenes without composer claim `CaretOwner::None`.
    pub fn caret_owner(&self) -> CaretOwner {
        use crate::shell::surfaces::{DialogKind, SheetKind};
        // The workspace-trust review replaces the thread body: there is no
        // composer behind it, and nothing on it takes text. Claiming the caret
        // would anchor the host IME over a decision that only keys answer.
        //
        // Gated on the same predicate the keyboard path uses, not on the bare
        // "is mounted" one: an overlay that renders *above* the review owns the
        // caret question in its own right, and a review parked behind another
        // tab's foreground is not this surface's business.
        if self.trust_review_owns_keyboard() {
            return CaretOwner::None;
        }
        if self.surfaces.surfaces.active_overlay().is_some() || self.active_sheet().is_some() {
            // Dialog key reference overlay suppresses caret
            if self.dialog_keys() {
                return CaretOwner::None;
            }
            // Confirmation sub-layers suppress caret
            if self.surfaces.pending_provider_delete.is_some() {
                return CaretOwner::None;
            }
            // The history panel is a composer extension (ADR-0044):
            // the composer is the single input and physical caret owner.
            if self.active_dialog() == Some(DialogKind::HistorySearch) {
                return if self.in_subagent_view() {
                    CaretOwner::None
                } else {
                    CaretOwner::Composer
                };
            }
            // Models and Connections search rows claim overlay caret
            if matches!(
                self.active_dialog(),
                Some(DialogKind::Models | DialogKind::Connections)
            ) {
                return if self.picker_search() {
                    CaretOwner::Overlay
                } else {
                    CaretOwner::None
                };
            }
            // Provider/Model key editor form
            if self
                .surfaces
                .surfaces
                .contains_sheet(SheetKind::ModelEditor)
            {
                return if !self.provider_editor.editor_model_settings_only
                    && self.provider_editor.editor_field == 0
                {
                    CaretOwner::Overlay
                } else {
                    CaretOwner::None
                };
            }
            if self.active_sheet() == Some(crate::shell::sheet::SheetKind::InputInjection)
                && self.surfaces.surfaces.active_overlay().is_none()
            {
                return CaretOwner::Overlay;
            }
            // The command palette query and the Custom Provider forms
            if matches!(self.active_dialog(), Some(DialogKind::Palette))
                || self
                    .surfaces
                    .surfaces
                    .contains_sheet(SheetKind::CustomProvider)
            {
                return CaretOwner::Overlay;
            }
            // Question Sheet's "Other" free-text entry
            if self.active_sheet() == Some(crate::shell::sheet::SheetKind::Question)
                && self.surfaces.surfaces.active_overlay().is_none()
                && self
                    .human
                    .question
                    .as_ref()
                    .is_some_and(|q| q.is_other_highlighted())
            {
                return CaretOwner::Overlay;
            }
            return CaretOwner::None;
        }

        // Scene layer: the composer owns the caret unless the transcript — its
        // peer plane — holds the keyboard (ADR-0145).
        if self.current_scene() == crate::shell::surfaces::SceneKind::Dashboard
            && self.surfaces.host_prompting
        {
            // The Dashboard's inline prompt borrows the composer buffer but
            // renders in the scene's own footer band, so the scene — not the
            // composer — owns the cursor while it is open.
            return CaretOwner::Scene;
        }
        if self.current_scene() != crate::shell::surfaces::SceneKind::Thread
            || self.threads.focus.is_transcript()
            || self.in_subagent_view()
        {
            CaretOwner::None
        } else {
            CaretOwner::Composer
        }
    }

    /// Whether the terminal cursor should be visible right now —
    /// `Self::caret_owner` plus the one extra rule that an active text
    /// selection hides the cursor (a block cursor would clash with the
    /// selection background). This is what every cursor site consults; no
    /// call site should re-derive visibility from raw fields.
    pub fn caret_visible(&self) -> bool {
        !self.threads.selection.is_active() && self.caret_owner() != CaretOwner::None
    }

    /// Whether the composer currently has input focus (owns the caret).
    pub fn is_composer_focused(&self) -> bool {
        self.caret_owner() == CaretOwner::Composer
    }

    /// Whether the composer has any draft text, active history recall, or staged attachments.
    pub fn has_composer_content(&self) -> bool {
        !self.composer.input.is_empty()
            || self.composer.history_index.is_some()
            || !self.composer.stashed_draft.is_empty()
            || !self.composer.pending_images.is_empty()
            || !self.composer.pending_text_pastes.is_empty()
    }

    /// The live composer buffers as a borrowed draft, without copying payloads.
    ///
    /// This is what the parked-draft ledger is fed. A `ComposerDraft` would have
    /// to clone every staged base64 image to say "nothing changed"; the borrow
    /// lets the ledger compare a cheap signal first and copy only on a real
    /// change ([`crate::shell::draft_store::LiveDraft`]).
    pub fn live_draft(&self) -> crate::shell::draft_store::LiveDraft<'_> {
        crate::shell::draft_store::LiveDraft {
            text: &self.composer.input,
            cursor_position: self.composer.cursor_position,
            pending_images: &self.composer.pending_images,
            pending_text_pastes: &self.composer.pending_text_pastes,
            input_scroll: self.composer.input_scroll,
        }
    }

    /// Clear the live composer buffer, attachments, scroll offset, and active history recall state.
    pub fn clear_composer(&mut self) {
        self.composer.input.clear();
        self.set_cursor(0);
        self.composer.input_scroll = 0;
        self.composer.history_index = None;
        self.clear_stashed_draft();
        self.composer.suggestion_index = None;
        self.composer.completion_dismissed = true;
        self.composer.pending_images.clear();
        self.composer.pending_text_pastes.clear();
        self.threads.selection = SelectionState::None;
        self.arm_ctrl_c(None);
        // An explicit clear is the user *deleting* the draft, not parking it
        // (ADR-0247): the ledger must forget it, or the next view transition
        // would hand the cleared text straight back.
        self.clear_parked_draft();
    }

    /// Mint the correlation id for a busy-Enter steer or a queued follow-up.
    ///
    /// The id is the **wire correlation** between the request the shell sends
    /// (`AgentRequest::Steer` / `AgentRequest::FollowUp`) and the admission
    /// event it observes (`SteerAdmitted` / `FollowUpStarted`). The message is
    /// not "transcript-owned" while pending: it waits in the outbox, and the
    /// transcript gains a row only at admission (ADR-0137). The same id is what
    /// `SteerMissed` / `SteerCancelled` / `SteerCancelFailed` and
    /// `DispatchRemoved` address.
    pub fn new_insert_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }

    /// Adopt `text` (plus its staged attachments) as the new **draft** — the
    /// live, editable, remembered input slot — entering draft mode
    /// (`history_index = None`). This is the single entry point for every
    /// path that places input into the composer as "the newest unsent input":
    /// the Phase-1 unsend restore, the Ctrl+R history insert, and the queue
    /// recall. With [`DraftAdoption::Replace`], whatever the draft held
    /// before is replaced (that content was either sent or superseded), so ↓
    /// past the newest history row later restores *this* input, never a
    /// stale one.
    ///
    /// [`DraftAdoption::StashCurrent`] is for the paths where the composer may
    /// hold work the user is mid-way through (an asynchronous steer restore, a
    /// queue recall): the adopted text becomes live and the previous content is
    /// captured into `stashed_draft`, so ↓ brings it back. Nothing is lost in
    /// either direction — which is the point: the old `OnlyIfIdle` policy made
    /// "the composer is busy" silently equivalent to "discard the restore".
    ///
    /// The staged attachments are stored both in `pending_*` (what ships on
    /// send) and mirrored into the stash (what ↓ restores).
    pub fn adopt_as_draft(
        &mut self,
        text: String,
        images: Vec<ImagePart>,
        text_pastes: Vec<String>,
        policy: DraftAdoption,
    ) {
        if policy == DraftAdoption::StashCurrent
            && (!self.composer.input.is_empty()
                || !self.composer.pending_images.is_empty()
                || !self.composer.pending_text_pastes.is_empty())
        {
            // Capture before the overwrite: the stash is an atomic
            // (text, caret, attachments, view offset) value, so the composer's
            // previous state returns intact rather than half-restored.
            self.stash_draft();
            // `stash_draft` clears the live buffers; the adopted content is
            // installed below. The stash must NOT then be re-pointed at that
            // content — the whole point is that ↓ brings back what the user was
            // writing, so the stash keeps the *previous* draft.
            self.composer.history_index = None;
            self.composer.input = text;
            self.set_cursor_end();
            if !images.is_empty() {
                self.composer.pending_images = images;
            }
            if !text_pastes.is_empty() {
                self.composer.pending_text_pastes = text_pastes;
            }
            self.composer.suggestion_index = None;
            self.composer.completion_dismissed = true;
            self.park_live_draft();
            return;
        }
        self.composer.history_index = None;
        self.composer.input = text;
        self.set_cursor_end();
        if !images.is_empty() {
            self.composer.pending_images = images;
        }
        if !text_pastes.is_empty() {
            self.composer.pending_text_pastes = text_pastes;
        }
        // Programmatic input replacement: latch the completion dismissal so
        // the popup doesn't flash until the next real edit.
        self.composer.suggestion_index = None;
        self.composer.completion_dismissed = true;
        // The adopted input *is* the returned draft: `↓` past the newest history
        // row must come back to this text, never to a stale remembered one.
        self.sync_stash_to_live();
        self.park_live_draft();
    }

    /// Atomic capture of the live composer into `stashed_draft`
    /// (ADR-0051 `[INV-COMP-03]`).
    ///
    /// This is the **park** half: the live buffers are cleared because the
    /// caller is about to lend the composer line to something else.
    pub fn stash_draft(&mut self) {
        self.composer.stashed_draft = nuo_view::composer_draft::ComposerDraft::capture(
            std::mem::take(&mut self.composer.input),
            self.composer.cursor_position,
            std::mem::take(&mut self.composer.pending_images),
            std::mem::take(&mut self.composer.pending_text_pastes),
            self.composer.input_scroll,
        );
        self.composer.cursor_position = 0;
        self.composer.input_scroll = 0;
    }

    /// Mirror the live composer into `stashed_draft` **without** taking it.
    ///
    /// This is the **`↓` return slot** half of the same value: while `↑` walks
    /// history the composer shows a read-only row, and the first `↑` parked the
    /// user's draft. Whenever the composer is in plain draft mode the stash must
    /// agree with the live buffer, otherwise walking `↓` past the newest row
    /// would restore a stale — or an empty — draft over text the user is looking
    /// at.
    fn sync_stash_to_live(&mut self) {
        self.composer.stashed_draft = nuo_view::composer_draft::ComposerDraft::capture(
            self.composer.input.clone(),
            self.composer.cursor_position,
            self.composer.pending_images.clone(),
            self.composer.pending_text_pastes.clone(),
            self.composer.input_scroll,
        );
    }

    /// Atomic restoration of `stashed_draft` into the live prompt, caret,
    /// attachments and view offset (ADR-0051 `[INV-COMP-03]`).
    pub fn restore_stashed_draft(&mut self) {
        let stashed = std::mem::take(&mut self.composer.stashed_draft);
        self.install_draft(stashed);
    }

    /// Install `draft` as the live composer state.
    ///
    /// The **only** way a stored draft becomes the live buffer. The caret is
    /// clamped to a `char` boundary by the value type, and the view offset is
    /// carried rather than re-derived, so restoring a long multi-line draft
    /// lands exactly where the user left the caret instead of at the end of a
    /// viewport that had scrolled to the top.
    ///
    /// Deliberately does **not** touch the stash: a restore *consumes* the stash
    /// (`restore_stashed_draft` takes it first), and a caller that means "this
    /// text is now the unsent draft" goes through [`Self::adopt_as_draft`].
    /// Mirroring here would make a rollback leave a stash behind, and the next
    /// `↓` would then resurrect text the user had just dismissed.
    pub fn install_draft(&mut self, draft: nuo_view::composer_draft::ComposerDraft) {
        let cursor = draft.clamped_cursor();
        self.composer.input = draft.text;
        self.composer.pending_images = draft.pending_images;
        self.composer.pending_text_pastes = draft.pending_text_pastes;
        self.composer.cursor_position = cursor;
        self.composer.input_scroll = draft.input_scroll;
        self.composer.input_scroll_follow_cursor = true;
        self.composer.suggestion_index = None;
        self.composer.completion_dismissed = true;
        self.park_live_draft();
    }

    /// Clear the stashed draft (ADR-0051 `[INV-COMP-03]`).
    pub fn clear_stashed_draft(&mut self) {
        self.composer.stashed_draft.clear();
    }

    /// Whether a stashed draft is currently held.
    pub fn has_stashed_draft(&self) -> bool {
        !self.composer.stashed_draft.is_empty()
    }

    /// The thread whose draft the composer is currently editing, if any.
    ///
    /// The active **tab's** thread id, and nothing else. A tab is what the user
    /// chose; its intra-tab scene (the transcript, a subagent zoom, a log, a
    /// diff) is a detail of how that thread is being read, and none of those
    /// stops the composer from owning the thread's draft. Only a workspace tab
    /// (Dashboard, Settings) has no thread — its inline prompt borrows the same
    /// buffer, and parking that borrow as a draft would resurrect a dashboard
    /// directive in the chat box.
    pub fn draft_thread_id(&self) -> Option<String> {
        self.surfaces
            .surfaces
            .active_tab()
            .and_then(|tab| tab.thread_id())
            .map(str::to_string)
            .filter(|id| !id.is_empty())
    }

    /// Whether the live composer buffers are the **thread's draft**.
    ///
    /// They are not while a sub-mode borrows the line: `↑`/`↓` recall shows a
    /// read-only history row, and Ctrl-R search shows the query needle. In both
    /// cases the user's actual draft is in `stashed_draft` (ADR-0051
    /// `[INV-COMP-03]`), so parking the live buffer then would overwrite the
    /// thread's draft with a history row or a search query.
    pub fn composer_owns_thread_draft(&self) -> bool {
        self.composer.history_index.is_none()
            && self.active_dialog() != Some(crate::shell::surfaces::DialogKind::HistorySearch)
            // The stdin prompt borrows the buffer for text meant for a running
            // command — possibly a password. It is never the thread's draft: the
            // draft is the stash the sheet parked, and persisting the buffer
            // would write that stdin to the draft ledger on disk (ADR-0288
            // `[INV-ASK-02]`).
            && self.active_sheet() != Some(crate::shell::sheet::SheetKind::InputInjection)
    }

    /// Park the composer under the thread that owns it, whichever mode it is in.
    ///
    /// Unlike [`Self::park_live_draft`], this does **not** require the composer
    /// to be showing the thread's draft: during `↑`/`↓` recall or Ctrl-R search
    /// it parks the stash instead of the borrowed buffer
    /// ([`Self::park_owned_composer`]). A departure is exactly the moment the
    /// borrow ends, so it must resolve the right source rather than skip.
    pub(crate) fn park_current_thread_draft(&mut self) {
        let Some(thread_id) = self.draft_owner() else {
            return;
        };
        self.park_owned_composer(&thread_id);
        self.composer.draft_thread = Some(thread_id);
    }

    /// The thread that **owns** the live composer buffers (ADR-0247).
    ///
    /// `draft_thread` is authoritative whenever it is set: the buffer may already
    /// be showing an arriving tab while the text in it still belongs to the
    /// thread being left, so re-deriving the owner from the foreground at that
    /// instant would park one thread's draft under another's id. The foreground is
    /// consulted only before the first hand-off (a freshly built `App`).
    fn draft_owner(&self) -> Option<String> {
        self.composer
            .draft_thread
            .clone()
            .or_else(|| self.draft_thread_id())
    }

    /// Park the live composer as the **current thread's** draft (ADR-0247).
    ///
    /// The one call site that publishes unsent input to durable state. It is
    /// cheap enough to run on every heartbeat: an unchanged draft is compared by
    /// a content signal and not copied at all.
    ///
    /// Deliberately *not* called from `clear_composer`/`send`: those paths must
    /// go through [`Self::clear_parked_draft`] instead, because "the user's input
    /// became an empty buffer" is a deletion, not a park.
    pub fn park_live_draft(&mut self) {
        if !self.composer_owns_thread_draft() {
            return;
        }
        let Some(thread_id) = self.draft_owner() else {
            return;
        };
        self.park_owned_composer(&thread_id);
        self.composer.draft_thread = Some(thread_id);
    }

    /// Park whatever the composer currently holds under `thread_id`.
    ///
    /// Three sources, one rule — the thread keeps **one** draft, and it is
    /// whichever text the user would get back by returning to the thread:
    ///
    /// - the composer owns the line: the live buffers are that draft;
    /// - a sub-mode borrows it (`↑`/`↓` recall, Ctrl-R search): the live buffers
    ///   hold a projection and the user's draft is the stash
    ///   ([ADR-0051](../../../../docs/adr/0051-composer-canonical-quadrant-modality-atomic-draft-capsule-and-in-place-recall-topology.md)
    ///   `[INV-COMP-03]`), so parking the borrowed row would overwrite the
    ///   thread's draft with whatever happened to be highlighted;
    /// - the live buffer is **empty** while the stash is not (the
    ///   input-injection sheet's borrow, or a queue recall the user then emptied):
    ///   the stash is the only real text, and parking the blank would *delete*
    ///   the thread's draft through `park_live`'s empty-means-gone rule.
    fn park_owned_composer(&mut self, thread_id: &str) {
        if self.composer_owns_thread_draft()
            && (!self.composer.input.is_empty()
                || !self.composer.pending_images.is_empty()
                || !self.composer.pending_text_pastes.is_empty())
        {
            let live = crate::shell::draft_store::LiveDraft {
                text: &self.composer.input,
                cursor_position: self.composer.cursor_position,
                pending_images: &self.composer.pending_images,
                pending_text_pastes: &self.composer.pending_text_pastes,
                input_scroll: self.composer.input_scroll,
            };
            self.surfaces.drafts.park_live(thread_id, live);
        } else if !self.composer.stashed_draft.is_empty() {
            let stashed = self.composer.stashed_draft.clone();
            self.surfaces.drafts.park(thread_id, stashed);
        } else if self.composer_owns_thread_draft() {
            // A genuinely empty composer: the user emptied it, so the stored
            // draft must go too (an explicit `clear_composer`/send already
            // forgets it directly; this covers the transition-path equivalent).
            self.surfaces.drafts.forget(thread_id);
        }
    }

    /// Hand the composer to the thread the user just arrived at.
    ///
    /// The **one** view-transition draft protocol (ADR-0247):
    ///
    /// 1. park what the composer holds, under the thread that owned it — the
    ///    departing one, read from `draft_thread`, never re-derived from whatever
    ///    the session id happens to be mid-transition;
    /// 2. install the arriving thread's parked draft, or a clean buffer when it
    ///    has none.
    ///
    /// Arriving at the thread that already owns the buffer is a no-op, which is
    /// what makes re-focusing the active tab (`Alt-1` on the tab you are on) a
    /// non-event instead of a silent draft reset.
    pub fn hand_composer_to_current_thread(&mut self) {
        let Some(arriving) = self.draft_thread_id() else {
            // A sub-mode borrowing the line ends first, handing the draft back
            // to the buffer, so the park below takes the draft and not the
            // borrowed query (ADR-0288).
            self.end_scene_surfaces();
            // Leaving the chat canvas for a workspace scene (Dashboard,
            // Settings): the composer line stops being any thread's draft. Park
            // it first — the scene borrows the same buffer for its inline
            // prompt, and a borrow must never be mistaken for the draft — then
            // release ownership so returning to the thread *installs* it again
            // instead of assuming the buffer still holds it.
            if let Some(departing) = self.composer.draft_thread.take() {
                self.park_owned_composer(&departing);
            }
            // The borrow ends with the canvas: `↑`/`↓` recall and Ctrl-R search
            // are thread-scoped modes, and leaving them armed over another
            // scene's buffer would let `↓` restore a history row into it.
            self.composer.history_index = None;
            self.clear_stashed_draft();
            self.composer.input.clear();
            self.composer.pending_images.clear();
            self.composer.pending_text_pastes.clear();
            self.composer.cursor_position = 0;
            self.composer.input_scroll = 0;
            return;
        };
        if self.composer.draft_thread.as_deref() == Some(arriving.as_str()) {
            return;
        }
        self.end_scene_surfaces();
        if let Some(departing) = self.composer.draft_thread.clone() {
            self.park_owned_composer(&departing);
        }
        self.composer.draft_thread = Some(arriving.clone());
        self.composer.history_index = None;
        self.clear_stashed_draft();
        self.composer.suggestion_index = None;
        self.composer.completion_dismissed = true;
        self.composer.input_drag_scroll = None;
        match self.surfaces.drafts.parked(&arriving).cloned() {
            Some(draft) => self.install_draft(draft),
            None => {
                self.composer.input.clear();
                self.composer.pending_images.clear();
                self.composer.pending_text_pastes.clear();
                self.composer.cursor_position = 0;
                self.composer.input_scroll = 0;
                self.composer.input_scroll_follow_cursor = true;
            }
        }
    }

    /// Park whatever the composer is holding **including the stash**, then
    /// force every parked draft on disk.
    ///
    /// The exit seam (ADR-0247). It runs before this `App` is torn down — a
    /// cross-thread tab switch, a `/new`, a fork, or a plain detach — because
    /// every one of those paths builds a *new* `App` and the unsent text must
    /// survive the gap. Park-under-`draft_thread` is shared with every other
    /// transition, so this adds only the flush.
    pub fn seal_drafts(&mut self) {
        self.park_current_thread_draft();
        self.surfaces.drafts.flush();
    }

    /// Retire the thread's draft: it is no longer unsent input.
    ///
    /// Called when the prompt was sent, the composer was explicitly cleared
    /// (Ctrl+C), or the thread was discarded. Both halves of "the draft" go:
    /// the ledger entry the thread owns **and** the transient stash, which may
    /// hold a duplicate of the same text (a queue recall / Ctrl+R insert mirrors
    /// the adopted text into the stash so `↓` returns it). Leaving either behind
    /// would resurrect text the user has already sent or deleted on the next view
    /// transition.
    pub fn clear_parked_draft(&mut self) {
        self.clear_stashed_draft();
        let Some(thread_id) = self.draft_owner() else {
            return;
        };
        self.surfaces.drafts.forget(&thread_id);
    }

    /// The currently active `ComposerExtensionKind`, if any.
    ///
    /// Floating overlays that attach directly to the Composer (History Search,
    /// Slash Commands, Mention completions) are extensions of the composer surface,
    /// borrowing its text buffer and projecting their candidates without self-contained footers.
    pub fn active_composer_extension(
        &self,
    ) -> Option<crate::shell::composer_extension::ComposerExtensionKind> {
        if self.active_dialog() == Some(crate::shell::surfaces::DialogKind::HistorySearch) {
            return Some(crate::shell::composer_extension::ComposerExtensionKind::HistorySearch);
        }
        if self.surfaces.surfaces.active_overlay().is_none() && !self.composer.completion_dismissed
        {
            match self.completion_kind() {
                crate::shell::completion::CompletionKind::Slash => {
                    let completions = self.completions();
                    let exact_match = completions.iter().any(|c| {
                        c.replace_start == 0
                            && c.replace_end == self.composer.input.len()
                            && c.label == self.composer.input
                    });
                    if !completions.is_empty() && !exact_match {
                        Some(crate::shell::composer_extension::ComposerExtensionKind::SlashCompletion)
                    } else {
                        None
                    }
                }
                crate::shell::completion::CompletionKind::Path => {
                    let completions = self.completions();
                    let exact_match = completions.iter().any(|c| {
                        c.replace_start == 0
                            && c.replace_end == self.composer.input.len()
                            && c.label == self.composer.input
                    });
                    if !completions.is_empty() && !exact_match {
                        Some(
                            crate::shell::composer_extension::ComposerExtensionKind::PathCompletion,
                        )
                    } else {
                        None
                    }
                }
                crate::shell::completion::CompletionKind::None => None,
            }
        } else {
            None
        }
    }

    /// Authoritative Canonical Quadrant Mode of the Composer (ADR-0051 [INV-COMP-01]).
    pub fn composer_mode(&self) -> nuo_view::composer_mode::ComposerMode {
        use nuo_view::composer_mode::{CompleteKind, ComposerMode};
        if self.active_dialog() == Some(crate::shell::surfaces::DialogKind::HistorySearch) {
            let selected_index = self
                .surfaces
                .surfaces
                .dlg::<crate::shell::surfaces::HistorySearchDialog>()
                .index;
            return ComposerMode::Search {
                query: self.composer.input.clone(),
                selected_index,
            };
        }
        if let Some(history_index) = self.composer.history_index {
            return ComposerMode::Recall { history_index };
        }
        if let Some(ext) = self.active_composer_extension() {
            match ext {
                crate::shell::composer_extension::ComposerExtensionKind::SlashCompletion => {
                    return ComposerMode::Complete {
                        kind: CompleteKind::Command,
                        needle: self.composer.input.clone(),
                        selected_index: self.composer.suggestion_index.unwrap_or(0),
                    };
                }
                crate::shell::composer_extension::ComposerExtensionKind::PathCompletion => {
                    return ComposerMode::Complete {
                        kind: CompleteKind::Context,
                        needle: self.composer.input.clone(),
                        selected_index: self.composer.suggestion_index.unwrap_or(0),
                    };
                }
                crate::shell::composer_extension::ComposerExtensionKind::HistorySearch => {
                    let selected_index = self
                        .surfaces
                        .surfaces
                        .dlg::<crate::shell::surfaces::HistorySearchDialog>()
                        .index;
                    return ComposerMode::Search {
                        query: self.composer.input.clone(),
                        selected_index,
                    };
                }
            }
        }
        ComposerMode::Edit
    }

    /// The editor chain's "end at chat" teardown:
    /// whatever picker the chain started from (the nav frame the opener
    /// just popped) hides with its parked composer draft handed back — the
    /// user resumes typing what they were typing before Ctrl+M. The stack
    /// is cleared: nothing between chat and here is reachable via Esc.
    pub(crate) fn restore_chat_after_editor_chain(&mut self) {
        while self.active_dialog().is_none() && self.surfaces.surfaces.active_overlay().is_some() {
            self.pop_transient_surface();
        }
        if let Some(id) = self.active_dialog() {
            self.deactivate_dialog(id);
        }
        // The editor chain ends at the dialog it started from; if even that
        // is gone, reveal the full-screen scene beneath.
        if self.active_dialog().is_none() && self.surfaces.surfaces.active_dialog().is_none() {
            self.surfaces.surfaces.dismiss_all_overlays();
        }
    }

    /// Park the composer into the shared draft stash so the input-injection
    /// modal (L3.5 β) can borrow the input line for free-text entry.
    ///
    /// Uses the same atomic stash as history recall (ADR-0051
    /// `[INV-COMP-03]`): one slot, one restore path, staged attachments
    /// included. The previous design kept a separate `injection_stashed_input:
    /// String` that silently dropped the user's pasted images and caret.
    pub fn park_input_draft(&mut self) {
        self.stash_draft();
        self.composer.input_scroll = 0;
        self.composer.suggestion_index = None;
    }

    /// Tear down the input-injection modal's borrowed state: hand the parked
    /// composer draft back. Does **not** touch the overlay stack.
    pub fn restore_input_draft(&mut self) {
        self.restore_stashed_draft();
        self.composer.input_scroll_follow_cursor = true;
        self.composer.suggestion_index = None;
        self.surfaces.modal_index = 0;
    }

    /// The active fuzzy query for the picker: the picker entity's own embedded
    /// field while its search sub-layer is active, else empty (browse mode
    /// shows every row). Never the composer line (ADR-0035).
    pub(crate) fn picker_query(&self) -> &str {
        match self.top_dialog() {
            Some(crate::shell::surfaces::DialogKind::Models)
                if self
                    .surfaces
                    .surfaces
                    .dlg::<crate::shell::surfaces::ModelsDialog>()
                    .search =>
            {
                self.surfaces
                    .surfaces
                    .dlg::<crate::shell::surfaces::ModelsDialog>()
                    .query
                    .text
                    .trim()
            }
            Some(crate::shell::surfaces::DialogKind::Connections)
                if self
                    .surfaces
                    .surfaces
                    .dlg::<crate::shell::surfaces::ConnectionsDialog>()
                    .search =>
            {
                self.surfaces
                    .surfaces
                    .dlg::<crate::shell::surfaces::ConnectionsDialog>()
                    .query
                    .text
                    .trim()
            }
            _ => "",
        }
    }
}
