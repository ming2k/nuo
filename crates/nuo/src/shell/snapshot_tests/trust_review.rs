//! The workspace-trust review card's painted surface.
//!
//! These assert the *rendered* text, not the state object: the card is the only
//! thing on the thread body while a decision pends, so its pixels are the
//! contract. Every claim below was wrong at some point in this surface's life —
//! `Esc skip` that silently denied everything, a re-review described as a first
//! contact, a prompt that hid which domains had changed, a status spliced into
//! the asset name with `  |  [` — and none of them was catchable from the state
//! alone.

use super::helpers::render_trust_review_grid;
use crate::shell::trust_review::{TrustReviewAction, TrustReviewState};
use nuo_protocol::{WorkspaceSecuritySnapshot, WorkspaceTrustState};

fn snapshot(instructions: WorkspaceTrustState) -> WorkspaceSecuritySnapshot {
    WorkspaceSecuritySnapshot {
        root: "/tmp/proj".to_string(),
        mcp: WorkspaceTrustState::Absent,
        skills: WorkspaceTrustState::Absent,
        hooks: WorkspaceTrustState::Absent,
        instructions,
        ex_workspace: WorkspaceTrustState::Absent,
        user_assets: WorkspaceTrustState::Absent,
    }
}

fn mixed_snapshot() -> WorkspaceSecuritySnapshot {
    WorkspaceSecuritySnapshot {
        root: "/tmp/proj".to_string(),
        mcp: WorkspaceTrustState::Quarantined,
        skills: WorkspaceTrustState::Absent,
        hooks: WorkspaceTrustState::Absent,
        instructions: WorkspaceTrustState::Changed,
        ex_workspace: WorkspaceTrustState::Absent,
        user_assets: WorkspaceTrustState::Expired,
    }
}

#[test]
fn the_painted_card_offers_no_key_that_leaves_without_deciding() {
    // The defect this pins, in the pixels: the footer said `Esc skip` while Esc
    // durably denied every offered asset. A review with a dismissal key is a
    // review that gets dismissed unread.
    let state = TrustReviewState::mounted(&snapshot(WorkspaceTrustState::Quarantined))
        .expect("never-trusted instructions must gate");
    let grid = render_trust_review_grid(&state, 80, 30);
    for forbidden in ["Esc", "skip", "dismiss", "close"] {
        assert!(
            !grid.contains(forbidden),
            "the card must not advertise `{forbidden}`:\n{grid}"
        );
    }
    // What it *does* offer: the two verbs and the keys that pick between them.
    assert!(grid.contains("Trust selected"), "the grant verb:\n{grid}");
    assert!(grid.contains("Decline all"), "the refusal verb:\n{grid}");
    assert!(
        grid.contains("Enter trust"),
        "the confirm key names the verb it commits:\n{grid}"
    );
    assert!(
        grid.contains("←→ verb"),
        "the key that walks between the two verbs:\n{grid}"
    );
}

#[test]
fn the_confirm_key_names_the_focused_verb() {
    let mut state = TrustReviewState::mounted(&snapshot(WorkspaceTrustState::Changed))
        .expect("changed instructions must gate");
    let trust = render_trust_review_grid(&state, 80, 30);
    assert!(trust.contains("Enter trust"), "{trust}");

    state.apply(TrustReviewAction::VerbNext);
    let decline = render_trust_review_grid(&state, 80, 30);
    assert!(
        decline.contains("Enter decline"),
        "the footer must not promise a grant while the refusal verb is focused:\n{decline}"
    );
    assert!(!decline.contains("Enter trust"), "{decline}");
}

#[test]
fn the_painted_card_describes_a_re_review_as_a_change() {
    // The regression: a `Changed` workspace is not a first contact. The painted
    // prompt must say the bytes moved, because that is the fact that makes the
    // decision informed.
    let state = TrustReviewState::mounted(&snapshot(WorkspaceTrustState::Changed))
        .expect("changed instructions must gate");
    let grid = render_trust_review_grid(&state, 80, 30);
    assert!(
        grid.contains("changed on disk"),
        "a re-review must say so on screen:\n{grid}"
    );
    assert!(
        grid.contains("Project instructions"),
        "the changed asset must be named on its row:\n{grid}"
    );
    assert!(
        !grid.contains("has not been reviewed"),
        "a re-review must not be painted as a first contact:\n{grid}"
    );
}

