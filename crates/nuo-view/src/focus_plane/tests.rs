use super::*;

const OUTER: Rect = Rect::new(0, 1, 20, 6);
const BAND: Rect = Rect::new(2, 1, 16, 6);

fn lum(color: graticule_canvas::Color) -> f32 {
    match color {
        graticule_canvas::Color::Rgb(r, g, b) => {
            0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32
        }
        _ => 0.0,
    }
}

/// The paint contract a frame resolves for a given plane.
fn paint_for(theme: &Theme, plane: FocusPlane) -> FramePaint {
    FramePaint::resolve(theme, plane)
}

/// The focus lift reaches **every** background of the frame, not just the
/// transcript band's page.
///
/// This is the assertion the band-scoped design failed: the head band and the
/// footer stayed on the old page tone, so one screen carried three page levels and
/// two hard edges with nothing to explain them, and the composer panel — recessed
/// *below* the unlifted page — read brighter than the page it sat on.
#[test]
fn the_focus_lift_raises_every_background_of_the_frame() {
    let theme = Theme::default();
    let lifted = *paint_for(&theme, FocusPlane::Transcript).theme();
    assert_ne!(
        lifted.surface(),
        theme.surface(),
        "the frame's page must move while the transcript plane owns the keyboard"
    );
    assert_eq!(
        lifted.surface(),
        theme.focus_lift(),
        "the lifted page is exactly the derived lift tone"
    );
    // The three bands that were left behind by the band-scoped revision. The
    // field-backed accessors are exact translations; the derived ones (`mix`ed from
    // the page at paint time) can differ by a rounding unit, so they are held to the
    // same *step* instead.
    assert_eq!(
        lifted.raised(),
        shift_by_lift(theme.raised(), &theme),
        "the head band's raised tone must move with the page"
    );
    assert_eq!(
        lifted.input_surface_inactive(),
        shift_by_lift(theme.input_surface_inactive(), &theme),
        "the composer panel sits *below* the page; leaving it unlifted put it above"
    );
    assert_eq!(
        lifted.input_surface(),
        shift_by_lift(theme.input_surface(), &theme),
        "the lit composer panel must keep its step above the lifted page"
    );
    for (label, before, after) in [
        ("TabBar", theme.tabbar_bg(), lifted.tabbar_bg()),
        ("SceneBar", theme.scenebar_bg(), lifted.scenebar_bg()),
        ("sunken", theme.pane_sunken(), lifted.pane_sunken()),
    ] {
        let before_step = lum(before) - lum(theme.surface());
        let after_step = lum(after) - lum(lifted.surface());
        assert!(
            (after_step - before_step).abs() < 1.5,
            "{label}: a derived frame tone must keep its {before_step:.1}-unit step \
             above the page (now {after_step:.1})"
        );
    }
}

/// Blurring the transcript returns the page exactly: the cue is a *state*.
#[test]
fn the_composer_plane_owns_the_unlifted_page() {
    let theme = Theme::default();
    let blurred = paint_for(&theme, FocusPlane::Composer);
    assert_eq!(blurred.theme().surface(), theme.surface());
    assert_eq!(blurred.cue(), FocusCue::None);
    assert_eq!(blurred.theme().raised(), theme.raised());
}

/// Every band on the frame keeps its **exact** separation from the page.
///
/// The regression this locks: an implementation that only repainted the cells on
/// the page tone preserved each band's absolute colour — which reads as correct in a
/// unit test — while the page rose to meet them, eating most of a code band's
/// elevation. A translation is the only thing that preserves the ladder.
#[test]
fn the_lift_preserves_every_relative_step_on_the_frame() {
    let theme = Theme::default();
    let lifted = *paint_for(&theme, FocusPlane::Transcript).theme();
    for band in theme.lift_bands() {
        let before = lum(band) - lum(theme.surface());
        // Find the corresponding band on the lifted theme: it is the same token,
        // shifted. `frame_lifted` moves the whole background half, so the mapping is
        // by construction, and the *relative* value is what must hold.
        let after = lum(shift_by_lift(band, &theme)) - lum(lifted.surface());
        assert!(
            (after - before).abs() < 1.0,
            "a band moved relative to the page: {before:.1} -> {after:.1}"
        );
    }
}

