//! Per-modal keybinding schemes.
//!
//! Each modal owns the single-letter *verb* keys that act on its rows and
//! sub-layers — `space`/`r` in the MCP manager, `d`/`n`/`i` in the sessions
//! picker, the dashboard's `a`/`i`/`k`/`s`/`p`/`n` console verbs, and so on —
//! plus its Enter/arrow/Tab verb family, moved here from the router's
//! fallback arms so each surface owns its full key vocabulary. Generic
//! cross-modal affordances (Esc close, readline editing, paste, scrolling)
//! stay in the shared layer of the router.
//!
//! `resolve_modal_key` returns `Some(action)` when the modal consumes the key
//! and `None` to fall through to the shared affordance library / text
//! insertion. It is consulted by `crate::shell::input::route_event` whenever a
//! modal is active, before the shared arms.
use crate::shell::keymap::{KeyCode, KeyModifiers};

use crate::shell::input::readline::{
    delete_next_grapheme, delete_previous_grapheme, next_grapheme_boundary, normalized_cursor_byte,
    previous_grapheme_boundary,
};
use crate::shell::input::{InputAction, OauthCopyTarget};
use crate::shell::keymap::LiveHint;

/// The modal handlers' own sub-state (M2): which modal sub-layer is
/// live, which field is focused, which pane owns focus. Built once per event
/// by the caller; every read below is modal-local, so nothing else leaks in.
#[derive(Debug, Default, Clone)]
pub struct ModalKeys {
    /// Whether the model picker's search sub-layer is active. Only meaningful
    /// while the foreground modal is `crate::Modal::Models` or
    /// `crate::Modal::Connections`: `false` is browse mode (typing is inert,
    /// `/` enters search, `*`/`e`/`d`/`D` act on the row), `true` borrows the
    /// composer line as the live fuzzy query. Mirrors `App::model_search`.
    pub model_searching: bool,
    /// Whether the history modal's search sub-layer is active. Only meaningful
    /// while the foreground modal is `crate::Modal::HistorySearch`: `false`
    /// is browse mode (typing is inert, `/` enters search), `true` borrows the
    /// composer line as the live fuzzy query. Mirrors `App::history_search`.
    pub history_searching: bool,
    /// Focused text-field index of the provider editor, or `None` when the
    /// modal is closed or an inline selector is focused.
    pub custom_provider_field: Option<u8>,
    /// Focused field of the key editor (`Modal::ModelEditor`): `0` = API key,
    /// `1` = effort selector, `2` = thinking toggle. `None` when that modal is
    /// not open. Drives ←/→ effort cycling (field 1) and Space thinking toggle
    /// (field 2). Mirrors `App::editor_field` while the key editor is open.
    pub editor_field: Option<u8>,
    /// Which pane of the Settings View currently owns focus. Mirrors `App::config_focus`.
    pub config_focus: crate::shell::overlays::ConfigFocus,
    /// While the sessions picker is drilled into its info sub-view (`i`), the
    /// list-only keys (delete `d`, new `n`, info `i`) are inert — the sub-view
    /// is a read-only read-out.
    pub session_info_detail: bool,
    /// While the connections picker is drilled into its detail sub-view (Enter),
    /// the list-only keys (delete `D`, preset `a`, custom `c`) are inert — the sub-view
    /// is a read-only read-out.
    pub connection_info_detail: bool,
    /// While the tools modal is drilled into its detail sub-view (Enter),
    /// list-only keys are inert.
    pub tools_info_detail: bool,
    /// While the models modal is drilled into its detail sub-view (`i`),
    /// the arrow keys scroll/adjust and Enter activates/saves.
    pub model_info_detail: bool,
    /// Active view inside `DialogKind::SessionTrace` (ADR-0263 `[INV-TRACE-02]`):
    /// `Enter` enters child containers (`Rounds` -> `Turns`), `i` inspects the
    /// highlighted item (`Rounds` -> `RoundInfo`, `Turns` -> `AttemptInfo`).
    pub trace_view: crate::shell::surfaces::TraceView,
    /// Whether the `/host` dashboard's inline prompt is open (`p` prompt or
    /// `n` new session). While true, printable keys edit the prompt text and
    /// Enter submits it. Mirrors `App::host_prompting`.
    pub host_prompting: bool,
    /// Whether the active dialog is displaying its localized key reference sub-view.
    pub dialog_keys: bool,
}

