//! Modal input routing tests: models/connections modals, fuzzy filters, question modals, queue/oauth editors, focus.

// Integration test target: assertions fail by panicking, so the production
// no-panic lints are meaningless here (the exemption ends at the test boundary).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::shell::surfaces::{DialogKind, OverlaySurface};

/// The queue bar's legend advertises `Ctrl+Q expand`, so `Ctrl+Q` must resolve
/// to the panel it names — at the top level only (the bar is session chrome and
/// is not on screen behind a modal). This is the dispatch half of
/// "a bar advertises a chord that fires, or nothing at all".
#[test]
fn ctrl_q_opens_the_queue_panel_at_the_top_level_only() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let ctrl_q = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);

    let action = route_event(
        Event::Key(ctrl_q),
        &mut input,
        &mut cursor,
        Dispatch::default(),
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action, InputAction::OpenQueue);

    // Behind a modal the chord is not the bar's: the modal owns the keyboard.
    let action = route_event(
        Event::Key(ctrl_q),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Models)),
            ..Default::default()
        },
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_ne!(action, InputAction::OpenQueue);
}

#[test]
fn star_in_models_modal_toggles_model_favorite() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Char('*'), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Models)),
            ..Default::default()
        },
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action, InputAction::ProviderPickerToggleFavorite);
}

#[test]
fn x_in_models_modal_blocks_model() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Models)),
            ..Default::default()
        },
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action, InputAction::ProviderPickerBlockModel);
}

#[test]
fn star_in_connections_modal_is_inert_favorite_is_model_level() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Char('*'), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Connections)),
            ..Default::default()
        },
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_ne!(action, InputAction::ProviderPickerToggleFavorite);
}

#[test]
fn letter_in_models_modal_feeds_the_fuzzy_filter() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Models)),
            ..Default::default()
        },
        &ModalKeys {
            model_searching: true,
            ..Default::default()
        },
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action, InputAction::InsertChar('k'));
    assert_eq!(input, "k");
}

#[test]
fn letter_in_models_browse_mode_is_inert_and_slash_enters_search() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let ctx = || Dispatch {
        overlay: Some(OverlaySurface::Dialog(DialogKind::Models)),
        ..Default::default()
    };
    let letter = route_event(
        Event::Key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        ctx(),
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(letter, InputAction::None);
    assert_eq!(input, "");
    let slash = route_event(
        Event::Key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        ctx(),
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(slash, InputAction::ModelEnterSearch);
    assert_eq!(input, "");
}

#[test]
fn q_while_focused_in_transcript_is_inert() {
    let mut input = String::new();
    let mut cursor = 0;
    let action = run_key(
        &mut input,
        &mut cursor,
        KeyCode::Char('q'),
        KeyModifiers::NONE,
        SurfaceFixture::None,
        true,
    );
    assert_eq!(action, InputAction::None);
    assert_eq!(input, "");
    assert_eq!(cursor, 0);
}

#[test]
fn mouse_wheel_scrolls_question_modal_body() {
    let mk = |kind| {
        let mut input = String::new();
        let mut cursor = 0;
        let mut drag = SelectionDrag::default();
        route_event(
            Event::Mouse(graticule::event::MouseEvent {
                kind,
                column: 5,
                row: 5,
                modifiers: KeyModifiers::NONE,
            }),
            &mut input,
            &mut cursor,
            Dispatch {
                sheet: Some(crate::shell::sheet::SheetKind::Question),
                ..Default::default()
            },
            &ModalKeys::default(),
            &SheetKeys::default(),
            &SceneKeys::default(),
            &mut drag,
        )
    };
    assert_eq!(
        mk(MouseEventKind::ScrollUp),
        InputAction::Wheel {
            up: true,
            x: 5,
            y: 5
        }
    );
    assert_eq!(
        mk(MouseEventKind::ScrollDown),
        InputAction::Wheel {
            up: false,
            x: 5,
            y: 5
        }
    );
}

#[test]
fn mouse_selection_drag_tracks_within_selectable_modals() {
    let mut drag = SelectionDrag::default();
    drag.start(SemanticCursor::new(0, 0, 0));
    let mut input = String::new();
    let mut cursor = 0;
    let action = route_event(
        Event::Mouse(graticule::event::MouseEvent {
            kind: MouseEventKind::Drag(MouseButton::Left),
            column: 10,
            row: 10,
            modifiers: KeyModifiers::NONE,
        }),
        &mut input,
        &mut cursor,
        Dispatch {
            sheet: Some(crate::shell::sheet::SheetKind::Permission),
            ..Default::default()
        },
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(
        action,
        InputAction::SelectionUpdate { x: 10, y: 10 },
        "Active drag inside selectable modal should update selection coordinates"
    );
}

#[test]
fn question_mark_in_dialog_browse_mode_toggles_dialog_keys() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Sessions)),
            ..Default::default()
        },
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action, InputAction::ToggleDialogKeys);
}

