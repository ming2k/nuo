//! The composer ⇄ transcript crossing must be **visible in both directions**
//! (ADR-0145 `[INV-FOCUS-04]`).
//!
//! The regression these tests lock: the composer answered "the keyboard is here"
//! with a bright panel and answered "it left" by recessing that panel, but the
//! transcript answered nothing at all until an entry happened to be highlighted —
//! and even then only with a foreground tint that vanished on an expanded step.
//! `Shift-Tab` therefore had one visible half, and the plane the keyboard arrived
//! in looked exactly like the plane it was not in.
//!
//! The first fix overshot: a tinted rail down both gutter columns plus a full-width
//! band behind the highlighted entry's header. The second fix got the scale right
//! (a page lift plus a one-cell marker) but the **extent** wrong: it lifted only
//! `transcript_area`, so the head band and the footer stack kept the old page tone.
//! One screen then carried three page levels separated by two full-width hard edges
//! with no glyph to explain either, and the composer panel — whose inactive tone is
//! only a hair above the page — ended up nearly fused with the body above it instead
//! of clearly recessed beneath it.
//!
//! The design under test lifts **the whole frame** by one quiet step and adds one
//! marker cell in the highlighted entry's gutter. Every assertion below is on the
//! painted grid rather than on the flags that feed it, and the two that matter most
//! are the seam tests: no row anywhere on the frame may be left at the old tone.

// Integration test target: assertions fail by panicking, so the production no-panic
// lints are meaningless here (the exemption ends at the test boundary).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use nuo_view::disclosure::Interaction;
use nuo_view::model::document::{MessageKind, TranscriptMessage};

/// A finished tool step, expanded or not.
fn step(name: &str, expanded: bool) -> TranscriptMessage {
    let mut m = TranscriptMessage::tool_step("call_1", name, r#"{"path":"a.rs"}"#);
    if let MessageKind::ToolStep {
        output,
        expanded: exp,
        status,
        ..
    } = &mut m.kind
    {
        *output = Some("ok".to_string());
        *exp = expanded;
        *status = nuo_view::model::document::ToolStepStatus::Ok;
    }
    m
}

struct Painted {
    terminal: graticule::TestTerminal,
}

/// Paint the whole stage (head band + body + footer stack + composer panel) for one
/// keyboard-ownership state.
///
/// The composer is drawn here because it is part of the same frame: the defect was
/// a *relationship* between the body and its chrome, so a fixture that painted only
/// the body could not have caught it.
fn paint(
    messages: &[TranscriptMessage],
    plane: FocusPlane,
    focused_entry: Option<nuo_view::model::layout::InteractiveTarget>,
) -> Painted {
    paint_with_theme(
        &Theme::default(),
        messages,
        plane,
        focused_entry,
        &SelectionState::None,
    )
}

/// Every theme the shipped scheme table exposes, so the painted-grid assertions cover
/// real palettes instead of only `zen`.
///
/// The lift is derived from each palette's own channel headroom, so a scheme whose
/// page sits close to its bands gets a *different* magnitude — and the question "does
/// the frame survive the lift" has a different answer on each. Covering one palette
/// would leave the derivation untested exactly where it does the most work.
fn shipped_schemes() -> Vec<Theme> {
    let custom = nuo_ui_primitives::color_scheme::ColorSchemeConfig::default();
    nuo_ui_primitives::theme::COLOR_SCHEMES
        .iter()
        .map(|scheme| Theme::from_color_scheme(&scheme.id, &custom))
        .collect()
}

/// Paint one frame with a caller-supplied theme and selection.
fn paint_with_theme(
    theme: &Theme,
    messages: &[TranscriptMessage],
    plane: FocusPlane,
    focused_entry: Option<nuo_view::model::layout::InteractiveTarget>,
    selection: &SelectionState,
) -> Painted {
    paint_detailed(theme, messages, plane, focused_entry, selection).0
}

fn paint_detailed(
    theme: &Theme,
    messages: &[TranscriptMessage],
    plane: FocusPlane,
    focused_entry: Option<nuo_view::model::layout::InteractiveTarget>,
    selection: &SelectionState,
) -> (Painted, StageRender) {
    let theme = *theme;
    let mut terminal = graticule::TestTerminal::new(80, 24);
    let mut render_out = None;
    terminal.draw(|f| {
        let mut layout_map = LayoutMap::new();
        let render = draw_transcript(
            f,
            &mut layout_map,
            TranscriptProps {
                messages,
                scroll: 0,
                selection,
                cell_selection: None,
                subagent_bar: None,
                hovered_step: None,
                focused_entry,
                layout: nuo_view::layout::Strategy::default(),
                height_cache: None,
                stage: stage_props(&theme, plane),
            },
        );
        // The footer slot's own surfaces, drawn exactly as the shell draws them.
        let mut input_scroll = 0usize;
        if render.input_rect.height > 0 {
            crate::shell::composer::draw_composer(
                crate::shell::composer::ComposerProps {
                    frame: f,
                    input_rect: render.input_rect,
                    theme: render.paint.theme(),
                    layout_map: &mut layout_map,
                    input_scroll: &mut input_scroll,
                    selection,
                },
                crate::shell::composer::ComposerText {
                    input: "draft",
                    byte_cursor: 5,
                },
                plane == FocusPlane::Composer,
                false,
                false,
                0,
                0,
                crate::shell::composer_hints::ComposerHints::default(),
            );
        }
        if render.hint_rect.height > 0 {
            draw_model_bar(
                f,
                render.hint_rect,
                ModelBarProps {
                    current_model: "mock-model",
                    model_label: Some("Mock"),
                    model_available: true,
                    provider_name: None,
                    reasoning_effort: None,
                    context_tokens: None,
                    context_window: 0,
                    cost_nano_usd: None,
                },
                render.paint.theme(),
                ModelBarKeys::default(),
            );
        }
        render_out = Some(render);
    });
    (
        Painted { terminal },
        render_out.expect("draw_transcript returns"),
    )
}

/// The stage props every fixture shares: a head band, a footer stack, and the plane
/// under test.
///
/// Borrows the caller's palette rather than leaking one: `Theme` is `Copy` and small,
/// so a fixture can own it on the stack, and a `Box::leak` per fixture would be a
/// test-only memory leak that also hid the lifetime the real props have.
fn stage_props(theme: &Theme, plane: FocusPlane) -> StageProps<'_> {
    StageProps {
        backoff: None,
        activity: "",
        awaiting_permission: false,
        spinner_phase: 0,
        input: "draft",
        chrome_hidden: false,
        queue_bar: QueueBarProps {
            items: &[],
            blocked: false,
            expand_key: Some(crate::shell::keymap::Key::CTRL_Q),
        },
        tasks_bar: Default::default(),
        interrupt_key: None,
        page_hints: None,
        tab_bar: None,
        thread_context: None,
        round_started_at: None,
        focus_plane: plane,
        theme,
    }
}

