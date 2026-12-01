//! TUI surface routing: Stage-Scene-Overlay architecture (ADR-0035).
//!
//! - A [`SceneKind`] is an **independent full-screen workspace** (`Conversation`,
//!   `Dashboard`, `Settings`, `Subagent`). Exactly one Scene is
//!   active at any given moment.
//! - A [`DialogKind`] names a **centered floating dialog** that floats over
//!   whatever Scene is active. Each dialog is an encapsulated entity in the
//!   [`Dialogs`] registry, owning its own cursor, scroll, input, and sub-layer
//!   state (`[INV-SURFACE-01]`).
//! - A [`SheetKind`] names an **edge-anchored action prompt** (Permission,
//!   Question, InputInjection, ModelEditor, etc.).
//! - The [`SurfaceRouter`] is the single authority managing the active Scene,
//!   the LIFO `overlay_stack`, and the dialog entity registry.
//!
//! ## Domain scoping (ADR-0035, ADR-0288)
//!
//! Every dialog declares exactly one [`DialogScope`], and the scope is the
//! dialog's **subject**: `App` (about the client — it lives across tab
//! switches and blocks the whole frame), `Thread` (about one thread — it
//! travels with that thread and blocks only its tab's body), or `Scene`
//! (about one scene of a thread tab — it ends when that scene, or its thread,
//! is left).
//! Precondition gating ([`DialogKind::is_available`]) hides and refuses a
//! dialog whose context is absent, and overlay eviction always runs the
//! entity's `on_dismiss` hook through the structured unwinding pipeline —
//! never a blunt `clear()` (`[INV-SURFACE-03]`, `[INV-SURFACE-04]`).
//!
//! ## Thread surfaces travel with their thread (ADR-0288 `[INV-SURFACE-12]`)
//!
//! There is one live overlay stack: what the user is looking at. Every router
//! method that changes the active tab ends in [`SurfaceRouter::rehome`], which
//! parks the departing thread's `Thread` overlays — entities intact — under its
//! thread id and restores the arriving thread's parked overlays beneath any
//! `App` overlay. Parking is structural, so no tab-switch path can bypass it.
//! `Scene` overlays borrow the composer line, so the composer's own hand-off
//! ends them (`App::end_scene_surfaces`). The effects a dialog holds only while
//! it is shown (the queue editor's auto-pause, a fetched projection) are
//! released and re-acquired by the App through [`SurfaceRouter::take_lifecycle`].

#![allow(dead_code)]

mod dialogs;

pub use dialogs::{
    ConnectionsDialog, ContextPlanDialog, DialogOutcome, DialogRenderCtx, DialogView, Dialogs,
    HelpDialog, HistorySearchDialog, McpDialog, ModelsDialog, NoticesDialog, PaletteDialog,
    PermissionsDialog, PortShareDialog, QueueDialog, QuotasDialog, SessionTraceDialog,
    SessionTreeDialog, SessionsDialog, SkillsDialog, ThreadStatsDialog, ThreadsDialog, ToolsDialog,
    TraceAttemptKey, TraceView, UsageStatsDialog, WorkspaceTrustDialog,
};

pub use nuo_view::view_header::{ClientTab, SceneKind, TabKind};

/// Centered, reference and management dialogs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DialogKind {
    Tools,
    Mcp,
    Skills,
    Permissions,
    WorkspaceTrust,
    UsageStats,
    Quotas,
    ThreadStats,
    SessionTrace,
    ContextPlan,
    Models,
    Connections,
    HistorySearch,
    Queue,
    Threads,
    SessionTree,
    Palette,
    PortShare,
    Help,
    Notices,
}

impl DialogKind {
    /// Backward-compatible alias for [`DialogKind::Threads`].
    #[allow(non_upper_case_globals)]
    pub const Sessions: DialogKind = DialogKind::Threads;

    /// Every dialog id that appears in the switcher's reference/discovery list.
    pub const ALL: [DialogKind; 19] = [
        DialogKind::Tools,
        DialogKind::Mcp,
        DialogKind::Skills,
        DialogKind::Permissions,
        DialogKind::UsageStats,
        DialogKind::Quotas,
        DialogKind::ThreadStats,
        DialogKind::SessionTrace,
        DialogKind::ContextPlan,
        DialogKind::Models,
        DialogKind::Connections,
        DialogKind::HistorySearch,
        DialogKind::Queue,
        DialogKind::Threads,
        DialogKind::SessionTree,
        DialogKind::WorkspaceTrust,
        DialogKind::PortShare,
        DialogKind::Help,
        DialogKind::Notices,
    ];