#[test]
fn the_painted_card_badges_a_first_contact_as_new() {
    let state = TrustReviewState::mounted(&snapshot(WorkspaceTrustState::Quarantined))
        .expect("never-trusted instructions must gate");
    let grid = render_trust_review_grid(&state, 80, 30);
    assert!(grid.contains("new"), "first contact status:\n{grid}");
    assert!(
        grid.contains("has not been reviewed"),
        "first contact wording:\n{grid}"
    );
    assert!(
        !grid.contains("changed on disk"),
        "not a re-review:\n{grid}"
    );
}

#[test]
fn the_painted_card_carries_no_status_syntax_in_the_asset_name() {
    // The row label used to read `Project instructions  |  [Changed]`, so the
    // status was punctuation the reader had to parse, in a bracket form this
    // product reserves for `[ROLE]` badges and `[N queued]` counts.
    let state = TrustReviewState::mounted(&snapshot(WorkspaceTrustState::Changed))
        .expect("changed instructions must gate");
    let grid = render_trust_review_grid(&state, 80, 30);
    assert!(
        !grid.contains("  |  ") && !grid.contains('\u{00B7}') && !grid.contains('─'),
        "no separator glyphs: fields are separated by columns and whitespace:\n{grid}"
    );
    let row = grid
        .lines()
        .find(|line| line.contains("Project instructions"))
        .unwrap_or_else(|| panic!("the asset row must be painted:\n{grid}"));
    assert!(
        row.trim_end().ends_with("changed"),
        "the status sits at the row's trailing edge, not inside the name: {row:?}"
    );
}

#[test]
fn the_painted_card_aligns_statuses_into_one_column() {
    // Two assets, two statuses: the tokens share a trailing column so the eye can
    // compare them vertically.
    //
    // The comparison is on the *untrimmed* grid: right alignment is about where a
    // token ends, and `painted_rows` trims exactly that information away.
    let state = TrustReviewState::mounted(&mixed_snapshot()).expect("mixed review must gate");
    let mut terminal = graticule::TestTerminal::new(80, 30);
    terminal.draw(|f| {
        crate::shell::trust_review::draw_trust_review(
            f,
            f.area(),
            &state,
            &crate::shell::Theme::default(),
        );
    });
    let buf = terminal.buffer();
    let width = buf.area().width as usize;
    let rows: Vec<String> = (0..buf.area().height as usize)
        .map(|y| {
            (0..width)
                .map(|x| buf.cells()[y * width + x].symbol.as_str())
                .collect::<String>()
        })
        .filter(|row| row.contains("[x]") || row.contains("[ ]"))
        .collect();
    assert_eq!(rows.len(), 3, "every row must be painted:\n{rows:#?}");
    // The status column's right edge is the band's, and the band spans the
    // card's inner body width (inset by `card_h_padding` from the card edge).
    let panel = crate::shell::trust_review::panel_width(buf.area()) as usize;
    let h_pad = crate::shell::trust_review::card_h_padding(panel as u16) as usize;
    let last_col = (width - panel) / 2 + panel - h_pad;
    for token in ["new", "changed", "expired"] {
        let row = rows
            .iter()
            .find(|row| row.contains(token))
            .unwrap_or_else(|| panic!("no row carries {token}: {rows:#?}"));
        // `find` returns a 0-based start, so `start + len` is the exclusive end —
        // one past the last painted column.
        let end = row.find(token).map(|at| at + token.len()).unwrap_or(0);
        assert_eq!(
            end, last_col,
            "{token} must end at the band's trailing edge, got column {end}: {row:?}"
        );
    }
}

