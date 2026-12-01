//! The semantic action vocabulary the dispatcher produces.
/// Which OAuth pending-sheet field to copy: the device verification code (the
/// value the user pastes at github.com/login/device) or the verification URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OauthCopyTarget {
    UserCode,
    Url,
    Selected,
}

/// Result of processing an input event.
#[derive(Debug, Clone, PartialEq)]
pub enum InputAction {
    /// Nothing to do.
    None,
    /// Open the sovereign Help & Keybindings modal dialog (F1 / Alt-h, ADR-0131).
    OpenHelp,
    /// Open or focus the sovereign Help reference tab (ADR-0293).
    OpenHelpReference,
    /// Enter the reference tab's filter line.
    HelpFilterOpen,
    /// Toggle the selected row's detail, or leave the filter line.
    HelpToggleDetail,
    /// Move the reference selection.
    HelpSelectPrev,
    HelpSelectNext,
    HelpSelectPagePrev,
    HelpSelectPageNext,
    HelpSelectFirst,
    HelpSelectLast,
    /// Append one character to the reference filter.
    HelpFilterChar(char),
    /// Delete the last character of the reference filter.
    HelpFilterBackspace,
    /// Cycle the reference tab's facet.
    HelpFacetNext,
    /// Close the reference tab and return via tab MRU.
    CloseHelpScene,
    /// Jump to tab by 0-based ordinal index (Alt+1..9, ADR-0040 [INV-KEY-01]).
    SelectTab(usize),
    /// Cycle to next tab.
    NextTab,
    /// Cycle to previous tab.
    PrevTab,
    /// Close active tab (Ctrl+W, ADR-0039 [INV-TAB-03]).
    CloseTab,
    /// Step back in active tab's navigation history stack (Alt+[, ADR-0092 [INV-NAV-03]).
    TabHistoryBack,
    /// Step forward in active tab's navigation history stack (Alt+], ADR-0092 [INV-NAV-03]).
    TabHistoryForward,
    /// Send a chat message.
    SendChat(String),
    /// Immediate steering intervention (while running).
    SteerImmediate(String),
    /// Enqueue follow-up prompt into outbox queue (while running).
    QueueFollowUp(String),
    /// Toggle between steer and follow-up queue mode while running.
    ToggleSendMode,
    /// Send a slash command.
    SendSlash(String),
    /// A retired slash spelling was submitted. Nothing is dispatched: the draft
    /// is handed back and a notice names the chord that replaced it
    /// (`[INV-CMD-14]`, ADR-0286).
    ///
    /// The action is a **refusal**, not an admission. It exists so that a
    /// spelling the vocabulary retired (because it never named an operation on
    /// the current thread) cannot decay into "unknown command" — which is a
    /// diagnostic about a typo, and this is not a typo.
    RetiredSlash {
        /// The draft exactly as typed, arguments included: nothing ran, so it is
        /// handed back to the composer verbatim.
        draft: String,
        /// Where the capability went (`Alt-t`, `Ctrl-c`, …).
        guidance: &'static str,
    },
    /// Open a stored thread by id (or unambiguous id prefix): the same flow the
    /// threads picker's Enter key drives, reachable from `/threads <id>`
    /// (ADR-0286).
    OpenThreadById(String),
    /// Activate the highlighted row of the **Models** picker: a flat
    /// (provider, model) pair. Falls through to the API-key setup modal when
    /// the target has no key. The Connections list has no activate concept —
    /// it only manages instances (`a`/`e`/`D`), leaving provider switching to
    /// this picker.
    ProviderPickerActivate,
    /// Drill into the connection detail sub-view for the highlighted connection row in Connections modal.
    OpenConnectionDetail,
    /// Drill into the tool detail sub-view for the highlighted tool in Tools modal.
    OpenToolDetail,
    /// Drill into the model detail sub-view for the highlighted model in Models modal.
    OpenModelDetail,
    /// Open the connection detail modal directly for the active connection (via click or Ctrl+N).
    OpenActiveConnectionDetail,
    /// Jump from ConnectionDetail to Models modal filtered by the connection provider.
    BrowseConnectionModels,
    /// Toggle the favorite flag on the highlighted Models row (model-level,
    /// ADR-0046). The Connections list has no favorite concept.
    ProviderPickerToggleFavorite,
    /// Block/intercept the highlighted model from the connection pipe (`x` in Models modal).
    ProviderPickerBlockModel,
    /// Open the unified provider editor (`e`): the per-model settings editor
    /// for the highlighted Models row, or the provider editor (key / meta) for
    /// the highlighted Connections row.
    OpenModelEditor,
    /// Submit the unified provider editor: persist the entered key / model-id and
    /// activate the target model.
    SubmitModelEditor,
    /// Cycle focus between the editor's fields (API key ↔ effort).
    ModelEditorNextField,
    /// Cycle the effort selector (←/→) on the Anthropic key editor's effort
    /// field. Carries a delta of ±1; wraps around the effort levels.
    ModelEditorEffortCycle {
        delta: i8,
    },
    /// Jump the effort selector straight to a tier (digit `1`..=`7` on the
    /// ladder, `0`-indexed here) on the effort field — the flat segmented
    /// layout makes direct selection the natural counterpart to ←/→ stepping.
    /// Ignored when the index is past the model's ladder.
    ModelEditorEffortJump {
        index: usize,
    },
    /// Toggle extended thinking on/off (Space) on the Anthropic key editor's
    /// thinking field. Orthogonal to effort.
    ModelEditorThinkingToggle,
    /// Cycle the vision capability override (layer 1) tri-state:
    /// inherit → force on → force off. Field 3 of the settings editor.
    ModelEditorVisionCycle,
    /// Cycle the tool-call capability override tri-state. Field 4.
    ModelEditorToolCycle,
    /// Submit the custom-provider editor → `AgentRequest::AddConnection`.
    SubmitCustomProvider,
    /// Cancel the custom-provider editor and return to the Connections list.
    CancelCustomProvider,
    /// Move focus to the next / previous field of the custom-provider editor
    /// (`Tab` / `BackTab`), wrapping at the ends.
    CustomProviderNextField,
    CustomProviderPrevField,
    /// Scroll the custom-provider form with `↑` / `↓`. `forward` = down.
    ScrollCustomProvider {
        forward: bool,
    },
    /// Cycle the focused custom provider selector (`Protocol` or
    /// `Budget`) with `←` / `→`.
    CycleCustomProviderChoice {
        forward: bool,
    },
    /// Move the preset-chooser selection with `↑` / `↓`. `forward` = down.
    MovePresetChoice {
        forward: bool,
    },
    /// Open the provider editor seeded from the highlighted preset (`Enter`).
    SelectPreset,
    /// Select the highlighted OAuth preset with an explicit login method.
    /// The preset chooser exposes `b` for browser PKCE and `d` for device
    /// authorization when the client registration supports them.
    SelectPresetWithOauthMethod {
        method: nuo_protocol::LoginMethod,
    },
    /// Cancel the preset chooser and return to the Connections list.
    CancelPresetChooser,
    /// Cancel the "Add preset connection → OAuth" browser flow (`Esc` while
    /// `Modal::OauthPending` is active).
    CancelOauthPending,
    /// Cycle focus between copyable targets (URL and device code) in OAuth pending sheet (`Tab`/`Left`/`Right`).
    CycleOauthSelection,
    /// Copy the OAuth pending sheet's primary content. `user_code` copies the
    /// device-verification code the user must paste at github.com/login/device;
    /// `url` copies the verification URL; `Selected` copies the focused card.
    CopyOauthContent {
        target: OauthCopyTarget,
    },
    /// Delete the entire highlighted custom provider from the Connections list
    /// (`Shift+D`). Built-in providers are ignored by the handler. Opens the
    /// provider-delete confirm overlay rather than deleting immediately.
    DeleteProvider,
    /// Confirm the pending provider-delete: dispatch the staged
    /// `AgentRequest::DeleteConnection` and close the confirm overlay. Only
    /// produced by the confirm overlay's Enter when focus is on Delete.
    DeleteProviderConfirm,
    /// Cancel the provider-delete confirm overlay: drop the staged provider id
    /// and return focus to the Connections list. Produced by Esc / Ctrl+C
    /// / Enter-on-Cancel inside the confirm overlay.
    DeleteProviderCancel,
    /// Interrupt current operation.
    Interrupt,
    /// Open the flat Models picker (`/models`, Ctrl+M) — the daily-driver
    /// model-switch surface.
    OpenSessions,
    OpenModels,
    /// Open the Connections list (`/connections`) — the provider-instance
    /// management surface.
    OpenConnections,
    /// Refresh available models for catalog-enabled providers from upstream.
    RefreshProviderModels,
    /// Open the curated preset chooser (`a` in the Connections modal).
    OpenPresetChooser,
    /// Open the standalone custom-connection editor (`c` in Connections).
    OpenCustomConnection,
    /// Open the input-history modal (Ctrl+R). Opens in browse mode — a plain
    /// newest-first list; `/` then enters the search sub-layer.
    OpenHistory,
    /// Open the queue overview modal (the full outbox list). Reached via the
    /// queue chord (`Ctrl+Q`) or by clicking the activity strip's queue
    /// affordance. Mirrors that click — the request is never forwarded, it only
    /// opens the overlay.
    OpenQueue,
    /// Open the notice log viewer (`Ctrl-o`): every disclosure this client
    /// surfaced, retained after its bubble faded. Reachable from every scene,
    /// because a fault is a fact about the client rather than about the
    /// conversation on screen.
    OpenNotices,
    /// Move the notice viewer's cursor by one retained notice.
    NoticesSelect {
        forward: bool,
    },
    /// Scroll the notice viewer's body by one page.
    NoticesPage {
        forward: bool,
    },
    /// Expand or collapse the notice viewer's selected row.
    NoticesToggleDetail,
    /// Forget every retained notice.
    NoticesClear,
    /// Copy the retained notices as one diagnostic block.
    NoticesCopy,
    /// Open the permissions manager modal: a centered list of cached "always
    /// allow" rules with per-row revoke and clear-all. Reached via the
    /// `/permissions` slash command (intercepted locally, never sent to the
    /// backend). `/permissions clear` still goes to the backend.
    OpenPermissions,
    /// Open the tools manager modal: a centered, selectable list of every
    /// session tool with a `Space` toggle. Reached via the `/tools` slash
    /// command (intercepted locally, never sent to the backend). The request is
    /// never forwarded — it only opens the overlay.
    OpenTools,
    /// Open the usage-statistics view (`/usage`): daily token totals,
    /// per-model breakdown, and the recent request event log, from the durable
    /// cross-session store. Intercepted locally; the handler fetches the report
    /// over the **session-free control plane** (`ControlRequest::GetUsageStats`,
    /// ADR-0129 [INV-USAGE-01]) on every open, so it never borrows a thread's
    /// duplex and works with no thread attached at all. While the reply is in
    /// flight the previously rendered numbers stay on screen.
    OpenUsage,
    /// Open the provider quota dashboard (`/quota`, ADR-0036): type-scoped
    /// batch inspection of provider allowances, sliding-window limits, and
    /// multi-account pool balances. Intercepted locally; the handler issues
    /// `AgentRequest::QueryProviderQuotas` on open.
    OpenQuotas,
    /// Activate/switch the highlighted account in the quota dashboard (`Space`).
    QuotasActivate,
    /// Force a remote concurrent refresh in the quota dashboard (`r`).
    RefreshQuotas,
    /// Toggle detail expansion of the selected quota row (`Enter`).
    QuotasToggleDetail,
    /// Open the MCP manager modal: a centered, selectable list of every
    /// configured MCP server with `Space` toggle and `r` reconnect. Reached via
    /// the `/mcp` slash command (intercepted locally, never sent to the
    /// backend). The request is never forwarded — it only opens the overlay.
    OpenMcp,
    /// Open the skills modal: a centered, selectable list of every loaded
    /// skill with a per-row detail expansion. Reached via
    /// the `/skills` slash command (intercepted locally, never sent to the
    /// backend; `/skills list` with args still forward).
    /// The request is never forwarded — it only opens the overlay.
    OpenSkills,
    /// Toggle the detail expansion of the selected skill row in the skills
    /// modal. Bound to `Enter`.
    SkillsToggleDetail,
    /// Open the config manager modal: a centered list of configurable
    /// categories (Appearance and Layout). Reached via the `/config` slash command
    /// (intercepted locally, never sent to the backend). `Enter` / `Space`
    /// on a category drills into its sub-page.
    OpenConfig,
    /// Connect/disconnect the selected MCP server in the MCP manager modal.
    /// Bound to `Space`.
    McpToggle,
    /// Reconnect the selected MCP server in the MCP manager modal. Bound to `r`.
    McpReconnect,
    /// Revoke the selected "always allow" rule in the permissions manager
    /// modal. Bound to `Space`.
    PermissionsActivate,
    /// Open the workspace trust manager (ADR-0290): the browse surface for the project's
    /// asset domains. The review scene stays the interrupt; this is where an operator looks
    /// later, and where the retired `/trust` and `/untrust` spellings went.
    OpenWorkspaceTrust,
    /// Grant the selected domain for its current content.
    WorkspaceTrustGrant,
    /// Record a refusal for the selected domain's current content.
    WorkspaceTrustDeny,
    /// Delete every project asset grant for this workspace.
    WorkspaceTrustRevokeAll,
    /// Clear every cached "always allow" rule. Bound to `c` in the
    /// permissions manager modal.
    QueueClear,
    RedrawScreen,
    PermissionsClearAll,
    /// Activate or toggle the selected item in the Settings View. Bound to `Enter` / `Space`.
    ConfigActivate,
    /// Delete the selected custom connection instance in Settings View. Bound to `d` / `D`.
    /// Switch to previous tab segment in Settings View (e.g. Web Search tab). Bound to `←` / `1` / `h`.
    ConfigSegmentPrev,
    /// Switch to next tab segment in Settings View (e.g. Web Fetch tab). Bound to `→` / `2` / `l`.
    ConfigSegmentNext,
    /// Toggle focus between Categories and Detail in the Settings View. Bound to `Tab`.
    ConfigFocusToggle,
    /// Move the tool-selection cursor in the session-context dashboard when it
    /// still hosts the tools list, and in the tools manager modal otherwise.
    /// `forward` = down, else up.
    SessionSelect {
        forward: bool,
    },
    /// Toggle the selected tool's enabled flag in the tools manager modal.
    /// Bound to `Space`.
    SessionActivate,
    /// Open the currently-selected session in the sessions picker.
    OpenSelectedSession,
    /// Toggle expand/fold of child timeline branches (forks) in the sessions picker.
    ToggleSessionTimelineExpand,
    /// `/host` panel Enter: switch the TUI to drive the selected server
    /// session. Handled by exiting to re-attach.
    HostSwitchSelected,
    /// Dashboard Enter on a dock selection: open the read-only preview modal
    /// for that session. Selection alone never triggers this —
    /// only an explicit Enter.
    HostPreviewSelected,
    /// Dashboard `Tab`: toggle keyboard focus between the session list and
    /// the detail pane.
    HostFocusToggle,
    /// Dashboard `i`: interrupt the selected session's current round
    /// (control-plane verb).
    HostInterruptSelected,
    /// Dashboard `k`: kill (tear down) the selected session — a two-press
    /// confirm, since a session's running work dies with it. The receipt
    /// lands in the console log.
    HostKillSelected,
    /// Dashboard `s`: suspend the selected session (park it in memory; the
    /// next attach rebuilds it via lazy resume). Refused while a client is
    /// attached or a round is active.
    HostSuspendSelected,
    /// Dashboard `p`: open the inline prompt to send a task to the selected
    /// session. While open, Enter submits the prompt text.
    HostPromptOpen,
    /// Dashboard `n`: open the inline new-session prompt (create + optional
    /// opening task). While open, Enter creates the session.
    HostNewSession,
    /// Dashboard printable key with no prompt open: open the inline prompt
    /// seeded with the typed char — the console is a command surface, so
    /// typing `@3 …` starts the composer directly instead of requiring a
    /// `p` first.
    HostPromptSeed(char),
    /// Dashboard inline-prompt submit (Enter while `p`/`n` is open).
    HostPromptSubmit,
    /// Dashboard `u`: toggle between the Threads Fleet view and the Model Usage
    /// analytics view (ADR-0129).
    HostToggleUsage,
    /// Dashboard `/`: toggle the inline thread-fleet filter input.
    HostFilterOpen,
    /// Enter the highlighted round's child turns list in the Session Trace modal. Bound to `Enter` on L1 (`Rounds`).
    TraceEnter,
    /// Inspect the highlighted round (L1) or turn/attempt (L2) in the Session Trace modal. Bound to `i`.
    TraceInspect,
    /// Open the Session Trace modal from Thread Stats. Bound to `t`.
    ThreadStatsOpenTrace,
    /// Delete the currently-selected session in the sessions picker.
    DeleteSelectedSession,
    /// Create a brand new session from the sessions picker ('n' / 'N').
    CreateNewSession,
    /// Open the session-info sub-view for the selected session ('i'). Shows the
    /// full last effective prompt, creation time, and message count.
    OpenSessionInfo,
    /// Close any modal.
    CloseModal,
    /// Scroll up.
    ScrollUp,
    /// Scroll down.
    ScrollDown,
    /// Mouse wheel tick at a screen position. Semantically the same intent as
    /// [`InputAction::ScrollUp`]/[`InputAction::ScrollDown`], but carrying the
    /// pointer cell so the handler can route spatially: a tick landing inside
    /// the composer panel scrolls the input's own viewport instead of the
    /// transcript (the panel is a scroll region when the draft outgrows the
    /// box). Keyboard-driven scroll keeps the bare variants.
    Wheel {
        up: bool,
        x: u16,
        y: u16,
    },
    /// Scroll up by one viewport page.
    ScrollPageUp,
    /// Scroll down by one viewport page.
    ScrollPageDown,
    /// Scroll to the very top.
    ScrollTop,
    /// Scroll to the very bottom and re-engage auto-follow.
    ScrollBottom,
    /// Extend a keyboard message selection by `delta` messages. Positive
    /// selects toward newer content, negative toward older.
    SelectMessages {
        delta: isize,
    },
    /// Open or focus the `Ctrl+F` transcript search bar.
    OpenTranscriptSearch,
    /// Close the `Ctrl+F` transcript search bar.
    CloseTranscriptSearch,
    /// Append a character to the transcript search query.
    TranscriptSearchChar(char),
    /// Delete the last character from the transcript search query.
    TranscriptSearchBackspace,
    /// Jump to the next transcript search match.
    TranscriptSearchNext,
    /// Jump to the previous transcript search match.
    TranscriptSearchPrev,
    /// Copy current selection.
    CopySelection,
    /// Plain Ctrl+C: copy selection, clear input, or arm quit. It never
    /// interrupts a running turn — only double-Esc does.
    CtrlC,
    /// Open the thread stats report (`/stats`).
    OpenThreadStats,
    /// Open the session execution trace report (`/trace`).
    OpenSessionTrace,
    /// Open the measured context plan for this thread (`/context`, ADR-0220).
    OpenContextPlan,
    /// Toggle the selected context-plan block's rendered body (`Enter`).
    ContextPlanToggleBody,
    /// Walk the transcript's entry highlight one step forward (toward newer
    /// entries). With no highlight yet, focuses the first (oldest) target.
    /// Driven by `Ctrl+N` (`session.focus_next`) and by `↓` while an entry is
    /// already highlighted. Walking past the last entry with nothing left to
    /// scroll crosses back to the composer plane
    /// ([ADR-0145](../../../docs/adr/0145-composer-and-transcript-are-peer-focus-planes.md)).
    FocusNextTarget,
    /// Walk the transcript's entry highlight one step backward. With no
    /// highlight yet, focuses the last (nearest-to-prompt) target. Driven by
    /// `Ctrl+P` (`session.focus_prev`) and by `↑` while an entry is already
    /// highlighted.
    FocusPrevTarget,
    /// Cross to the other peer focus plane (`Shift-Tab`): composer ⇄ transcript.
    ///
    /// An involution — the same chord returns — and the **only** explicit
    /// crossing. `Esc` deliberately does not cross planes
    /// ([ADR-0145](../../../docs/adr/0145-composer-and-transcript-are-peer-focus-planes.md)
    /// `[INV-FOCUS-01]`).
    ToggleFocusPlane,
    /// Activate the current keyboard-focused target (`Enter`).
    ActivateFocusedTarget,
    /// Open the focused target's whole log as a **scene** (`o` or `v`), pushed
    /// onto the active tab's scene stack so `Alt+[` / `Esc` return to the
    /// transcript through the paths every scene already has (ADR-0150).
    ViewFocusedTargetOutput,
    /// Copy the command-log scene's current slice (`y`): the invocation line plus
    /// every visible row, or just the hidden middle when the reader scoped the
    /// view to it.
    CommandLogCopy,
    /// Flip the command-log scene between the full log and the rows the
    /// transcript's fold hid (`h`).
    CommandLogToggleScope,
    /// Open the fullscreen diff viewer scene (`SceneKind::Diff`).
    OpenDiffViewer,
    /// Select the next changed file in the diff viewer (`n`).
    DiffNextFile,
    /// Select the previous changed file in the diff viewer (`p`).
    DiffPrevFile,
    /// Toggle the reviewed flag on the current file in the diff viewer (`r`).
    DiffToggleReviewed,
    /// Send a key event to the focused transcript target at stack top.
    FocusedTargetKey(crate::shell::keymap::Key),
    /// Copy the content of the currently focused target (`y` or `c` while a step is focused).
    CopyFocusedTarget,
    /// Copy the currently focused target (or the last visible notice entry)
    /// **as a diagnostic record**: a one-line `key=value` header naming the
    /// entry's kind, severity, topic, route, attempt, timestamp, thread and log
    /// path, a blank line, then the entry's verbatim text.
    ///
    /// This is the channel a user needs when the reason they are copying is to
    /// have someone else read it: the body alone does not say which model
    /// produced it, on which attempt, or where the corresponding log lives.
    CopyFocusedDiagnostic,
    /// Cancel the inline ↑/↓ history recall and restore the stashed draft
    /// (text + attachments). Triggered by `Esc` while the recall pointer sits
    /// on a history row — the universal "get me back" chord must exit the
    /// recall state, which otherwise has no exit short of walking ↓ to the
    /// end or sending.
    CancelHistoryRecall,
    /// Paste from the system clipboard (image or text). Resolved by the app
    /// loop, which reads the clipboard asynchronously.
    Paste,
    /// Terminal-level bracketed paste. The text payload is already available;
    /// the app loop routes it through the same chip-or-inline logic as
    /// [`InputAction::Paste`].
    BracketedPaste(String),
    /// Input character.
    InsertChar(char),
    /// Delete character before cursor.
    Backspace,
    /// Delete character after the cursor (the `Del` key's forward delete).
    /// The input layer has already spliced the text; the action signals the
    /// event loop to run the same post-edit passes as `Backspace`
    /// (completion latch reset, focus reclaim, attachment reconcile).
    DeleteForward,
    /// Cycle suggestion forward.
    SuggestNext,
    /// Cycle suggestion backward.
    SuggestPrev,
    /// Accept the next/previous completion item by index without closing the
    /// popup. Used by `Tab`, which cycles through candidates one splice at a
    /// time. The popup re-renders against the spliced input so the user can
    /// keep cycling.
    AcceptSuggestion(String),
    /// Re-open a completion menu that Esc dismissed, without accepting
    /// anything. Bound to `Tab` while the composer still holds the trigger
    /// text (a partial `/command` or an `@mention`): Esc closes the popup,
    /// Tab brings it back, so the toggle is symmetric and the user never has
    /// to re-edit the text to recover the menu.
    ReopenCompletion,
    /// Like [`InputAction::AcceptSuggestion`] but the popup is closed
    /// afterwards. Used by `Enter` (both the slash-prefix auto-accept and the
    /// highlighted-item path). The harness latches a `completion_dismissed`
    /// flag so the popup stays hidden until the next `InsertChar` /
    /// `Backspace`, matching the expectation that pressing Enter "finishes"
    /// the current completion.
    CommitSuggestion(String),
    /// Dismiss the completion popup without accepting anything. Used by `Esc`
    /// when a slash/path completion menu is open. Latches the same
    /// `completion_dismissed` flag as [`InputAction::CommitSuggestion`] so the
    /// popup stays hidden until the next edit clears the latch.
    CloseCompletion,
    /// Navigate history up.
    HistoryPrev,
    /// Navigate history down.
    HistoryNext,
    /// Re-edit the queue modal's *selected* item (not always the newest):
    /// recall it into the composer and close the modal. Bound to `Enter`
    /// inside the queue modal. The queue is auto-blocked on modal open, so
    /// this is always safe.
    RecallQueuedSelected,
    /// Toggle the user block on the viewed session's outbox. While blocked,
    /// no queued message auto-drains — not even after the round completes.
    /// Reachable from `Ctrl+P` (bar, no modal) and the queue modal's block
    /// control.
    QueueToggleBlock,
    /// Delete the queue modal's selected item. Bound to `D` inside the queue
    /// modal (matching the destructive-delete convention in Connections /
    /// Sessions).
    QueueDelete,
    /// Move the queue modal's selected item one slot. `delta = -1` toward the
    /// front (next to pop), `delta = 1` toward the tail. Bound to `K` / `J`
    /// (vim convention) inside the queue modal.
    QueueMoveItem {
        delta: i32,
    },
    /// Accept the focused entry in the Ctrl+R history modal (Enter, in either
    /// browse or search mode): insert it into the input box and close the modal.
    /// The message is not sent — the user can edit and press Enter again to ship
    /// it.
    HistoryInsert,
    /// Delete the focused entry in the Ctrl+R history modal (Shift+Delete):
    /// permanently remove it from in-memory history, drop from SQLite, and
    /// clamp modal selection.
    HistoryDeleteSelected,
    /// Enter the model picker's search sub-layer (`/` in browse mode): start
    /// borrowing the composer line as a live fuzzy query and re-rank the list.
    ModelEnterSearch,
    /// Leave the model picker's search sub-layer (first Esc while searching):
    /// clear the query and return to the full browse list. A second Esc then
    /// closes the modal.
    ModelExitSearch,
    /// Select modal item up.
    ModalUp,
    /// Select modal item down.
    ModalDown,
    /// Submit the selected permission decision.
    PermissionSubmit,
    /// Reject the active permission request.
    PermissionReject,
    /// Return from the always-allow confirmation step.
    PermissionBack,
    /// Scroll the expanded "Details" body of the permission sheet up a row.
    PermissionDetailsUp,
    /// Scroll the expanded "Details" body of the permission sheet down a row.
    PermissionDetailsDown,
    /// Move the selection up inside the question modal.
    QuestionUp,
    /// Move the selection down inside the question modal.
    QuestionDown,
    /// Toggle/select the currently highlighted question option. For
    /// multi-select this flips the highlighted row on/off (Space); for
    /// single-select it is a harmless no-op because the highlight already
    /// *is* the live selection.
    QuestionToggle,
    /// Move selection to previous action in the permission sheet (Left / BackTab).
    PermissionPrevOption,
    /// Move selection to next action in the permission sheet (Right / Tab).
    PermissionNextOption,
    /// Advance to the next question, or submit all answers from the final
    /// question (Enter).
    QuestionSubmit,
    /// Advance to the next question in a multi-question ask_user request (Tab / Right).
    QuestionNext,
    /// Return to the previous question (Shift+Tab / Left).
    QuestionPrevious,
    /// Cancel the question modal.
    QuestionCancel,
    /// Actions on the thread-scene workspace-trust review. Its own family,
    /// disjoint from the question sheet's, because the review's answer is a
    /// verb over assets rather than an option list — and because it must not
    /// share a `Cancel`.
    TrustReviewUp,
    TrustReviewDown,
    TrustReviewToggle,
    TrustReviewVerbPrev,
    TrustReviewVerbNext,
    TrustReviewSubmit,
    /// Submit the input-injection panel's typed text (L3.5 β).
    InputSubmit,
    /// Cancel the input-injection panel (run the command non-interactively).
    InputCancel,
    /// Select a question option by its 1-based index.
    QuestionSelect(usize),
    /// Insert a character into the question modal's "Other" free-text field.
    QuestionInsertChar(char),
    /// Delete a character from the question modal's "Other" free-text field.
    QuestionBackspace,
    /// Start selection at screen coordinates.
    SelectionStart {
        x: u16,
        y: u16,
    },
    /// Update selection to screen coordinates.
    SelectionUpdate {
        x: u16,
        y: u16,
    },
    /// End selection.
    SelectionEnd,
    /// Select entire block at coordinates (e.g. triple-click).
    SelectBlock {
        x: u16,
        y: u16,
    },
    /// Right-click at screen coordinates. Opens a context/detail view for the
    /// interactive element under the cursor (e.g. a tool step's full output).
    RightClick {
        x: u16,
        y: u16,
    },
    /// Mouse pointer moved to screen coordinates (hover tracking). Used to
    /// drive hover affordances on clickable elements like reasoning-trace
    /// headers. Suppressed while an overlay modal is open.
    Hover {
        x: u16,
        y: u16,
    },
    /// Open or close the contextual command palette (`Ctrl-Shift-p`, RFC-0005).
    PaletteToggle,
    /// Open the Port & Network Sharing Palette (`/port`, or via Command Palette).
    OpenPortPalette,
    /// Toggle the TCP listener in the Port & Network Sharing Palette.
    TogglePortListener,
    /// Copy connection link or token in the Port & Network Sharing Palette.
    CopyPortConnectInfo,
    /// Type one character into the palette query.
    PaletteInsert {
        ch: char,
    },
    /// Drop the last grapheme of the palette query.
    PaletteBackspace,
    /// Run the highlighted palette entry: the palette pops, then the entry's
    /// own command or action is dispatched exactly as its key would be
    /// (RFC-0005 `[INV-PAL-CTX-03]`).
    PaletteRun,
    /// Interrupt the viewed subagent's in-flight round (Esc inside the Subagent
    /// scene). Scene-scoped: it stops only the focused child and never
    /// the enclosing primary round or a sibling subagent. The target is the top
    /// of the focus stack.
    InterruptSubagent,
    /// Toggle the in-dialog localized key reference overlay (`?` inside an active dialog).
    ToggleDialogKeys,
    /// Scroll the in-dialog localized key reference overlay (`↑`/`↓`/`PgUp`/`PgDn`).
    DialogKeysScroll {
        delta: i8,
    },
    /// Step back one level inside the active Scene — a dropdown, a drill-in
    /// pane, the dashboard's preview or inline prompt. Esc on a scene produces
    /// this. It never leaves the Scene: tab closure is
    /// [`InputAction::CloseTab`] (`C-x w`, ADR-0077), never the universal
    /// dismiss chord (`[INV-TUI-CLEAN-02]`).
    SceneBack,
    /// Navigate directly to the server session orchestrator dashboard scene (`C-x d`).
    NavigateDashboard,
    /// Navigate directly to the application settings workspace scene (`C-x ,`, ADR-0043).
    NavigateSettings,
    /// Terminal was resized (`SIGWINCH`). The event loop resizes the retained
    /// grid, invalidates layout caches, and re-arms the active `graticule` mouse
    /// tracking mode in case a multiplexer reset terminal state during resize.
    TerminalResized {
        cols: u16,
        rows: u16,
    },
}

impl InputAction {
    /// Whether this action is a modal-opening command reached by typing a
    /// slash command into the composer (e.g. `/models`) — as opposed to a
    /// keybinding such as Ctrl+R (history).
    ///
    /// These commands consume the composer text (the typed `/cmd`) the same
    /// way `SendSlash` does, but unlike `SendSlash` they are intercepted
    /// locally and never forwarded to the server. The text they consumed is
    /// therefore not carried on the action and would be lost for input-history
    /// purposes; the event loop snapshots the composer before dispatch and uses
    /// this predicate to decide whether to record it.
    pub fn is_text_modal_command(&self) -> bool {
        matches!(
            self,
            InputAction::OpenSessions
                | InputAction::OpenModels
                | InputAction::OpenConnections
                | InputAction::OpenPermissions
                | InputAction::OpenTools
                | InputAction::OpenMcp
                | InputAction::OpenSkills
                | InputAction::OpenConfig
                | InputAction::OpenThreadStats
                | InputAction::OpenSessionTrace
                | InputAction::OpenContextPlan
        )
    }
}