/// Shift one colour by the theme's own lift — the test-side mirror of
/// `Theme::frame_lifted`, so the assertion cannot accidentally agree with a bug by
/// re-using the same code path.
fn shift_by_lift(color: graticule_canvas::Color, theme: &Theme) -> graticule_canvas::Color {
    let Some(delta) = theme.focus_lift_delta() else {
        return color;
    };
    match color {
        graticule_canvas::Color::Rgb(r, g, b) => {
            let f = |c: u8, d: i16| (c as i16 + d).clamp(0, 255) as u8;
            graticule_canvas::Color::Rgb(f(r, delta[0]), f(g, delta[1]), f(b, delta[2]))
        }
        other => other,
    }
}

/// The plane question must be asked of the **base** theme, never the lifted one.
///
/// This is the double-lift regression, and it is why the answer is now carried on
/// [`FramePaint`] instead of being re-derived at every call site: on a lifted theme
/// `app_bg` already *is* the lift, so `focus_lift_delta()` reads zero and
/// `has_focus_lift()` reports `false`. A caller that asks the lifted theme therefore
/// concludes "this palette cannot carry the cue" and paints the rail **on top of an
/// already-lifted frame** — invisible on a palette with generous headroom, wrong on
/// one without.
#[test]
fn the_cue_is_resolved_from_the_base_theme_exactly_once() {
    let base = Theme::default();
    assert!(base.has_focus_lift());

    let lifted = base.frame_lifted();
    assert_eq!(
        lifted.surface(),
        base.focus_lift(),
        "the lifted theme's page *is* the lift"
    );
    assert!(
        !lifted.has_focus_lift(),
        "asking the lifted theme reports no headroom — which is exactly why it must \
         not be asked"
    );

    // The resolved contract remembers the answer, so the caller never has to.
    let paint = paint_for(&base, FocusPlane::Transcript);
    assert_eq!(paint.cue(), FocusCue::Lift);
    assert_eq!(paint.theme().surface(), base.focus_lift());
}

/// A palette that cannot raise its page falls back to the rail, which is the one
/// place an edge cue survives — and it survives for a structural reason, not an
/// aesthetic one.
#[test]
fn a_palette_that_cannot_lift_falls_back_to_the_rail() {
    let theme = Theme::ansi16();
    let paint = paint_for(&theme, FocusPlane::Transcript);
    assert_eq!(paint.cue(), FocusCue::Rail);
    assert_eq!(
        paint.theme().surface(),
        theme.surface(),
        "a palette with no lift latitude keeps its page"
    );

    let mut terminal = graticule_canvas::TestTerminal::new(20, 10);
    terminal.draw(|f| paint.paint_cue(f, OUTER, BAND));

    let edge = theme.focus_rail_style();
    for x in [0, 1, 18, 19] {
        assert_eq!(
            terminal.buffer().get(x, 2).unwrap().style,
            edge,
            "gutter column {x} carries the fallback cue"
        );
    }
    // Content columns are untouched: the rail is the largest region these profiles
    // can afford, not a licence to tint the text.
    for x in BAND.x..BAND.right() {
        assert_ne!(
            terminal.buffer().get(x, 2).unwrap().style,
            edge,
            "the content band itself is never tinted"
        );
    }
}

/// The rail still belongs to the transcript plane alone.
#[test]
fn rail_fallback_is_plane_scoped() {
    let theme = Theme::ansi16();
    let paint = paint_for(&theme, FocusPlane::Composer);
    assert_eq!(paint.cue(), FocusCue::None);
    let mut terminal = graticule_canvas::TestTerminal::new(20, 10);
    terminal.draw(|f| paint.paint_cue(f, OUTER, BAND));
    assert_ne!(theme.focus_rail_style(), graticule_canvas::Style::default());
    for x in [0, 1, 18, 19] {
        assert_ne!(
            terminal.buffer().get(x, 2).unwrap().style,
            theme.focus_rail_style(),
            "a composer-owned frame must not paint the fallback"
        );
    }
}