/// The page tone a frame paints with for this keyboard state.
///
/// The lift arrives through the **theme** (ADR-0145, amended), not through a
/// post-pass restyle, so the expected value is the lifted theme's own surface — which
/// is also the faithful statement of the design: the frame's page *is* that tone while
/// the transcript plane owns the keyboard.
fn page_tone(theme: &Theme, plane: FocusPlane) -> graticule::Color {
    nuo_view::focus_plane::FramePaint::resolve(theme, plane)
        .theme()
        .surface()
}

fn lum(c: graticule::Color) -> f32 {
    match c {
        graticule::Color::Rgb(r, g, b) => 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32,
        _ => 0.0,
    }
}

/// Every background colour present in one row, left to right.
fn row_backgrounds(painted: &Painted, y: u16) -> Vec<graticule::Color> {
    let width = painted.terminal.buffer().area().width;
    (0..width)
        .map(|x| painted.terminal.buffer().get(x, y).unwrap().style.bg)
        .collect()
}

/// Rows whose **whole** width carries one background tone — i.e. an unbroken
/// surface, as opposed to a row with content bands sitting on the page.
fn rows_painted_entirely(painted: &Painted, tone: graticule::Color) -> Vec<u16> {
    let height = painted.terminal.buffer().area().height;
    (0..height)
        .filter(|&y| row_backgrounds(painted, y).iter().all(|bg| *bg == tone))
        .collect()
}

/// Every cell on the frame carrying `tone`, as `(x, y)`.
fn cells_with_bg(painted: &Painted, tone: graticule::Color) -> Vec<(u16, u16)> {
    let b = painted.terminal.buffer();
    let mut out = Vec::new();
    for y in 0..b.area().height {
        for x in 0..b.area().width {
            if b.get(x, y).unwrap().style.bg == tone {
                out.push((x, y));
            }
        }
    }
    out
}