use crate::shell::surfaces::{DialogKind, OverlaySurface, SceneKind, SheetKind};

/// Whether the keyboard foreground pages its own body on the scroll keys.
///
/// A dialog or one of the body-owning sheets scrolls itself; with no overlay,
/// the answer is the *scene's* own capability — a scene that is not the chat
/// pane owns its whole viewport and therefore its own scroll, rather than the
/// transcript it does not paint. Spelling the set out here is how a fifth scene
/// could be added and still push its scroll keys at a transcript nobody sees.
fn has_body_scroll(overlay: Option<OverlaySurface>, scene: SceneKind) -> bool {
    if let Some(overlay) = overlay {
        matches!(
            overlay,
            OverlaySurface::Dialog(_)
                | OverlaySurface::Sheet(
                    SheetKind::OAuthPending | SheetKind::ProviderPreset | SheetKind::CustomProvider,
                )
        )
    } else {
        !scene.is_chat_pane()
    }
}

/// Whether the overlay or scene currently treats the composer line as an editable free-text field.
/// Only the chat-like scenes (`Conversation`/`TaskInspection`) own the composer when no
/// overlay is up; the full-screen `Dashboard`/`Settings` scenes never borrow it.
pub fn modal_claims_composer_line(
    overlay: Option<OverlaySurface>,
    scene: SceneKind,
    keys: &ModalKeys,
) -> bool {
    match overlay {
        None => matches!(scene, SceneKind::Thread | SceneKind::Subagent),
        Some(OverlaySurface::Sheet(SheetKind::ModelEditor)) => true,
        Some(OverlaySurface::Dialog(DialogKind::Models | DialogKind::Connections)) => {
            keys.model_searching
        }
        Some(OverlaySurface::Dialog(DialogKind::HistorySearch)) => keys.history_searching,
        Some(OverlaySurface::Sheet(SheetKind::CustomProvider)) => {
            keys.custom_provider_field.is_some()
        }
        _ => false,
    }
}

/// Whether the ModelEditor's toggle fields currently swallow printable characters.
pub fn modal_swallows_printable(overlay: Option<OverlaySurface>, keys: &ModalKeys) -> bool {
    overlay == Some(OverlaySurface::Sheet(SheetKind::ModelEditor))
        && matches!(keys.editor_field, Some(2..=4))
}

fn resolve_enter_action(
    overlay: Option<OverlaySurface>,
    scene: SceneKind,
    keys: &ModalKeys,
) -> Option<InputAction> {
    if let Some(overlay) = overlay {
        Some(match overlay {
            OverlaySurface::Dialog(DialogKind::Models) => InputAction::ProviderPickerActivate,
            OverlaySurface::Dialog(DialogKind::Connections) if keys.connection_info_detail => {
                InputAction::BrowseConnectionModels
            }
            OverlaySurface::Dialog(DialogKind::Connections) => InputAction::OpenConnectionDetail,
            OverlaySurface::Sheet(SheetKind::ModelEditor) => InputAction::SubmitModelEditor,
            OverlaySurface::Sheet(SheetKind::ProviderPreset) => InputAction::SelectPreset,
            OverlaySurface::Sheet(SheetKind::OAuthPending) => InputAction::CopyOauthContent {
                target: OauthCopyTarget::Selected,
            },
            OverlaySurface::Sheet(SheetKind::CustomProvider) => InputAction::SubmitCustomProvider,
            OverlaySurface::Dialog(DialogKind::Threads) if keys.session_info_detail => {
                return None;
            }
            OverlaySurface::Dialog(DialogKind::Threads) => InputAction::OpenSelectedSession,
            OverlaySurface::Dialog(DialogKind::Tools) if !keys.tools_info_detail => {
                InputAction::OpenToolDetail
            }
            OverlaySurface::Dialog(DialogKind::Tools) => return None,
            OverlaySurface::Dialog(
                DialogKind::Mcp
                | DialogKind::Permissions
                | DialogKind::SessionTree
                | DialogKind::UsageStats,
            ) => InputAction::CloseModal,
            OverlaySurface::Dialog(DialogKind::Quotas) => InputAction::QuotasToggleDetail,
            OverlaySurface::Dialog(DialogKind::Skills) => InputAction::SkillsToggleDetail,
            OverlaySurface::Dialog(DialogKind::ContextPlan) => InputAction::ContextPlanToggleBody,
            OverlaySurface::Dialog(DialogKind::Queue) => InputAction::RecallQueuedSelected,
            OverlaySurface::Dialog(DialogKind::SessionTrace)
                if keys.trace_view == crate::shell::surfaces::TraceView::Rounds =>
            {
                InputAction::TraceEnter
            }
            OverlaySurface::Dialog(DialogKind::SessionTrace) => return None,
            _ => return None,
        })
    } else {
        match scene {
            SceneKind::Dashboard => Some(InputAction::HostPreviewSelected),
            SceneKind::Settings => Some(InputAction::ConfigActivate),
            _ => None,
        }
    }
}

