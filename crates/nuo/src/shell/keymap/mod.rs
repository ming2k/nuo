//! Authoritative Action & Command Registry — Single Source of Truth (SSOT).
//!
//! Every global and session command, with its shortcut, availability and
//! footer hint, is declared here as a [`CommandSpec`]. Slash spellings are a
//! separate discovery projection (`crate::shell::slash_catalog`, ADR-0292);
//! the registry does not author them. Verbs that belong to one
//! scene or dialog are declared beside their resolvers' contract in
//! `palette::verbs`, as the exact `InputAction` their key produces.
//!
//! ## Core Architectural Principles
//!
//! 1. **Peer focus planes, no modality**: the composer and the transcript are
//!    coequal surfaces of a chat scene (ADR-0145). Printable input belongs to
//!    whichever plane owns the keyboard; it never falls through to a hidden
//!    draft.
//! 2. **Single input owner**: exactly one region/dialog/plane owns focus at any
//!    moment.
//! 3. **Visible, predictable, recoverable focus**: overlays trap focus, closing
//!    restores source, and crossing between peer planes is one symmetric chord.
//! 4. **Single semantic origin**: one action has one semantic source.
//! 5. **Unified derivation**: shortcuts, Footer, and Command Palette are derived from this registry.
//! 6. **Discovery over memorization**: rare actions are found via the contextual
//!    command palette (`Ctrl-Shift-p`, RFC-0005), which also lists each scene's
//!    and dialog's own verbs from `palette::verbs`.
//! 7. **No modal penetration**: overlays strictly isolate input from background views.
//! 8. **Zero silent typing**: a printable key on the transcript plane is inert,
//!    never absorbed into a draft the user is not looking at.
//! 9. **Terminal independence**: core workflows work without Kitty enhanced keyboard protocol.
//! 10. **Zero legacy baggage**: breaking clean from leader chords and modal keymaps.
use std::collections::{HashMap, HashSet};

use graticule::event::KeyEvent;

use crate::shell::surfaces::{DialogKind, SceneKind};

// Canonical key vocabulary and display formatting

/// Repeated legend tokens — glyph strings that stand for an affordance.
/// Glyph vocabulary for chords. The constants live in the pure substrate so a
/// footer's key token needs no driver; re-exported here because every overlay
/// already imports this module for its hint types.
pub use nuo_ui_primitives::keyvocab;

/// The pure chord model — `Key`, `KeyCode`, `KeyModifiers` and their display
/// tokens — lives in the substrate so bindings carry no terminal-driver
/// dependency ([INV-ARCH-UI-ZERO-IO]).
pub use nuo_ui_primitives::chord::{Key, KeyCode, KeyModifiers, chord_token, display_token};

/// Fold a terminal driver key event into the pure [`Key`].
///
/// The driver type never leaves this boundary: modifiers are normalized here so
/// that a bare uppercase character is a plain key, and a Ctrl chord is
/// lowercased regardless of the terminal's case reporting.
pub fn key_from_event(event: KeyEvent) -> Key {
    let mut code = match event.code {
        graticule::event::KeyCode::Char(c) => KeyCode::Char(c),
        graticule::event::KeyCode::Enter => KeyCode::Enter,
        graticule::event::KeyCode::Esc => KeyCode::Esc,
        graticule::event::KeyCode::Tab => KeyCode::Tab,
        graticule::event::KeyCode::BackTab => KeyCode::BackTab,
        graticule::event::KeyCode::Backspace => KeyCode::Backspace,
        graticule::event::KeyCode::Delete => KeyCode::Delete,
        graticule::event::KeyCode::Up => KeyCode::Up,
        graticule::event::KeyCode::Down => KeyCode::Down,
        graticule::event::KeyCode::Left => KeyCode::Left,
        graticule::event::KeyCode::Right => KeyCode::Right,
        graticule::event::KeyCode::Home => KeyCode::Home,
        graticule::event::KeyCode::End => KeyCode::End,
        graticule::event::KeyCode::PageUp => KeyCode::PageUp,
        graticule::event::KeyCode::PageDown => KeyCode::PageDown,
        graticule::event::KeyCode::F(n) => KeyCode::F(n),
        _ => KeyCode::Other,
    };
    let mut modifiers = KeyModifiers::NONE;
    for (flag, ours) in [
        (graticule::event::KeyModifiers::SHIFT, KeyModifiers::SHIFT),
        (
            graticule::event::KeyModifiers::CONTROL,
            KeyModifiers::CONTROL,
        ),
        (graticule::event::KeyModifiers::ALT, KeyModifiers::ALT),
        (graticule::event::KeyModifiers::SUPER, KeyModifiers::SUPER),
    ] {
        if event.modifiers.contains(flag) {
            modifiers.insert(ours);
        }
    }
    // `BackTab` *is* Shift+Tab. Terminals report it two ways — the dedicated
    // CSI Z sequence (which may arrive with or without a SHIFT modifier flag,
    // depending on the emulator and on whether the enhanced-keyboard protocol
    // is active) or as Tab-with-Shift. The pure model has one shape for it, so
    // the shift bit is normalized here rather than re-derived at every
    // comparison site; without this a `Shift-Tab` binding silently misses on
    // terminals that omit the flag.
    if code == KeyCode::BackTab {
        modifiers.insert(KeyModifiers::SHIFT);
    }
    if let KeyCode::Char(c) = code {
        if c.is_ascii_uppercase()
            && !modifiers.contains(KeyModifiers::CONTROL)
            && !modifiers.contains(KeyModifiers::ALT)
        {
            modifiers.remove(KeyModifiers::SHIFT);
        } else if modifiers.contains(KeyModifiers::CONTROL) {
            code = KeyCode::Char(c.to_ascii_lowercase());
        }
    }
    Key { modifiers, code }
}