#[test]
fn f1_in_dialog_toggles_dialog_keys() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Sessions)),
            ..Default::default()
        },
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action, InputAction::ToggleDialogKeys);
}

#[test]
fn f1_when_dialog_keys_open_toggles_off() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let modal_keys = ModalKeys {
        dialog_keys: true,
        ..Default::default()
    };
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Sessions)),
            ..Default::default()
        },
        &modal_keys,
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action, InputAction::ToggleDialogKeys);
}

#[test]
fn f1_on_chat_surface_triggers_open_help() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: None,
            ..Default::default()
        },
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action, InputAction::OpenHelp);
}

#[test]
fn f1_and_alt_h_in_help_dialog_toggle_closed() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let dispatch = Dispatch {
        overlay: Some(OverlaySurface::Dialog(DialogKind::Help)),
        ..Default::default()
    };
    let action_f1 = route_event(
        Event::Key(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        dispatch.clone(),
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action_f1, InputAction::CloseModal);

    let action_alt_h = route_event(
        Event::Key(KeyEvent::new(KeyCode::Char('h'), KeyModifiers::ALT)),
        &mut input,
        &mut cursor,
        dispatch,
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action_alt_h, InputAction::CloseModal);
}

#[test]
fn help_dialog_keyboard_navigation_and_scrolling() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let dispatch = Dispatch {
        overlay: Some(OverlaySurface::Dialog(DialogKind::Help)),
        ..Default::default()
    };

    for (key, expected) in [
        (
            KeyEvent::new(KeyCode::Right, KeyModifiers::NONE),
            InputAction::OpenHelpReference,
        ),
        // `Tab` is the composer's steer/follow-up verb and the card prints it,
        // so inside the card it must stay inert (ADR-0272 §1).
        (
            KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
            InputAction::None,
        ),
        (
            KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT),
            InputAction::None,
        ),
        (
            KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
            InputAction::ScrollUp,
        ),
        (
            KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE),
            InputAction::ScrollUp,
        ),
        (
            KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
            InputAction::ScrollDown,
        ),
        (
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE),
            InputAction::ScrollDown,
        ),
        (
            KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE),
            InputAction::ScrollPageUp,
        ),
        (
            KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
            InputAction::ScrollPageDown,
        ),
        (
            KeyEvent::new(KeyCode::Home, KeyModifiers::NONE),
            InputAction::ScrollTop,
        ),
        (
            KeyEvent::new(KeyCode::End, KeyModifiers::NONE),
            InputAction::ScrollBottom,
        ),
        // ADR-0151 [INV-PLANE-02]: Help dialog is a pure reference modal.
        // Bare printable characters do not dispatch modal actions.
        (
            KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE),
            InputAction::None,
        ),
        (
            KeyEvent::new(KeyCode::Char('w'), KeyModifiers::NONE),
            InputAction::None,
        ),
        (
            KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE),
            InputAction::None,
        ),
        (
            KeyEvent::new(KeyCode::Char(','), KeyModifiers::NONE),
            InputAction::None,
        ),
        (
            KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE),
            InputAction::None,
        ),
        (
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE),
            InputAction::None,
        ),
        (
            KeyEvent::new(KeyCode::Char('o'), KeyModifiers::NONE),
            InputAction::None,
        ),
    ] {
        let action = route_event(
            Event::Key(key),
            &mut input,
            &mut cursor,
            dispatch.clone(),
            &ModalKeys::default(),
            &SheetKeys::default(),
            &SceneKeys::default(),
            &mut drag,
        );
        assert_eq!(action, expected);
    }
}