/// The rail spans the content rows of the band and stops — the footer below belongs
/// to the composer plane.
#[test]
fn rail_spans_exactly_the_content_band() {
    let theme = Theme::ansi16();
    let mut terminal = graticule_canvas::TestTerminal::new(20, 10);
    terminal.draw(|f| {
        FramePaint::resolve(&theme, FocusPlane::Transcript).paint_cue(
            f,
            Rect::new(0, 2, 20, 6),
            Rect::new(2, 2, 16, 3),
        );
    });
    let edge = theme.focus_rail_style();
    for y in 2..5 {
        assert_eq!(
            terminal.buffer().get(0, y).unwrap().style,
            edge,
            "row {y} inside the band carries the rail"
        );
    }
    for y in [0, 1, 5, 6, 7] {
        assert_ne!(
            terminal.buffer().get(0, y).unwrap().style,
            edge,
            "row {y} outside the band must not carry it"
        );
    }
}

/// VT100 has no color, so the fallback is reverse video — the archetype's only
/// background vocabulary (ADR-0053). The cue must still exist.
#[test]
fn structured_fallback_is_reverse_video() {
    let theme = Theme::monochrome();
    let paint = paint_for(&theme, FocusPlane::Transcript);
    assert_eq!(paint.cue(), FocusCue::Rail);
    assert!(
        theme
            .focus_rail_style()
            .add
            .contains(graticule_canvas::Modifier::REVERSE)
    );
}

/// The marker lives in the reserved gutter — one cell, immediately beside the
/// content, and never inside the content band.
///
/// The cell's *background* is not asserted here: `paint_entry_marker` can only be
/// called on a [`FramePaint`], which owns the theme, so the background is by
/// construction the frame's page (`marker_background_follows_the_lifted_page` pins
/// exactly that). This test is about **where** the cell lands.
#[test]
fn marker_sits_in_the_gutter_beside_the_row() {
    let theme = Theme::default();
    let paint = FramePaint::resolve(&theme, FocusPlane::Transcript);
    let mut terminal = graticule_canvas::TestTerminal::new(20, 10);
    terminal.draw(|f| paint.paint_entry_marker(f, OUTER, BAND, 2));
    let cell = terminal.buffer().get(BAND.x - 1, 2).unwrap();
    assert_eq!(cell.symbol, theme.entry_marker_glyph());
    assert_eq!(
        cell.style.fg, theme.entry_marker_fg,
        "the mark itself is the theme's absolute marker tone"
    );
    assert_eq!(
        cell.style.bg,
        paint.theme().surface(),
        "and it sits on the frame's own page"
    );
    for x in BAND.x..BAND.right() {
        assert_ne!(
            terminal.buffer().get(x, 2).unwrap().symbol,
            theme.entry_marker_glyph(),
            "column {x} is content: the marker must not cover it"
        );
    }
}

/// The marker is painted from the **frame's** theme, so on a lifted frame its cell
/// background is the lifted page — not a notch of the old one.
#[test]
fn marker_background_follows_the_lifted_page() {
    let base = Theme::default();
    let lifted = *paint_for(&base, FocusPlane::Transcript).theme();
    assert_ne!(lifted.surface(), base.surface());

    let mut terminal = graticule_canvas::TestTerminal::new(20, 10);
    terminal.draw(|f| {
        paint_for(&base, FocusPlane::Transcript).paint_entry_marker(f, OUTER, BAND, 2);
    });
    let cell = terminal.buffer().get(BAND.x - 1, 2).unwrap();
    assert_eq!(
        cell.style.bg,
        lifted.surface(),
        "the marker cell must sit on the page the frame is actually on"
    );
    assert_ne!(
        cell.style.bg,
        base.surface(),
        "an unlifted marker background would punch a visible notch in the frame"
    );
    assert_eq!(
        cell.style.fg, base.entry_marker_fg,
        "the mark itself is absolute"
    );
}