// Command Registry SSOT Specification Types

/// Exhaustive identifier for every executable command in the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandId {
    // Global (Hard-Bound Shortcuts)
    CommandPalette,
    CancelOrBack,
    /// Cross the chat scene's peer focus planes (`Shift-Tab`, ADR-0145).
    ToggleFocusPlane,
    InterruptTask,
    Quit,
    KillThread,
    CloseTab,
    /// Create a fresh **thread** and mount it in a new tab.
    ///
    /// The verb names the entity, not the container: `Alt-w` closes a tab
    /// (detach), `Alt-t` creates a thread (ADR-0292).
    NewThread,
    /// Jump to a tab by ordinal (`Alt-1..9`), a declared range binding.
    SwitchTab,
    /// Step back through the active tab's scene history (`Alt-[`).
    TabHistoryBack,
    /// Step forward through the active tab's scene history (`Alt-]`).
    TabHistoryForward,
    CopySelection,
    CopyRecentDiagnostics,
    /// Open the notice log viewer: every disclosure this client surfaced,
    /// retained after its bubble faded.
    OpenNotices,
    /// Open the sovereign Help & Keybindings modal dialog (F1 / Alt-h, ADR-0131).
    OpenHelp,
    /// Open or focus the sovereign Help reference tab (ADR-0293).
    OpenHelpReference,

    // Session & Composer
    SendPrompt,
    QueueFollowUp,
    SteerImmediate,
    ToggleSendMode,
    HistorySearch,

    // Surface Navigation
    NavigateThread,
    NavigateDashboard,
    NavigateSettings,
    OpenQueue,
    OpenThreadStats,
    OpenSessionTrace,
    /// Open the measured context-plan inspector (`/context`, ADR-0220).
    OpenContextPlan,
    OpenModels,
    OpenConnections,
    OpenActiveConnectionDetail,
    OpenPortShare,
    OpenTools,
    OpenMcp,
    OpenSkills,
    OpenPermissions,
    OpenUsage,
    OpenQuotas,
    OpenTree,
    ForkThread,
    OpenSessions,

    // Management & Actions
    ToggleQueueBlock,
    ClearQueue,
    PermissionsClearAll,
    /// Open the workspace trust manager (ADR-0290).
    WorkspaceTrust,
    ProviderAddConnection,
    RedrawScreen,
}

/// Scope context where a command is applicable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    Global,
    Session,
    Composer,
}

/// Category of the command for palette grouping and reference presentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandCategory {
    Global,
    Navigate,
    Session,
    Actions,
    Settings,
}

impl CommandCategory {
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Global => "Global",
            Self::Navigate => "Navigate",
            Self::Session => "Session",
            Self::Actions => "Actions",
            Self::Settings => "Settings",
        }
    }
}

/// Danger classification for critical/destructive actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DangerLevel {
    Safe,
    Cautious,
    Dangerous,
}

/// Progressive disclosure priority level (L0 to L3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DisclosurePriority {
    /// L0: Maximum of 3 primary actions rendered in the active footer.
    L0Footer,
    /// L1: Local action displayed in a focused region bar.
    L1FocusRegion,
    /// L2: Offered by the command palette (`Ctrl-Shift-p`).
    L2Palette,
    /// L3: Full contextual reference retained for exhaustive command coverage.
    L3Reference,
}

/// Dynamic availability status for a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Available,
    Unavailable(&'static str),
}