#[test]
fn alt_question_mark_silent_alias_toggles_dialog_keys() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::ALT)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Sessions)),
            ..Default::default()
        },
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action, InputAction::ToggleDialogKeys);
}

#[test]
fn question_mark_when_dialog_keys_open_toggles_off() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let modal_keys = ModalKeys {
        dialog_keys: true,
        ..Default::default()
    };
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Sessions)),
            ..Default::default()
        },
        &modal_keys,
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action, InputAction::ToggleDialogKeys);
}

#[test]
fn esc_when_dialog_keys_open_toggles_off() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let modal_keys = ModalKeys {
        dialog_keys: true,
        ..Default::default()
    };
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Sessions)),
            ..Default::default()
        },
        &modal_keys,
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action, InputAction::ToggleDialogKeys);
}

#[test]
fn arrows_when_dialog_keys_open_scroll() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let modal_keys = ModalKeys {
        dialog_keys: true,
        ..Default::default()
    };
    let up_action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Sessions)),
            ..Default::default()
        },
        &modal_keys,
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(up_action, InputAction::DialogKeysScroll { delta: -1 });

    let down_action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Sessions)),
            ..Default::default()
        },
        &modal_keys,
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(down_action, InputAction::DialogKeysScroll { delta: 1 });
}

#[test]
fn dialog_verbs_are_swallowed_when_dialog_keys_open() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let modal_keys = ModalKeys {
        dialog_keys: true,
        ..Default::default()
    };
    // 'd' is delete session in Sessions dialog, but must be swallowed when dialog_keys is open
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Sessions)),
            ..Default::default()
        },
        &modal_keys,
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action, InputAction::None);
    assert!(input.is_empty(), "input must not receive the character");
}

#[test]
fn question_mark_in_dialog_search_mode_inserts_char() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();
    let modal_keys = ModalKeys {
        model_searching: true,
        ..Default::default()
    };
    let action = route_event(
        Event::Key(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE)),
        &mut input,
        &mut cursor,
        Dispatch {
            overlay: Some(OverlaySurface::Dialog(DialogKind::Models)),
            ..Default::default()
        },
        &modal_keys,
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action, InputAction::InsertChar('?'));
    assert_eq!(input, "?");
    assert_eq!(cursor, 1);
}