#[test]
fn the_painted_card_separates_sections_by_area_not_by_a_rule() {
    // A horizontal rule spends a row to say what a background step already says,
    // and reads as a table where there is no table. The decision is a band.
    let state = TrustReviewState::mounted(&mixed_snapshot()).expect("mixed review must gate");
    let (grid, (bg_map, legend)) = {
        let mut terminal = graticule::TestTerminal::new(80, 30);
        terminal.draw(|f| {
            crate::shell::trust_review::draw_trust_review(
                f,
                f.area(),
                &state,
                &crate::shell::Theme::default(),
            );
        });
        super::helpers::painted_rows(terminal.buffer(), 80, 30)
    };
    assert!(
        !grid.contains('─') && !grid.contains("──"),
        "no horizontal rules:\n{grid}"
    );
    assert!(
        !bg_map.is_empty(),
        "the decision band must paint a background:\nlegend: {legend}\n{grid}"
    );
}

#[test]
fn the_painted_card_names_the_workspace_only_when_the_decision_crosses_projects() {
    // A project-only decision happens in the directory the user just opened, so
    // the path is zero information there; a user-global asset makes the boundary
    // the actual question.
    let project_only = TrustReviewState::mounted(&snapshot(WorkspaceTrustState::Changed))
        .expect("changed instructions must gate");
    let grid = render_trust_review_grid(&project_only, 80, 30);
    assert!(
        !grid.contains("/tmp/proj"),
        "a project-only decision must not spend a line restating the project:\n{grid}"
    );

    let global = TrustReviewState::mounted(&mixed_snapshot()).expect("mixed review must gate");
    let grid = render_trust_review_grid(&global, 80, 30);
    assert!(
        grid.contains("/tmp/proj"),
        "a global asset must be distinguishable from the project's own:\n{grid}"
    );
}

#[test]
fn the_painted_card_never_breaks_a_word_in_the_headline() {
    // The panel geometry once gave the question body 46 usable columns while the
    // re-review sentence contained a 47-column clause, so the wrapper split it as
    // "…different conten" / "t, so…". A mid-word break in the sentence
    // explaining *what changed* is the worst place in the product for a
    // typographic bug: it is the text the decision depends on.
    for width in [56u16, 60, 80, 120] {
        let state = TrustReviewState::mounted(&snapshot(WorkspaceTrustState::Changed))
            .expect("changed instructions must gate");
        let grid = render_trust_review_grid(&state, width, 30);
        for word in ["changed", "disk", "approved"] {
            assert!(
                grid.contains(word),
                "{word} missing at {width} columns:\n{grid}"
            );
        }
        for line in grid.lines() {
            let t = line.trim();
            assert!(
                !t.ends_with("conten") && !t.ends_with("approve") && !t.ends_with("unreviewe"),
                "row ends mid-word at {width} columns: {t:?}\n{grid}"
            );
        }
    }
}

#[test]
fn the_painted_card_advertises_only_keys_that_exist() {
    // The footer used to spend half its width on `↑↓ move` and `Space toggle`
    // for a one-row list, which left the keys that actually commit the decision
    // as the quietest things on screen.
    let single = TrustReviewState::mounted(&snapshot(WorkspaceTrustState::Changed))
        .expect("changed instructions must gate");
    let grid = render_trust_review_grid(&single, 80, 30);
    assert!(
        !grid.contains("↑↓") && !grid.contains("toggle"),
        "a one-row gate must not advertise navigation:\n{grid}"
    );

    let multi = TrustReviewState::mounted(&mixed_snapshot()).expect("mixed review must gate");
    let grid = render_trust_review_grid(&multi, 80, 30);
    assert!(
        grid.contains("↑↓") && grid.contains("toggle"),
        "a multi-row gate must advertise navigation:\n{grid}"
    );
}