    /// Human label: palette section titles and context headers.
    pub fn label(self) -> &'static str {
        match self {
            DialogKind::Tools => "Tools",
            DialogKind::Mcp => "MCP servers",
            DialogKind::Skills => "Skills",
            DialogKind::Permissions => "Permissions",
            // The surface paints this name in its own header, so it is the one owner of it
            // ([INV-CMD-15]): the palette row projects the destination rather than authoring a
            // second capitalisation of the same title.
            DialogKind::WorkspaceTrust => "Workspace Trust",
            DialogKind::UsageStats => "Usage stats",
            DialogKind::Quotas => "Provider quotas",
            DialogKind::ThreadStats => "Thread stats",
            DialogKind::SessionTrace => "Session trace",
            DialogKind::ContextPlan => "Context plan",
            DialogKind::Models => "Switch model",
            DialogKind::Connections => "Connections",
            DialogKind::HistorySearch => "History",
            DialogKind::Queue => "Queue (outbox)",
            DialogKind::Threads => "Threads",
            DialogKind::SessionTree => "Session tree",
            DialogKind::Palette => "Command palette",
            DialogKind::PortShare => "Port & sharing",
            DialogKind::Help => "Help",
            DialogKind::Notices => "Notices",
        }
    }

    /// This dialog's subject (`[INV-SURFACE-02]`, ADR-0288). Exactly one scope
    /// per dialog; the matrix is defined once, here.
    pub fn scope(self) -> DialogScope {
        match self {
            // App: the client's own surfaces. They are about no thread, so
            // they live across tab switches and block the whole frame.
            DialogKind::Palette
            | DialogKind::PortShare
            | DialogKind::Threads
            | DialogKind::Models
            | DialogKind::Connections
            | DialogKind::UsageStats
            | DialogKind::Quotas
            | DialogKind::Help
            | DialogKind::Notices => DialogScope::App,
            // Thread: inspectors of one thread. They travel with it — parked
            // when its tab is left, restored when it is re-entered — and block
            // only that tab's body. A context plan is per-thread, so it belongs
            // here with the other inspectors (ADR-0220 §6).
            DialogKind::ThreadStats
            | DialogKind::SessionTrace
            | DialogKind::ContextPlan
            | DialogKind::SessionTree
            | DialogKind::Tools
            | DialogKind::Mcp
            | DialogKind::Skills
            | DialogKind::Permissions
            | DialogKind::WorkspaceTrust
            | DialogKind::Queue => DialogScope::Thread,
            // Scene: a sub-mode of one scene of a thread tab.
            DialogKind::HistorySearch => DialogScope::Scene(SceneKind::Thread),
        }
    }

    /// Whether this dialog may be opened or advertised in the current
    /// environment (`[INV-SURFACE-03]`).
    ///
    /// A thread surface needs a thread **in view**, not merely an ambient
    /// session: opened over a Dashboard or Settings tab it would belong to a
    /// thread the user is not looking at, and there would be no tab for it to
    /// travel with (ADR-0288 `[INV-SURFACE-12]`).
    pub fn is_available(self, current_scene: SceneKind, has_session: bool) -> bool {
        match self.scope() {
            DialogScope::App => true,
            DialogScope::Thread => has_session && current_scene.belongs_to_thread(),
            DialogScope::Scene(required) => current_scene == required && has_session,
        }
    }

    /// Retention policy for this dialog. Switchers and reference cards are
    /// ephemeral; everything else keeps its state across dismissal (per thread
    /// for thread dialogs, through [`Dialogs::switch_session`]).
    pub fn retention_policy(self) -> RetentionPolicy {
        match self {
            DialogKind::Palette | DialogKind::PortShare | DialogKind::Help => {
                RetentionPolicy::Ephemeral
            }
            _ => RetentionPolicy::Retained,
        }
    }
}

/// A dialog's subject: what it is about, and therefore what it blocks and how
/// long it lives (`[INV-SURFACE-02]`, ADR-0288 `[INV-SURFACE-11]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DialogScope {
    /// About the client. Lives across tab switches; blocks the whole frame,
    /// tab strip included.
    App,
    /// About one thread. Travels with that thread's tab; blocks only the tab
    /// body, leaving the tab strip live.
    Thread,
    /// About one scene of a thread tab. Ends when that scene or its thread is
    /// left, through its own close path; blocks what a thread surface blocks.
    Scene(SceneKind),
}

impl DialogScope {
    /// Whether this surface blocks the whole frame (tab strip included) rather
    /// than only the tab body beneath the strip (`[INV-SURFACE-11]`).
    pub fn is_app_modal(self) -> bool {
        self == DialogScope::App
    }
}

/// Action-oriented, task-driven edge prompts and wizard steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SheetKind {
    Permission,
    Question,
    InputInjection,
    ModelEditor,
    ProviderPreset,
    OAuthPending,
    CustomProvider,
    ProviderDeleteConfirm,
}

impl SheetKind {
    pub fn retention_policy(self) -> RetentionPolicy {
        RetentionPolicy::Ephemeral
    }
}

/// Any surface floating above the active scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverlaySurface {
    Dialog(DialogKind),
    Sheet(SheetKind),
}

impl OverlaySurface {
    pub fn dialog(self) -> Option<DialogKind> {
        match self {
            Self::Dialog(d) => Some(d),
            Self::Sheet(_) => None,
        }
    }

    pub fn sheet(self) -> Option<SheetKind> {
        match self {
            Self::Sheet(s) => Some(s),
            Self::Dialog(_) => None,
        }
    }

    /// This surface's subject. Provider sheets configure the client, so they
    /// are app surfaces like the connections dialog they are opened from.
    pub fn scope(self) -> DialogScope {
        match self {
            Self::Dialog(d) => d.scope(),
            Self::Sheet(_) => DialogScope::App,
        }
    }
}

/// One focused TUI surface: either the underlying root scene or an overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Surface {
    Scene(SceneKind),
    Overlay(OverlaySurface),
}

impl Surface {
    pub fn scene(self) -> Option<SceneKind> {
        match self {
            Self::Scene(s) => Some(s),
            Self::Overlay(_) => None,
        }
    }

    pub fn overlay(self) -> Option<OverlaySurface> {
        match self {
            Self::Overlay(o) => Some(o),
            Self::Scene(_) => None,
        }
    }

    pub fn dialog(self) -> Option<DialogKind> {
        self.overlay().and_then(OverlaySurface::dialog)
    }

    pub fn sheet(self) -> Option<SheetKind> {
        self.overlay().and_then(OverlaySurface::sheet)
    }
}

/// Whether a dialog's state survives its dismissal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RetentionPolicy {
    /// Preserved across dismissal.
    #[default]
    Retained,
    /// Discarded immediately upon dismissal or pop.
    Ephemeral,
}

/// One overlay entry: the surface identity and — for dialogs — the
/// encapsulated view the stack owns (ADR-0035 §4). Sheets are action prompts,
/// not `DialogView` entities, so their `view` is `None`. The scope is not
/// stored: it is a fact of the surface ([`OverlaySurface::scope`]), and a
/// cached copy is a second owner of it.
#[derive(Debug)]
pub struct StackEntry {
    pub overlay: OverlaySurface,
    pub view: Option<Box<dyn DialogView>>,
}

impl StackEntry {
    fn dialog(id: DialogKind, view: Box<dyn DialogView>) -> Self {
        Self {
            overlay: OverlaySurface::Dialog(id),
            view: Some(view),
        }
    }

    fn sheet(sheet: SheetKind) -> Self {
        Self {
            overlay: OverlaySurface::Sheet(sheet),
            view: None,
        }
    }

    fn scope(&self) -> DialogScope {
        self.overlay.scope()
    }
}