/// Snapshot of application state passed to availability predicates.
///
/// Every field here must be **read** by an availability predicate below —
/// this is deliberately a narrow projection, not a mirror of `App`. Layering
/// questions (which scene, which overlay) are answered by
/// `App::current_scene()` / `App::surfaces` / `App::caret_owner()` at the
/// point of use, so they are not duplicated here.
#[derive(Debug, Clone, Copy, Default)]
pub struct AppContext {
    pub has_overlay: bool,
    pub active_dialog: Option<DialogKind>,
    pub is_responding: bool,
    pub has_selection: bool,
    /// Whether a transcript entry currently holds keyboard focus. Copy and
    /// diagnostic-copy act on the focused entry, so both must be able to say
    /// why they are unavailable instead of silently doing nothing.
    pub has_focused_entry: bool,
    /// Whether the notice log holds anything at all (`app::receipts`). The
    /// viewer and the copy verb both need a non-empty log to act on.
    pub has_notices: bool,
    pub has_running_task: bool,
    pub queue_count: usize,
    /// Whether an ambient session exists (ADR-0035 precondition gating).
    pub has_session: bool,
    /// The active root scene (ADR-0035 precondition gating).
    pub scene: SceneKind,
    /// A sheet, the trust review, or a dialog other than Palette/Help is in
    /// front. Opening the Help reference tab would dismiss it, so the entry
    /// must be unavailable (ADR-0293).
    pub has_pending_interaction: bool,
}

/// One declared chord family for a command.
///
/// A command may be bound to an exact chord (`Alt-w`) or to a contiguous
/// ordinal range (`Alt-1..9`). The range is deliberately narrow: it exists for
/// the tab ordinal family, not as a general key-pattern language. One range is
/// one command, one Help row, and one canonical token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    /// One chord, one command.
    Exact(Key),
    /// One command, a contiguous ordinal range (`Alt-1..9`).
    OrdinalRange { first: Key, last: Key },
}

impl Binding {
    /// The key that represents this binding when one concrete chord is needed
    /// (palette projection, config remap target). A range yields its first key;
    /// display code must use [`Binding::display`] instead.
    pub const fn first_key(self) -> Key {
        match self {
            Self::Exact(key) => key,
            Self::OrdinalRange { first, .. } => first,
        }
    }

    /// Whether `key` fires this binding.
    pub fn contains(self, key: Key) -> bool {
        match self {
            Self::Exact(bound) => bound == key,
            Self::OrdinalRange { first, last } => {
                if key.modifiers != first.modifiers || key.modifiers != last.modifiers {
                    return false;
                }
                match (first.code, last.code, key.code) {
                    (KeyCode::Char(start), KeyCode::Char(end), KeyCode::Char(pressed)) => {
                        start <= pressed && pressed <= end
                    }
                    _ => false,
                }
            }
        }
    }

    /// Every concrete chord this binding covers, in order. Used by the
    /// completeness gates; display code uses [`Binding::display`].
    pub fn keys(self) -> Vec<Key> {
        match self {
            Self::Exact(key) => vec![key],
            Self::OrdinalRange { first, last } => match (first.code, last.code) {
                (KeyCode::Char(start), KeyCode::Char(end)) => (start..=end)
                    .map(|c| Key {
                        modifiers: first.modifiers,
                        code: KeyCode::Char(c),
                    })
                    .collect(),
                _ => vec![first],
            },
        }
    }

    /// The canonical token a surface paints: `Alt-w`, or `Alt-1..9`.
    ///
    /// `None` when the chord has no legend (`?`); a surface must not invent a
    /// plausible keycap for a chord the key vocabulary cannot name
    /// (`[INV-AFFORDANCE-08]`).
    pub fn display(self) -> Option<String> {
        match self {
            Self::Exact(key) => {
                let shown = key.display();
                (shown != "?").then(|| shown.to_string())
            }
            Self::OrdinalRange { first, last } => {
                let start = first.display();
                let end = last.display();
                if start == "?" || end == "?" {
                    return None;
                }
                if let (KeyCode::Char(start_ch), KeyCode::Char(end_ch)) = (first.code, last.code)
                    && let Some(prefix) = start.strip_suffix(start_ch)
                {
                    return Some(format!("{prefix}{start_ch}..{end_ch}"));
                }
                Some(format!("{start}..{end}"))
            }
        }
    }
}

/// The surface a command opens, when it opens one.
///
/// A destination owns its name; a command with a target projects
/// [`SurfaceTarget::label`] instead of authoring a second string (ADR-0292).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceTarget {
    Scene(SceneKind),
    Dialog(DialogKind),
}

impl SurfaceTarget {
    /// The destination's canonical label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Scene(scene) => scene.label(),
            Self::Dialog(dialog) => dialog.label(),
        }
    }
}