#[test]
fn the_submitting_state_is_one_line_and_offers_nothing_to_press() {
    // Three sentences said this before. One fact, one line — and the rows are
    // gone, because a decision in flight is not answerable.
    let mut state = TrustReviewState::mounted(&snapshot(WorkspaceTrustState::Changed))
        .expect("changed instructions must gate");
    let _ = state.apply(TrustReviewAction::Submit);
    assert!(state.submitting());
    let grid = render_trust_review_grid(&state, 80, 30);
    assert!(
        grid.contains("Applying trust settings"),
        "the wait must be stated:\n{grid}"
    );
    assert!(
        !grid.contains("Project instructions"),
        "an in-flight decision must not offer rows to toggle:\n{grid}"
    );
    assert!(
        !grid.contains("Enter") && !grid.contains("Decline all"),
        "an in-flight decision must not advertise a key that does nothing:\n{grid}"
    );
}

#[test]
fn a_failed_attestation_is_stated_as_a_failure_with_its_cause() {
    let mut state = TrustReviewState::mounted(&snapshot(WorkspaceTrustState::Changed))
        .expect("changed instructions must gate");
    let _ = state.apply(TrustReviewAction::Submit);
    state.note_attestation_error("cannot open sqlite db".to_string());
    let grid = render_trust_review_grid(&state, 80, 30);
    assert!(
        grid.contains("Trust was not applied"),
        "the failure must be named:\n{grid}"
    );
    assert!(
        grid.contains("cannot open sqlite db"),
        "the cause must be on screen, not only in the logs:\n{grid}"
    );
    assert!(
        grid.contains("Project instructions"),
        "a failed round-trip must return the decision to the user:\n{grid}"
    );
}

#[test]
fn the_painted_card_renders_as_a_compact_centered_elevated_card() {
    let state = TrustReviewState::mounted(&snapshot(WorkspaceTrustState::Changed))
        .expect("changed instructions must gate");
    let theme = crate::shell::Theme::default();
    assert_ne!(
        theme.panel(),
        theme.backdrop,
        "card surface must be elevated above the backdrop"
    );

    let (width, height) = (90u16, 30u16);
    let mut terminal = graticule::TestTerminal::new(width, height);
    terminal.draw(|f| {
        crate::shell::trust_review::draw_trust_review(f, f.area(), &state, &theme);
    });
    let buf = terminal.buffer();

    // Find bounding box of all cells that are NOT painted with `theme.backdrop`.
    let mut min_x = width;
    let mut max_x = 0u16;
    let mut min_y = height;
    let mut max_y = 0u16;
    for y in 0..height {
        for x in 0..width {
            let bg = buf.get(x, y).expect("in bounds").bg();
            if bg != theme.backdrop {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }

    let card_w = max_x - min_x + 1;
    let card_h = max_y - min_y + 1;
    let expected_w = crate::shell::trust_review::panel_width(buf.area());
    assert_eq!(card_w, expected_w, "card width matches compact measure");
    assert!(
        card_w < width - 20,
        "card ({card_w}) must not span across the {width}-col body"
    );

    // Horizontally and vertically centered within 1 cell of rounding.
    let left_margin = min_x;
    let right_margin = width - 1 - max_x;
    assert!(
        left_margin.abs_diff(right_margin) <= 1,
        "card must be horizontally centered: left={left_margin}, right={right_margin}"
    );
    let top_margin = min_y;
    let bottom_margin = height - 1 - max_y;
    assert!(
        top_margin.abs_diff(bottom_margin) <= 1,
        "card must be vertically centered: top={top_margin}, bottom={bottom_margin}"
    );

    // Every cell inside the card is painted with either `theme.panel()` or a
    // decision band (`theme.selected()` / `theme.raised()` / the verb tones),
    // never the backdrop or `Color::Reset`.
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let bg = buf.get(x, y).expect("in bounds").bg();
            assert!(
                bg == theme.panel()
                    || bg == theme.selected()
                    || bg == theme.raised()
                    || bg == theme.brand()
                    || bg == theme.err(),
                "unexpected bg at ({x}, {y}) inside card: {bg:?}"
            );
        }
    }
    assert_eq!(
        buf.get(min_x, min_y).expect("in bounds").bg(),
        theme.panel()
    );
    assert_eq!(
        buf.get(max_x, max_y).expect("in bounds").bg(),
        theme.panel()
    );
    assert!(card_h >= 10 && card_h < height);
}

