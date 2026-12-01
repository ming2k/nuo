//! The Help card's disclosure, completeness, and typography contract
//! (ADR-0272 `[INV-HELP-05..07]`).
//!
//! These assert what a snapshot cannot: that `Now` admits a binding only when
//! its own declared precondition holds, that `All` is *complete* against the
//! verb and command tables rather than against a hand-written list, that both
//! columns only merge when the measurement proves they fit, and that no view
//! reintroduces a leading indent or a separator glyph.

use super::*;
use crate::shell::focus::FocusPlane;
use crate::shell::keymap::Availability;
use crate::shell::palette::verbs::{Requires, scene_verbs};
use crate::shell::surfaces::SceneKind;

fn line_text(line: &Line<'_>) -> String {
    line.spans.iter().map(|s| s.content.as_ref()).collect()
}

fn lines_text(lines: &[Line<'_>]) -> String {
    lines.iter().map(line_text).collect::<Vec<_>>().join("\n")
}

/// Render the whole frame buffer back to a string (rows joined by `\n`).
fn buffer_text(terminal: &graticule::TestTerminal) -> String {
    let buf = terminal.buffer();
    let area = buf.area();
    let mut out = String::new();
    for y in 0..area.height {
        let mut row = String::new();
        for x in 0..area.width {
            if let Some(cell) = buf.get(x, y) {
                row.push_str(cell.symbol.as_str());
            }
        }
        out.push_str(row.trim_end());
        out.push('\n');
    }
    out
}

/// A frame context for `scene` with everything a chat scene normally has.
fn ctx(scene: SceneKind) -> PaletteContext {
    let mut ctx = PaletteContext {
        has_messages: true,
        ..PaletteContext::default()
    };
    ctx.state.scene = scene;
    ctx.state.has_session = true;
    ctx.focus = FocusPlane::Composer;
    ctx.tabs = (0..1)
        .map(|index| crate::shell::palette::context::TabRef {
            index,
            label: "thread".to_string(),
            key: format!("tab:thread:{index}"),
            active: true,
        })
        .collect();
    ctx
}

fn now_text(ctx: &PaletteContext) -> String {
    lines_text(&build_help_lines(ctx, 60, &Theme::default()))
}

fn all_text(ctx: &PaletteContext) -> String {
    lines_text(&build_reference_lines(ctx, 90, &Theme::default()))
}

// ------------------------------------------------------------------ [05] gating

#[test]
fn now_hides_every_verb_whose_precondition_is_unmet() {
    // A fresh single-tab thread with an empty transcript and an idle round:
    // every precondition the chat scene declares is false.
    let mut fresh = ctx(SceneKind::Thread);
    fresh.has_messages = false;
    fresh.tabs.truncate(1);
    fresh.state.is_responding = false;
    let text = now_text(&fresh);

    for group in scene_verbs(SceneKind::Thread) {
        for verb in group.iter() {
            if verb.requires == Requires::Nothing {
                continue;
            }
            assert!(
                !text.contains(verb.title),
                "`{}` requires {:?} and must not appear on a fresh card:\n{text}",
                verb.title,
                verb.requires
            );
        }
    }
}

#[test]
fn now_admits_a_verb_once_its_precondition_holds() {
    let mut running = ctx(SceneKind::Thread);
    running.state.is_responding = true;
    let text = now_text(&running);
    assert!(text.contains("Toggle steer / follow-up"), "{text}");
    assert!(text.contains("Interrupt the running round"), "{text}");

    // The same card with the round idle loses both again.
    let mut idle = ctx(SceneKind::Thread);
    idle.state.is_responding = false;
    let idle_text = now_text(&idle);
    assert!(
        !idle_text.contains("Toggle steer / follow-up"),
        "{idle_text}"
    );
}

#[test]
fn now_never_lists_a_binding_that_cannot_act() {
    // The invariant stated as one loop over every scene and every focus plane.
    for scene in [
        SceneKind::Thread,
        SceneKind::Subagent,
        SceneKind::CommandLog,
        SceneKind::Diff,
        SceneKind::Dashboard,
        SceneKind::Settings,
    ] {
        for focus in [FocusPlane::Composer, FocusPlane::Transcript] {
            for responding in [false, true] {
                let mut probe = ctx(scene);
                probe.focus = focus;
                probe.state.is_responding = responding;
                let text = now_text(&probe);
                for group in scene_verbs(scene) {
                    for verb in group.iter() {
                        if verb.requires.check(&probe) == Availability::Available {
                            continue;
                        }
                        assert!(
                            !text.contains(verb.title),
                            "{scene:?}/{focus:?}/responding={responding}: `{}` cannot act but \
                             was listed:\n{text}",
                            verb.title
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn now_says_where_to_go_instead_of_showing_a_dead_binding() {
    // With nothing highlighted, `y`/`v` cannot act — so the card omits them and
    // still teaches how to get there, rather than leaving the reader stuck.
    let mut no_entry = ctx(SceneKind::Thread);
    no_entry.focus = FocusPlane::Transcript;
    no_entry.state.has_focused_entry = false;
    let text = now_text(&no_entry);
    assert!(!text.contains("Copy entry"), "{text}");
    assert!(text.contains("Highlight previous entry"), "{text}");
    assert!(text.contains("Highlight next entry"), "{text}");
}

// ------------------------------------------------------------- [06] completeness

/// `All` is a view of the declaration, not a second copy of it.
#[test]
fn all_lists_every_keycap_bearing_verb_of_the_scene() {
    for scene in [
        SceneKind::Thread,
        SceneKind::Subagent,
        SceneKind::CommandLog,
        SceneKind::Diff,
        SceneKind::Dashboard,
        SceneKind::Settings,
    ] {
        let probe = ctx(scene);
        let text = all_text(&probe);
        for group in scene_verbs(scene) {
            for verb in group.iter() {
                let Some(keycap) = verb.effective_keycap(&probe) else {
                    continue;
                };
                let Some(shown) = chord(keycap) else {
                    continue;
                };
                assert!(
                    text.contains(&shown),
                    "{scene:?}: `{}` is bound to `{shown}` but `All` never prints that chord:\n{text}",
                    verb.title
                );
            }
        }
    }
}

/// Every bound registry command reaches `All`, with the chord that fires.
#[test]
fn all_lists_every_bound_registry_command() {
    let probe = ctx(SceneKind::Thread);
    let text = all_text(&probe);
    for spec in all_commands() {
        let bound = probe
            .global_keys
            .effective_binding_display(spec.id)
            .or_else(|| spec.bindings.first().copied());
        let Some(shown) = bound.and_then(Binding::display) else {
            continue;
        };
        assert!(
            text.contains(&shown),
            "`{}` is bound to `{shown}` but `All` never prints that chord:\n{text}",
            spec.label
        );
    }
}

/// Slash discoverability is the union of the routing table and the registry, so
/// a new client route or command alias is listed without editing the card.
#[test]
fn reference_lists_every_canonical_slash() {
    let text = all_text(&ctx(SceneKind::Thread));
    for route in crate::shell::action_routes::ROUTES {
        // A retired row is a refusal, not a spelling: the index teaches what can be typed,
        // and the guidance a refusal carries is printed where the draft was refused.
        if matches!(
            route.source,
            crate::shell::action_routes::RouteSource::Retired { .. }
        ) {
            continue;
        }
        let slash = route.canonical();
        if slash.is_empty() || slash.contains(' ') {
            continue;
        }
        assert!(
            text.contains(slash),
            "`{slash}` missing from the index:\n{text}"
        );
    }
    // Multi-word spellings keep their arguments visible instead of being
    // folded into a single-word index.
    for slash in ["/queue block", "/queue clear", "/permissions clear"] {
        assert!(
            text.contains(slash),
            "`{slash}` is routed but missing from the index:\n{text}"
        );
    }

    // These are client-owned routes over this thread's own state — the spellings an index
    // built from the registry alone missed, and the ones ADR-0287's ladder left standing.
    for slash in ["/focus", "/history", "/queue", "/redraw"] {
        assert!(
            text.contains(slash),
            "`{slash}` is routed but missing from the index:\n{text}"
        );
    }
}

/// The card can name itself: `F1` is a registry command too, so the reader can
/// see how to get back here instead of only how to leave.
#[test]
fn all_lists_the_help_command_itself() {
    let text = all_text(&ctx(SceneKind::Thread));
    assert!(text.contains("F1"), "help chord missing:\n{text}");
    assert!(text.contains("Help"), "help command missing:\n{text}");
}

/// A remap moves the painted chord, everywhere, with no second copy to update.
#[test]
fn all_and_now_follow_the_live_keymap() {
    let mut probe = ctx(SceneKind::Thread);
    probe.has_input_history = true;
    let mut surface_map = std::collections::HashMap::new();
    surface_map.insert("open_history".to_string(), "alt-b".to_string());
    probe.surface_keys = crate::shell::keymap::SurfaceOverrides::from_config(&surface_map);

    let now = now_text(&probe);
    assert!(now.contains("Alt-b"), "the remap must reach `Now`:\n{now}");
    assert!(
        !now.contains("Ctrl-r"),
        "the old chord must be gone:\n{now}"
    );
    let all = all_text(&probe);
    assert!(all.contains("Alt-b"), "the remap must reach `All`:\n{all}");
}

// ------------------------------------------------------------- [03] one chord

/// Split a painted row into its key cell and the rest.
fn key_cell(raw: &str) -> Option<&str> {
    let first = raw.split("  ").next()?;
    (!first.is_empty()).then_some(first)
}

#[test]
fn every_row_carries_exactly_one_canonical_chord() {
    // `[INV-PLANE-03]`: no `t, Alt-t`, no `Esc, q`, no `↑ / ↓, j / k`. A key
    // cell is one chord. The one legitimate comma is `Alt-,` — a comma *is* the
    // chord — so the banned shape is a comma used as a **separator**: a comma
    // followed by a space and another key.
    for scene in [
        SceneKind::Thread,
        SceneKind::CommandLog,
        SceneKind::Diff,
        SceneKind::Subagent,
    ] {
        for reference in [false, true] {
            let lines = if reference {
                build_reference_lines(&ctx(scene), 90, &Theme::default())
            } else {
                build_help_lines(&ctx(scene), 90, &Theme::default())
            };
            for line in &lines {
                let raw = line_text(line);
                let Some(cell) = key_cell(&raw) else { continue };
                assert!(
                    !cell.contains(", "),
                    "dual-chord key cell `{cell}` in {scene:?}:\n{raw}"
                );
                // `A / B` is allowed and must read as two *verbs*, not as two
                // spellings of one. The banned shape (`t, Alt-t`) is a comma
                // list, which the check above already rejects; what remains to
                // police is that a pair is not padded with filler.
                for half in cell.split(" / ") {
                    assert_eq!(
                        half.trim(),
                        half,
                        "padded key half `{half}` in {cell} in {scene:?}:\n{raw}"
                    );
                }
            }
        }
    }
}

// ----------------------------------------------------------------- typography

/// In the two-column layout only a row's *own* cell starts at column 0; a
/// right-hand cell is padded by design, and a row that exists only on the right
/// is padded from the left column's measured width. What must not happen is a
/// body whose left column is globally indented — so the header, and every row
/// that has a left cell, start at 0.

// ----------------------------------------------------------------- typography

#[test]
fn zero_indentation_and_zero_middle_dot_across_every_scene_and_view() {
    let theme = Theme::default();
    for scene in [
        SceneKind::Thread,
        SceneKind::Subagent,
        SceneKind::Dashboard,
        SceneKind::Settings,
        SceneKind::CommandLog,
        SceneKind::Diff,
    ] {
        for reference in [false, true] {
            let probe = ctx(scene);
            // 44 forces `All` to stack, so every line is a first-column line
            // and "no leading indent" is checkable without the second column's
            // deliberate offset confusing it.
            let lines = if reference {
                build_reference_lines(&probe, 44, &theme)
            } else {
                build_help_lines(&probe, 44, &theme)
            };
            for line in &lines {
                let raw = line_text(line);
                assert!(
                    !raw.contains('\u{00B7}'),
                    "prohibited separator glyph in {scene:?} (all={reference}): {raw:?}"
                );
                if !raw.is_empty() {
                    assert!(
                        !raw.starts_with(' '),
                        "unexpected leading indent in {scene:?} (all={reference}): {raw:?}"
                    );
                }
            }
        }
    }
}

/// The reference is one column, flush left at every width.
#[test]
fn reference_starts_flush_left_in_one_column() {
    let theme = Theme::default();
    for scene in [SceneKind::Thread, SceneKind::Subagent, SceneKind::Diff] {
        let probe = ctx(scene);
        let painted: Vec<String> = build_reference_lines(&probe, 92, &theme)
            .iter()
            .map(line_text)
            .collect();
        for raw in painted.iter().filter(|raw| !raw.is_empty()) {
            assert!(
                !raw.starts_with(' '),
                "{scene:?}: a reference line is indented: {raw:?}"
            );
        }
    }
}

#[test]
fn reference_names_the_tab_global_and_slash_sections_at_every_width() {
    let theme = Theme::default();
    let probe = ctx(SceneKind::Thread);
    for width in [44, 90, 120] {
        let text = lines_text(&build_reference_lines(&probe, width, &theme));
        assert!(text.contains("Tabs"), "{width}: {text}");
        assert!(text.contains("Global"), "{width}: {text}");
        assert!(text.contains("Slash"), "{width}: {text}");
        assert!(text.contains("Alt-1..9"), "{width}: {text}");
    }
}

// -------------------------------------------------------------- [07] chrome

#[test]
fn footer_never_degrades_to_the_f1_overflow_token() {
    for width in 12u16..=120 {
        for overflows in [false, true] {
            for can_open in [false, true] {
                let hints = footer_hints(width as usize, overflows, can_open);
                assert!(!hints.is_empty());
                let painted =
                    nuo_ui_primitives::primitives::modal_footer_text(&hints, width as usize);
                assert!(
                    !painted.contains("F1 more"),
                    "at width {width} the footer fell back to the overflow token: {painted:?}"
                );
                assert!(
                    painted.contains("close"),
                    "at width {width} the dismissal disappeared: {painted:?}"
                );
            }
        }
    }
}

#[test]
fn narrow_terminal_paints_the_card_whole() {
    let probe = ctx(SceneKind::Thread);
    for _ in [false, true] {
        let mut terminal =
            graticule::TestTerminal::new(nuo_ui_primitives::design::MIN_TERMINAL_COLS, 24);
        let mut scroll = 0;
        terminal.draw(|f| {
            draw_help_modal(f, &probe, &mut scroll, &Theme::default());
        });
        let screen = buffer_text(&terminal);
        assert!(!screen.contains("F1 more"), "{screen}");
        assert!(screen.contains("close"), "{screen}");
        assert!(!screen.contains('\u{00B7}'), "{screen}");
    }
}

#[test]
fn footer_offers_the_reference_only_when_it_can_open() {
    let closed = footer_hints(60, false, false);
    let open = footer_hints(60, false, true);
    assert!(open.iter().any(|h| h.key == "→" && h.label == "full help"));
    assert!(!closed.iter().any(|h| h.key == "→"));
    // `Tab` is the composer's steer verb and is printed on the card, so it can
    // never also be a card action.
    assert!(!open.iter().chain(closed.iter()).any(|h| h.key == "Tab"));
}

#[test]
fn help_modal_renders_compactly_and_drops_the_retired_click_hint() {
    let mut terminal = graticule::TestTerminal::new(100, 40);
    let mut scroll = 0;
    let mut fresh = ctx(SceneKind::Thread);
    fresh.has_messages = false;
    let mut bounds = Rect::default();
    terminal.draw(|f| {
        bounds = draw_help_modal(f, &fresh, &mut scroll, &Theme::default());
    });
    assert!(
        bounds.height <= 16,
        "the contextual card must stay short, got {}",
        bounds.height
    );
    let screen = buffer_text(&terminal);
    assert!(!screen.contains("Key/Click"), "{screen}");
    assert!(screen.contains("full help"), "{screen}");
    // Nothing overflowed, so nothing may advertise scrolling.
    assert!(!screen.contains("scroll"), "{screen}");
}

/// The subtitle reads the authentic title and never a random id fragment
/// (ADR-0268: UUID-free chrome).
#[test]
fn subtitle_uses_the_thread_title_or_the_scene_alone() {
    let mut titled = ctx(SceneKind::Thread);
    titled.thread_label = Some("fix auth retry".to_string());
    assert_eq!(subtitle(&titled), "Thread  fix auth retry");

    let mut untitled = ctx(SceneKind::Thread);
    untitled.thread_label = None;
    assert_eq!(subtitle(&untitled), "Thread");

    // A non-ASCII title must not be sliced by bytes anywhere on the path.
    let mut unicode = ctx(SceneKind::Thread);
    unicode.thread_label = Some("修复登录".to_string());
    assert_eq!(subtitle(&unicode), "Thread  修复登录");

    // Sanity: no id tail survives in any shape.
    assert!(!subtitle(&titled).contains('#'));
}

/// Every dialog with a verb table reaches the reference, so the page is a
/// catalog of the whole terminal, not only the scene the reader came from.
#[test]
fn reference_lists_every_dialog_with_verbs() {
    let text = all_text(&ctx(SceneKind::Thread));
    for dialog in crate::shell::surfaces::DialogKind::ALL {
        let verbs = crate::shell::palette::verbs::dialog_verbs(dialog);
        if verbs.is_empty() {
            continue;
        }
        assert!(
            text.contains(dialog.label()),
            "dialog {:?} is missing from the reference:\n{text}",
            dialog
        );
    }
}

/// The reference explains an unmet precondition instead of hiding the verb.
#[test]
fn reference_shows_the_reason_a_verb_cannot_act() {
    let mut probe = ctx(SceneKind::Thread);
    probe.focus = FocusPlane::Transcript;
    probe.state.has_focused_entry = false;
    let text = all_text(&probe);
    assert!(text.contains("Copy entry"), "{text}");
    assert!(
        text.contains("highlight an entry first (Ctrl-p)"),
        "the reference must explain the unmet precondition:\n{text}"
    );
}