/// Authoritative declaration of a single application command.
#[derive(Debug, Clone, Copy)]
pub struct CommandSpec {
    pub id: CommandId,
    pub label: &'static str,
    pub hint: &'static str,
    pub category: CommandCategory,
    pub scope: Scope,
    pub bindings: &'static [Binding],
    /// The surface this command opens, when it opens one. When `Some`, the
    /// displayed label is `target.label()`; `label` stays as the command-owned
    /// fallback and is checked equal by the label gate.
    pub target: Option<SurfaceTarget>,
    pub availability: fn(&AppContext) -> Availability,
    pub disclosure: DisclosurePriority,
    pub danger: DangerLevel,
    pub description: &'static str,
}

impl CommandSpec {
    /// The label a surface paints: the destination's own name when this
    /// command opens one, else the command-owned label.
    pub fn title(&self) -> &'static str {
        self.target.map(SurfaceTarget::label).unwrap_or(self.label)
    }
}

// Availability Predicates

fn avail_always(_: &AppContext) -> Availability {
    Availability::Available
}

/// A session-scoped dialog is available only when an ambient session exists
/// (`[INV-SURFACE-03]`).
fn avail_session(ctx: &AppContext) -> Availability {
    if ctx.has_session {
        Availability::Available
    } else {
        Availability::Unavailable("no active session")
    }
}

/// A scene-scoped dialog (the thread-bound HistorySearch) additionally
/// requires the thread scene (`[INV-SURFACE-03]`).
fn avail_thread(ctx: &AppContext) -> Availability {
    if !ctx.has_session {
        Availability::Unavailable("no active session")
    } else if ctx.scene != SceneKind::Thread {
        Availability::Unavailable("only in the thread scene")
    } else {
        Availability::Available
    }
}

fn avail_running(ctx: &AppContext) -> Availability {
    if ctx.is_responding || ctx.has_running_task {
        Availability::Available
    } else {
        Availability::Unavailable("only while running")
    }
}

fn avail_idle_composer(ctx: &AppContext) -> Availability {
    if ctx.has_overlay {
        Availability::Unavailable("overlay active")
    } else if ctx.is_responding {
        Availability::Unavailable("currently running")
    } else {
        Availability::Available
    }
}

/// Copy verbs act on whatever the keyboard is on: an active selection or a
/// focused entry. Unavailable only when it is neither, and the reason names
/// both ways to aim.
fn avail_copyable(ctx: &AppContext) -> Availability {
    if ctx.has_selection || ctx.has_focused_entry {
        Availability::Available
    } else {
        Availability::Unavailable("nothing selected or focused")
    }
}

/// Recent-fault copy needs at least one retained receipt: with none, the
/// command has nothing to hand over and says so rather than copying an empty
/// block.
fn avail_has_notices(ctx: &AppContext) -> Availability {
    if ctx.has_notices {
        Availability::Available
    } else {
        Availability::Unavailable("no notices retained yet")
    }
}

/// The complete Help reference may only open when doing so cannot discard a
/// pending sheet, trust decision, or dialog (ADR-0293).
fn avail_help_reference(ctx: &AppContext) -> Availability {
    if ctx.has_pending_interaction {
        Availability::Unavailable("finish or dismiss the pending prompt first")
    } else {
        Availability::Available
    }
}

fn avail_queue_nonempty(ctx: &AppContext) -> Availability {
    if ctx.queue_count > 0 {
        Availability::Available
    } else {
        Availability::Unavailable("queue is empty")
    }
}

// Static Command Registry Master Table

mod commands;
#[cfg(test)]
mod tests;

pub use self::commands::COMMAND_REGISTRY;

/// Complete set of registered command specs.
pub fn all_commands() -> &'static [CommandSpec] {
    COMMAND_REGISTRY
}

/// Look up a command by its unique identifier.
pub fn find_command(id: CommandId) -> Option<&'static CommandSpec> {
    COMMAND_REGISTRY.iter().find(|cmd| cmd.id == id)
}

/// Which side of a hint row a chord is advertised on: navigation (left) or the
/// primary action (right).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HintSide {
    Nav,
    Action,
}

/// A chord a surface advertises in a run state, with the label a hint row
/// shows. The discovery side of a keybinding scheme: a hint renders
/// exactly the chords a scheme's `live_*_hints` returns, and the tests pin
/// them to the resolver so a hint can never advertise a dead shortcut.
#[derive(Debug, Clone, Copy)]
pub struct LiveHint {
    pub key: Key,
    pub label: &'static str,
    pub side: HintSide,
    pub glyph: Option<&'static str>,
}

impl LiveHint {
    pub const fn nav(key: Key, label: &'static str) -> Self {
        Self {
            key,
            label,
            side: HintSide::Nav,
            glyph: None,
        }
    }

    pub const fn nav_glyph(key: Key, glyph: &'static str, label: &'static str) -> Self {
        Self {
            key,
            label,
            side: HintSide::Nav,
            glyph: Some(glyph),
        }
    }

