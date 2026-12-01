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
//!   the three structurally scoped overlay layers (`app_overlays`,
//!   `thread_overlays`, and `scene_overlays`), and the dialog entity registry.
//!
//! ## Domain scoping (ADR-0035, ADR-0288, ADR-0294)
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
//! ## Thread surfaces travel with their thread (ADR-0288 `[INV-SURFACE-12]`, ADR-0294 `[INV-SURFACE-13]`, `[INV-SURFACE-14]`)
//!
//! Overlays live in three structurally ordered layers (`scene_overlays <
//! active_thread_overlays < app_overlays`). `thread_overlays` is keyed by
//! thread id, so switching tabs is an O(1) lookup with zero entry movement or
//! splicing. Every tab transition invokes `SurfaceRouter::on_tab_changed`,
//! which unwinds `scene_overlays` and switches the retained dialog archive.
//! External effects a dialog holds only while visible (such as the queue
//! editor's outbox auto-pause and stale-while-revalidate refreshes) are
//! reconciled declaratively from the live surface layers on every sync tick.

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

/// Unified router managing the active root scene, the three structurally
/// ordered overlay layers (`scene < thread < app`, ADR-0294 `[INV-SURFACE-13]`),
/// and the retained registry of closed dialogs.
#[derive(Debug)]
pub struct SurfaceRouter {
    /// The active full-screen root workspace.
    scene: SceneKind,
    /// App-modal layer: client-wide dialogs and provider sheets. Always topmost
    /// and lives across every tab switch (`[INV-SURFACE-13]`).
    app_overlays: Vec<StackEntry>,
    /// Per-thread modal layer, keyed by thread id. Switching tabs is an O(1)
    /// active-key change with zero entry movement or splicing (`[INV-SURFACE-13]`).
    thread_overlays: std::collections::HashMap<String, Vec<StackEntry>>,
    /// Fallback thread modal layer when no tabs are mounted (bare test harnesses).
    detached_thread_overlays: Vec<StackEntry>,
    /// Scene-modal layer for the active scene (sits beneath thread overlays).
    scene_overlays: Vec<StackEntry>,
    /// Client-owned active tabs in this viewport (ADR-0039 [INV-TAB-01]).
    tabs: Vec<ClientTab>,
    /// Active tab index within `tabs`.
    active_tab: usize,
    /// MRU history of activated tabs (most recently active at the end).
    tab_mru_history: Vec<TabKind>,
    /// Retained state for every dialog that is not currently open.
    pub dialogs: Dialogs,
}

impl Default for SurfaceRouter {
    fn default() -> Self {
        Self {
            scene: SceneKind::Thread,
            app_overlays: Vec::new(),
            thread_overlays: Default::default(),
            detached_thread_overlays: Vec::new(),
            scene_overlays: Vec::new(),
            tabs: Vec::new(),
            active_tab: 0,
            tab_mru_history: Vec::new(),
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
        let mut router = Self::default();
        router.present_dialog(id);
        router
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
            app_overlays: Vec::new(),
            thread_overlays: Default::default(),
            detached_thread_overlays: Vec::new(),
            scene_overlays: Vec::new(),
            tabs,
            active_tab: 0,
            tab_mru_history,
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
                self.discard_thread_overlays(id);
            }
            if index == self.active_tab {
                self.sync_scene_to_active_tab();
                self.record_active_tab();
            }
            self.on_tab_changed(departing);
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
            self.on_tab_changed(departing);
            return pos;
        }