#[test]
fn the_painted_card_frames_itself_in_monochrome_mode() {
    let state = TrustReviewState::mounted(&snapshot(WorkspaceTrustState::Changed))
        .expect("changed instructions must gate");
    let mono = crate::shell::Theme::monochrome();
    let mut terminal = graticule::TestTerminal::new(80, 24);
    terminal.draw(|f| {
        crate::shell::trust_review::draw_trust_review(f, f.area(), &state, &mono);
    });
    let (grid, _) = super::helpers::painted_rows(terminal.buffer(), 80, 24);
    assert!(
        grid.contains('+') && grid.contains('-'),
        "monochrome card draws an explicit ASCII frame:\n{grid}"
    );
    assert!(
        grid.contains("Workspace trust") && grid.contains("Enter trust"),
        "monochrome card preserves content and the confirm affordance:\n{grid}"
    );
}

// ---- Narrow-width and no-color-ladder degradation -------------------------
//
// Three defects this section pins, all of them "the surface still *worked* but
// had stopped *saying* anything" — the class of failure a state-only test
// cannot see.

#[test]
fn a_narrow_card_never_advertises_a_legend_this_surface_does_not_have() {
    // The shared keycap ladder degrades overflow to `F1 more`, which is a promise
    // that F1 opens a legend listing what it hid. Here F1 is the global Help
    // dialog: it cannot answer, reorder, or even name this surface's keys. So the
    // card must drop its lowest-ranked affordance instead — and the two keys that
    // end the decision must never be the ones dropped.
    for width in [44u16, 46, 48, 50, 52, 54, 56] {
        let state = TrustReviewState::mounted(&mixed_snapshot()).expect("mixed review must gate");
        let grid = render_trust_review_grid(&state, width, 40);
        assert!(
            !grid.contains("F1"),
            "the card advertised a legend it does not have at {width} columns:\n{grid}"
        );
        if let Some(footer) = grid.lines().rev().find(|line| line.contains("Enter")) {
            assert!(
                footer.contains("verb"),
                "the verb key survives every width ({width} columns): {footer:?}\n{grid}"
            );
        }
    }
}

#[test]
fn the_verb_band_survives_a_palette_with_no_color_ladder() {
    // On a `Structured` palette every color is `Reset`, so filling the focused
    // verb with `brand()` painted `Reset` on `Reset` and the two verbs were told
    // apart by weight alone. The archetype's own vocabulary is reverse video.
    let mut state = TrustReviewState::mounted(&mixed_snapshot()).expect("mixed review must gate");
    state.apply(TrustReviewAction::VerbNext);
    let theme = crate::shell::Theme::monochrome();
    let mut terminal = graticule::TestTerminal::new(60, 24);
    terminal.draw(|f| {
        crate::shell::trust_review::draw_trust_review(f, f.area(), &state, &theme);
    });
    let buf = terminal.buffer();
    let width = buf.area().width as usize;
    let band = (0..buf.area().height as usize)
        .map(|y| {
            (0..width)
                .map(|x| buf.cells()[y * width + x].clone())
                .collect::<Vec<_>>()
        })
        .find(|row: &Vec<graticule::Cell>| {
            let text: String = row.iter().map(|c| c.symbol.as_str()).collect();
            text.contains("Decline all")
        })
        .expect("the verb band must be painted");
    let text: String = band.iter().map(|c| c.symbol.as_str()).collect();
    let start = text.find("Decline all").expect("painted");
    let focused = &band[start];
    let resting = &band[start.saturating_sub(3)];
    assert!(
        focused.style.add.contains(graticule::Modifier::REVERSE),
        "the focused verb must be reverse video on a colorless palette"
    );
    assert!(
        focused.style.add != resting.style.add,
        "the focused verb must be distinguishable from the resting one: {text:?}"
    );
}