/// A change in which thread dialogs are on screen, reported so the App can run
/// the effects a dialog holds only while it is shown (ADR-0288
/// `[INV-SURFACE-12]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SurfaceLifecycle {
    /// A thread dialog left the screen with its thread (parked) or with its
    /// tab (discarded). Effects it held — the queue editor's auto-pause — must
    /// be released: a hidden surface may not hold back background work.
    Concealed(DialogKind),
    /// A parked thread dialog came back with its thread. Its projection is
    /// stale (the App's per-thread caches follow the foreground), so it must be
    /// re-fetched, and its effects re-acquired, for `thread_id`.
    Revealed { kind: DialogKind, thread_id: String },
}

/// Autonomous per-tab intra-scene interaction context (ADR-0091 `[INV-TAB-12]`,
/// revised by [ADR-0247](../../../../docs/adr/0247-a-draft-belongs-to-a-thread-and-outlives-every-view-transition.md)).
///
/// Holds **view** state only: which plane owns the keyboard and where the
/// transcript was scrolled. The unsent draft is deliberately absent — it belongs
/// to the thread, not to the tab that happens to be showing it, and it lives in
/// the parked-draft ledger (`App::surfaces.drafts`).
///
/// A per-tab draft copy was a second owner of one fact, and every write path had
/// to remember to keep the two in step. The three that forgot were the three
/// reported losses: a cross-thread switch (new `App`, tab struct carried, draft
/// blanked a frame later), a tab replaced in place (arriving `Default` context
/// overwrote the typed text), and a process restart (nothing durable at all).
/// Canonical client tab representation (ADR-0039 [INV-TAB-01], ADR-0040 [INV-HEAD-02], ADR-0253 [INV-INSTANCE-04]).
///
/// A tab points at a thread; it does not hold the thread's scroll/focus pose — that lives
/// solely on `ThreadInstance` (ADR-0253 §3).
/// Unified router managing the active root scene, the LIFO overlay stack (which
/// **owns** each open dialog's entity), and the retained registry of dialogs
/// that are not currently open.
#[derive(Debug)]
pub struct SurfaceRouter {
    /// The active full-screen root workspace.
    scene: SceneKind,
    /// Stack of overlays currently floating over `scene` (bottom to top). The
    /// top of the stack has primary input focus and owns its dialog's entity.
    overlay_stack: Vec<StackEntry>,
    /// Client-owned active tabs in this viewport (ADR-0039 [INV-TAB-01]).
    tabs: Vec<ClientTab>,
    /// Active tab index within `tabs`.
    active_tab: usize,
    /// MRU history of activated tabs (most recently active at the end).
    tab_mru_history: Vec<TabKind>,
    /// Thread overlays of thread tabs that are not in view, keyed by thread
    /// id, bottom to top, entities intact (ADR-0288 `[INV-SURFACE-12]`).
    parked: std::collections::HashMap<String, Vec<StackEntry>>,
    /// Thread dialogs that left or re-entered the screen since the App last
    /// drained them (`Self::take_lifecycle`).
    lifecycle: Vec<SurfaceLifecycle>,
    /// Retained state for every dialog that is not currently open.
    pub dialogs: Dialogs,
}

impl Default for SurfaceRouter {
    fn default() -> Self {
        Self {
            scene: SceneKind::Thread,
            overlay_stack: Vec::new(),
            tabs: Vec::new(),
            active_tab: 0,
            tab_mru_history: Vec::new(),
            parked: Default::default(),
            lifecycle: Vec::new(),
            dialogs: Dialogs::default(),
        }
    }
}