#[test]
fn adr_0151_workspace_tab_chords_and_palette_routing() {
    let mut input = String::new();
    let mut cursor = 0;
    let mut drag = SelectionDrag::default();

    // Alt-0 dispatches NavigateDashboard (ADR-0151 [INV-PLANE-04])
    let action_alt_0 = route_event(
        Event::Key(KeyEvent::new(KeyCode::Char('0'), KeyModifiers::ALT)),
        &mut input,
        &mut cursor,
        Dispatch::default(),
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action_alt_0, InputAction::NavigateDashboard);

    // Ctrl-Shift-P dispatches PaletteToggle (ADR-0151 [INV-PLANE-05])
    let action_palette = route_event(
        Event::Key(KeyEvent::new(
            KeyCode::Char('p'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        )),
        &mut input,
        &mut cursor,
        Dispatch::default(),
        &ModalKeys::default(),
        &SheetKeys::default(),
        &SceneKeys::default(),
        &mut drag,
    );
    assert_eq!(action_palette, InputAction::PaletteToggle);
}

/// Every canonical global chord resolves to the action its `CommandId` promises.
///
/// This is the table that would have caught the nearest miss in ADR-0286: `Alt-s` was
/// registered in the keymap, `resolve_global_key` returned `OpenSessions`, the unit test
/// above it passed — and the router had no arm for that command, so the chord did nothing.
/// `every_global_binding_has_a_resolver_handler` only checks the *registry* half, which is
/// why a second gate has to drive the whole keyboard.
#[test]
fn every_canonical_global_chord_reaches_its_action() {
    fn route(key: KeyEvent) -> InputAction {
        let mut input = String::new();
        let mut cursor = 0;
        let mut drag = SelectionDrag::default();
        route_event(
            Event::Key(key),
            &mut input,
            &mut cursor,
            Dispatch::default(),
            &ModalKeys::default(),
            &SheetKeys::default(),
            &SceneKeys::default(),
            &mut drag,
        )
    }
    fn alt(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT)
    }
    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    for (key, expected) in [
        (alt('0'), InputAction::NavigateDashboard),
        (alt(','), InputAction::NavigateSettings),
        (alt('w'), InputAction::CloseTab),
        (alt('t'), InputAction::CreateNewSession),
        (alt('o'), InputAction::OpenNotices),
        (alt('s'), InputAction::OpenSessions),
        (ctrl('q'), InputAction::OpenQueue),
        (ctrl('c'), InputAction::CtrlC),
        (
            KeyEvent::new(
                KeyCode::Char('p'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            ),
            InputAction::PaletteToggle,
        ),
        (
            KeyEvent::new(
                KeyCode::Char('c'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            ),
            InputAction::CopySelection,
        ),
        (
            KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT),
            InputAction::ToggleFocusPlane,
        ),
        (
            KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE),
            InputAction::OpenHelp,
        ),
    ] {
        assert_eq!(
            route(key),
            expected,
            "chord {key:?} reached the wrong action"
        );
    }
}

/// Every remappable global chord reaches an action.
///
/// The gap this closes: the declared binding (what the config can remap) and
/// `registered_global_action` (what the router can translate) are two tables, and a command in
/// the first but not the second is a chord that resolves in the keymap, passes
/// `every_global_binding_has_a_resolver_handler`, and still does nothing when pressed. `Alt-s`
/// shipped exactly that way for one revision.
///
/// Two commands are handled *before* the registry path by design, and are named here rather
/// than silenced by a wildcard:
/// - `OpenHelp` — `F1`/`Alt-h` is hardcoded early so it only fires when no overlay is up
///   (inside a dialog the key falls through to in-dialog guidance, ADR-0131 `[INV-HELP-03]`);
/// - `CancelOrBack` — `Esc` is arbitrated by the overlay/sheet/scene ladder, never by the
///   registry.
#[test]
fn every_remappable_global_chord_reaches_an_action() {
    use crate::shell::keymap::CommandId;

    let handled_before_the_registry = [CommandId::OpenHelp, CommandId::CancelOrBack];
    let dispatch = Dispatch::default();
    let mut checked = 0usize;
    for spec in crate::shell::keymap::all_commands() {
        // Only `Scope::Global` commands resolve as global chords; the composer's `Enter`,
        // `Tab` and `Ctrl-r` belong to a surface's own key scheme.
        if spec.scope != crate::shell::keymap::Scope::Global {
            continue;
        }
        let Some(binding) = spec.bindings.first().copied() else {
            continue;
        };
        if handled_before_the_registry.contains(&spec.id) {
            continue;
        }
        for chord in binding.keys() {
            checked += 1;
            assert!(
                crate::shell::input::router::registered_global_action(chord, &dispatch).is_some(),
                "{:?} has the remappable chord {} but the router cannot translate it: pressing \
                 it does nothing",
                spec.id,
                chord.display()
            );
        }
    }
    assert!(
        checked >= 10,
        "only {checked} remappable chords were checked: this gate would certify nothing"
    );
}