    pub const fn action(key: Key, label: &'static str) -> Self {
        Self {
            key,
            label,
            side: HintSide::Action,
            glyph: None,
        }
    }

    #[allow(dead_code)]
    pub const fn action_glyph(key: Key, glyph: &'static str, label: &'static str) -> Self {
        Self {
            key,
            label,
            side: HintSide::Action,
            glyph: Some(glyph),
        }
    }

    pub fn display_key(&self) -> &'static str {
        if let Some(glyph) = self.glyph {
            glyph
        } else {
            self.key.display()
        }
    }
}

/// The canonical binding a user may remap via the `[keybindings]` config.
///
/// This is a projection of the registry, not a second table: a command's first
/// declared binding is its canonical family. A range command keeps its range,
/// and the config parser refuses a single-chord replacement for it.
fn canonical_binding(cmd: CommandId) -> Option<Binding> {
    find_command(cmd).and_then(|spec| spec.bindings.first().copied())
}

/// The canonical resolution table, derived from the registry. Only
/// `Scope::Global` commands participate: `Enter`, `Tab`, and `Ctrl-r` belong to
/// the composer/session surfaces and must never resolve as global chords.
///
/// This replaces the old hand-written if-chain and, with it, the shadow
/// `hard_bound_global_action` table in `input::router` ([INV-KEY-03]).
fn canonical_global_key(key: Key) -> Option<CommandId> {
    COMMAND_REGISTRY
        .iter()
        .filter(|spec| spec.scope == Scope::Global)
        .find(|spec| spec.bindings.iter().any(|binding| binding.contains(key)))
        .map(|spec| spec.id)
}

/// Map a config table key (snake_case command name) to its [`CommandId`].
pub fn command_id_from_name(name: &str) -> Option<CommandId> {
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "command_palette" | "command-palette" | "palette" => CommandId::CommandPalette,
        "focus" | "switch_focus" | "switch-focus" | "toggle_focus_plane" | "toggle-focus-plane" => {
            CommandId::ToggleFocusPlane
        }
        "interrupt" | "interrupt_task" | "interrupt-task" => CommandId::InterruptTask,
        "quit" | "quit_nuo" | "quit-nuo" => CommandId::Quit,
        // The picker answers to the noun it picks (`threads`), and to its registry id, so a
        // remap can target it by either name.
        "open_sessions" | "open-sessions" | "threads" => CommandId::OpenSessions,
        "workspace_trust" | "workspace-trust" | "trust" => CommandId::WorkspaceTrust,
        "close_tab" | "close-tab" | "close" => CommandId::CloseTab,
        // The verb names the created entity. `new_tab` and `new-tab` are
        // deliberately absent: the config parser must fail closed and name
        // `new_thread`, not silently preserve the wrong noun (ADR-0292).
        "new_thread" | "new-thread" | "new" => CommandId::NewThread,
        "switch_tab" | "switch-tab" | "select_tab" | "select-tab" => CommandId::SwitchTab,
        "tab_history_back" | "tab-history-back" | "previous_scene" | "previous-scene" => {
            CommandId::TabHistoryBack
        }
        "tab_history_forward" | "tab-history-forward" | "next_scene" | "next-scene" => {
            CommandId::TabHistoryForward
        }
        "dashboard" | "navigate_dashboard" => CommandId::NavigateDashboard,
        "settings" | "config" | "navigate_settings" => CommandId::NavigateSettings,
        "kill" | "kill_thread" | "kill-thread" | "kill_conversation" | "kill-conversation" => {
            CommandId::KillThread
        }
        "copy" | "copy_selection" | "copy-selection" => CommandId::CopySelection,
        "notices" | "open_notices" | "open-notices" => CommandId::OpenNotices,
        "stats" | "thread_stats" | "thread-stats" | "open_thread_stats" | "open-thread-stats" => {
            CommandId::OpenThreadStats
        }
        "trace" | "session_trace" | "session-trace" | "open_session_trace"
        | "open-session-trace" | "telemetry" | "open_telemetry" | "open-telemetry" => {
            CommandId::OpenSessionTrace
        }
        "context" | "context_plan" | "context-plan" | "open_context_plan" | "open-context-plan"
        | "prompt" | "instructions" => CommandId::OpenContextPlan,
        "connection"
        | "connection_detail"
        | "active_connection_detail"
        | "active-connection-detail" => CommandId::OpenActiveConnectionDetail,
        "port" | "port_share" | "port-share" | "open_port_share" | "open-port-share" | "share" => {
            CommandId::OpenPortShare
        }
        _ => return None,
    })
}