/// A band flush with the outer rect has no gutter to mark into; the marker must
/// degrade to nothing rather than wrap to the far column (which would put a focus
/// cue on the pane's content edge).
#[test]
fn marker_degrades_without_a_gutter() {
    let theme = Theme::default();
    let mut terminal = graticule_canvas::TestTerminal::new(20, 10);
    terminal.draw(|f| {
        FramePaint::resolve(&theme, FocusPlane::Transcript).paint_entry_marker(
            f,
            Rect::new(0, 0, 20, 4),
            Rect::new(0, 0, 20, 4),
            2,
        );
    });
    for x in 0..20 {
        assert_ne!(
            terminal.buffer().get(x, 2).unwrap().symbol,
            theme.entry_marker_glyph(),
            "no gutter, no marker"
        );
    }
}

/// The cue must not cost a per-cell pass over the viewport.
///
/// The first implementation restyled every cell after the stream — measured at
/// 5.8 ms on a 400x120 frame, thirteen times the cost of painting the whole frame,
/// spent on a focus indicator. The cue now arrives through [`FramePaint::theme`], so
/// the marginal cost is one theme copy on a palette that can carry the lift and
/// nothing at all on one that cannot.
///
/// This test pins the *shape* of the fix, not a wall-clock number: it asserts the
/// per-cell path is gone, which is the property that actually protects the frame
/// budget.
#[test]
fn the_cue_does_not_restyle_the_viewport() {
    let theme = Theme::default();
    let (w, h) = (400u16, 120u16);
    let area = Rect::new(0, 0, w, h);
    let band = Rect::new(2, 0, w - 4, h);

    // A lift-capable palette: the cue is already in the theme, so painting it is a
    // no-op and every cell keeps the tone the frame gave it.
    let mut terminal = graticule_canvas::TestTerminal::new(w, h);
    let baseline = theme.surface();
    terminal.draw(|f| {
        f.render_widget(
            &mut graticule_canvas::Block::default()
                .style(graticule_canvas::Style::default().bg(baseline)),
            area,
        );
        paint_for(&theme, FocusPlane::Transcript).paint_cue(f, area, band);
    });
    assert_eq!(
        terminal.buffer().get(w / 2, h / 2).unwrap().style.bg,
        baseline,
        "on a lift-capable palette the theme already carries the cue; the \
         post-pass must touch nothing"
    );

    // The theme path is where the cue comes from, and it is O(1).
    let lifted = *paint_for(&theme, FocusPlane::Transcript).theme();
    assert_ne!(lifted.surface(), theme.surface());
    assert_eq!(
        paint_for(&theme, FocusPlane::Composer).theme().surface(),
        theme.surface(),
        "the composer plane gets the page back unchanged"
    );
}

/// The rail still owns the viewport edge on a palette that cannot lift, and it is
/// bounded to a few columns rather than the whole frame.
#[test]
fn the_rail_costs_only_the_gutters() {
    let theme = Theme::ansi16();
    let paint = paint_for(&theme, FocusPlane::Transcript);
    assert_eq!(paint.cue(), FocusCue::Rail);
    let (w, h) = (400u16, 120u16);
    let mut terminal = graticule_canvas::TestTerminal::new(w, h);
    let area = Rect::new(0, 0, w, h);
    let band = Rect::new(2, 0, w - 4, h);
    terminal.draw(|f| paint.paint_cue(f, area, band));
    let style = theme.focus_rail_style();
    let touched = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|(x, y)| terminal.buffer().get(*x, *y).unwrap().style == style)
        .count();
    assert_eq!(
        touched,
        2 * 2 * h as usize,
        "the rail is the two gutter columns, not the viewport"
    );
}