/// `Shift-Tab` must change something the user can *see* on the side the keyboard
/// arrives at — not only on the side it leaves — and that something must be the
/// frame's page, because a page-level state is a pixel-level fact.
#[test]
fn crossing_lifts_the_whole_frame() {
    let theme = Theme::default();
    let messages = vec![step("read", false)];

    let composer_plane = paint(&messages, FocusPlane::Composer, None);
    let transcript_plane = paint(&messages, FocusPlane::Transcript, None);

    let lifted_page = page_tone(&theme, FocusPlane::Transcript);
    assert_ne!(lifted_page, theme.surface());

    let washed = rows_painted_entirely(&transcript_plane, lifted_page);
    assert!(
        washed.len() >= 15,
        "the frame must lift while the transcript owns the keyboard — a band-scoped \
         lift leaves most rows on the old tone (found {} fully-lifted rows)",
        washed.len()
    );
    assert_eq!(
        rows_painted_entirely(&composer_plane, lifted_page),
        Vec::<u16>::new(),
        "the lift is a transcript-plane state, never permanent decoration"
    );
    assert!(
        !rows_painted_entirely(&composer_plane, theme.surface()).is_empty(),
        "on the composer plane the frame stays on the page tone"
    );
}

/// **No seam.** Not one row of the frame may be left on the old page tone while the
/// transcript plane owns the keyboard.
///
/// This is the assertion that would have caught the band-scoped lift: the head band
/// and the footer stack were painted from the unlifted theme, so their rows were
/// entirely `theme.surface()` while the body was not. A single fully-old-page row is
/// therefore a hard edge somewhere on the screen — and on this frame the composer
/// panel made it worse than a seam, because a *recessed* panel left unlifted sits
/// above the lifted page.
#[test]
fn no_row_of_the_frame_is_left_on_the_unlifted_page() {
    let theme = Theme::default();
    let messages = vec![step("read", true)];
    let transcript_plane = paint(&messages, FocusPlane::Transcript, None);

    let stale = rows_painted_entirely(&transcript_plane, theme.surface());
    assert!(
        stale.is_empty(),
        "rows {stale:?} are still painted on the unlifted page while the transcript \
         plane owns the keyboard — every one of them is a hard edge"
    );

    // And the whole screen is one page tone plus the bands that legitimately sit on
    // it: the lifted page must still be the dominant background by a wide margin.
    let lifted_page = page_tone(&theme, FocusPlane::Transcript);
    let lifted_cells = cells_with_bg(&transcript_plane, lifted_page).len();
    let total = transcript_plane.terminal.buffer().area().width as usize
        * transcript_plane.terminal.buffer().area().height as usize;
    assert!(
        lifted_cells * 2 > total,
        "the lifted page must own the frame ({lifted_cells}/{total} cells)"
    );
}

/// The lift must reach the **interior** of every region, not just a margin: the
/// original rail cue tinted two gutter columns and left the middle of the viewport
/// exactly as it was, so the cue lived where nobody was reading.
#[test]
fn lift_reaches_the_column_the_reader_is_reading_and_the_chrome_around_it() {
    let theme = Theme::default();
    let messages = vec![step("read", false)];
    let (painted, render) = paint_detailed(
        &theme,
        &messages,
        FocusPlane::Transcript,
        None,
        &SelectionState::None,
    );
    let page = page_tone(&theme, FocusPlane::Transcript);
    let width = painted.terminal.buffer().area().width;

    let y = rows_painted_entirely(&painted, page)[0];
    for x in [0, 2, width / 2, width - 3, width - 1] {
        assert_eq!(
            painted.terminal.buffer().get(x, y).unwrap().style.bg,
            page,
            "column {x} of row {y} must be part of the lifted frame"
        );
    }

    // The head band's own tone moved with it: the raised rung a TabBar/SceneBar
    // paints is `Theme::raised()`, and it must be the *lifted* raised rung.
    if let Some(rect) = render.tab_bar_rect.or(render.scene_bar_rect) {
        let head = painted.terminal.buffer().get(rect.x + 1, rect.y).unwrap();
        assert!(
            head.style.bg != theme.raised(),
            "the head band must not keep the unlifted raised tone (row {})",
            rect.y
        );
    }
}

