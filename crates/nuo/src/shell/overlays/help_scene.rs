//! The sovereign Help reference tab (ADR-0293).
//!
//! The contextual `F1` card stays a `DialogKind::Help`; this scene is the
//! complete catalog it opens. Both surfaces read the same pure row projection
//! in [`super::help::build_help_lines`], so the card can never disagree with
//! the page about a chord or a label.

use graticule::{Constraint, Direction, Frame, Layout, Rect, Style};

use super::help::{reference_sections, render_reference_view, slash_lines};
use crate::shell::app::state::{HelpFacet, HelpReferenceState};
use crate::shell::render::{Theme, draw_scene_bar, draw_tab_bar};
use nuo_ui_primitives::components::footer::FooterHint;
use nuo_ui_primitives::primitives::{render_modal_footer, viewport_rect};
use nuo_view::view_header::{TabBarNavRects, TabBarProps, ViewHints};

/// Rects the scene reports so pointer targets can be mounted.
#[derive(Debug, Clone, Default)]
pub struct HelpSceneRects {
    pub area: Rect,
    pub body: Rect,
    pub tab_bar_rect: Option<Rect>,
    pub tab_rects: Vec<(usize, Rect)>,
    pub tab_close_rects: Vec<(usize, Rect)>,
    pub tab_add_rect: Option<Rect>,
    pub tab_reveal_active: bool,
    pub tab_shimmer_active: bool,
    pub tab_prev_rect: Option<Rect>,
    pub tab_next_rect: Option<Rect>,
    pub tab_overflow_rect: Option<Rect>,
    pub tab_notices_rect: Option<Rect>,
    pub tab_help_rect: Option<Rect>,
}

/// What the scene needs to paint itself.
pub(crate) struct HelpSceneProps<'a> {
    pub state: &'a mut HelpReferenceState,
    pub tab_bar: Option<TabBarProps<'a>>,
    pub lifecycle_status: Option<&'a str>,
}