/// Parse a `[keybindings]` chord spec like `"ctrl-shift-p"`, `"ctrl+p"`, `"f1"`, or
/// `"alt-enter"` into the exact [`Key`] the input layer produces for that
/// keystroke (normalized through [`key_from_event`]), so a config chord and a
/// pressed key compare equal.
pub fn parse_key(spec: &str) -> Option<Key> {
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut cmd = false;
    let mut code = None;

    let parts: Vec<&str> = spec.split(['+', '-']).collect();
    for part in parts {
        let p = part.trim().to_ascii_lowercase();
        if p.is_empty() {
            continue;
        }
        match p.as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            "super" | "cmd" | "meta" | "command" => cmd = true,
            "esc" | "escape" => code = Some(KeyCode::Esc),
            "enter" | "return" => code = Some(KeyCode::Enter),
            "tab" => code = Some(KeyCode::Tab),
            "space" => code = Some(KeyCode::Char(' ')),
            "backspace" => code = Some(KeyCode::Backspace),
            "delete" | "del" => code = Some(KeyCode::Delete),
            "home" => code = Some(KeyCode::Home),
            "end" => code = Some(KeyCode::End),
            "pageup" | "pgup" => code = Some(KeyCode::PageUp),
            "pagedown" | "pgdn" => code = Some(KeyCode::PageDown),
            "up" => code = Some(KeyCode::Up),
            "down" => code = Some(KeyCode::Down),
            "left" => code = Some(KeyCode::Left),
            "right" => code = Some(KeyCode::Right),
            _ => {
                if let Some(n) = p.strip_prefix('f').and_then(|s| s.parse::<u8>().ok())
                    && (1..=12).contains(&n)
                {
                    code = Some(KeyCode::F(n));
                } else if let Some(ch) = p.chars().next()
                    && p.chars().count() == 1
                {
                    code = Some(KeyCode::Char(ch));
                } else {
                    return None;
                }
            }
        }
    }

    let mut modifiers = KeyModifiers::NONE;
    if ctrl {
        modifiers |= KeyModifiers::CONTROL;
    }
    if alt {
        modifiers |= KeyModifiers::ALT;
    }
    if shift {
        modifiers |= KeyModifiers::SHIFT;
    }
    if cmd {
        modifiers |= KeyModifiers::SUPER;
    }
    // Graticule reports Shift+Tab as the dedicated BackTab code, not
    // Tab-with-Shift; mirror that so comparisons with real keystrokes hold.
    let code = if code == Some(KeyCode::Tab) && shift {
        Some(KeyCode::BackTab)
    } else {
        code
    };
    Some(Key {
        modifiers,
        code: code?,
    })
}

/// User remaps of the global chords (`[keybindings]` config).
///
/// A remapped command's canonical chord becomes inactive; the assigned chord
/// triggers the command. Resolution is override-first, then canonical
/// (minus the remapped commands), so the two never double-fire.
#[derive(Debug, Clone, Default)]
pub struct GlobalOverrides {
    assigned: HashMap<Key, CommandId>,
    remapped: HashSet<CommandId>,
    /// Configuration diagnostics collected while building the table. The app
    /// surfaces these as a startup notice instead of silently dropping a
    /// binding (ADR-0292).
    warnings: Vec<String>,
}

impl GlobalOverrides {
    /// Build from a `[keybindings]` table (`command-id → chord spec`).
    /// Unknown command ids and unparseable chords are skipped; `Esc`/Back and
    /// `Shift-Tab`/SwitchFocus are deliberately not remappable (the universal escape
    /// hatch, and the remove half of the `Tab` grammar pair). A range command
    /// (`SwitchTab`) is not remappable to a single chord: a single chord cannot
    /// express nine destinations, so the attempt is refused and logged rather
    /// than silently collapsing the range.
    pub fn from_config(map: &HashMap<String, String>) -> Self {
        let mut o = Self::default();
        for (id, spec) in map {
            let Some(cmd) = command_id_from_name(id) else {
                let hint = if id.eq_ignore_ascii_case("new_tab")
                    || id.eq_ignore_ascii_case("new-tab")
                {
                    " (use `new_thread`; `new_tab` was retired because the verb creates a thread)"
                } else {
                    ""
                };
                let message =
                    format!("keybinding `{id}` ignored: unknown or retired command{hint}");
                tracing::warn!(command = id.as_str(), "{message}");
                o.warnings.push(message);
                continue;
            };
            let Some(key) = parse_key(spec) else {
                let message = format!("keybinding `{id}` ignored: `{spec}` is not a valid chord");
                tracing::warn!("{message}");
                o.warnings.push(message);
                continue;
            };
            if matches!(cmd, CommandId::CancelOrBack | CommandId::ToggleFocusPlane) {
                let message = format!(
                    "keybinding `{id}` ignored: this chord is grammar, not a remappable shortcut"
                );
                tracing::warn!("{message}");
                o.warnings.push(message);
                continue;
            }
            if cmd == CommandId::SwitchTab {
                let message = format!(
                    "keybinding `{id}` ignored: `switch_tab` is the Alt-1..9 range and cannot be one chord"
                );
                tracing::warn!(command = id.as_str(), "{message}");
                o.warnings.push(message);
                continue;
            }
            o.assigned.insert(key, cmd);
            o.remapped.insert(cmd);
        }
        o
    }

