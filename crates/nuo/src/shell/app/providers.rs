//! Provider modals state: template chooser, custom editor fields, the OAuth flow, and delete staging.
use super::*;

impl App {
    /// Open the curated template chooser — the "Add curated connection" entry
    /// point.
    /// The chat draft is already parked in `stashed_input` (the Connections list
    /// stashed it on open); the chooser is a pure list, so the composer line
    /// stays clear.
    pub fn open_preset_chooser(&mut self) {
        self.surfaces
            .surfaces
            .present_sheet(crate::shell::surfaces::SheetKind::ProviderPreset);
        self.provider_editor.preset_choice = 0;
        self.provider_editor.preset_scroll = 0;
        self.composer.input.clear();
        self.set_cursor(0);
    }

    /// Open the standalone custom-connection editor directly from
    /// Connections. Unlike a curated template selection, this is a sibling
    /// branch of the add flow, so the Connections panel stays below it on the
    /// transient navigation stack.
    pub fn open_custom_connection_editor(&mut self) {
        self.seed_custom_provider_from_template(&nuo_view::providers::CUSTOM_TEMPLATE);
        self.surfaces
            .surfaces
            .present_sheet(crate::shell::surfaces::SheetKind::CustomProvider);
        self.composer.input.clear();
        self.set_cursor(0);
    }

    /// Move the template-chooser selection, wrapping at the ends.
    pub fn move_preset_choice(&mut self, forward: bool) {
        let n = crate::PROVIDER_PRESETS.len();
        if n == 0 {
            return;
        }
        self.provider_editor.preset_choice = if forward {
            (self.provider_editor.preset_choice + 1) % n
        } else {
            (self.provider_editor.preset_choice + n - 1) % n
        };
    }

    /// Seed create-mode buffers from `template` without opening the editor.
    pub fn seed_custom_provider_from_template(&mut self, template: &ConnectionTemplate) {
        self.provider_editor.custom_edit_id = None;
        self.provider_editor.custom_fields = template.fields();
        self.provider_editor.custom_field = 0;
        self.provider_editor.custom_protocol_wire = template.protocol.to_string();
        self.provider_editor.custom_models =
            template.models.iter().map(|m| m.to_string()).collect();
        self.provider_editor.custom_url_hint = template.url_hint.to_string();
        self.provider_editor.custom_user_agent = template.user_agent.map(str::to_string);
        self.provider_editor.custom_auth = template.auth.clone();
        self.provider_editor.custom_provider_id = Some(template.id.to_string());
        self.provider_editor.custom_name.clear();
        self.provider_editor.custom_base_url =
            template.default_url.map(str::to_string).unwrap_or_default();
        self.provider_editor.custom_token.clear();
        self.provider_editor.custom_model.clear();
    }

    /// Open the provider editor seeded from `template` (create mode) on the Name
    /// field. The composer line is borrowed for the focused Name field.
    pub fn open_custom_provider_editor(&mut self, template: &ConnectionTemplate) {
        self.seed_custom_provider_from_template(template);
        self.surfaces
            .surfaces
            .present_sheet(crate::shell::surfaces::SheetKind::CustomProvider);
        self.composer.input.clear();
        self.set_cursor(0);
    }