/// Resolve a key an overlay or scene owns.
pub(crate) fn resolve_modal_key(
    overlay: Option<OverlaySurface>,
    scene: SceneKind,
    key: crate::shell::keymap::Key,
    keys: &ModalKeys,
    input: &mut String,
    cursor_position: &mut usize,
) -> Option<InputAction> {
    if let Some(overlay) = overlay {
        match overlay {
            OverlaySurface::Dialog(DialogKind::HistorySearch) => {
                return resolve_history_search_key(key);
            }
            OverlaySurface::Dialog(DialogKind::Palette) => return resolve_palette_key(key),
            OverlaySurface::Dialog(DialogKind::PortShare) => match key.code {
                KeyCode::Char(' ') => return Some(InputAction::TogglePortListener),
                KeyCode::Char('y') | KeyCode::Char('c') => {
                    return Some(InputAction::CopyPortConnectInfo);
                }
                KeyCode::Esc => return Some(InputAction::CloseModal),
                _ => return None,
            },
            OverlaySurface::Dialog(DialogKind::Help) => {
                if key.code == KeyCode::F(1)
                    || key.code == KeyCode::Esc
                    || (key.modifiers.contains(KeyModifiers::ALT)
                        && (key.code == KeyCode::Char('h') || key.code == KeyCode::Char('H')))
                {
                    return Some(InputAction::CloseModal);
                }
                match key.code {
                    // The two views are a horizontal pair, and the arrow says
                    // which way the card moves. `Tab` stays inert here: it is
                    // the composer's steer/follow-up verb, and the card prints it.
                    KeyCode::Right => {
                        return Some(InputAction::HelpSetAll { show_all: true });
                    }
                    KeyCode::Left => {
                        return Some(InputAction::HelpSetAll { show_all: false });
                    }
                    KeyCode::Up | KeyCode::Char('k') => return Some(InputAction::ScrollUp),
                    KeyCode::Down | KeyCode::Char('j') => return Some(InputAction::ScrollDown),
                    KeyCode::PageUp => return Some(InputAction::ScrollPageUp),
                    KeyCode::PageDown => return Some(InputAction::ScrollPageDown),
                    KeyCode::Home => return Some(InputAction::ScrollTop),
                    KeyCode::End => return Some(InputAction::ScrollBottom),
                    _ => return None,
                }
            }
            OverlaySurface::Dialog(DialogKind::Notices) => match key.code {
                KeyCode::Char('y') | KeyCode::Char('c') | KeyCode::Char('C') => {
                    return Some(InputAction::NoticesCopy);
                }
                KeyCode::Char('x') | KeyCode::Char('d') | KeyCode::Char('D') => {
                    return Some(InputAction::NoticesClear);
                }
                KeyCode::Char(' ') => return Some(InputAction::NoticesToggleDetail),
                KeyCode::Enter => return Some(InputAction::NoticesToggleDetail),
                KeyCode::Up | KeyCode::Char('k') => {
                    return Some(InputAction::NoticesSelect { forward: false });
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    return Some(InputAction::NoticesSelect { forward: true });
                }
                KeyCode::PageUp => return Some(InputAction::NoticesPage { forward: false }),
                KeyCode::PageDown => return Some(InputAction::NoticesPage { forward: true }),
                KeyCode::Esc => return Some(InputAction::CloseModal),
                _ => return None,
            },
            _ => {}
        }
    } else if scene == SceneKind::Dashboard && keys.host_prompting {
        return Some(resolve_host_prompt_key(key, input, cursor_position));
    }

    if keys.dialog_keys && matches!(overlay, Some(OverlaySurface::Dialog(_))) {
        return Some(resolve_dialog_keys_key(key));
    }

    match key.code {
        KeyCode::Enter if !key.modifiers.contains(KeyModifiers::ALT) => {
            return resolve_enter_action(overlay, scene, keys);
        }
        KeyCode::Up
            if !(key.modifiers.contains(KeyModifiers::CONTROL)
                && has_body_scroll(overlay, scene)) =>
        {
            return Some(if let Some(overlay) = overlay {
                match overlay {
                    OverlaySurface::Dialog(
                        DialogKind::ContextPlan
                        | DialogKind::Models
                        | DialogKind::Connections
                        | DialogKind::Threads
                        | DialogKind::Permissions
                        | DialogKind::SessionTree
                        | DialogKind::SessionTrace,
                    ) => InputAction::ModalUp,
                    OverlaySurface::Dialog(
                        DialogKind::Tools
                        | DialogKind::Mcp
                        | DialogKind::Skills
                        | DialogKind::Queue
                        | DialogKind::Quotas,
                    ) => InputAction::SessionSelect { forward: false },
                    OverlaySurface::Sheet(SheetKind::ProviderPreset) => {
                        InputAction::MovePresetChoice { forward: false }
                    }
                    OverlaySurface::Sheet(SheetKind::OAuthPending) => InputAction::ScrollUp,
                    OverlaySurface::Sheet(SheetKind::CustomProvider) => {
                        InputAction::ScrollCustomProvider { forward: false }
                    }
                    OverlaySurface::Dialog(
                        DialogKind::UsageStats | DialogKind::ThreadStats | DialogKind::Help,
                    ) => InputAction::ScrollUp,
                    _ => return None,
                }
            } else {
                match scene {
                    SceneKind::Dashboard | SceneKind::Settings => InputAction::ModalUp,
                    _ => return None,
                }
            });
        }
        KeyCode::Down
            if !(key.modifiers.contains(KeyModifiers::CONTROL)
                && has_body_scroll(overlay, scene)) =>
        {
            return Some(if let Some(overlay) = overlay {
                match overlay {
                    OverlaySurface::Dialog(
                        DialogKind::ContextPlan
                        | DialogKind::Models
                        | DialogKind::Connections
                        | DialogKind::Threads
                        | DialogKind::Permissions
                        | DialogKind::SessionTree
                        | DialogKind::SessionTrace,
                    ) => InputAction::ModalDown,
                    OverlaySurface::Dialog(
                        DialogKind::Tools
                        | DialogKind::Mcp
                        | DialogKind::Skills
                        | DialogKind::Queue
                        | DialogKind::Quotas,
                    ) => InputAction::SessionSelect { forward: true },
                    OverlaySurface::Sheet(SheetKind::ProviderPreset) => {
                        InputAction::MovePresetChoice { forward: true }
                    }
                    OverlaySurface::Sheet(SheetKind::OAuthPending) => InputAction::ScrollDown,
                    OverlaySurface::Sheet(SheetKind::CustomProvider) => {
                        InputAction::ScrollCustomProvider { forward: true }
                    }
                    OverlaySurface::Dialog(
                        DialogKind::UsageStats | DialogKind::ThreadStats | DialogKind::Help,
                    ) => InputAction::ScrollDown,
                    _ => return None,
                }
            } else {
                match scene {
                    SceneKind::Dashboard | SceneKind::Settings => InputAction::ModalDown,
                    _ => return None,
                }
            });
        }
        KeyCode::Left => {
            if let Some(overlay) = overlay {
                match overlay {
                    OverlaySurface::Sheet(SheetKind::ModelEditor)
                        if keys.editor_field == Some(1) =>
                    {
                        return Some(InputAction::ModelEditorEffortCycle { delta: -1 });
                    }
                    OverlaySurface::Sheet(SheetKind::CustomProvider)
                        if keys.custom_provider_field.is_none() =>
                    {
                        return Some(InputAction::CycleCustomProviderChoice { forward: false });
                    }
                    _ => {}
                }
            } else if scene == SceneKind::Settings
                && keys.config_focus == crate::shell::overlays::ConfigFocus::Detail
            {
                return Some(InputAction::ConfigSegmentPrev);
            }
        }
        KeyCode::Right => {
            if let Some(overlay) = overlay {
                match overlay {
                    OverlaySurface::Sheet(SheetKind::ModelEditor)
                        if keys.editor_field == Some(1) =>
                    {
                        return Some(InputAction::ModelEditorEffortCycle { delta: 1 });
                    }
                    OverlaySurface::Sheet(SheetKind::CustomProvider)
                        if keys.custom_provider_field.is_none() =>
                    {
                        return Some(InputAction::CycleCustomProviderChoice { forward: true });
                    }
                    _ => {}
                }
            } else if scene == SceneKind::Settings
                && keys.config_focus == crate::shell::overlays::ConfigFocus::Detail
            {
                return Some(InputAction::ConfigSegmentNext);
            }
        }
        KeyCode::Tab => {
            return Some(if let Some(overlay) = overlay {
                match overlay {
                    OverlaySurface::Sheet(SheetKind::ModelEditor) => {
                        InputAction::ModelEditorNextField
                    }
                    OverlaySurface::Sheet(SheetKind::CustomProvider) => {
                        InputAction::CustomProviderNextField
                    }
                    OverlaySurface::Sheet(SheetKind::OAuthPending) => {
                        InputAction::CycleOauthSelection
                    }
                    OverlaySurface::Dialog(DialogKind::Threads) => {
                        InputAction::ToggleSessionTimelineExpand
                    }
                    _ => return None,
                }
            } else if scene == SceneKind::Dashboard {
                InputAction::HostFocusToggle
            } else {
                return None;
            });
        }
        KeyCode::BackTab => {
            let overlay = overlay?;
            return match overlay {
                OverlaySurface::Sheet(SheetKind::CustomProvider) => {
                    Some(InputAction::CustomProviderPrevField)
                }

                OverlaySurface::Sheet(SheetKind::OAuthPending) => {
                    Some(InputAction::CycleOauthSelection)
                }
                _ => None,
            };
        }
        _ => {}
    }

    // F1 / Alt+? / Alt+/ toggles dialog keys overlay for any active dialog (ADR-0054)
    if let Some(overlay) = overlay {
        let is_f1 = key.code == KeyCode::F(1);
        let is_alt_help = key.modifiers.contains(KeyModifiers::ALT)
            && (key.code == KeyCode::Char('?') || key.code == KeyCode::Char('/'));
        if (is_f1 || is_alt_help)
            && matches!(
                overlay,
                OverlaySurface::Dialog(kind) if kind != DialogKind::Help
            )
        {
            return Some(InputAction::ToggleDialogKeys);
        }
    }

    let KeyCode::Char(c) = key.code else {
        return None;
    };
    if key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
    {
        return None;
    }

    if let Some(overlay) = overlay {
        if c == '?'
            && matches!(
                overlay,
                OverlaySurface::Dialog(kind) if kind != DialogKind::Help
            )
            && !modal_claims_composer_line(Some(overlay), scene, keys)
        {
            return Some(InputAction::ToggleDialogKeys);
        }
        match overlay {
            OverlaySurface::Dialog(DialogKind::Tools) if c == ' ' => {
                Some(InputAction::SessionActivate)
            }
            OverlaySurface::Dialog(DialogKind::Mcp) => match c {
                ' ' => Some(InputAction::McpToggle),
                'r' => Some(InputAction::McpReconnect),
                _ => None,
            },
            OverlaySurface::Sheet(SheetKind::OAuthPending) => match c {
                'c' => Some(InputAction::CopyOauthContent {
                    target: OauthCopyTarget::UserCode,
                }),
                'u' => Some(InputAction::CopyOauthContent {
                    target: OauthCopyTarget::Url,
                }),
                ' ' | 'y' => Some(InputAction::CopyOauthContent {
                    target: OauthCopyTarget::Selected,
                }),
                _ => None,
            },
            OverlaySurface::Sheet(SheetKind::ProviderPreset) => match c {
                'b' => Some(InputAction::SelectPresetWithOauthMethod {
                    method: nuo_protocol::LoginMethod::Browser,
                }),
                'd' => Some(InputAction::SelectPresetWithOauthMethod {
                    method: nuo_protocol::LoginMethod::Device,
                }),
                _ => None,
            },
            OverlaySurface::Dialog(DialogKind::WorkspaceTrust) => match c {
                'g' | 'G' => Some(InputAction::WorkspaceTrustGrant),
                'd' | 'D' => Some(InputAction::WorkspaceTrustDeny),
                'r' | 'R' => Some(InputAction::WorkspaceTrustRevokeAll),
                _ => None,
            },
            OverlaySurface::Dialog(DialogKind::Permissions) => match c {
                ' ' => Some(InputAction::PermissionsActivate),
                'c' => Some(InputAction::PermissionsClearAll),
                _ => None,
            },
            OverlaySurface::Dialog(DialogKind::Quotas) => match c {
                ' ' => Some(InputAction::QuotasActivate),
                'r' | 'R' => Some(InputAction::RefreshQuotas),
                _ => None,
            },
            OverlaySurface::Dialog(DialogKind::ThreadStats) => match c {
                't' | 'T' => Some(InputAction::ThreadStatsOpenTrace),
                _ => None,
            },
            OverlaySurface::Dialog(DialogKind::SessionTrace) if !keys.trace_view.is_inspector() => {
                match c {
                    'i' => Some(InputAction::TraceInspect),
                    _ => None,
                }
            }
            OverlaySurface::Dialog(DialogKind::Models) if keys.model_info_detail => match c {
                'e' => Some(InputAction::OpenModelEditor),
                'r' | 'R' => Some(InputAction::RefreshProviderModels),
                '*' => Some(InputAction::ProviderPickerToggleFavorite),
                _ => None,
            },
            OverlaySurface::Dialog(DialogKind::Models) => resolve_picker_key(c, true, keys),
            OverlaySurface::Dialog(DialogKind::Connections) if keys.connection_info_detail => {
                match c {
                    'm' | 'M' => Some(InputAction::BrowseConnectionModels),
                    'r' | 'R' => Some(InputAction::RefreshProviderModels),
                    'e' => Some(InputAction::OpenModelEditor),
                    _ => None,
                }
            }
            OverlaySurface::Dialog(DialogKind::Connections) => resolve_picker_key(c, false, keys),
            OverlaySurface::Dialog(DialogKind::Threads) if !keys.session_info_detail => match c {
                'd' => Some(InputAction::DeleteSelectedSession),
                'n' | 'N' => Some(InputAction::CreateNewSession),
                'i' => Some(InputAction::OpenSessionInfo),
                _ => None,
            },
            OverlaySurface::Dialog(DialogKind::Queue) => match c {
                'D' => Some(InputAction::QueueDelete),
                'K' => Some(InputAction::QueueMoveItem { delta: -1 }),
                'J' => Some(InputAction::QueueMoveItem { delta: 1 }),
                _ => None,
            },
            OverlaySurface::Sheet(SheetKind::ModelEditor) => resolve_model_editor_key(c, keys),
            _ => None,
        }
    } else {
        match scene {
            SceneKind::Settings => resolve_config_key(c, keys),
            SceneKind::Dashboard => resolve_host_key(c),
            _ => None,
        }
    }
}