/// Content bands inside the frame keep their **elevation**, which is the property the
/// lift has to preserve.
///
/// An earlier version of this test asserted that a code band's background was
/// *exactly* `code_surface()` after the lift, and that assertion was the bug: it
/// locked the band's absolute tone, so an implementation that raised the page to meet
/// the band passed while eating more than half of the elevation — the document
/// flattened into a single slab. What matters is the step above the page.
#[test]
fn lift_preserves_the_relative_step_of_a_content_band() {
    let theme = Theme::default();
    let messages = vec![step("read", true)];

    // Locate the code band in the **blurred** frame, where its tone is the token
    // itself, then sample the same cells in the focused frame.
    let blurred = paint(&messages, FocusPlane::Composer, None);
    let focused = paint(&messages, FocusPlane::Transcript, None);
    let code = theme.code_surface();
    let mut sampled = 0usize;
    for y in 0..blurred.terminal.buffer().area().height {
        for x in 0..blurred.terminal.buffer().area().width {
            if blurred.terminal.buffer().get(x, y).unwrap().style.bg != code {
                continue;
            }
            sampled += 1;
            let before = lum(code) - lum(theme.surface());
            let after = lum(focused.terminal.buffer().get(x, y).unwrap().style.bg)
                - lum(page_tone(&theme, FocusPlane::Transcript));
            assert!(
                (after - before).abs() < 1.5,
                "({x},{y}): the code band must keep its {before:.1}-unit elevation \
                 (now {after:.1})"
            );
        }
    }
    assert!(sampled > 0, "an expanded read step must render a code band");
}

/// A **sent-message panel** inside the transcript must keep its elevation after the
/// page is lifted.
#[test]
fn lift_keeps_the_sent_message_panel_raised_above_the_page() {
    let theme = Theme::default();
    let messages = vec![
        TranscriptMessage::new(nuo_tool::Role::User, "please refactor this")
            .with_round(1)
            .with_sent_at_ms(1_700_000_000_000),
        step("read", false),
    ];

    let blurred = paint(&messages, FocusPlane::Composer, None);
    let focused = paint(&messages, FocusPlane::Transcript, None);
    let panel = theme.user_surface();
    let mut sampled = 0usize;
    for y in 0..blurred.terminal.buffer().area().height {
        for x in 0..blurred.terminal.buffer().area().width {
            if blurred.terminal.buffer().get(x, y).unwrap().style.bg != panel {
                continue;
            }
            sampled += 1;
            let before = lum(panel) - lum(theme.surface());
            let after = lum(focused.terminal.buffer().get(x, y).unwrap().style.bg)
                - lum(page_tone(&theme, FocusPlane::Transcript));
            assert!(
                (after - before).abs() < 1.5,
                "({x},{y}): the sent-message panel must keep its {before:.1}-unit \
                 elevation above the page (now {after:.1})"
            );
        }
    }
    assert!(sampled > 0, "a user message must paint its panel surface");
}

/// The composer panel keeps its **rung** across the crossing: both of its tones moved
/// with the page, so its separation from the page is unchanged.
///
/// This is the specific defect the band-scoped lift produced. The page rose while the
/// composer panel stayed at its absolute tone, so the recessed (`inactive`) panel ended
/// up only a couple of units above the page and nearly fused with the *body* directly
/// above it — the composer stopped reading as recessed chrome. A translation of the
/// whole frame is what keeps the panel's rung where the design put it.
#[test]
fn the_composer_panel_keeps_its_rung_across_the_crossing() {
    let base = Theme::default();
    let frame_paint = nuo_view::focus_plane::FramePaint::resolve(&base, FocusPlane::Transcript);
    let frame_theme = frame_paint.theme();
    // Both states moved with the page, so their own separation is unchanged.
    let before = lum(base.input_surface()) - lum(base.input_surface_inactive());
    let after = lum(frame_theme.input_surface()) - lum(frame_theme.input_surface_inactive());
    assert!(
        (after - before).abs() < 1.5,
        "the composer's two states must keep their {before:.1}-unit separation \
         (now {after:.1})"
    );
    // And each keeps its distance from the page, which is the relationship the
    // band-scoped lift compressed: the recessed panel used to sit 9 units above the
    // page and only 3 above the lifted one, i.e. it nearly fused with the body.
    for (label, tone) in [
        ("inactive", base.input_surface_inactive()),
        ("active", base.input_surface()),
    ] {
        let sampled = match tone {
            graticule::Color::Rgb(..) => tone,
            other => other,
        };
        let before = lum(sampled) - lum(base.surface());
        let shifted = match sampled {
            graticule::Color::Rgb(r, g, b) => {
                let d = base.focus_lift_delta().expect("zen carries a lift");
                let f = |c: u8, d: i16| (c as i16 + d).clamp(0, 255) as u8;
                graticule::Color::Rgb(f(r, d[0]), f(g, d[1]), f(b, d[2]))
            }
            other => other,
        };
        let after = lum(shifted) - lum(base.focus_lift());
        assert!(
            (after - before).abs() < 1.5,
            "the {label} composer panel must keep its {before:.1}-unit distance from \
             the page (now {after:.1})"
        );
    }
}