    /// Open the OAuth waiting sheet and seed create buffers from `template`.
    pub fn begin_oauth_add(
        &mut self,
        template: &ConnectionTemplate,
        method: nuo_protocol::LoginMethod,
    ) {
        self.seed_custom_provider_from_template(template);
        self.provider_editor.awaiting_oauth_add = true;
        // The default message mirrors the selected login method: the device
        // flow prints a URL + user code,
        // while the browser flow opens a loopback callback. The auth subagent
        // overwrites this with the live URL/code as soon as the device-code
        // request returns.
        self.provider_editor.oauth_pending_message = match method {
            nuo_protocol::LoginMethod::Device => "Requesting device code…".to_string(),
            nuo_protocol::LoginMethod::Browser => {
                "Complete authorization in your browser (or open the link below).".to_string()
            }
        };
        self.provider_editor.oauth_pending_url.clear();
        self.provider_editor.oauth_pending_user_code.clear();
        self.provider_editor.oauth_pending_error = None;
        self.provider_editor.oauth_scroll = 0;
        self.threads.selection = SelectionState::None;
        self.viewport.drag.cancel();
        self.threads.focus.enter_composer();
        self.viewport.ui.runtime.release_pointer();
        if !self
            .surfaces
            .surfaces
            .contains_sheet(crate::shell::surfaces::SheetKind::OAuthPending)
        {
            self.surfaces
                .surfaces
                .present_sheet(crate::shell::surfaces::SheetKind::OAuthPending);
        }
        self.composer.input.clear();
        self.set_cursor(0);
    }

    /// After OAuth succeeds: name-only editor (default name derived from the
    /// in-flight auth — "xAI" for SuperGrok, "ChatGPT Subscription" for the
    /// ChatGPT plan).
    pub fn open_oauth_instance_name_editor(&mut self) {
        self.provider_editor.awaiting_oauth_add = false;
        self.provider_editor.oauth_pending_url.clear();
        self.provider_editor.oauth_pending_user_code.clear();
        self.provider_editor.oauth_pending_message.clear();
        self.provider_editor.oauth_pending_error = None;
        self.provider_editor.oauth_scroll = 0;

        // Dismiss OAuthPending from the stack so it does not linger as a zombie layer
        self.surfaces
            .surfaces
            .dismiss_sheet_kind(crate::shell::surfaces::SheetKind::OAuthPending);

        // Reset all mouse selection, drag, and focus states so the user can immediately type!
        self.threads.selection = SelectionState::None;
        self.viewport.drag.cancel();
        self.threads.focus.enter_composer();
        self.viewport.ui.runtime.release_pointer();

        if !self
            .surfaces
            .surfaces
            .contains_sheet(crate::shell::surfaces::SheetKind::CustomProvider)
        {
            self.surfaces
                .surfaces
                .present_sheet(crate::shell::surfaces::SheetKind::CustomProvider);
        }
        self.provider_editor.custom_fields = vec![CustomField::Name];
        self.provider_editor.custom_field = 0;
        self.provider_editor.custom_edit_id = None;
        let default_name = match &self.provider_editor.custom_auth {
            nuo_protocol::ConnectionAuth::Negotiated { provider } => match provider.as_ref() {
                "chatgpt" => "ChatGPT Subscription",
                "copilot" => "Copilot",
                "google-antigravity" => "Google Antigravity",
                "qoder" => "Qoder",
                _ => "xAI",
            },
            nuo_protocol::ConnectionAuth::Static => "Custom",
        };
        self.provider_editor.custom_name = default_name.to_string();
        self.composer.input = default_name.to_string();
        self.set_cursor_end();
    }

    /// Return which OAuth target is currently selected.
    pub fn oauth_selected_target(&self) -> crate::shell::input::OauthCopyTarget {
        if self.provider_editor.oauth_selected_item == 1
            && !self.provider_editor.oauth_pending_user_code.is_empty()
        {
            crate::shell::input::OauthCopyTarget::UserCode
        } else {
            crate::shell::input::OauthCopyTarget::Url
        }
    }

    /// Cancel in-flight OAuth authorization and unwind the OAuth sheet.
    pub fn cancel_oauth_pending(&mut self) {
        if self
            .surfaces
            .surfaces
            .contains_sheet(crate::shell::surfaces::SheetKind::OAuthPending)
        {
            self.send_intent(nuo_protocol::AgentRequest::CancelAuthorizeOAuth);
            self.provider_editor.awaiting_oauth_add = false;
            self.provider_editor.oauth_pending_url.clear();
            self.provider_editor.oauth_pending_user_code.clear();
            self.provider_editor.oauth_pending_message.clear();
            self.provider_editor.oauth_pending_error = None;
            self.threads.selection = SelectionState::None;
            self.viewport.drag.cancel();
            self.threads.focus.enter_composer();
            self.viewport.ui.runtime.release_pointer();
            self.surfaces
                .surfaces
                .dismiss_sheet_kind(crate::shell::surfaces::SheetKind::OAuthPending);
            if !self
                .surfaces
                .surfaces
                .contains_sheet(crate::shell::surfaces::SheetKind::ProviderPreset)
                && self.active_dialog() != Some(crate::shell::surfaces::DialogKind::Connections)
            {
                self.open_preset_chooser();
            }
        }
    }