/// The history modal (Ctrl+R) owns its family across key codes: `Esc` closes
/// (restoring the stashed draft), `Enter`/`Tab` insert the focused entry into
/// the composer and close, `↑`/`↓` walk the list. While the search sub-layer
/// is active, printable keys and Backspace edit the borrowed composer line via
/// the shared editing layer (`edits_input_field`).
pub(crate) fn resolve_history_search_key(key: crate::shell::keymap::Key) -> Option<InputAction> {
    if key == crate::shell::keymap::Key::CTRL_P || key == crate::shell::keymap::Key::CTRL_SHIFT_R {
        return Some(InputAction::ModalUp);
    }
    if key == crate::shell::keymap::Key::CTRL_N || key == crate::shell::keymap::Key::CTRL_R {
        return Some(InputAction::ModalDown);
    }
    match key.code {
        KeyCode::Esc => Some(InputAction::CloseModal),
        KeyCode::Delete if key.modifiers.contains(KeyModifiers::SHIFT) => {
            Some(InputAction::HistoryDeleteSelected)
        }
        KeyCode::Enter if !key.modifiers.contains(KeyModifiers::ALT) => {
            Some(InputAction::HistoryInsert)
        }
        KeyCode::Tab => Some(InputAction::HistoryInsert),
        KeyCode::Up
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            Some(InputAction::ModalUp)
        }
        KeyCode::Down
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            Some(InputAction::ModalDown)
        }
        _ => None,
    }
}