/// The crossing is visible even with **no entry highlighted**, which is exactly where
/// `Shift-Tab` lands — and that visibility must not come from tinting a row the
/// keyboard is not on.
#[test]
fn browse_focus_paints_no_entry_marker() {
    let theme = Theme::default();
    let messages = vec![step("read", false)];
    let transcript_plane = paint(&messages, FocusPlane::Transcript, None);

    let glyph = theme.entry_marker_glyph();
    let baked = (0..transcript_plane.terminal.buffer().area().height).any(|y| {
        (0..transcript_plane.terminal.buffer().area().width)
            .any(|x| transcript_plane.terminal.buffer().get(x, y).unwrap().symbol == glyph)
    });
    assert!(
        !baked,
        "browse focus must not mark an arbitrary entry: nothing is highlighted"
    );
}

/// The highlighted entry gets exactly one **marker cell**, in its reserved gutter —
/// not a band under its text.
#[test]
fn focused_entry_is_marked_with_one_gutter_cell() {
    let theme = Theme::default();
    let messages = vec![step("read", false)];
    let target = nuo_view::model::layout::InteractiveTarget::tool_step(0);

    let composer_plane = paint(&messages, FocusPlane::Composer, Some(target));
    let transcript_plane = paint(&messages, FocusPlane::Transcript, Some(target));

    let marker = theme.entry_marker_glyph();
    let marker_cells = |p: &Painted| -> Vec<(u16, u16)> {
        let b = p.terminal.buffer();
        let mut cells = Vec::new();
        for y in 0..b.area().height {
            for x in 0..b.area().width {
                if b.get(x, y).unwrap().symbol == marker {
                    cells.push((x, y));
                }
            }
        }
        cells
    };

    assert_eq!(
        marker_cells(&composer_plane),
        Vec::new(),
        "the composer plane must not mark a transcript entry"
    );
    let cells = marker_cells(&transcript_plane);
    assert_eq!(
        cells.len(),
        1,
        "the marker is one cell, not a row: {cells:?}"
    );

    // It sits in the reserved gutter, immediately beside the content band.
    let (x, _) = cells[0];
    assert!(
        x < TRANSCRIPT_H_INSET,
        "the marker belongs in the pane gutter (x={x}), never over content"
    );
}

/// The marker sits on the **lifted** page, so it can never punch an unlifted notch
/// into the frame.
///
/// The earlier shape painted the marker from the base theme and suppressed the
/// gutter fallback by asking the same base theme again — so the marker's background
/// was the pre-lift page. One cell of old page in an otherwise lifted frame is a
/// visible speck, and it is exactly the class of artifact this amendment removes.
#[test]
fn the_marker_sits_on_the_lifted_page() {
    let theme = Theme::default();
    let messages = vec![step("read", false)];
    let target = nuo_view::model::layout::InteractiveTarget::tool_step(0);
    let (painted, render) = paint_detailed(
        &theme,
        &messages,
        FocusPlane::Transcript,
        Some(target),
        &SelectionState::None,
    );

    let marker = theme.entry_marker_glyph();
    let cell = (0..painted.terminal.buffer().area().height)
        .find_map(|y| {
            (0..painted.terminal.buffer().area().width)
                .find(|&x| painted.terminal.buffer().get(x, y).unwrap().symbol == marker)
                .map(|x| (x, y))
        })
        .expect("the focused entry must be marked");
    assert_eq!(
        painted
            .terminal
            .buffer()
            .get(cell.0, cell.1)
            .unwrap()
            .style
            .bg,
        render.paint.theme().surface(),
        "the marker cell must sit on the page the frame is actually on"
    );
}