    /// Whether any global chord is remapped.
    pub fn is_empty(&self) -> bool {
        self.assigned.is_empty()
    }

    /// Configuration diagnostics collected by [`GlobalOverrides::from_config`].
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// The binding that should *display* for a command: the user's override
    /// when one is configured, else the declared canonical binding — and
    /// `None` when the command has no chord at all.
    ///
    /// Chrome must render the binding that actually fires, and nothing when
    /// none does: a keycap is a promise, so there is no fallback
    /// value here. Returning a placeholder chord for an unbound command is
    /// exactly how the queue bar came to advertise a `Ctrl-q` that resolved to
    /// nothing.
    pub fn effective_binding_display(&self, cmd: CommandId) -> Option<Binding> {
        if let Some((key, _)) = self.assigned.iter().find(|(_, c)| **c == cmd) {
            return Some(Binding::Exact(*key));
        }
        canonical_binding(cmd)
    }

    /// The concrete key that should display for a command. A range yields its
    /// first key; surfaces that can paint a range must use
    /// [`GlobalOverrides::effective_binding_display`].
    pub fn effective_binding(&self, cmd: CommandId) -> Option<Key> {
        self.effective_binding_display(cmd).map(Binding::first_key)
    }
}

/// One resolved global chord: the command and the exact chord that fired.
///
/// A range command (`SwitchTab`) needs the chord to derive its argument; a
/// command id alone would collapse nine destinations into one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedCommand {
    pub id: CommandId,
    pub key: Key,
}

/// Resolve a key against the canonical global chords plus any user overrides.
pub fn resolve_global_command_with(
    key: Key,
    overrides: &GlobalOverrides,
) -> Option<ResolvedCommand> {
    if let Some(cmd) = overrides.assigned.get(&key) {
        return Some(ResolvedCommand { id: *cmd, key });
    }
    canonical_global_key(key)
        .filter(|cmd| !overrides.remapped.contains(cmd))
        .map(|id| ResolvedCommand { id, key })
}

/// Resolve a key to its command id, discarding the matched chord.
pub fn resolve_global_key_with(key: Key, overrides: &GlobalOverrides) -> Option<CommandId> {
    resolve_global_command_with(key, overrides).map(|resolved| resolved.id)
}

/// A user-remappable **surface verb** — a single-purpose chord the full-screen
/// views own (step 9). Verbs are the *shortcut* layer of a surface's
/// scheme: each maps one chord to one semantic action, possibly gated by the
/// surface's run state. The interaction grammar (Enter send/queue/activate/
/// commit, Tab act-inside-the-composer, Shift-Tab cross-to-the-transcript, Esc
/// dismiss/interrupt, ↑/↓ walk, printable text) is deliberately **not**
/// remappable — it is the surface's language, not a shortcut, mirroring how
/// `Esc`/Back/`Shift-Tab` are never remappable in the global layer (ADR-0145).
///
/// A verb also never *navigates between planes*: there is no `clear_focus` or
/// `toggle_focus` member, because the crossing is grammar. The three verbs that
/// remain close to focus (`FocusPrev/NextTarget`, `ScrollTop/Bottom`) act
/// *inside* the transcript plane and are guarded by the plane being active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfaceVerb {
    /// Open the Ctrl+R history recall modal.
    OpenHistory,
    /// Toggle between steer and follow-up queue mode while running (`Tab`).
    ToggleSendMode,
    /// Previous / next prompt-history recall (`Alt+P` / `Alt+N`).
    HistoryPrev,
    HistoryNext,
    /// Enter or step backward through transcript step focus (`Ctrl+P`).
    FocusPrevTarget,
    /// Step forward through transcript step focus (`Ctrl+N`).
    FocusNextTarget,
    /// Jump the focused step's scroll to the thread edges (`Home`/`End`).
    ScrollTop,
    ScrollBottom,
    /// Subagent/scene navigation back (`Alt+[`).
    SceneHistoryBack,
    /// Subagent/scene navigation forward (`Alt+]`).
    SceneHistoryForward,
}