#[test]
fn the_row_cursor_survives_a_palette_with_no_luminance_ladder() {
    // `selected()` and `raised()` are both `Reset` on a monochrome palette, so the
    // cursor band was invisible and the cursor was an artifact of the state
    // machine rather than something a user could see or follow.
    let mut state = TrustReviewState::mounted(&mixed_snapshot()).expect("mixed review must gate");
    state.apply(TrustReviewAction::Down); // cursor onto the second row
    let theme = crate::shell::Theme::monochrome();
    assert_eq!(
        theme.selected(),
        theme.raised(),
        "this test is only meaningful on a palette without a luminance ladder"
    );
    let mut terminal = graticule::TestTerminal::new(60, 24);
    terminal.draw(|f| {
        crate::shell::trust_review::draw_trust_review(f, f.area(), &state, &theme);
    });
    let buf = terminal.buffer();
    let width = buf.area().width as usize;
    let rows: Vec<Vec<graticule::Cell>> = (0..buf.area().height as usize)
        .map(|y| {
            (0..width)
                .map(|x| buf.cells()[y * width + x].clone())
                .collect()
        })
        .filter(|row: &Vec<graticule::Cell>| {
            let text: String = row.iter().map(|c| c.symbol.as_str()).collect();
            text.contains("[x]") || text.contains("[ ]")
        })
        .collect();
    let reversed = |row: &Vec<graticule::Cell>| {
        row.iter()
            .any(|cell| cell.style.add.contains(graticule::Modifier::REVERSE))
    };
    let pointed = rows.iter().position(reversed);
    assert!(
        pointed.is_some(),
        "exactly one row must be visibly pointed at on a colorless palette"
    );
    for (idx, row) in rows.iter().enumerate() {
        if Some(idx) != pointed {
            assert!(
                !reversed(row),
                "only the pointed-at row may invert, row {idx} inverted too"
            );
        }
    }
}

#[test]
fn the_card_never_clips_its_own_footer_or_rows_at_the_smallest_body() {
    // The defect this pins is the worst one this surface can have: a `Paragraph`
    // in a too-tall rect clips from the bottom, and the bottom is the footer. On
    // the app's own minimum terminal (44x12, so a 44x10 body under the head band)
    // the six-asset gate painted its rows and silently dropped the verb band, the
    // consequence, and every key — a mandatory decision with no visible way to
    // answer it.
    //
    // The ladder gives up separators, then context, then the consequence, then
    // the headline; the rows, the verbs and the footer survive every geometry
    // that can hold them at all.
    for (width, height) in [(44u16, 10u16), (44, 11), (44, 12), (46, 12), (50, 13)] {
        let state = TrustReviewState::acceptance_fixture();
        let grid = render_trust_review_grid(&state, width, height);
        assert!(
            grid.contains("Workspace trust"),
            "the surface must name itself at {width}x{height}:\n{grid}"
        );
        assert_eq!(
            grid.matches("[x]").count(),
            6,
            "every offered row must be painted at {width}x{height}:\n{grid}"
        );
        assert!(
            grid.contains("Trust selected") && grid.contains("Decline all"),
            "both verbs must be reachable at {width}x{height}:\n{grid}"
        );
        assert!(
            grid.contains("Enter trust"),
            "the confirm key must be visible at {width}x{height}:\n{grid}"
        );
    }
}

#[test]
fn a_body_too_short_for_the_decision_states_the_geometry_instead_of_painting_half() {
    // Below the height the decision itself needs, the only honest answer is to
    // say so: a clipped card would ask the user to answer about rows they cannot
    // see, or hide the key that answers them.
    for height in [3u16, 4, 6] {
        let state = TrustReviewState::acceptance_fixture();
        let grid = render_trust_review_grid(&state, 44, height);
        assert!(
            grid.contains("does not fit this viewport"),
            "a body this short must state the geometry at 44x{height}:\n{grid}"
        );
        assert!(
            !grid.contains("[x]") && !grid.contains("Enter"),
            "no half-painted decision at 44x{height}:\n{grid}"
        );
    }
}