/// The entry's own row keeps its composition: keyboard ownership must not recolour a
/// summary.
///
/// This is the invariant the band violated. A running step is the sharpest case — its
/// accent is the in-flight hue, and the band used to blend it toward the primary
/// foreground so it could be read against the band.
#[test]
fn marking_an_entry_does_not_recolour_its_summary() {
    let theme = Theme::default();
    let messages = vec![step("read", true)];
    let target = nuo_view::model::layout::InteractiveTarget::tool_step(0);

    let composer_plane = paint(&messages, FocusPlane::Composer, Some(target));
    let transcript_plane = paint(&messages, FocusPlane::Transcript, Some(target));

    let header_y = (0..transcript_plane.terminal.buffer().area().height)
        .find(|&y| {
            (0..transcript_plane.terminal.buffer().area().width).any(|x| {
                transcript_plane.terminal.buffer().get(x, y).unwrap().symbol
                    == theme.entry_marker_glyph()
            })
        })
        .expect("the focused entry must be marked");

    // Content columns must be identical on both planes: focus adds a gutter marker,
    // it may not recolor the summary.
    let summary_cells =
        |p: &Painted, y: u16| -> Vec<(String, graticule::Color, graticule::Modifier)> {
            (TRANSCRIPT_H_INSET..p.terminal.buffer().area().width)
                .map(|x| p.terminal.buffer().get(x, y).unwrap())
                // Background is *expected* to differ (that is the frame lift). Only
                // the glyph and its foreground are under test.
                .map(|c| (c.symbol.to_string(), c.style.fg, c.style.add))
                .collect()
        };
    assert_eq!(
        summary_cells(&composer_plane, header_y),
        summary_cells(&transcript_plane, header_y),
        "the crossing must not recolor the focused entry's header row"
    );
}

/// An **expanded** entry keeps its marker. The old affordance-hue cue was suppressed
/// exactly here — on the state where inspection actually happens — so the plane the
/// user was reading from had no focus signal at all.
#[test]
fn expanded_entry_keeps_its_marker() {
    let theme = Theme::default();
    let messages = vec![step("read", true)];
    let target = nuo_view::model::layout::InteractiveTarget::tool_step(0);

    let transcript_plane = paint(&messages, FocusPlane::Transcript, Some(target));
    let glyph = theme.entry_marker_glyph();
    let found = (0..transcript_plane.terminal.buffer().area().height).any(|y| {
        (0..transcript_plane.terminal.buffer().area().width)
            .any(|x| transcript_plane.terminal.buffer().get(x, y).unwrap().symbol == glyph)
    });
    assert!(
        found,
        "an expanded focused entry must still be marked: keyboard ownership is not a \
         disclosure fact"
    );
}

/// The two planes speak in the **same** channel: the composer's panel and the frame's
/// page are both background surfaces, and both are visibly off their blurred state.
#[test]
fn both_planes_announce_ownership_in_the_background_channel() {
    let theme = Theme::default();
    let messages = vec![step("read", false)];

    let panel_at = |focused: bool| -> graticule::Color {
        let mut terminal = graticule::TestTerminal::new(30, 6);
        terminal.draw(|f| {
            crate::shell::composer::draw_composer(
                crate::shell::composer::ComposerProps {
                    frame: f,
                    input_rect: Rect::new(0, 0, 30, 4),
                    theme: &theme,
                    layout_map: &mut LayoutMap::new(),
                    input_scroll: &mut 0,
                    selection: &SelectionState::None,
                },
                crate::shell::composer::ComposerText {
                    input: "draft",
                    byte_cursor: 5,
                },
                focused,
                focused,
                false,
                0,
                0,
                crate::shell::composer_hints::ComposerHints::default(),
            );
        });
        terminal.buffer().get(0, 0).unwrap().style.bg
    };
    let lit = panel_at(true);
    let receded = panel_at(false);
    assert_eq!(
        lit,
        theme.input_surface(),
        "the composer panel is the active input surface while it owns the keyboard"
    );
    assert_ne!(lit, theme.surface(), "and it is visibly off the page");
    assert_eq!(receded, theme.input_surface_inactive());
    assert_ne!(receded, lit, "the composer's two states must differ");

    // The transcript half: the same channel, the same kind of state change.
    let transcript = paint(&messages, FocusPlane::Transcript, None);
    let lifted_page = page_tone(&theme, FocusPlane::Transcript);
    assert!(
        !rows_painted_entirely(&transcript, lifted_page).is_empty(),
        "the frame must be visibly off the page, like the composer's panel"
    );

    // Neither plane's lit state may be mistakable for the other's ambient one.
    assert_ne!(lifted_page, receded);
    assert_ne!(lifted_page, theme.surface());
}