/// The command palette (`Ctrl-Shift-p`, RFC-0005) owns its filter family:
/// every printable key types into the palette's own query (never the
/// composer), `Backspace` trims it, `Delete` is inert, and `Enter` runs the
/// highlighted entry. List walking (↑/↓) and Esc-close stay in the shared
/// affordance layer — they are cross-modal verbs.
fn resolve_palette_key(key: crate::shell::keymap::Key) -> Option<InputAction> {
    match key.code {
        KeyCode::Char(c)
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER) =>
        {
            Some(InputAction::PaletteInsert { ch: c })
        }
        KeyCode::Backspace => Some(InputAction::PaletteBackspace),
        // Inert, never a fall-through: the composer under the palette must not
        // lose a character to a key aimed at the palette.
        KeyCode::Delete => Some(InputAction::None),
        KeyCode::Enter if !key.modifiers.contains(KeyModifiers::ALT) => {
            Some(InputAction::PaletteRun)
        }
        _ => None,
    }
}

/// The history modal's hint row (single origin for the composer's history
/// hint): every chord advertised here is handled by
/// [`resolve_history_search_key`].
const HISTORY_HINTS: &[LiveHint] = &[
    LiveHint::nav(crate::shell::keymap::Key::ESC, "close"),
    LiveHint::nav_glyph(
        crate::shell::keymap::Key::UP,
        crate::shell::keymap::keyvocab::ARROWS_UD,
        "navigate",
    ),
    LiveHint::nav(crate::shell::keymap::Key::SHIFT_DELETE, "delete"),
    LiveHint::action(crate::shell::keymap::Key::TAB, "insert"),
    LiveHint::action(crate::shell::keymap::Key::ENTER, "insert"),
];