impl SurfaceVerb {
    /// The canonical chord, used for dispatch when unremapped and for hints
    /// when the user has not overridden it.
    pub(crate) fn canonical(self) -> Key {
        match self {
            SurfaceVerb::OpenHistory => Key::CTRL_R,
            SurfaceVerb::ToggleSendMode => Key::TAB,
            SurfaceVerb::HistoryPrev => Key::ALT_P,
            SurfaceVerb::HistoryNext => Key::ALT_N,
            SurfaceVerb::FocusPrevTarget => Key::CTRL_P,
            SurfaceVerb::FocusNextTarget => Key::CTRL_N,
            SurfaceVerb::ScrollTop => Key::HOME,
            SurfaceVerb::ScrollBottom => Key::END,
            SurfaceVerb::SceneHistoryBack => Key::ALT_BRACKET_LEFT,
            SurfaceVerb::SceneHistoryForward => Key::ALT_BRACKET_RIGHT,
        }
    }

    /// The `[keybindings.session]` config name (a `[keybindings]` top-level
    /// name would collide with a global command id, so surface verbs live in
    /// the nested `session` table).
    pub(crate) fn name(self) -> &'static str {
        match self {
            SurfaceVerb::OpenHistory => "open_history",
            SurfaceVerb::ToggleSendMode => "toggle_send_mode",
            SurfaceVerb::HistoryPrev => "history_prev",
            SurfaceVerb::HistoryNext => "history_next",
            SurfaceVerb::FocusPrevTarget => "focus_prev",
            SurfaceVerb::FocusNextTarget => "focus_next",
            SurfaceVerb::ScrollTop => "scroll_top",
            SurfaceVerb::ScrollBottom => "scroll_bottom",
            SurfaceVerb::SceneHistoryBack => "scene_back",
            SurfaceVerb::SceneHistoryForward => "scene_forward",
        }
    }

    fn from_name(name: &str) -> Option<SurfaceVerb> {
        SurfaceVerb::ALL.into_iter().find(|v| v.name() == name)
    }

    /// All verbs — `from_name` and the consistency test iterate this so a new
    /// verb must ship a config name, a canonical chord, and a resolvable
    /// handling path.
    pub const ALL: [SurfaceVerb; 10] = [
        SurfaceVerb::OpenHistory,
        SurfaceVerb::ToggleSendMode,
        SurfaceVerb::HistoryPrev,
        SurfaceVerb::HistoryNext,
        SurfaceVerb::FocusPrevTarget,
        SurfaceVerb::FocusNextTarget,
        SurfaceVerb::ScrollTop,
        SurfaceVerb::ScrollBottom,
        SurfaceVerb::SceneHistoryBack,
        SurfaceVerb::SceneHistoryForward,
    ];
}

/// User remaps of the surface verbs (`[keybindings.session]` config table —
/// Step 9).
///
/// Mirrors [`GlobalOverrides`]: a remapped verb's canonical chord goes inactive
/// and the assigned chord triggers the verb. Resolution is override-first.
#[derive(Debug, Clone, Default)]
pub struct SurfaceOverrides {
    assigned: HashMap<Key, SurfaceVerb>,
    remapped: HashSet<SurfaceVerb>,
}

impl SurfaceOverrides {
    /// Build from the `[keybindings.session]` table (verb → chord spec).
    /// Unknown verbs and unparseable chords are skipped; `Esc` / `BackTab`
    /// are deliberately not assignable (the universal escape hatch, mirroring
    /// the global layer).
    pub fn from_config(map: &HashMap<String, String>) -> Self {
        let mut o = Self::default();
        for (id, spec) in map {
            if let (Some(verb), Some(key)) = (SurfaceVerb::from_name(id), parse_key(spec))
                && !matches!(key.code, KeyCode::Esc | KeyCode::BackTab)
            {
                o.assigned.insert(key, verb);
                o.remapped.insert(verb);
            }
        }
        o
    }

    /// Whether any surface verb is remapped.
    pub fn is_empty(&self) -> bool {
        self.assigned.is_empty()
    }

    /// Whether a specific surface verb has been explicitly remapped in configuration.
    pub fn is_remapped(&self, verb: SurfaceVerb) -> bool {
        self.remapped.contains(&verb)
    }

    /// The chord that should *display* and *dispatch* for a verb (override,
    /// else canonical), so hints keep showing the binding that actually fires.
    pub fn effective_binding(&self, verb: SurfaceVerb) -> Key {
        if let Some((key, _)) = self.assigned.iter().find(|(_, v)| **v == verb) {
            return *key;
        }
        verb.canonical()
    }

    /// Whether `key` is a verb's effective chord. Resolvers gate on this so
    /// remapping just re-points the chord; the verb's run-state guard runs
    /// unchanged.
    pub fn matches(&self, key: Key, verb: SurfaceVerb) -> bool {
        key == self.effective_binding(verb)
    }
}

/// Resolve one of the canonical global bindings.
///
/// Returns `Some(CommandId)` only when the key matches a designated global binding.
pub fn resolve_global_key(key: Key) -> Option<CommandId> {
    resolve_global_key_with(key, &GlobalOverrides::default())
}

// Tests