        self.tabs.push(tab);
        self.active_tab = self.tabs.len().saturating_sub(1);
        self.sync_scene_to_active_tab();
        self.record_active_tab();
        self.on_tab_changed(departing);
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
        // A closed tab takes its thread-scoped overlays with it: there is no
        // tab left for them to return to.
        if let Some(id) = closed.thread_id() {
            self.discard_thread_overlays(id);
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
        self.on_tab_changed(departing);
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
        // Thread overlays follow the tab: they are addressed by the identity
        // the tab now carries.
        if let Some(entries) = self.thread_overlays.remove(previous_id) {
            self.thread_overlays.insert(next_id.to_string(), entries);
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
            self.on_tab_changed(departing);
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
            self.on_tab_changed(departing);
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
            self.on_tab_changed(departing);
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

    /// Update the retained dialog archive and clean up departed overlays when
    /// the active tab changes (ADR-0294 `[INV-SURFACE-13]`).
    ///
    /// Thread overlays live directly in `thread_overlays[thread_id]`, so
    /// switching tabs is an O(1) active-key change with zero entry movement or
    /// splicing. `App` overlays stay in `app_overlays` above every tab; `Scene`
    /// overlays (which own their own buffers, `[INV-INPUT-01]`) unwind
    /// structurally whenever the tab changes.
    fn on_tab_changed(&mut self, departing: Option<String>) {
        let arriving = self.active_thread_id();
        if departing == arriving {
            return;
        }
        while let Some(entry) = self.scene_overlays.pop() {
            self.retire(entry);
        }
        if let Some(id) = departing
            && !self.tabs.iter().any(|t| t.thread_id() == Some(id.as_str()))
        {
            self.discard_thread_overlays(&id);
        }
        if let Some(thread_id) = arriving {
            self.dialogs.switch_session(&thread_id);
        }
    }

    /// Discard the thread overlays of `thread_id`, whose tab is gone.
    fn discard_thread_overlays(&mut self, thread_id: &str) {
        if let Some(entries) = self.thread_overlays.remove(thread_id) {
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

    /// The active thread's modal layer (or the detached fallback layer when no
    /// tabs are mounted).
    fn active_thread_overlays(&self) -> &[StackEntry] {
        if self.tabs.is_empty() {
            return &self.detached_thread_overlays;
        }
        match self.active_thread_id() {
            Some(id) => self
                .thread_overlays
                .get(&id)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
            None => &[],
        }
    }

    /// Mutable access to the active thread's modal layer, if a thread is active
    /// (or no tabs are mounted).
    fn active_thread_overlays_mut(&mut self) -> Option<&mut Vec<StackEntry>> {
        if self.tabs.is_empty() {
            return Some(&mut self.detached_thread_overlays);
        }
        self.active_thread_id()
            .map(|id| self.thread_overlays.entry(id).or_default())
    }

    /// The live overlay stack across all three structurally ordered layers,
    /// bottom to top: `scene_overlays < active_thread_overlays < app_overlays`
    /// (`[INV-SURFACE-13]`).
    pub fn live_overlays(&self) -> impl DoubleEndedIterator<Item = &StackEntry> {
        self.scene_overlays
            .iter()
            .chain(self.active_thread_overlays().iter())
            .chain(self.app_overlays.iter())
    }

    /// Thread dialogs currently visible in the active thread's layer, bottom to top.
    pub fn visible_thread_dialogs(&self) -> Vec<DialogKind> {
        self.active_thread_overlays()
            .iter()
            .filter_map(|e| e.overlay.dialog())
            .collect()
    }

    /// Whether `kind` is currently visible in the active thread's modal layer.
    pub fn is_thread_dialog_visible(&self, kind: DialogKind) -> bool {
        self.active_thread_overlays()
            .iter()
            .any(|e| e.overlay == OverlaySurface::Dialog(kind))
    }

    /// The dialogs resident in an *inactive* thread's modal layer, bottom to top.
    pub fn parked_dialogs(&self, thread_id: &str) -> Vec<DialogKind> {
        if self.active_thread_id().as_deref() == Some(thread_id) {
            return Vec::new();
        }
        self.thread_overlays
            .get(thread_id)
            .map(|entries| entries.iter().filter_map(|e| e.overlay.dialog()).collect())
            .unwrap_or_default()
    }

    /// The focused surface: top overlay if any, otherwise the active root scene.
    pub fn active_surface(&self) -> Surface {
        if let Some(top) = self.active_overlay() {
            Surface::Overlay(top)
        } else {
            Surface::Scene(self.scene)
        }
    }

    /// The full-screen root scene beneath any overlays.
    pub fn active_scene(&self) -> SceneKind {
        self.scene
    }

    /// The top overlay, if any.
    pub fn active_overlay(&self) -> Option<OverlaySurface> {
        self.live_overlays().next_back().map(|e| e.overlay)
    }

    /// The active dialog, if the top overlay is a dialog.
    pub fn active_dialog(&self) -> Option<DialogKind> {
        self.active_overlay().and_then(OverlaySurface::dialog)
    }

    /// The topmost dialog anywhere in the live layers (even under a sheet).
    pub fn top_dialog(&self) -> Option<DialogKind> {
        self.live_overlays().rev().find_map(|e| e.overlay.dialog())
    }

    /// If an overlay is active, return the overlay immediately underneath the top overlay, if any.
    pub fn underlying_overlay(&self) -> Option<OverlaySurface> {
        self.live_overlays().rev().nth(1).map(|e| e.overlay)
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
        self.live_overlays().next_back()?.view.as_deref()
    }

    /// The mutable entity of the active dialog, if any.
    pub fn active_view_mut(&mut self) -> Option<&mut dyn DialogView> {
        if !self.app_overlays.is_empty() {
            return self.app_overlays.last_mut()?.view.as_deref_mut();
        }
        if !self.active_thread_overlays().is_empty() {
            return self
                .active_thread_overlays_mut()?
                .last_mut()?
                .view
                .as_deref_mut();
        }
        self.scene_overlays.last_mut()?.view.as_deref_mut()
    }

    /// A typed reference to the entity for `T`, resolving it wherever it lives
    /// (an open stack entry, else the retained registry).
    pub fn view<T: DialogView + 'static>(&self) -> Option<&T> {
        let kind = T::kind_static();
        if let Some(entry) = self
            .live_overlays()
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
        if let Some(v) = self.view_by_kind_mut(kind) {
            return v.as_any_mut().downcast_mut::<T>();
        }
        None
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
            .live_overlays()
            .rev()
            .find(|e| e.overlay.dialog() == Some(kind))
        {
            return entry.view.as_deref();
        }
        Some(self.dialogs.view(kind))
    }

    /// A mutable trait-object reference to the entity for `kind`.
    pub fn view_by_kind_mut(&mut self, kind: DialogKind) -> Option<&mut dyn DialogView> {
        let target = OverlaySurface::Dialog(kind);
        match kind.scope() {
            DialogScope::App => {
                if let Some(pos) = self.app_overlays.iter().rposition(|e| e.overlay == target) {
                    return self.app_overlays[pos].view.as_deref_mut();
                }
            }
            DialogScope::Thread => {
                if let Some(pos) = self
                    .active_thread_overlays()
                    .iter()
                    .rposition(|e| e.overlay == target)
                {
                    return self.active_thread_overlays_mut()?[pos].view.as_deref_mut();
                }
            }
            DialogScope::Scene(_) => {
                if let Some(pos) = self
                    .scene_overlays
                    .iter()
                    .rposition(|e| e.overlay == target)
                {
                    return self.scene_overlays[pos].view.as_deref_mut();
                }
            }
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

    /// Take the top dialog's entity out of its layer entry so the caller can
    /// render/input it against a disjoint borrow. A **clone** placeholder is
    /// left for dialogs whose own query drives App-side reads during render, so
    /// those reads observe the same state; the clone is overwritten by
    /// `Self::put_active_view`.
    pub fn take_active_view(&mut self) -> Option<Box<dyn DialogView>> {
        let entry = if !self.app_overlays.is_empty() {
            self.app_overlays.last_mut()?
        } else if let Some(layer) = self.active_thread_overlays_mut()
            && !layer.is_empty()
        {
            layer.last_mut()?
        } else {
            self.scene_overlays.last_mut()?
        };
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
    /// entry in its own scoped layer, wherever that entry is now.
    pub fn put_active_view(&mut self, view: Box<dyn DialogView>) {
        let kind = OverlaySurface::Dialog(view.kind());
        let vacated = |e: &StackEntry| e.overlay == kind && e.view.is_none();
        match view.scope() {
            DialogScope::App => {
                if let Some(pos) = self.app_overlays.iter().rposition(vacated) {
                    self.app_overlays[pos].view = Some(view);
                    return;
                }
                if let Some(pos) = self.app_overlays.iter().rposition(|e| e.overlay == kind) {
                    self.app_overlays[pos].view = Some(view);
                    return;
                }
            }
            DialogScope::Thread => {
                if let Some(entry) = self
                    .thread_overlays
                    .values_mut()
                    .flatten()
                    .chain(self.detached_thread_overlays.iter_mut())
                    .find(|e| vacated(e))
                {
                    entry.view = Some(view);
                    return;
                }
                if let Some(layer) = self.active_thread_overlays_mut()
                    && let Some(pos) = layer.iter().rposition(|e| e.overlay == kind)
                {
                    layer[pos].view = Some(view);
                    return;
                }
            }
            DialogScope::Scene(_) => {
                if let Some(pos) = self.scene_overlays.iter().rposition(vacated) {
                    self.scene_overlays[pos].view = Some(view);
                    return;
                }
                if let Some(pos) = self.scene_overlays.iter().rposition(|e| e.overlay == kind) {
                    self.scene_overlays[pos].view = Some(view);
                    return;
                }
            }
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

    /// Resolve all live overlay layers, running every dialog entity's
    /// `on_dismiss` hook in reverse LIFO order (`[INV-SURFACE-04]`).
    fn unwind_all(&mut self) {
        while let Some(entry) = self.app_overlays.pop() {
            self.retire(entry);
        }
        let thread_entries: Vec<StackEntry> = self
            .active_thread_overlays_mut()
            .map(std::mem::take)
            .unwrap_or_default();
        for entry in thread_entries.into_iter().rev() {
            self.retire(entry);
        }
        while let Some(entry) = self.scene_overlays.pop() {
            self.retire(entry);
        }
    }

    /// The dialogs bound to `scene`, top to bottom.
    pub fn scene_dialogs(&self, scene: SceneKind) -> Vec<DialogKind> {
        self.scene_overlays
            .iter()
            .rev()
            .filter(|e| e.scope() == DialogScope::Scene(scene))
            .filter_map(|e| e.overlay.dialog())
            .collect()
    }

    /// Remove `kind` from its scoped layer wherever it sits, running its
    /// dismissal hook (`[INV-SURFACE-04]`).
    pub fn dismiss_dialog(&mut self, kind: DialogKind) {
        let target = OverlaySurface::Dialog(kind);
        let entry = match kind.scope() {
            DialogScope::App => self
                .app_overlays
                .iter()
                .rposition(|e| e.overlay == target)
                .map(|pos| self.app_overlays.remove(pos)),
            DialogScope::Thread => self.active_thread_overlays_mut().and_then(|layer| {
                layer
                    .iter()
                    .rposition(|e| e.overlay == target)
                    .map(|pos| layer.remove(pos))
            }),
            DialogScope::Scene(_) => self
                .scene_overlays
                .iter()
                .rposition(|e| e.overlay == target)
                .map(|pos| self.scene_overlays.remove(pos)),
        };
        if let Some(entry) = entry {
            self.retire(entry);
        }
    }

    /// Unwind every dialog owned by `leaving_scene` in reverse LIFO order,
    /// preserving overlays of other domains (`[INV-SURFACE-04]`).
    pub fn unwind_scene(&mut self, leaving_scene: SceneKind) {
        let mut idx = self.scene_overlays.len();
        while idx > 0 {
            idx -= 1;
            if self.scene_overlays[idx].scope() == DialogScope::Scene(leaving_scene) {
                let entry = self.scene_overlays.remove(idx);
                self.retire(entry);
            }
        }
    }

    /// Remove every overlay whose dialog is no longer available in the current
    /// environment (`[INV-SURFACE-03]`), running dismissal hooks.
    pub fn retain_available(&mut self, scene: SceneKind, has_session: bool) {
        let mut retired = Vec::new();
        let mut drain_unavailable = |layer: &mut Vec<StackEntry>| {
            let mut idx = layer.len();
            while idx > 0 {
                idx -= 1;
                let unavailable = matches!(
                    layer[idx].overlay,
                    OverlaySurface::Dialog(d) if !d.is_available(scene, has_session)
                );
                if unavailable {
                    retired.push(layer.remove(idx));
                }
            }
        };
        drain_unavailable(&mut self.app_overlays);
        if let Some(layer) = self.active_thread_overlays_mut() {
            drain_unavailable(layer);
        }
        drain_unavailable(&mut self.scene_overlays);
        for entry in retired {
            self.retire(entry);
        }
    }

    /// Unwind every live thread dialog in reverse LIFO order, for a thread in
    /// view whose identity changed underneath its tab (`[INV-SURFACE-05]`):
    /// the projections they show describe a thread that is no longer there.
    pub fn unwind_thread(&mut self) {
        let entries: Vec<StackEntry> = self
            .active_thread_overlays_mut()
            .map(std::mem::take)
            .unwrap_or_default();
        for entry in entries.into_iter().rev() {
            self.retire(entry);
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
            // resets transient sheets, while dialogs of other domains stay.
            self.app_overlays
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
        self.app_overlays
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

    /// Push an overlay onto its scoped layer (`[INV-SURFACE-13]`).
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

    /// Present a dialog on top of its scoped layer, moving its entity out of
    /// the retained registry into the layer entry. Re-presenting an already-open
    /// dialog re-focuses it within its layer instead of duplicating it.
    pub fn present_dialog(&mut self, id: DialogKind) {
        let target = OverlaySurface::Dialog(id);
        match id.scope() {
            DialogScope::App => {
                if let Some(pos) = self.app_overlays.iter().position(|e| e.overlay == target) {
                    let entry = self.app_overlays.remove(pos);
                    self.app_overlays.push(entry);
                    return;
                }
                let view = self.dialogs.take(id);
                self.app_overlays.push(StackEntry::dialog(id, view));
            }
            DialogScope::Thread => {
                let already = self
                    .active_thread_overlays()
                    .iter()
                    .position(|e| e.overlay == target);
                if let Some(pos) = already {
                    if let Some(layer) = self.active_thread_overlays_mut() {
                        let entry = layer.remove(pos);
                        layer.push(entry);
                    }
                    return;
                }
                if self.tabs.is_empty() || self.active_thread_id().is_some() {
                    let view = self.dialogs.take(id);
                    if let Some(layer) = self.active_thread_overlays_mut() {
                        layer.push(StackEntry::dialog(id, view));
                    }
                }
            }
            DialogScope::Scene(_) => {
                if let Some(pos) = self.scene_overlays.iter().position(|e| e.overlay == target) {
                    let entry = self.scene_overlays.remove(pos);
                    self.scene_overlays.push(entry);
                    return;
                }
                let view = self.dialogs.take(id);
                self.scene_overlays.push(StackEntry::dialog(id, view));
            }
        }
    }

    /// Present a sheet on top of the app overlay layer.
    pub fn present_sheet(&mut self, sheet: SheetKind) {
        self.app_overlays.push(StackEntry::sheet(sheet));
    }

    /// Replace the top overlay (or push if empty).
    pub fn replace_top_overlay(&mut self, overlay: OverlaySurface) {
        self.pop_overlay();
        self.push_overlay(overlay);
    }

    /// Pop the topmost live overlay across the three layers (`app > thread > scene`),
    /// running its entity dismissal hook.
    pub fn pop_overlay(&mut self) -> Option<OverlaySurface> {
        let entry = if let Some(entry) = self.app_overlays.pop() {
            entry
        } else if let Some(entry) = self.active_thread_overlays_mut().and_then(Vec::pop) {
            entry
        } else {
            self.scene_overlays.pop()?
        };
        let overlay = entry.overlay;
        self.retire(entry);
        Some(overlay)
    }

    /// Dismiss all overlays over the active scene, running every hook.
    pub fn dismiss_all_overlays(&mut self) {
        self.unwind_all();
    }

    /// Remove and return every sheet currently on the app layer (top-to-bottom),
    /// so the caller can run the App-side teardown each sheet owns. Sheets are
    /// action prompts, not [`DialogView`] entities, so their `on_dismiss`
    /// equivalent lives on `App`.
    pub fn take_sheets(&mut self) -> Vec<SheetKind> {
        let mut sheets = Vec::new();
        let mut idx = self.app_overlays.len();
        while idx > 0 {
            idx -= 1;
            if let OverlaySurface::Sheet(s) = self.app_overlays[idx].overlay {
                sheets.push(s);
                self.app_overlays.remove(idx);
            }
        }
        sheets
    }

    /// Remove any occurrences of a specific sheet from the app overlay layer.
    pub fn dismiss_sheet_kind(&mut self, sheet: SheetKind) {
        let mut idx = self.app_overlays.len();
        while idx > 0 {
            idx -= 1;
            if self.app_overlays[idx].overlay == OverlaySurface::Sheet(sheet) {
                let entry = self.app_overlays.remove(idx);
                self.retire(entry);
            }
        }
    }

    /// Check if a specific dialog is anywhere in the live overlay layers.
    pub fn contains_dialog(&self, id: DialogKind) -> bool {
        self.live_overlays()
            .any(|e| e.overlay == OverlaySurface::Dialog(id))
    }

    /// Check if a specific sheet is anywhere in the live overlay layers.
    pub fn contains_sheet(&self, sheet: SheetKind) -> bool {
        self.app_overlays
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