pub(crate) fn live_history_hints() -> &'static [LiveHint] {
    HISTORY_HINTS
}

/// Question sheet: `space` toggles the selection (unless the free-text
/// "Other" row is highlighted), `1..9` picks an option, anything else types
/// into the focused field.
/// Settings scene: `space` activates the row; in the Detail pane `1`/`h` and
/// `2`/`l` step segments. The scene has **no exit verb of its own**: leaving is
/// the `Ctrl+X` namespace alone, so no printable letter is
/// overloaded here.
fn resolve_config_key(c: char, keys: &ModalKeys) -> Option<InputAction> {
    if c == ' ' {
        return Some(InputAction::ConfigActivate);
    }
    if keys.config_focus == crate::shell::overlays::ConfigFocus::Detail {
        if c == '1' || c == 'h' {
            return Some(InputAction::ConfigSegmentPrev);
        }
        if c == '2' || c == 'l' {
            return Some(InputAction::ConfigSegmentNext);
        }
    }
    None
}

/// Dialog key reference sub-view input routing (ADR-0054 modeless help).
fn resolve_dialog_keys_key(key: crate::shell::keymap::Key) -> InputAction {
    match key.code {
        KeyCode::Esc | KeyCode::F(1) => InputAction::ToggleDialogKeys,
        KeyCode::Char('?')
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER) =>
        {
            InputAction::ToggleDialogKeys
        }
        KeyCode::Char('/') if key.modifiers.contains(KeyModifiers::ALT) => {
            InputAction::ToggleDialogKeys
        }
        KeyCode::Up => InputAction::DialogKeysScroll { delta: -1 },
        KeyCode::Down => InputAction::DialogKeysScroll { delta: 1 },
        KeyCode::PageUp => InputAction::DialogKeysScroll { delta: -5 },
        KeyCode::PageDown => InputAction::DialogKeysScroll { delta: 5 },
        KeyCode::Home => InputAction::DialogKeysScroll { delta: -100 },
        _ => InputAction::None,
    }
}