/// Paint the reference tab and return the rects the caller mounts.
pub(crate) fn draw_help_scene(
    frame: &mut Frame,
    props: HelpSceneProps<'_>,
    theme: &Theme,
) -> HelpSceneRects {
    let HelpSceneProps {
        state,
        tab_bar,
        lifecycle_status,
    } = props;

    frame.render_widget(&mut graticule::Clear::default(), frame.area());
    frame.render_widget(
        &mut graticule::Block::default().style(Style::default().bg(theme.app_bg)),
        frame.area(),
    );

    let full = frame.area();
    let area = viewport_rect(frame);
    let rows_area = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),                                   // head band
            Constraint::Min(1),                                      // body
            Constraint::Length(1),                                   // gap
            Constraint::Length(1),                                   // footer
            Constraint::Length(if area.height > 8 { 1 } else { 0 }), // margin
        ])
        .split(area);
    let head = Rect {
        x: full.x,
        width: full.width,
        ..rows_area[0]
    };
    let body = rows_area[1];
    let footer = rows_area[3];

    let tab_rects = match tab_bar.as_ref() {
        Some(bar) => draw_tab_bar(frame, Rect { height: 1, ..head }, bar, theme),
        None => TabBarNavRects::default(),
    };
    let context = match &state.query {
        query if !query.is_empty() => format!("\"{query}\""),
        _ => "reference".to_string(),
    };
    draw_scene_bar(
        frame,
        Rect {
            y: head.y.saturating_add(1),
            height: 1,
            ..head
        },
        &ViewHints {
            kind: crate::shell::surfaces::SceneKind::Help,
            role: None,
            context: Some(context.as_str()),
            context_warn: false,
            breadcrumbs: None,
            can_back: false,
            can_forward: false,
        },
        None,
        theme,
    );

    let Some(snapshot) = state.snapshot.as_ref() else {
        let line = graticule::Line::from(graticule::Span::styled(
            "Open Help to capture where you were.",
            Style::default().fg(theme.muted()),
        ));
        frame.render_widget(&mut graticule::Paragraph::new(line), body);
        let hints = vec![FooterHint::always("Esc", "close")];
        render_modal_footer(frame, footer, &hints, theme);
        return rects(area, head, body, tab_rects);
    };

    let sections = filter_sections(reference_sections(snapshot), &state.query, state.facet);
    let row_count: usize = sections.iter().map(|section| section.rows.len()).sum();
    state.row_count = row_count;
    state.selected = if row_count == 0 {
        0
    } else {
        state.selected.min(row_count - 1)
    };
    let (mut lines, selected_line) = render_reference_view(
        &sections,
        body.width as usize,
        theme,
        Some(state.selected),
        state.expanded,
    );
    if matches!(state.facet, HelpFacet::All | HelpFacet::Slash) {
        if !lines.is_empty() {
            lines.push(graticule::Line::from(""));
        }
        let mut slash = slash_lines(body.width as usize, theme);
        if !state.query.is_empty() {
            let needle = state.query.to_lowercase();
            slash.retain(|line| {
                let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
                text.to_lowercase().contains(&needle)
            });
        }
        lines.extend(slash);
    }

    state.body_height = body.height;
    let total = lines.len();
    let body_h = body.height as usize;
    let max_scroll = total.saturating_sub(body_h);
    if state.follow_selection {
        if let Some(selected_line) = selected_line {
            // Leave room for the expanded detail (at most two lines).
            let focus = selected_line.saturating_add(if state.expanded { 2 } else { 0 });
            if selected_line < state.scroll {
                state.scroll = selected_line;
            } else if focus >= state.scroll.saturating_add(body_h.max(1)) {
                state.scroll = focus + 1 - body_h.max(1);
            }
        }
        state.follow_selection = false;
    }
    state.scroll = state.scroll.min(max_scroll);

    for (row, line) in lines.iter().skip(state.scroll).take(body_h).enumerate() {
        let rect = Rect::new(body.x, body.y + row as u16, body.width, 1);
        frame.render_widget(&mut graticule::Paragraph::new(line.clone()), rect);
    }
    if total == 0 {
        let line = graticule::Line::from(graticule::Span::styled(
            "No row matches this filter.",
            Style::default().fg(theme.muted()),
        ));
        frame.render_widget(&mut graticule::Paragraph::new(line), body);
    }

    let mut hints = Vec::new();
    if state.row_count > 0 {
        hints.push(FooterHint::secondary("↑↓", "select"));
    }
    hints.push(FooterHint::secondary(
        "/",
        if state.filtering { "typing" } else { "filter" },
    ));
    hints.push(FooterHint::secondary("Tab", state.facet.label()));
    if state.row_count > 0 {
        hints.push(FooterHint::secondary(
            "Enter",
            if state.filtering { "done" } else { "details" },
        ));
    }
    let esc = if !state.query.is_empty() {
        "clear"
    } else if state.facet != HelpFacet::All {
        "all"
    } else {
        "close"
    };
    hints.push(FooterHint::always("Esc", esc));
    while hints.len() > 1
        && nuo_ui_primitives::components::footer::footer_overflows(&hints, footer.width as usize)
    {
        let drop = hints
            .iter()
            .position(|h| {
                h.priority == nuo_ui_primitives::components::footer::FooterPriority::Secondary
            })
            .unwrap_or(0);
        hints.remove(drop);
    }
    render_modal_footer(frame, footer, &hints, theme);

    let _ = lifecycle_status;
    rects(area, head, body, tab_rects)
}

fn rects(area: Rect, head: Rect, body: Rect, tab_rects: TabBarNavRects) -> HelpSceneRects {
    HelpSceneRects {
        area,
        body,
        tab_bar_rect: Some(Rect { height: 1, ..head }),
        tab_rects: tab_rects.tab_rects,
        tab_close_rects: tab_rects.close_rects,
        tab_add_rect: tab_rects.add_rect,
        tab_reveal_active: tab_rects.reveal_active,
        tab_shimmer_active: tab_rects.shimmer_active,
        tab_prev_rect: tab_rects.prev_rect,
        tab_next_rect: tab_rects.next_rect,
        tab_overflow_rect: tab_rects.overview_rect,
        tab_notices_rect: tab_rects.notices_rect,
        tab_help_rect: tab_rects.help_rect,
    }
}