    /// Cancel preset chooser and restore underlying surface.
    pub fn cancel_preset_chooser(&mut self) {
        if self
            .surfaces
            .surfaces
            .contains_sheet(crate::shell::surfaces::SheetKind::ProviderPreset)
        {
            self.composer.input.clear();
            self.set_cursor(0);
            self.threads.selection = SelectionState::None;
            self.viewport.drag.cancel();
            self.threads.focus.enter_composer();
            self.viewport.ui.runtime.release_pointer();
            self.pop_transient_surface();
            self.set_picker_search(false);
            self.reset_picker_nav();
        }
    }

    /// Cancel custom provider editor and restore underlying surface.
    pub fn cancel_custom_provider(&mut self) {
        if self
            .surfaces
            .surfaces
            .contains_sheet(crate::shell::surfaces::SheetKind::CustomProvider)
        {
            self.composer.input.clear();
            self.set_cursor(0);
            self.provider_editor.custom_field = 0;
            self.provider_editor.custom_edit_id = None;
            self.threads.selection = SelectionState::None;
            self.viewport.drag.cancel();
            self.threads.focus.enter_composer();
            self.viewport.ui.runtime.release_pointer();
            self.pop_transient_surface();
            self.set_picker_search(false);
            self.reset_picker_nav();
        }
    }

    /// Cycle selection between URL (0) and Code (1) in OAuth Pending sheet.
    pub fn cycle_oauth_selection(&mut self) {
        if !self.provider_editor.oauth_pending_user_code.is_empty() {
            self.provider_editor.oauth_selected_item =
                if self.provider_editor.oauth_selected_item == 0 {
                    1
                } else {
                    0
                };
        } else {
            self.provider_editor.oauth_selected_item = 0;
        }
    }