/// Models / Connections picker browse-mode verbs. While the search sub-layer
/// is active every char is a query and the modal owns nothing here.
fn resolve_picker_key(c: char, is_models: bool, keys: &ModalKeys) -> Option<InputAction> {
    if keys.model_searching {
        return None;
    }
    if c == '/' {
        // Browse mode: `/` opens the search sub-layer rather than inserting
        // a literal slash — mirrors the history modal.
        return Some(InputAction::ModelEnterSearch);
    }
    if is_models && c == '*' {
        // Models browse mode only: star the highlighted MODEL as a favorite.
        return Some(InputAction::ProviderPickerToggleFavorite);
    }
    if is_models && c == 'i' {
        // Models browse mode: 'i' drills into model details & settings inspector.
        return Some(InputAction::OpenModelDetail);
    }
    if is_models && c == 'x' {
        // Models browse mode: 'x' blocks/intercepts the highlighted model from the connection pipe.
        return Some(InputAction::ProviderPickerBlockModel);
    }
    if !is_models && c == 'a' {
        // Connections browse mode: `a` opens the curated preset branch.
        return Some(InputAction::OpenPresetChooser);
    }
    if !is_models && c == 'c' {
        // Custom connections are a sibling of the preset branch.
        return Some(InputAction::OpenCustomConnection);
    }
    if c == 'e' {
        // Connections: edit the highlighted provider. Models: edit the
        // highlighted model's per-model settings.
        return Some(InputAction::OpenModelEditor);
    }
    if c == 'r' || c == 'R' {
        return Some(InputAction::RefreshProviderModels);
    }
    if !is_models && c == 'D' {
        // Connections browse mode: `Shift+D` deletes the highlighted custom
        // provider (ignored for built-ins by the handler).
        return Some(InputAction::DeleteProvider);
    }
    None
}