/// Keep only the blocks and rows that belong to the selected facet and query.
fn filter_sections(
    sections: Vec<super::help::HelpSection>,
    query: &str,
    facet: HelpFacet,
) -> Vec<super::help::HelpSection> {
    let needle = query.to_lowercase();
    sections
        .into_iter()
        .filter_map(|section| {
            if !facet_matches(facet, section.title) {
                return None;
            }
            let rows = section
                .rows
                .into_iter()
                .filter(|row| {
                    needle.is_empty()
                        || row.key.to_lowercase().contains(&needle)
                        || row.desc.to_lowercase().contains(&needle)
                        || row.detail.to_lowercase().contains(&needle)
                        || row
                            .reason
                            .is_some_and(|reason| reason.to_lowercase().contains(&needle))
                })
                .collect::<Vec<_>>();
            if rows.is_empty() && !needle.is_empty() {
                None
            } else {
                Some(super::help::HelpSection {
                    title: section.title,
                    rows,
                })
            }
        })
        .collect()
}

fn facet_matches(facet: HelpFacet, title: &str) -> bool {
    match facet {
        HelpFacet::All => true,
        HelpFacet::Slash => false,
        HelpFacet::Global => title == "Global",
        HelpFacet::Tabs => title == "Tabs",
        HelpFacet::Scene => {
            title == "Transcript"
                || crate::shell::surfaces::SceneKind::ALL
                    .iter()
                    .any(|scene| scene.label() == title)
        }
        HelpFacet::Dialogs => crate::shell::surfaces::DialogKind::ALL
            .iter()
            .any(|dialog| dialog.label() == title),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::palette::PaletteContext;

    fn state() -> HelpReferenceState {
        HelpReferenceState {
            snapshot: Some(PaletteContext::default()),
            ..Default::default()
        }
    }

    fn screen(terminal: &graticule::TestTerminal) -> String {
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

    #[test]
    fn facets_keep_only_their_section() {
        let theme = Theme::default();
        let ctx = PaletteContext::default();
        let text = |lines: &[graticule::Line<'static>]| {
            lines
                .iter()
                .map(|line| {
                    line.spans
                        .iter()
                        .map(|s| s.content.as_ref())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n")
        };

        let tabs = filter_sections(reference_sections(&ctx), "", HelpFacet::Tabs);
        let (tabs_lines, _) = render_reference_view(&tabs, 80, &theme, None, false);
        let tabs = text(&tabs_lines);
        assert!(tabs.contains("Tabs"), "{tabs}");
        assert!(tabs.contains("Alt-1..9"), "{tabs}");
        assert!(!tabs.contains("Command Palette"), "{tabs}");

        let slash = text(&slash_lines(80, &theme));
        assert!(slash.contains("Slash"), "{slash}");
        assert!(slash.contains("/threads"), "{slash}");
        assert!(
            !slash.contains("/help"),
            "a refused spelling is not a discovered one: {slash}"
        );
    }

    #[test]
    fn enter_expands_the_selected_rows_detail() {
        let theme = Theme::default();
        let ctx = PaletteContext::default();
        let sections = reference_sections(&ctx);
        let (collapsed, selected_line) =
            render_reference_view(&sections, 100, &theme, Some(0), false);
        assert!(selected_line.is_some());
        let collapsed_text = collapsed
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !collapsed_text.contains("Move the keyboard"),
            "{collapsed_text}"
        );

        let (expanded, _) = render_reference_view(&sections, 100, &theme, Some(0), true);
        let expanded_text = expanded
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            expanded_text.contains("Move the keyboard"),
            "detail line missing:\n{expanded_text}"
        );
    }

    #[test]
    fn reference_tab_paints_the_catalog_at_the_floor_and_wide() {
        for (w, h) in [(44, 24), (120, 40)] {
            let mut terminal = graticule::TestTerminal::new(w, h);
            let mut state = state();
            terminal.draw(|f| {
                let _ = draw_help_scene(
                    f,
                    HelpSceneProps {
                        state: &mut state,
                        tab_bar: None,
                        lifecycle_status: None,
                    },
                    &Theme::default(),
                );
            });
            let text = screen(&terminal);
            assert!(text.contains("Thread"), "{w}x{h}: {text}");
            assert!(!text.contains('\u{00B7}'), "{w}x{h}: {text}");

            state.facet = HelpFacet::Slash;
            state.scroll = 0;
            state.selected = 0;
            terminal.draw(|f| {
                let _ = draw_help_scene(
                    f,
                    HelpSceneProps {
                        state: &mut state,
                        tab_bar: None,
                        lifecycle_status: None,
                    },
                    &Theme::default(),
                );
            });
            let bottom = screen(&terminal);
            assert!(bottom.contains("Slash"), "{w}x{h}: {bottom}");
        }
    }
}