/// A row that is **both focused and hovered** still answers the pointer.
#[test]
fn a_focused_row_under_the_pointer_still_shows_the_hover_cue() {
    let theme = Theme::default();
    let messages = vec![step("read", false)];
    let target = nuo_view::model::layout::InteractiveTarget::tool_step(0);

    let summary_fg = |painted: &Painted| -> graticule::Color {
        let b = painted.terminal.buffer();
        for y in 0..b.area().height {
            for x in 0..b.area().width {
                if b.get(x, y).unwrap().symbol == "+" {
                    return b.get(x, y).unwrap().style.fg;
                }
            }
        }
        panic!("no collapsed-step marker painted");
    };

    // `hovered_step` is the frame's pointer answer, `focused_entry` the keyboard's.
    let paint_with = |hovered: Option<usize>| -> Painted {
        let mut terminal = graticule::TestTerminal::new(80, 24);
        terminal.draw(|f| {
            let _ = draw_transcript(
                f,
                &mut LayoutMap::new(),
                TranscriptProps {
                    messages: &messages,
                    scroll: 0,
                    selection: &SelectionState::None,
                    cell_selection: None,
                    subagent_bar: None,
                    hovered_step: hovered,
                    focused_entry: Some(target),
                    layout: nuo_view::layout::Strategy::default(),
                    height_cache: None,
                    stage: stage_props(&theme, FocusPlane::Transcript),
                },
            );
        });
        Painted { terminal }
    };

    let focused_only = summary_fg(&paint_with(None));
    let focused_and_hovered = summary_fg(&paint_with(Some(0)));
    assert_ne!(
        focused_only, focused_and_hovered,
        "a focused row under the pointer must still show the hover cue, not just the marker"
    );
}

/// The whole painted-grid contract holds on **every shipped scheme**, not just `zen`.
///
/// Each palette derives its own lift magnitude from its own headroom, so this is where
/// the derivation is actually exercised: a scheme with little room gets a smaller lift,
/// and a `Reset`-surface scheme gets no lift at all and must still announce the plane.
#[test]
fn every_shipped_scheme_announces_the_transcript_plane() {
    let messages = vec![
        TranscriptMessage::new(nuo_tool::Role::User, "selectable prose for the frame")
            .with_round(1),
        step("read", true),
    ];
    let target = nuo_view::model::layout::InteractiveTarget::tool_step(1);
    let selection = SelectionState::Range {
        anchor: nuo_view::model::layout::SemanticCursor::new(0, 0, 0),
        head: nuo_view::model::layout::SemanticCursor::new(0, 0, 26),
    };

    for theme in shipped_schemes() {
        let label = theme.elevation as u8;
        let blurred = paint_with_theme(
            &theme,
            &messages,
            FocusPlane::Composer,
            Some(target),
            &selection,
        );
        let (focused, render) = paint_detailed(
            &theme,
            &messages,
            FocusPlane::Transcript,
            Some(target),
            &selection,
        );

        // 1. The marker is present, on the frame's own page.
        let marker = theme.entry_marker_glyph();
        let marked = (0..focused.terminal.buffer().area().height).any(|y| {
            (0..focused.terminal.buffer().area().width)
                .any(|x| focused.terminal.buffer().get(x, y).unwrap().symbol == marker)
        });
        assert!(marked, "scheme {label}: the focused entry must be marked");
        let frame_page = render.paint.theme().surface();
        let marker_bg = (0..focused.terminal.buffer().area().height).find_map(|y| {
            (0..focused.terminal.buffer().area().width)
                .find(|&x| focused.terminal.buffer().get(x, y).unwrap().symbol == marker)
                .map(|x| focused.terminal.buffer().get(x, y).unwrap().style.bg)
        });
        if frame_page != graticule::Color::Reset {
            // A `Reset` page has no tone to name, and a `Reset` background is
            // "transparent" by contract (`Paint::put_in` keeps whatever is beneath),
            // so the cell-tone assertion only means something on a page that is a
            // real colour.
            assert_eq!(
                marker_bg,
                Some(frame_page),
                "scheme {label}: the marker must sit on the page the frame is on"
            );
        }

        if !theme.has_focus_lift() {
            // No lift: the rail fallback must be there instead, so the plane is still
            // announced in a background channel.
            let edge = theme.focus_rail_style();
            let rail = (0..focused.terminal.buffer().area().height).any(|y| {
                (0..2).any(|x| focused.terminal.buffer().get(x, y).unwrap().style == edge)
            });
            assert!(
                rail,
                "scheme {label}: a lift-less palette still needs a cue"
            );
            assert_eq!(
                frame_page,
                theme.surface(),
                "scheme {label}: a lift-less palette keeps its page"
            );
            continue;
        }

        // 2. The frame moved as one piece: no row is left on the old page, and every
        // band keeps its separation from the new one.
        let stale = rows_painted_entirely(&focused, theme.surface());
        assert!(
            stale.is_empty(),
            "scheme {label}: rows {stale:?} were left on the unlifted page"
        );
        // Band-by-band sampling is confined to the transcript body: the footer's own
        // surfaces change state with the crossing (the composer panel goes from lit to
        // recessed), so they answer a different question and are asserted by
        // `the_composer_panel_keeps_its_rung_across_the_crossing` instead.
        let body = super::transcript_band_rect(graticule::Rect::new(
            0,
            0,
            blurred.terminal.buffer().area().width,
            render.input_rect.y,
        ));
        let mut sampled = 0usize;
        // Hoisted: the classification is an iterator (the paint path pays no
        // allocation for it), so the cell walk collects the band set once instead of
        // re-walking it for every cell on the frame.
        let bands: Vec<graticule::Color> = theme.lift_bands().collect();
        for y in body.y..body.bottom() {
            for x in body.x..body.right() {
                let before = blurred.terminal.buffer().get(x, y).unwrap().style.bg;
                // Only cells the lift must carry: the frame's own backgrounds.
                if !bands.contains(&before) || before == theme.surface() {
                    continue;
                }
                sampled += 1;
                let after = focused.terminal.buffer().get(x, y).unwrap().style.bg;
                let before_step = lum(before) - lum(theme.surface());
                let after_step = lum(after) - lum(frame_page);
                assert!(
                    (after_step - before_step).abs() < 1.5,
                    "scheme {label} ({x},{y}): a band's elevation changed \
                     {before_step:.1} -> {after_step:.1}"
                );
            }
        }
        assert!(
            sampled > 0,
            "scheme {label}: the fixture must paint at least one lifted surface"
        );
    }
}