/// Dashboard (Host) console verbs. Every printable key is an action here —
/// never literal input — with `a` attach, `i` interrupt, `k` kill, `s`
/// suspend, `p`/`n` opening the inline prompt / new-session field, and any
/// other char seeding the console composer ("typing is opening"). The scene has
/// **no exit verb of its own**: leaving is the `Ctrl+X` namespace alone
/// so `q` types like every other unclaimed letter.
fn resolve_host_key(c: char) -> Option<InputAction> {
    match c {
        'a' => Some(InputAction::HostSwitchSelected),
        'i' => Some(InputAction::HostInterruptSelected),
        'k' => Some(InputAction::HostKillSelected),
        's' => Some(InputAction::HostSuspendSelected),
        'p' => Some(InputAction::HostPromptOpen),
        'n' => Some(InputAction::HostNewSession),
        'u' => Some(InputAction::HostToggleUsage),
        '/' => Some(InputAction::HostFilterOpen),
        _ => Some(InputAction::HostPromptSeed(c)),
    }
}

/// The dashboard's inline prompt (moved verbatim from the router's
/// inline-prompt stage): printable keys and Backspace edit the borrowed
/// prompt line, Delete forward-deletes (no chip handling — the dashboard
/// prompt never stages attachments), ←/→ move the caret, Enter submits, Esc
/// cancels the prompt (the scene-local step back), and every other key is
/// swallowed so the prompt owns the keyboard.
fn resolve_host_prompt_key(
    key: crate::shell::keymap::Key,
    input: &mut String,
    cursor_position: &mut usize,
) -> InputAction {
    match key.code {
        KeyCode::Char(c) => {
            let byte_pos = normalized_cursor_byte(input, *cursor_position);
            input.insert(byte_pos, c);
            *cursor_position = byte_pos + c.len_utf8();
            InputAction::InsertChar(c)
        }
        KeyCode::Backspace => {
            delete_previous_grapheme(input, cursor_position);
            InputAction::None
        }
        KeyCode::Delete => {
            delete_next_grapheme(input, cursor_position);
            InputAction::None
        }
        KeyCode::Left => {
            *cursor_position = previous_grapheme_boundary(input, *cursor_position);
            InputAction::None
        }
        KeyCode::Right => {
            *cursor_position = next_grapheme_boundary(input, *cursor_position);
            InputAction::None
        }
        KeyCode::Enter => InputAction::HostPromptSubmit,
        // Esc cancels the prompt — a scene-local step back, never a scene exit
        KeyCode::Esc => InputAction::SceneBack,
        _ => InputAction::None,
    }
}

/// Key editor (ModelEditor): `space` cycles the non-text fields (thinking
/// toggle / capability overrides), a digit on the effort field jumps to that
/// ladder rung; everything else edits the borrowed input line (shared layer).
fn resolve_model_editor_key(c: char, keys: &ModalKeys) -> Option<InputAction> {
    if c == ' ' && matches!(keys.editor_field, Some(2..=4)) {
        Some(match keys.editor_field {
            Some(3) => InputAction::ModelEditorVisionCycle,
            Some(4) => InputAction::ModelEditorToolCycle,
            _ => InputAction::ModelEditorThinkingToggle,
        })
    } else if c.is_ascii_digit() && c != '0' && keys.editor_field == Some(1) {
        // A digit on the effort field jumps straight to that ladder rung
        // (`1` = shallowest … `7` = deepest) instead of inserting into the
        // borrowed input line. `0` is not a tier.
        let index = c as usize - '1' as usize;
        Some(InputAction::ModelEditorEffortJump { index })
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