    /// Auth mode of a provider picker row (for OAuth re-connect routing).
    pub fn provider_row_auth(&self, id: &str) -> nuo_protocol::ConnectionAuth {
        self.surfaces
            .provider_picker
            .rows
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.auth.clone())
            .unwrap_or_default()
    }

    /// Open the provider editor in **edit** mode for an existing connection,
    /// pre-filling its metadata. The visible fields depend on whether it is a
    /// curated or `custom` connection, and its auth type: a custom API-key
    /// connection shows Name / Base URL / Token, a curated API-key connection
    /// shows Name / Token, and an OAuth connection (ChatGPT/Codex, xAI, Copilot,
    /// Antigravity) shows Name only. The Model field is always hidden (models
    /// are managed in the Models picker).
    ///
    /// `key` is the connection's identity (INV-3) — the request that
    /// saves this form is keyed by it, and a changed Name is submitted as the
    /// separate `RenameConnection` transaction.
    #[allow(clippy::too_many_arguments)] // Editor state is seeded from one connection snapshot.
    pub fn open_edit_provider_editor(
        &mut self,
        key: String,
        name: String,
        protocol: String,
        base_url: String,
        auth: ConnectionAuth,
        curated: bool,
        budget: nuo_protocol::ConnectionBudget,
    ) {
        self.surfaces
            .surfaces
            .present_sheet(crate::shell::surfaces::SheetKind::CustomProvider);
        self.provider_editor.custom_edit_id = Some(key);
        self.provider_editor.custom_fields = edit_fields(curated, auth.clone());
        self.provider_editor.custom_field = 0;
        self.provider_editor.custom_protocol_wire = protocol;
        self.provider_editor.custom_budget = budget;
        self.provider_editor.custom_models.clear();
        self.provider_editor.custom_url_hint.clear();
        self.provider_editor.custom_user_agent = None;
        self.provider_editor.custom_auth = auth;
        // Edit mode never carries a provider id: edits to an existing
        // connection are sent as `EditConnection`, which is keyed by the
        // connection name, and a stray id here must not leak into a later
        // create flow.
        self.provider_editor.custom_provider_id = None;
        self.provider_editor.custom_name = name.clone();
        self.provider_editor.custom_base_url = base_url;
        self.provider_editor.custom_token.clear();
        self.provider_editor.custom_model.clear();
        self.composer.input = name;
        self.set_cursor_end();
    }

    /// Whether the provider editor is editing an existing provider.
    pub fn custom_is_editing(&self) -> bool {
        self.provider_editor.custom_edit_id.is_some()
    }

    /// The currently focused editor field, or `None` when no editor is open.
    pub fn current_custom_field(&self) -> Option<CustomField> {
        self.provider_editor
            .custom_fields
            .get(self.provider_editor.custom_field as usize)
            .copied()
    }

    /// Number of visible fields the editor exposes for the active template.
    fn custom_field_count(&self) -> u8 {
        self.provider_editor.custom_fields.len().max(1) as u8
    }

    /// Scroll the custom editor body with `↑` / `↓`.
    pub fn scroll_custom_provider(&mut self, forward: bool) {
        if forward {
            self.provider_editor.custom_scroll =
                self.provider_editor.custom_scroll.saturating_add(1);
        } else {
            self.provider_editor.custom_scroll =
                self.provider_editor.custom_scroll.saturating_sub(1);
        }
    }

    /// Cycle an inline selector in the custom editor with `←` / `→`.
    pub fn cycle_custom_choice(&mut self, forward: bool) {
        match self.current_custom_field() {
            Some(CustomField::Protocol) => {
                const PROTOCOLS: &[nuo_protocol::WireProtocol] = &[
                    nuo_protocol::WireProtocol::OpenAiChatCompletions,
                    nuo_protocol::WireProtocol::OpenAiResponses,
                    nuo_protocol::WireProtocol::AnthropicMessages,
                    nuo_protocol::WireProtocol::GoogleGenerateContent,
                    nuo_protocol::WireProtocol::GoogleInteractions,
                ];
                let current = self
                    .provider_editor
                    .custom_protocol_wire
                    .parse::<nuo_protocol::WireProtocol>()
                    .unwrap_or_default();
                let index = PROTOCOLS
                    .iter()
                    .position(|value| *value == current)
                    .unwrap_or(0);
                let next = if forward {
                    (index + 1) % PROTOCOLS.len()
                } else {
                    (index + PROTOCOLS.len() - 1) % PROTOCOLS.len()
                };
                self.provider_editor.custom_protocol_wire = PROTOCOLS[next].to_string();
            }
            Some(CustomField::Budget) => {
                let options = [
                    nuo_protocol::ConnectionBudget::Remote,
                    nuo_protocol::ConnectionBudget::local(1.0, nuo_protocol::BudgetPeriod::Session),
                    nuo_protocol::ConnectionBudget::local(5.0, nuo_protocol::BudgetPeriod::Daily),
                    nuo_protocol::ConnectionBudget::local(20.0, nuo_protocol::BudgetPeriod::Total),
                ];
                let index = options
                    .iter()
                    .position(|value| *value == self.provider_editor.custom_budget)
                    .unwrap_or(0);
                let next = if forward {
                    (index + 1) % options.len()
                } else {
                    (index + options.len() - 1) % options.len()
                };
                self.provider_editor.custom_budget = options[next].clone();
            }
            _ => {}
        }
    }

    /// Whether the focused provider field owns the composer text buffer.
    pub fn custom_text_field_focused(&self) -> bool {
        matches!(
            self.current_custom_field(),
            Some(
                CustomField::Name | CustomField::BaseUrl | CustomField::Token | CustomField::Model
            )
        )
    }

    /// Save the composer line into the focused text field's buffer (Name / Base
    /// URL / Token / Model). Selector fields do not own a text value.
    pub fn stash_custom_field(&mut self) {
        let value = std::mem::take(&mut self.composer.input);
        match self.current_custom_field() {
            Some(CustomField::Name) => self.provider_editor.custom_name = value,
            Some(CustomField::BaseUrl) => self.provider_editor.custom_base_url = value,
            Some(CustomField::Token) => self.provider_editor.custom_token = value,
            Some(CustomField::Model) => self.provider_editor.custom_model = value,
            _ => {}
        }
    }

    /// Load the focused field into the composer line: the buffer for a text
    /// field. Inline selector fields leave the composer empty.
    pub fn load_custom_field(&mut self) {
        self.composer.input = match self.current_custom_field() {
            Some(CustomField::Name) => self.provider_editor.custom_name.clone(),
            Some(CustomField::BaseUrl) => self.provider_editor.custom_base_url.clone(),
            Some(CustomField::Token) => self.provider_editor.custom_token.clone(),
            Some(CustomField::Model) => self.provider_editor.custom_model.clone(),
            _ => String::new(),
        };
        self.set_cursor_end();
    }

    /// Move the provider editor focus (`Tab` / `BackTab`), wrapping across the
    /// active template's visible fields.
    pub fn cycle_custom_field(&mut self, forward: bool) {
        self.stash_custom_field();
        let n = self.custom_field_count();
        self.provider_editor.custom_field = if forward {
            (self.provider_editor.custom_field + 1) % n
        } else {
            (self.provider_editor.custom_field + n - 1) % n
        };
        self.load_custom_field();
    }

    /// Compute the **Connections** provider rows. Delegates to
    /// `providers_filtered_from` so the input handler and the renderer share
    /// one filter+sort implementation.
    pub fn providers_filtered(&self) -> Vec<RankedProvider> {
        providers_filtered_from(&self.surfaces.provider_picker, self.picker_query())
    }

    /// Compute the **flat Models** rows — every (provider, model) pair in the
    /// snapshot, filtered by the current picker query. Delegates to
    /// `models_flat_filtered_from` so the input handler and the renderer
    /// share one filter+sort implementation.
    pub fn models_flat_filtered(&self) -> Vec<RankedModel> {
        let mut rows = models_flat_filtered_from_with_quotas(
            &self.surfaces.provider_picker,
            &self.threads.current_provider,
            &self.threads.current_model,
            self.picker_query(),
            self.telemetry.provider_quotas.as_ref(),
        );
        // Overlay the viewed thread's authoritative per-thread tunings onto
        // its active `(connection, model)` row so the picker, inspector, and
        // model editor agree with the model bar (ADR-0277).
        for row in &mut rows {
            if row.provider_id == self.threads.current_provider
                && row.model == self.threads.current_model
            {
                if self.threads.current_effort.is_some() {
                    row.effort = self.threads.current_effort.clone();
                }
                if self.threads.current_thinking.is_some() {
                    row.thinking = self.threads.current_thinking;
                }
            }
        }
        rows
    }

    /// Return the authoritative model info for the currently active route
    /// (current_provider, current_model) as projected by the server.
    pub fn active_model_info(&self) -> Option<&nuo_protocol::ProviderModelInfo> {
        self.surfaces
            .provider_picker
            .rows
            .iter()
            .find(|row| row.id == self.threads.current_provider)
            .and_then(|row| {
                row.model_info
                    .iter()
                    .find(|info| info.model == self.threads.current_model)
            })
    }

    /// Return the authoritative context window (in tokens) for the active route.
    ///
    /// Read straight from the server's projected row — this client never
    /// re-resolves capabilities, because it does not link the provider registry
    /// and would therefore disagree with what the server actually routes. The
    /// static baseline is consulted only when the snapshot has not mounted at
    /// all (startup).
    pub fn active_model_context_window(&self) -> usize {
        if let Some(info) = self.active_model_info() {
            return info.context_window;
        }
        nuo_protocol::model::resolve(&self.threads.current_model).context_window
    }

    /// Whether images would travel to the active route.
    ///
    /// **Permissive on undeclared**: `true` unless the server's projected row
    /// declared that the route rejects images. Answering this from a
    /// locally-invented capability set would let the composer offer a paste the
    /// wire would strip (ADR-0126: one authority per fact).
    pub fn active_model_supports_vision(&self) -> bool {
        match self.active_model_info() {
            Some(info) => info.vision != Some(false),
            // No server row yet: attempt the image rather than silently
            // stripping it, matching the three-valued policy.
            None => true,
        }
    }

    /// Whether the provider with this snapshot id is user-defined (not a
    /// curated provider). Drives the Connections `e`/`Shift+D` routing and the
    /// Models `d` (remove-model) gate.
    pub fn provider_is_custom(&self, id: &str) -> bool {
        self.surfaces
            .provider_picker
            .rows
            .iter()
            .find(|row| row.id == id)
            .map(|row| !row.builtin)
            .unwrap_or(false)
    }

    /// Number of selectable rows in the active picker. Connections counts only
    /// the provider rows (adding a connection is a footer shortcut now, not a
    /// synthetic list row); Models counts the flat (provider, model) rows. Used
    /// to clamp the ↑/↓ selection cursor. Returns 0 when no picker is open.
    pub fn picker_row_count(&self) -> usize {
        match self.active_dialog() {
            Some(crate::shell::surfaces::DialogKind::Connections) => {
                self.providers_filtered().len()
            }
            Some(crate::shell::surfaces::DialogKind::Models) => self.models_flat_filtered().len(),
            _ => 0,
        }
    }

    /// Stage the highlighted user-defined connection for deletion: open the
    /// confirm overlay (`App::pending_provider_delete`) over the Connections
    /// list without destroying anything yet. No-op for curated providers or when
    /// an overlay is already open (prevents re-staging). Driven by the `Shift+D`
    /// → `DeleteProvider` input action.
    pub fn stage_provider_delete(&mut self) {
        if self.active_dialog() != Some(crate::shell::surfaces::DialogKind::Connections)
            || self.surfaces.pending_provider_delete.is_some()
        {
            return;
        }
        let ranked = self.providers_filtered();
        if let Some(row) = ranked.get(self.active_index()).or_else(|| ranked.first())
            && !row.builtin
        {
            self.surfaces.pending_provider_delete = Some(row.id.clone());
            self.surfaces.provider_delete_focus = ProviderDeleteChoice::default();
        }
    }

    /// Confirm the staged deletion: dispatch `AgentRequest::DeleteConnection`
    /// for the staged connection name and tear the overlay down. Returns
    /// `Some(request)` when a deletion was staged (the harness applies it),
    /// `None` when the overlay was not open. Driven by the overlay's
    /// Enter-on-Delete. Decrementing `modal_index` mirrors the picker's other
    /// removal paths so the cursor lands on a valid row once this row vanishes.
    pub fn confirm_provider_delete(&mut self) -> Option<AgentRequest> {
        let name = self.surfaces.pending_provider_delete.take()?;
        let idx = self.active_index().saturating_sub(1);
        self.set_active_index(idx);
        self.surfaces.provider_delete_focus = ProviderDeleteChoice::default();
        Some(AgentRequest::DeleteConnection { name })
    }

    /// Cancel the staged deletion: drop the staged id and return keyboard
    /// focus to the Connections list. The modal itself stays open.
    /// Driven by the overlay's Esc / Ctrl+C / Enter-on-Cancel.
    pub fn cancel_provider_delete(&mut self) {
        self.surfaces.pending_provider_delete = None;
        self.surfaces.provider_delete_focus = ProviderDeleteChoice::default();
    }
}