impl SurfaceRouter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Boot directly into a dialog (e.g. startup sessions picker).
    pub fn with_dialog(id: DialogKind) -> Self {
        let mut dialogs = Dialogs::default();
        let view = dialogs.take(id);
        Self {
            scene: SceneKind::Thread,
            overlay_stack: vec![StackEntry::dialog(id, view)],
            tabs: Vec::new(),
            active_tab: 0,
            tab_mru_history: Vec::new(),
            parked: Default::default(),
            lifecycle: Vec::new(),
            dialogs,
        }
    }

    /// Boot directly into a root scene (e.g. dashboard or settings).
    pub fn with_scene(scene: SceneKind) -> Self {
        let tab = match scene {
            SceneKind::Dashboard => Some(ClientTab::dashboard()),
            SceneKind::Settings => Some(ClientTab::settings()),
            _ => None,
        };
        let tab_mru_history = tab
            .as_ref()
            .map(|t| vec![t.kind.clone()])
            .unwrap_or_default();
        let tabs = tab.into_iter().collect();
        Self {
            scene,
            overlay_stack: Vec::new(),
            tabs,
            active_tab: 0,
            tab_mru_history,
            parked: Default::default(),
            lifecycle: Vec::new(),
            dialogs: Dialogs::default(),
        }
    }

    /// View client tabs currently mounted in this viewport (ADR-0039 [INV-TAB-01]).
    pub fn tabs(&self) -> &[ClientTab] {
        &self.tabs
    }

    /// Active tab index within mounted tabs.
    pub fn active_tab_index(&self) -> usize {
        self.active_tab
    }

    /// Currently active tab, if any.
    pub fn active_tab(&self) -> Option<&ClientTab> {
        self.tabs.get(self.active_tab)
    }

    /// The thread tabs in order, plus the focused thread id (ADR-0282).
    ///
    /// This is the *only* projection a bench stores. Dashboard and settings
    /// tabs carry no thread id and are therefore invisible here: a desk is a
    /// list of threads, not of views, so opening the dashboard must never
    /// rewrite what the user had open.
    pub fn thread_signature(&self) -> (Vec<String>, Option<String>) {
        let open: Vec<String> = self
            .tabs
            .iter()
            .filter_map(|tab| tab.thread_id())
            .map(str::to_string)
            .collect();
        let active = self
            .tabs
            .get(self.active_tab)
            .and_then(|tab| tab.thread_id())
            .map(str::to_string);
        (open, active)
    }

    /// Currently active tab mutably, if any.
    pub fn active_tab_mut(&mut self) -> Option<&mut ClientTab> {
        self.tabs.get_mut(self.active_tab)
    }

    /// View the MRU history of activated tabs (most recently active at the end).
    pub fn tab_mru_history(&self) -> &[TabKind] {
        &self.tab_mru_history
    }

    /// Set or restore the MRU history of activated tabs.
    pub fn set_tab_mru_history(&mut self, history: Vec<TabKind>) {
        self.tab_mru_history = history;
    }

    fn record_active_tab(&mut self) {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            let kind = tab.kind.clone();
            self.tab_mru_history.retain(|k| k != &kind);
            self.tab_mru_history.push(kind);
        }
    }

    /// Replace the tab at `index` with `tab`. Returns true if replaced.
    pub fn replace_tab(&mut self, index: usize, tab: ClientTab) -> bool {
        let departing = self.active_thread_id();
        if let Some(slot) = self.tabs.get_mut(index) {
            let old_kind = slot.kind.clone();
            self.tab_mru_history.retain(|k| k != &old_kind);
            *slot = tab;
            if let TabKind::Thread(id) = &old_kind
                && index != self.active_tab
            {
                self.discard_parked(id);
            }
            if index == self.active_tab {
                self.sync_scene_to_active_tab();
                self.record_active_tab();
            }
            self.rehome(departing);
            true
        } else {
            false
        }
    }

    /// Open or focus a tab in this viewport (ADR-0039 [INV-TAB-02]).
    pub fn open_tab(&mut self, tab: ClientTab) -> usize {
        let departing = self.active_thread_id();
        if let Some(pos) = self.tabs.iter().position(|t| match (&t.kind, &tab.kind) {
            (TabKind::Thread(a), TabKind::Thread(b)) => a == b,
            (TabKind::Dashboard, TabKind::Dashboard) => true,
            (TabKind::Settings, TabKind::Settings) => true,
            (TabKind::Help, TabKind::Help) => true,
            _ => false,
        }) {
            self.active_tab = pos;
            self.sync_scene_to_active_tab();
            self.record_active_tab();
            self.rehome(departing);
            return pos;
        }

        self.tabs.push(tab);
        self.active_tab = self.tabs.len().saturating_sub(1);
        self.sync_scene_to_active_tab();
        self.record_active_tab();
        self.rehome(departing);
        self.active_tab
    }

    /// Close tab at `index` (ADR-0039 [INV-TAB-03]). Returns closed tab.
    pub fn close_tab(&mut self, index: usize) -> Option<ClientTab> {
        if index >= self.tabs.len() {
            return None;
        }
        let departing = self.active_thread_id();
        let was_active = index == self.active_tab;
        let closed = self.tabs.remove(index);
        self.tab_mru_history.retain(|k| k != &closed.kind);
        // A closed view takes its parked surfaces with it: there is no tab left
        // for them to come back to. (The active tab's live ones go in `rehome`.)
        if !was_active && let Some(id) = closed.thread_id() {
            self.discard_parked(id);
        }

        if self.tabs.is_empty() {
            self.active_tab = 0;
            self.tab_mru_history.clear();
        } else if was_active {
            // Find the most recently active tab from tab_mru_history that still exists in self.tabs
            let mut resolved = None;
            while let Some(last_kind) = self.tab_mru_history.last() {
                if let Some(pos) = self.tabs.iter().position(|t| &t.kind == last_kind) {
                    resolved = Some(pos);
                    break;
                } else {
                    self.tab_mru_history.pop();
                }
            }
            if let Some(pos) = resolved {
                self.active_tab = pos;
            } else {
                // Fallback: previous adjacent tab or clamped index
                if index >= self.tabs.len() {
                    self.active_tab = self.tabs.len() - 1;
                } else {
                    self.active_tab = index;
                }
                self.record_active_tab();
            }
        } else {
            // Closing an inactive tab: maintain current active tab's identity
            if index < self.active_tab {
                self.active_tab = self.active_tab.saturating_sub(1);
            }
        }
        self.sync_scene_to_active_tab();
        self.rehome(departing);
        Some(closed)
    }

    /// Dynamically update the authentic title of a thread tab (ADR-0050 [INV-TAB-08]).
    pub fn update_tab_title(&mut self, thread_id: &str, title: impl Into<String>) -> bool {
        let title_str = title.into();
        let trimmed = title_str.trim();
        let cleaned = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        let mut updated = false;
        for tab in &mut self.tabs {
            if let TabKind::Thread(id) = &tab.kind
                && id == thread_id
            {
                tab.title = cleaned.clone();
                updated = true;
            }
        }
        updated
    }

    /// Rebase the thread tab representing `previous_id` onto `next_id`
    /// (ADR-0123 `[INV-TAB-13]`).
    ///
    /// Returns whether a tab was rebased. Addressing by session identity is the
    /// point: the caller cannot accidentally retarget a tab it did not name, and
    /// a receipt for a session no longer on screen is a no-op instead of a
    /// corruption. The MRU history is rebased alongside so "most recently used"
    /// keeps naming a tab that still exists.
    pub fn rebase_thread_tab(&mut self, previous_id: &str, next_id: &str) -> bool {
        let Some(pos) = self
            .tabs
            .iter()
            .position(|t| t.thread_id() == Some(previous_id))
        else {
            return false;
        };
        let old_kind = self.tabs[pos].kind.clone();
        self.tabs[pos].kind = TabKind::Thread(next_id.to_string());
        for entry in &mut self.tab_mru_history {
            if entry == &old_kind {
                *entry = TabKind::Thread(next_id.to_string());
            }
        }
        // The parked surfaces follow the tab: they are addressed by the
        // identity the tab now carries.
        if let Some(entries) = self.parked.remove(previous_id) {
            self.parked.insert(next_id.to_string(), entries);
        }
        true
    }

    /// Clear the authentic title of the thread tab representing `thread_id`.
    ///
    /// Separate from `Self::rebase_thread_tab` on purpose: the two are
    /// independent facts, and folding them together is what let the old
    /// positional rebase clear an unrelated tab's title.
    pub fn clear_tab_title(&mut self, thread_id: &str) {
        for tab in &mut self.tabs {
            if tab.thread_id() == Some(thread_id) {
                tab.title = None;
            }
        }
    }

    /// Remove the thread tab representing `thread_id`, for a session the server
    /// proved no longer exists (ADR-0123 `[INV-ATTACH-02]`).
    ///
    /// Returns the removed tab. The MRU history entry is dropped with it so a
    /// later close cannot resolve to a stale kind, and the active index is
    /// repaired by the ordinary `Self::close_tab` selection rule.
    pub fn retire_thread_tab(&mut self, thread_id: &str) -> Option<ClientTab> {
        let pos = self
            .tabs
            .iter()
            .position(|t| t.thread_id() == Some(thread_id))?;
        self.close_tab(pos)
    }

    /// Select tab by ordinal index.
    pub fn select_tab(&mut self, index: usize) -> bool {
        if index < self.tabs.len() {
            let departing = self.active_thread_id();
            self.active_tab = index;
            self.sync_scene_to_active_tab();
            self.record_active_tab();
            self.rehome(departing);
            true
        } else {
            false
        }
    }

    /// Switch to next tab.
    pub fn next_tab(&mut self) {
        if !self.tabs.is_empty() {
            let departing = self.active_thread_id();
            self.active_tab = (self.active_tab + 1) % self.tabs.len();
            self.sync_scene_to_active_tab();
            self.record_active_tab();
            self.rehome(departing);
        }
    }

    /// Switch to previous tab.
    pub fn prev_tab(&mut self) {
        if !self.tabs.is_empty() {
            let departing = self.active_thread_id();
            if self.active_tab == 0 {
                self.active_tab = self.tabs.len() - 1;
            } else {
                self.active_tab -= 1;
            }
            self.sync_scene_to_active_tab();
            self.record_active_tab();
            self.rehome(departing);
        }
    }

    /// Step back in active tab's navigation stack (ADR-0040 [INV-KEY-02]).
    pub fn tab_history_back(&mut self) -> bool {
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && let Some(scene) = tab.back()
        {
            self.scene = scene;
            return true;
        }
        false
    }

    /// Step forward in active tab's navigation stack (ADR-0040 [INV-KEY-02]).
    pub fn tab_history_forward(&mut self) -> bool {
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && let Some(scene) = tab.forward()
        {
            self.scene = scene;
            return true;
        }
        false
    }

    fn sync_scene_to_active_tab(&mut self) {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            self.scene = tab.current_scene();
        } else {
            self.scene = SceneKind::Thread;
        }
    }

    /// The thread the active tab shows, if it is a thread tab.
    pub fn active_thread_id(&self) -> Option<String> {
        self.active_tab()
            .and_then(ClientTab::thread_id)
            .map(str::to_string)
    }

    /// Re-home the live stack after the active tab changed from the one that
    /// showed `departing` (ADR-0288 `[INV-SURFACE-12]`).
    ///
    /// - `Thread` overlays leave with their thread: parked under its id while
    ///   its tab exists, discarded when the tab itself is gone.
    /// - The arriving thread's parked overlays come back **beneath** any `App`
    ///   overlay, which is app-modal and stays on top.
    ///
    /// `App` overlays are untouched: they are about the client, not the tab.
    /// `Scene` overlays are untouched too, and that is deliberate: the one
    /// scene surface (Ctrl-R history search) borrows the composer line, so it
    /// must end through its own close path — which hands the stashed draft
    /// back — *before* the departing draft is parked. Ending it here, mid
    /// switch, would leave the search query in the buffer to be parked as the
    /// thread's draft; the composer hand-off ends it at the right moment
    /// (`App::end_scene_surfaces`).
    ///
    /// A no-op when the thread in view did not change, so a re-selected tab or
    /// a Dashboard ⇄ Settings move never disturbs anything.
    fn rehome(&mut self, departing: Option<String>) {
        let arriving = self.active_thread_id();
        if departing == arriving {
            return;
        }
        let mut leaving = Vec::new();
        let mut idx = self.overlay_stack.len();
        while idx > 0 {
            idx -= 1;
            if self.overlay_stack[idx].scope() == DialogScope::Thread {
                leaving.push(self.overlay_stack.remove(idx));
            }
        }
        leaving.reverse();
        for entry in &leaving {
            if let Some(kind) = entry.overlay.dialog() {
                self.lifecycle.push(SurfaceLifecycle::Concealed(kind));
            }
        }
        let departing_tab_exists = departing
            .as_deref()
            .is_some_and(|id| self.tabs.iter().any(|t| t.thread_id() == Some(id)));
        match departing {
            Some(id) if departing_tab_exists && !leaving.is_empty() => {
                self.parked.insert(id, leaving);
            }
            _ => leaving.into_iter().for_each(Self::discard),
        }
        let Some(thread_id) = arriving else {
            return;
        };
        self.dialogs.switch_session(&thread_id);
        let restored = self.parked.remove(&thread_id).unwrap_or_default();
        for entry in &restored {
            if let Some(kind) = entry.overlay.dialog() {
                self.lifecycle.push(SurfaceLifecycle::Revealed {
                    kind,
                    thread_id: thread_id.clone(),
                });
            }
        }
        let floor = self
            .overlay_stack
            .iter()
            .position(|e| e.scope().is_app_modal())
            .unwrap_or(self.overlay_stack.len());
        self.overlay_stack.splice(floor..floor, restored);
    }

    /// Discard the parked overlays of `thread_id`, whose tab is gone.
    fn discard_parked(&mut self, thread_id: &str) {
        if let Some(entries) = self.parked.remove(thread_id) {
            entries.into_iter().for_each(Self::discard);
        }
    }

    /// End an entry that has no surface left to return to: run its dismissal
    /// hook and drop it. Never returned to the registry, which holds another
    /// thread's state by now.
    fn discard(mut entry: StackEntry) {
        if let Some(mut view) = entry.view.take() {
            view.on_dismiss();
            dialogs::dismiss_cleanup(&mut *view);
        }
    }

    /// Drain the thread-dialog lifecycle changes since the last call, in the
    /// order they happened (ADR-0288 `[INV-SURFACE-12]`).
    pub fn take_lifecycle(&mut self) -> Vec<SurfaceLifecycle> {
        std::mem::take(&mut self.lifecycle)
    }

    /// The dialogs parked with `thread_id`, bottom to top.
    pub fn parked_dialogs(&self, thread_id: &str) -> Vec<DialogKind> {
        self.parked
            .get(thread_id)
            .map(|entries| entries.iter().filter_map(|e| e.overlay.dialog()).collect())
            .unwrap_or_default()
    }

    /// The focused surface: top overlay if any, otherwise the active root scene.
    pub fn active_surface(&self) -> Surface {
        if let Some(top) = self.overlay_stack.last() {
            Surface::Overlay(top.overlay)
        } else {
            Surface::Scene(self.scene)
        }
    }

    /// The full-screen root scene beneath any overlays.
    pub fn active_scene(&self) -> SceneKind {
        self.scene
    }

    /// The overlay stack (bottom to top).
    pub fn overlay_stack(&self) -> &[StackEntry] {
        &self.overlay_stack
    }

    /// The top overlay, if any.
    pub fn active_overlay(&self) -> Option<OverlaySurface> {
        self.overlay_stack.last().map(|e| e.overlay)
    }

    /// The active dialog, if the top overlay is a dialog.
    pub fn active_dialog(&self) -> Option<DialogKind> {
        self.active_overlay().and_then(OverlaySurface::dialog)
    }

    /// The topmost dialog anywhere in the stack (even under a sheet).
    pub fn top_dialog(&self) -> Option<DialogKind> {
        self.overlay_stack
            .iter()
            .rev()
            .find_map(|e| e.overlay.dialog())
    }

    /// If an overlay is active, return the overlay immediately underneath the top overlay, if any.
    pub fn underlying_overlay(&self) -> Option<OverlaySurface> {
        let len = self.overlay_stack.len();
        if len >= 2 {
            self.overlay_stack.get(len - 2).map(|e| e.overlay)
        } else {
            None
        }
    }

    /// If an overlay is active, return the dialog immediately underneath the top overlay, if any.
    pub fn underlying_dialog(&self) -> Option<DialogKind> {
        self.underlying_overlay().and_then(OverlaySurface::dialog)
    }

    /// The active sheet, if the top overlay is a sheet.
    pub fn active_sheet(&self) -> Option<SheetKind> {
        self.active_overlay().and_then(OverlaySurface::sheet)
    }

    /// The entity of the active dialog, if any.
    pub fn active_view(&self) -> Option<&dyn DialogView> {
        self.overlay_stack.last()?.view.as_deref()
    }

    /// The mutable entity of the active dialog, if any.
    pub fn active_view_mut(&mut self) -> Option<&mut dyn DialogView> {
        self.overlay_stack.last_mut()?.view.as_deref_mut()
    }

    /// A typed reference to the entity for `T`, resolving it wherever it lives
    /// (an open stack entry, else the retained registry).
    pub fn view<T: DialogView + 'static>(&self) -> Option<&T> {
        let kind = T::kind_static();
        if let Some(entry) = self
            .overlay_stack
            .iter()
            .rev()
            .find(|e| e.overlay.dialog() == Some(kind))
        {
            return entry.view.as_deref()?.as_any().downcast_ref::<T>();
        }
        self.dialogs.view(kind).as_any().downcast_ref::<T>()
    }

    /// A typed mutable reference to the entity for `T`.
    pub fn view_mut<T: DialogView + 'static>(&mut self) -> Option<&mut T> {
        let kind = T::kind_static();
        if let Some(pos) = self
            .overlay_stack
            .iter()
            .rposition(|e| e.overlay.dialog() == Some(kind))
        {
            return self.overlay_stack[pos]
                .view
                .as_deref_mut()?
                .as_any_mut()
                .downcast_mut::<T>();
        }
        self.dialogs.view_mut(kind).as_any_mut().downcast_mut::<T>()
    }

    /// A typed reference to the entity for `T`, panicking if it does not exist
    /// (every kind always has one).
    #[allow(clippy::expect_used)]
    pub fn dlg<T: DialogView + 'static>(&self) -> &T {
        self.view::<T>()
            .expect("dialog entity exists for every kind")
    }

    /// A typed mutable reference to the entity for `T`.
    #[allow(clippy::expect_used)]
    pub fn dlg_mut<T: DialogView + 'static>(&mut self) -> &mut T {
        self.view_mut::<T>()
            .expect("dialog entity exists for every kind")
    }

    /// A trait-object reference to the entity for `kind`, resolving it wherever
    /// it lives (an open stack entry, else the retained registry).
    pub fn view_by_kind(&self, kind: DialogKind) -> Option<&dyn DialogView> {
        if let Some(entry) = self
            .overlay_stack
            .iter()
            .rev()
            .find(|e| e.overlay.dialog() == Some(kind))
        {
            return entry.view.as_deref();
        }
        Some(self.dialogs.view(kind))
    }

    /// A mutable trait-object reference to the entity for `kind`.
    pub fn view_by_kind_mut(&mut self, kind: DialogKind) -> Option<&mut dyn DialogView> {
        if let Some(pos) = self
            .overlay_stack
            .iter()
            .rposition(|e| e.overlay.dialog() == Some(kind))
        {
            return self.overlay_stack[pos].view.as_deref_mut();
        }
        Some(self.dialogs.view_mut(kind))
    }

    /// The selection cursor for `kind`.
    pub fn nav_index(&self, kind: DialogKind) -> usize {
        self.view_by_kind(kind).map_or(0, |v| v.nav_index())
    }

    /// Set the selection cursor for `kind`.
    pub fn set_nav_index(&mut self, kind: DialogKind, value: usize) {
        if let Some(v) = self.view_by_kind_mut(kind) {
            v.set_nav_index(value);
        }
    }

    /// Take the top dialog's entity out of its stack entry so the caller can
    /// render/input it against a disjoint borrow. A **clone** placeholder is
    /// left for dialogs whose own query drives App-side reads during render, so
    /// those reads observe the same state; the clone is overwritten by
    /// `Self::put_active_view`.
    pub fn take_active_view(&mut self) -> Option<Box<dyn DialogView>> {
        let entry = self.overlay_stack.last_mut()?;
        let view = entry.view.take()?;
        if matches!(
            view.kind(),
            DialogKind::Models | DialogKind::Connections | DialogKind::HistorySearch
        ) {
            entry.view = Some(view.clone_box());
        }
        Some(view)
    }

    /// Put an entity taken with `Self::take_active_view` back into **its own**
    /// entry, wherever that entry is now.
    ///
    /// The entity may have switched tabs while it was out (the threads picker
    /// does): its entry can have moved down the live stack, been parked with
    /// its thread, or have ended. Writing into "the top entry" would then hand
    /// one dialog's state to another. A dialog occurs at most once per stack,
    /// so its kind addresses it; an entry that ended takes the entity with it.
    pub fn put_active_view(&mut self, view: Box<dyn DialogView>) {
        let kind = OverlaySurface::Dialog(view.kind());
        // The vacated entry first — live or parked — so an entity never lands
        // on another thread's open copy of the same kind; then the entry that
        // holds a render-time clone placeholder (`take_active_view`).
        let vacated = |e: &StackEntry| e.overlay == kind && e.view.is_none();
        if let Some(pos) = self.overlay_stack.iter().rposition(vacated) {
            self.overlay_stack[pos].view = Some(view);
            return;
        }
        if let Some(entry) = self.parked.values_mut().flatten().find(|e| vacated(e)) {
            entry.view = Some(view);
            return;
        }
        if let Some(pos) = self.overlay_stack.iter().rposition(|e| e.overlay == kind) {
            self.overlay_stack[pos].view = Some(view);
            return;
        }
        // The entry ended while its entity was out: end the entity the way the
        // entry's own scope would have.
        let entry = StackEntry {
            overlay: kind,
            view: Some(view),
        };
        if entry.scope() == DialogScope::Thread {
            Self::discard(entry);
        } else {
            self.retire(entry);
        }
    }

    /// Retire one entry: run its dialog's dismissal hook + cleanup, then either
    /// drop it (ephemeral) or return it to the retained registry.
    fn retire(&mut self, mut entry: StackEntry) {
        if let Some(mut view) = entry.view.take() {
            view.on_dismiss();
            dialogs::dismiss_cleanup(&mut *view);
            let kind = view.kind();
            if kind.retention_policy() != RetentionPolicy::Ephemeral {
                self.dialogs.put(kind, view);
            }
        }
    }

    /// Resolve the whole overlay stack, running every dialog entity's
    /// `on_dismiss` hook in reverse LIFO order (`[INV-SURFACE-04]`).
    fn unwind_all(&mut self) {
        while let Some(entry) = self.overlay_stack.pop() {
            self.retire(entry);
        }
    }

    /// The dialogs bound to `scene`, top to bottom.
    pub fn scene_dialogs(&self, scene: SceneKind) -> Vec<DialogKind> {
        self.overlay_stack
            .iter()
            .rev()
            .filter(|e| e.scope() == DialogScope::Scene(scene))
            .filter_map(|e| e.overlay.dialog())
            .collect()
    }

    /// Remove `kind` from the live stack wherever it sits, running its
    /// dismissal hook (`[INV-SURFACE-04]`).
    pub fn dismiss_dialog(&mut self, kind: DialogKind) {
        if let Some(pos) = self
            .overlay_stack
            .iter()
            .rposition(|e| e.overlay == OverlaySurface::Dialog(kind))
        {
            let entry = self.overlay_stack.remove(pos);
            self.retire(entry);
        }
    }

    /// Unwind every dialog owned by `leaving_scene` in reverse LIFO order,
    /// preserving overlays of other domains (`[INV-SURFACE-04]`).
    pub fn unwind_scene(&mut self, leaving_scene: SceneKind) {
        let mut idx = self.overlay_stack.len();
        while idx > 0 {
            idx -= 1;
            if self.overlay_stack[idx].scope() == DialogScope::Scene(leaving_scene) {
                let entry = self.overlay_stack.remove(idx);
                self.retire(entry);
            }
        }
    }

    /// Remove every overlay whose dialog is no longer available in the current
    /// environment (`[INV-SURFACE-03]`), running dismissal hooks.
    pub fn retain_available(&mut self, scene: SceneKind, has_session: bool) {
        let mut idx = self.overlay_stack.len();
        while idx > 0 {
            idx -= 1;
            let unavailable = matches!(
                self.overlay_stack[idx].overlay,
                OverlaySurface::Dialog(d) if !d.is_available(scene, has_session)
            );
            if unavailable {
                let entry = self.overlay_stack.remove(idx);
                self.retire(entry);
            }
        }
    }

    /// Unwind every live thread dialog in reverse LIFO order, for a thread in
    /// view whose identity changed underneath its tab (`[INV-SURFACE-05]`):
    /// the projections they show describe a thread that is no longer there.
    pub fn unwind_thread(&mut self) {
        let mut idx = self.overlay_stack.len();
        while idx > 0 {
            idx -= 1;
            if self.overlay_stack[idx].scope() == DialogScope::Thread {
                let entry = self.overlay_stack.remove(idx);
                self.retire(entry);
            }
        }
    }

    /// Navigate to a root scene, unwinding the leaving scene's bound dialogs.
    ///
    /// [INV-TAB-10], [INV-ROUTER-02]: For workspace targets (`Dashboard`, `Settings`),
    /// this routes through sovereign tab allocation (`open_tab`), ensuring the
    /// active tab's scene stack is never polluted with cross-container scenes.
    pub fn switch_scene(&mut self, scene: SceneKind) {
        if scene != self.scene {
            let leaving = self.scene;
            self.unwind_scene(leaving);
            // Sheet overlays carry no scene binding; a scene switch still
            // resets the transient stack, but dialogs of other domains stay.
            self.overlay_stack
                .retain(|e| matches!(e.overlay, OverlaySurface::Dialog(_)));
        }
        match scene {
            SceneKind::Dashboard => {
                self.open_tab(ClientTab::dashboard());
                return;
            }
            SceneKind::Settings => {
                self.open_tab(ClientTab::settings());
                return;
            }
            SceneKind::Help => {
                self.open_tab(ClientTab::help());
                return;
            }
            // The log view is a thread-tab scene: it is a reading of one
            // transcript step, so it belongs to the tab that owns that step and
            // pushes onto that tab's own stack (peer of `Subagent`). A
            // workspace container would let a thread's log outlive the thread.
            SceneKind::Thread | SceneKind::Subagent | SceneKind::CommandLog | SceneKind::Diff => {}
        }
        self.scene = scene;
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && !tab.push_scene(scene)
        {
            tracing::warn!(
                ?scene,
                kind = ?tab.kind,
                "rejected cross-container scene push onto tab"
            );
        }
    }

    /// Navigate back to the previous scene in history, or the root scene of the active tab.
    pub fn back_scene(&mut self) -> SceneKind {
        let leaving = self.scene;
        let next = if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.back().unwrap_or(match &tab.kind {
                TabKind::Thread(_) => SceneKind::Thread,
                TabKind::Dashboard => SceneKind::Dashboard,
                TabKind::Settings => SceneKind::Settings,
                TabKind::Help => SceneKind::Help,
            })
        } else {
            SceneKind::Thread
        };
        self.unwind_scene(leaving);
        self.overlay_stack
            .retain(|e| matches!(e.overlay, OverlaySurface::Dialog(_)));
        self.scene = next;
        next
    }

    /// Hard reset to Thread home scene: unwind all overlays and history.
    pub fn reset_to_thread(&mut self) {
        self.unwind_all();
        self.scene = SceneKind::Thread;
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.history = vec![SceneKind::Thread];
            tab.cursor = 0;
        }
    }

    /// Push an overlay onto the stack.
    ///
    /// There is deliberately **no** capacity truncation here: a bounded stack
    /// would have to evict out of LIFO order (the bottom entry), which
    /// `[INV-SURFACE-04]` forbids. Overlays are only ever removed by the
    /// structured `pop`/`unwind_*` pipelines, which run `on_dismiss` in reverse
    /// LIFO order.
    pub fn push_overlay(&mut self, overlay: OverlaySurface) {
        match overlay {
            OverlaySurface::Dialog(d) => self.present_dialog(d),
            OverlaySurface::Sheet(s) => self.present_sheet(s),
        }
    }

    /// Present a dialog on top of the stack, moving its entity out of the
    /// retained registry into the stack entry. Re-presenting an already-open
    /// dialog re-focuses it instead of duplicating it.
    pub fn present_dialog(&mut self, id: DialogKind) {
        if let Some(pos) = self
            .overlay_stack
            .iter()
            .position(|e| e.overlay == OverlaySurface::Dialog(id))
        {
            let entry = self.overlay_stack.remove(pos);
            self.overlay_stack.push(entry);
            return;
        }
        let view = self.dialogs.take(id);
        self.overlay_stack.push(StackEntry::dialog(id, view));
    }

    /// Present a sheet on top of the stack.
    pub fn present_sheet(&mut self, sheet: SheetKind) {
        self.overlay_stack.push(StackEntry::sheet(sheet));
    }

    /// Replace the top overlay (or push if empty).
    pub fn replace_top_overlay(&mut self, overlay: OverlaySurface) {
        if let Some(entry) = self.overlay_stack.pop() {
            self.retire(entry);
        }
        self.push_overlay(overlay);
    }

    /// Pop the top overlay, running its entity dismissal hook.
    pub fn pop_overlay(&mut self) -> Option<OverlaySurface> {
        let entry = self.overlay_stack.pop()?;
        let overlay = entry.overlay;
        self.retire(entry);
        Some(overlay)
    }

    /// Dismiss all overlays over the active scene, running every hook.
    pub fn dismiss_all_overlays(&mut self) {
        self.unwind_all();
    }

    /// Remove and return every sheet currently on the stack (top-to-bottom),
    /// so the caller can run the App-side teardown each sheet owns. Sheets are
    /// action prompts, not [`DialogView`] entities, so their `on_dismiss`
    /// equivalent lives on `App`.
    pub fn take_sheets(&mut self) -> Vec<SheetKind> {
        let mut sheets = Vec::new();
        let mut idx = self.overlay_stack.len();
        while idx > 0 {
            idx -= 1;
            if let OverlaySurface::Sheet(s) = self.overlay_stack[idx].overlay {
                sheets.push(s);
                self.overlay_stack.remove(idx);
            }
        }
        sheets
    }

    /// Remove any occurrences of a specific sheet from the overlay stack.
    pub fn dismiss_sheet_kind(&mut self, sheet: SheetKind) {
        let mut idx = self.overlay_stack.len();
        while idx > 0 {
            idx -= 1;
            if self.overlay_stack[idx].overlay == OverlaySurface::Sheet(sheet) {
                let entry = self.overlay_stack.remove(idx);
                self.retire(entry);
            }
        }
    }

    /// Check if a specific dialog is anywhere in the overlay stack.
    pub fn contains_dialog(&self, id: DialogKind) -> bool {
        self.overlay_stack
            .iter()
            .any(|e| e.overlay == OverlaySurface::Dialog(id))
    }

    /// Check if a specific sheet is anywhere in the overlay stack.
    pub fn contains_sheet(&self, sheet: SheetKind) -> bool {
        self.overlay_stack
            .iter()
            .any(|e| e.overlay == OverlaySurface::Sheet(sheet))
    }
}

/// A MRU-ordered registry of opened dialogs. Dialog *state* is owned by the
/// [`Dialogs`] entity registry; this store only tracks open order (first-open
/// detection) and drives explicit forgetting.
#[derive(Debug, Default)]
pub struct SurfaceStore {
    /// Most-recent-first open order.
    order: Vec<DialogKind>,
}

impl SurfaceStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Focus a dialog: moves it to front of MRU order.
    pub fn open(&mut self, id: DialogKind) {
        self.order.retain(|&v| v != id);
        self.order.insert(0, id);
    }

    /// Explicit close: forget MRU order.
    pub fn close(&mut self, id: DialogKind) {
        self.order.retain(|&v| v != id);
    }

    /// Forget all MRU entries.
    pub fn close_all(&mut self) {
        self.order.clear();
    }

    /// Whether a dialog has an active entry in the store.
    pub fn is_open(&self, id: impl Into<DialogKind>) -> bool {
        self.order.contains(&id.into())
    }

    /// MRU order of opened dialogs.
    pub fn order(&self) -> &[DialogKind] {
        &self.order
    }
}

#[cfg(test)]
mod tests;