/// Focus is a **background state + one marker**, not a hue tint.
///
/// The last remaining way to reintroduce the original asymmetry is to smuggle a
/// foreground cue back into the interaction channel. That channel is hover's.
#[test]
fn focus_contributes_no_tint() {
    let theme = Theme::default();
    assert_eq!(Interaction::Focused.color(&theme), None);
    assert_eq!(Interaction::Hovered.color(&theme), Some(theme.affordance()));
}

/// End-to-end closure check: a **selection** inside a focused transcript keeps its
/// separation from the page.
///
/// The lift is a translation, so its delta is invariant; this samples a real selected
/// cell in both planes to prove the argument holds through the actual render path.
#[test]
fn a_selection_keeps_its_separation_under_the_lift() {
    let theme = Theme::default();
    // A user message with real selectable prose: the point is the *selection band*,
    // and a step's chrome carries no selectable text to select.
    let messages = vec![
        TranscriptMessage::new(
            nuo_tool::Role::User,
            "please refactor the selection rendering path",
        )
        .with_round(1),
    ];
    let target = nuo_view::model::layout::InteractiveTarget::tool_step(0);

    let selection = SelectionState::Range {
        anchor: nuo_view::model::layout::SemanticCursor::new(0, 0, 0),
        head: nuo_view::model::layout::SemanticCursor::new(0, 0, 44),
    };
    let render = |plane: FocusPlane| -> graticule::TestTerminal {
        paint_detailed(&theme, &messages, plane, Some(target), &selection)
            .0
            .terminal
    };

    let blurred = render(FocusPlane::Composer);
    let focused = render(FocusPlane::Transcript);
    let selected = theme.selected();

    // Locate the selection band where its tone is nameable (the blurred frame), then
    // read the same cells in the focused frame.
    let mut sampled = 0usize;
    for y in 0..blurred.buffer().area().height {
        for x in 0..blurred.buffer().area().width {
            if blurred.buffer().get(x, y).unwrap().style.bg != selected {
                continue;
            }
            sampled += 1;
            let before = lum(selected) - lum(theme.surface());
            let after = lum(focused.buffer().get(x, y).unwrap().style.bg)
                - lum(page_tone(&theme, FocusPlane::Transcript));
            assert!(
                (after - before).abs() < 1.5,
                "({x},{y}): the selection band must keep its {before:.1}-unit separation \
                 above the page (now {after:.1})"
            );
        }
    }
    assert!(sampled > 0, "a block selection must paint its band");
}
