//! The Help & Keybindings modal dialog (ADR-0131, ADR-0151 `[INV-PLANE-02]`,
//! ADR-0272 `[INV-HELP-05..07]`).
//!
//! Pure read-only reference with pure-state progressive disclosure, and **no
//! key literal of its own**: every row this module paints is generated from the
//! two declarations that already own those facts —
//!
//! - `crate::shell::palette::verbs` (`scene_verbs`) for the scene's own verbs,
//!   each carrying the `Requires` predicate that says when it can act;
//! - [`crate::shell::keymap::COMMAND_REGISTRY`] for client commands and their
//!   chords;
//! - [`crate::shell::action_routes::ROUTES`] for the slash vocabulary the
//!   composer actually routes. The registry's `slash` field is a command's own
//!   alias, not the routing table — `/dashboard`, `/settings`, `/close` and
//!   `/help` are client-owned workspace routes and live only here, while
//!   `/interrupt` and `/fork` live only in the registry. The index prints the
//!   union.
//!
//! That is why the card cannot drift from what the keys do: a remap moves the
//! painted chord, a new verb appears in `All` without anyone editing this file,
//! and a verb whose precondition is unmet is filtered by the same predicate the
//! palette dims it with.
//!
//! - **`Now`** (default) admits a row only when its declared predicate says it
//!   can act *right now*, and only for verbs the declaration marked `.now()` —
//!   the ones worth rediscovering. `All` is the completeness claim; `Now` is
//!   the short answer.
//! - **`All`** (`→`, `←` returns) lists every keycap-bearing verb of the scene
//!   plus every bound registry command, in two columns when the measurement
//!   proves they fit, stacked otherwise.
//!
//! Typography follows `docs/reference/tui/visual-language.md`: zero leading
//! indent inside the already-padded body, a measured key column, whitespace
//! peer separation (`JOIN_ENUMERATE_COLS`), one canonical chord per row
//! (`[INV-PLANE-03]`), and no separator glyphs (U+00B7 is banned).

use graticule::{Frame, Line, Modifier, Rect, Span, Style};
use unicode_width::UnicodeWidthStr;

use crate::shell::keymap::{Binding, CommandId, Key, all_commands, find_command};
use crate::shell::palette::PaletteContext;
use crate::shell::palette::verbs::{Verb, dialog_verbs, scene_verbs};
use crate::shell::render::Theme;
use nuo_ui_primitives::components::footer::FooterPriority;
use nuo_ui_primitives::components::modal::modal_body_width;
use nuo_ui_primitives::design::JOIN_ENUMERATE_COLS;
use nuo_ui_primitives::elevation::{HeaderPart, modal_frame, modal_header_parts};
use nuo_ui_primitives::primitives::{
    BodyRenderOptions, ContentModalSpec, FooterHint, content_modal_area, modal_chrome_rows,
    render_body, render_modal_footer,
};

/// Minimum key column width so very short keycaps (`/`, `y`) keep an even
/// rhythm beside their labels.
const MIN_KEY_COL_WIDTH: usize = 8;

/// The client commands `Now` offers when they are runnable.
///
/// Deliberately a list of *ids*, never of chords or labels: both come from
/// [`COMMAND_REGISTRY`], so a remap or a relabel reaches the card for free. The
/// list itself is editorial — which destinations deserve a row on a card that
/// must stay short — and `All` lists the rest.
const NOW_WORKSPACE: &[CommandId] = &[
    CommandId::NewThread,
    CommandId::CloseTab,
    CommandId::NavigateDashboard,
    CommandId::NavigateSettings,
    CommandId::CommandPalette,
    CommandId::OpenNotices,
];

// ---------------------------------------------------------------- row model

#[derive(Debug, Clone)]
pub(crate) struct HelpRow {
    pub key: String,
    pub desc: String,
    pub warn: bool,
    /// One-line explanation shown when the reference row is expanded.
    pub detail: &'static str,
    /// The declared reason this row cannot act, when it cannot.
    pub reason: Option<&'static str>,
}

impl HelpRow {
    fn detailed(
        key: impl Into<String>,
        desc: impl Into<String>,
        detail: &'static str,
        reason: Option<&'static str>,
    ) -> Self {
        Self {
            key: key.into(),
            desc: desc.into(),
            warn: false,
            detail,
            reason,
        }
    }

    fn warn(key: impl Into<String>, desc: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            desc: desc.into(),
            warn: true,
            detail: "",
            reason: None,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct HelpSection {
    pub title: &'static str,
    pub rows: Vec<HelpRow>,
}

/// The chord a key paints, or `None` when the chord has no legend.
fn chord(key: Key) -> Option<String> {
    let shown = key.display();
    (shown != "?").then(|| shown.to_string())
}

/// One verb as a card row, under the user's remaps.
fn verb_row(verb: &Verb, ctx: &PaletteContext) -> Option<HelpRow> {
    let key = chord(verb.effective_keycap(ctx)?)?;
    let (desc, reason) = match verb.requires.check(ctx) {
        crate::shell::keymap::Availability::Unavailable(reason) => {
            (format!("{} ({reason})", verb.title), Some(reason))
        }
        crate::shell::keymap::Availability::Available => (verb.title.to_string(), None),
    };
    Some(HelpRow::detailed(key, desc, verb.detail, reason))
}

/// Scene verbs that belong in the contextual card and can act right now.
///
/// `scene_verbs` yields groups most-specific-first; the first group is the
/// scene's own, the rest are shared (e.g. the chat entry verbs). Both are
/// consulted, so a thread's card teaches `Ctrl-f` as readily as `y`.
fn now_scene_rows(ctx: &PaletteContext) -> Vec<HelpRow> {
    let mut rows = Vec::new();
    for group in scene_verbs(ctx.scene()) {
        for verb in group.iter().filter(|verb| verb.now) {
            if verb.requires.check(ctx) != crate::shell::keymap::Availability::Available {
                continue;
            }
            if let Some(row) = verb_row(verb, ctx) {
                rows.push(row);
            }
        }
    }
    rows
}

/// Registry commands that are bound, runnable, and belong on the card.
///
/// `CloseTab` joins only once a second tab exists, and `NewThread` is listed once:
/// tab commands *are* workspace commands, so a separate `Tabs` section would
/// print `Alt-t` twice on a single-tab card.
fn now_workspace_rows(ctx: &PaletteContext) -> Vec<HelpRow> {
    let mut rows = Vec::new();
    for id in NOW_WORKSPACE {
        if *id == CommandId::CloseTab && ctx.tabs.len() < 2 {
            continue;
        }
        if let Some(row) = registry_row(*id, ctx) {
            rows.push(row);
        }
    }
    rows
}

fn registry_row(id: CommandId, ctx: &PaletteContext) -> Option<HelpRow> {
    let spec = find_command(id)?;
    if (spec.availability)(&ctx.state) != crate::shell::keymap::Availability::Available {
        return None;
    }
    let key = chord(ctx.global_keys.effective_binding(id)?)?;
    let desc = match id {
        CommandId::OpenNotices if ctx.unread_faults > 0 => {
            return Some(HelpRow::warn(
                key,
                format!("Notices ({} unread)", ctx.unread_faults),
            ));
        }
        _ => spec.title().to_string(),
    };
    Some(HelpRow::detailed(key, desc, spec.description, None))
}

/// The contextual card: only what can act right now.
fn build_now_sections(ctx: &PaletteContext) -> Vec<HelpSection> {
    let mut sections = Vec::new();

    let scene_rows = now_scene_rows(ctx);
    if !scene_rows.is_empty() {
        sections.push(HelpSection {
            title: scene_title(ctx),
            rows: scene_rows,
        });
    }
    let workspace = now_workspace_rows(ctx);
    if !workspace.is_empty() {
        sections.push(HelpSection {
            title: "Workspace",
            rows: workspace,
        });
    }
    sections
}

/// The scene's own heading.
///
/// `SceneKind::label()` is the client's own vocabulary for a scene, so the card
/// and the palette title agree. However the chat scene's row set is about the
/// *transcript* when the transcript owns the keyboard, and the heading has to
/// say which half of the scene the reader is looking at.
fn scene_title(ctx: &PaletteContext) -> &'static str {
    if ctx.scene() == crate::shell::surfaces::SceneKind::Thread
        && ctx.focus == crate::shell::focus::FocusPlane::Transcript
    {
        "Transcript"
    } else {
        ctx.scene().label()
    }
}

// ------------------------------------------------------------------ all view

/// Everything: the scene's own verbs, then the tab verbs, then the rest of
/// the global commands. One column; the tab is a reading surface, not a dialog
/// that has to compress two columns into 92 cells (ADR-0288).
pub(crate) fn reference_sections(ctx: &PaletteContext) -> Vec<HelpSection> {
    let mut scene_rows = Vec::new();
    for group in scene_verbs(ctx.scene()) {
        for verb in group.iter() {
            if let Some(row) = verb_row(verb, ctx) {
                scene_rows.push(row);
            }
        }
    }

    let mut tab_rows = Vec::new();
    let mut global_rows = Vec::new();
    for spec in all_commands() {
        let bound = ctx
            .global_keys
            .effective_binding_display(spec.id)
            .or_else(|| spec.bindings.first().copied());
        let Some(key) = bound.and_then(Binding::display) else {
            continue;
        };
        // One chord per row: a command bound twice keeps its primary. The
        // reference explains an unmet precondition instead of hiding the row.
        let (desc, reason) = match (spec.availability)(&ctx.state) {
            crate::shell::keymap::Availability::Unavailable(reason) => {
                (format!("{} ({reason})", spec.title()), Some(reason))
            }
            crate::shell::keymap::Availability::Available => (spec.title().to_string(), None),
        };
        let row = HelpRow::detailed(key, desc, spec.description, reason);
        if is_tab_command(spec.id) {
            tab_rows.push(row);
        } else {
            global_rows.push(row);
        }
    }

    let mut sections = vec![
        HelpSection {
            title: scene_title(ctx),
            rows: scene_rows,
        },
        HelpSection {
            title: "Tabs",
            rows: tab_rows,
        },
        HelpSection {
            title: "Global",
            rows: global_rows,
        },
    ];
    for dialog in crate::shell::surfaces::DialogKind::ALL {
        let rows: Vec<HelpRow> = dialog_verbs(dialog)
            .iter()
            .filter_map(|verb| verb_row(verb, ctx))
            .collect();
        if !rows.is_empty() {
            sections.push(HelpSection {
                title: dialog.label(),
                rows,
            });
        }
    }
    sections
}

fn is_tab_command(id: CommandId) -> bool {
    matches!(
        id,
        CommandId::CloseTab
            | CommandId::NewThread
            | CommandId::SwitchTab
            | CommandId::TabHistoryBack
            | CommandId::TabHistoryForward
    )
}

/// Every canonical single-word slash spelling the client knows, as an index.
///
/// [`crate::shell::slash_catalog`] is the one discovery projection over the
/// client routes, the manifest, the server built-ins, and the console. The
/// registry no longer carries a `slash` field, so a dead spelling cannot be
/// printed here (ADR-0287).
fn slash_triggers() -> Vec<&'static str> {
    crate::shell::slash_catalog::canonical_spellings()
        .into_iter()
        .filter(|slash| !slash.is_empty())
        .collect()
}

/// Pack `items` into lines no wider than `width`, separated by the peer gap.
fn pack(items: &[&'static str], width: usize) -> Vec<Vec<&'static str>> {
    let mut lines: Vec<Vec<&'static str>> = Vec::new();
    let mut current: Vec<&'static str> = Vec::new();
    let mut used = 0usize;
    for item in items {
        let w = item.width();
        let need = if current.is_empty() {
            w
        } else {
            JOIN_ENUMERATE_COLS + w
        };
        if !current.is_empty() && used + need > width {
            lines.push(std::mem::take(&mut current));
            used = w;
        } else {
            used += need;
        }
        current.push(item);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

// ------------------------------------------------------------------ painting

fn format_key_padded(key: &str, col_width: usize) -> String {
    let pad = col_width.saturating_sub(key.width());
    let mut out = String::with_capacity(key.len() + pad);
    out.push_str(key);
    out.extend(std::iter::repeat_n(' ', pad));
    out
}

fn section_title_span(title: &str, theme: &Theme) -> Span<'static> {
    Span::styled(title.to_string(), Style::default().fg(theme.muted()))
}

/// Trim a label to `budget` columns, ending in `…` when it does not fit.
///
/// The card is width-capped, so an over-long label would otherwise be clipped
/// by the terminal mid-word with nothing to mark the loss. Descriptions yield
/// first; a keycap never does, because a clipped chord is a wrong chord.
fn fit_desc(desc: &str, budget: usize) -> String {
    if desc.width() <= budget {
        return desc.to_string();
    }
    if budget <= 1 {
        return "…".repeat(budget.max(1));
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in desc.chars() {
        let w = ch.to_string().width();
        if used + w > budget - 1 {
            break;
        }
        used += w;
        out.push(ch);
    }
    out.push('…');
    out
}

fn desc_budget(body_width: usize, key_col_w: usize) -> usize {
    body_width
        .saturating_sub(key_col_w)
        .saturating_sub(JOIN_ENUMERATE_COLS)
        .max(1)
}

fn binding_spans(
    row: &HelpRow,
    key_col_w: usize,
    budget: usize,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let key_style = Style::default()
        .fg(theme.keycap_accent())
        .add_modifier(Modifier::BOLD);
    let desc_style = if row.warn {
        Style::default().fg(theme.warn())
    } else {
        theme.keycap_label_style()
    };
    vec![
        Span::styled(format_key_padded(&row.key, key_col_w), key_style),
        Span::raw(" ".repeat(JOIN_ENUMERATE_COLS)),
        Span::styled(fit_desc(&row.desc, budget), desc_style),
    ]
}

fn section_key_width(sections: &[HelpSection]) -> usize {
    sections
        .iter()
        .flat_map(|s| s.rows.iter())
        .map(|r| r.key.width())
        .max()
        .unwrap_or(0)
        .max(MIN_KEY_COL_WIDTH)
}

fn render_sections_single_column(
    sections: &[HelpSection],
    body_width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let key_col_w = section_key_width(sections);
    let budget = desc_budget(body_width, key_col_w);
    let mut lines = Vec::new();
    for section in sections.iter().filter(|s| !s.rows.is_empty()) {
        if !lines.is_empty() {
            lines.push(Line::from(""));
        }
        lines.push(Line::from(section_title_span(section.title, theme)));
        for row in &section.rows {
            lines.push(Line::from(binding_spans(row, key_col_w, budget, theme)));
        }
    }
    lines
}

pub(crate) fn slash_lines(body_width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let style = Style::default()
        .fg(theme.keycap_accent())
        .add_modifier(Modifier::BOLD);
    let triggers = slash_triggers();
    let mut lines = vec![Line::from(section_title_span("Slash", theme))];
    for chunk in pack(&triggers, body_width) {
        let mut spans = Vec::with_capacity(chunk.len() * 2);
        for (idx, item) in chunk.iter().enumerate() {
            if idx > 0 {
                spans.push(Span::raw(" ".repeat(JOIN_ENUMERATE_COLS)));
            }
            spans.push(Span::styled((*item).to_string(), style));
        }
        lines.push(Line::from(spans));
    }
    lines
}

pub(crate) fn render_reference_view(
    sections: &[HelpSection],
    body_width: usize,
    theme: &Theme,
    selected: Option<usize>,
    expanded: bool,
) -> (Vec<Line<'static>>, Option<usize>) {
    let key_col_w = section_key_width(sections);
    let budget = desc_budget(body_width, key_col_w);
    let mut lines = Vec::new();
    let mut row_index = 0usize;
    let mut selected_line = None;
    let mut first = true;
    for section in sections.iter().filter(|section| !section.rows.is_empty()) {
        if !first {
            lines.push(Line::from(""));
        }
        first = false;
        lines.push(Line::from(section_title_span(section.title, theme)));
        for row in &section.rows {
            let is_selected = selected == Some(row_index);
            if is_selected {
                selected_line = Some(lines.len());
            }
            let line = Line::from(binding_spans(row, key_col_w, budget, theme));
            lines.push(if is_selected {
                line.style(Style::default().bg(theme.selected_bg))
            } else {
                line
            });
            if is_selected && expanded {
                if !row.detail.is_empty() {
                    lines.push(detail_line(row.detail, body_width, theme.muted()));
                }
                if let Some(reason) = row.reason {
                    lines.push(detail_line(reason, body_width, theme.warn()));
                }
            }
            row_index += 1;
        }
    }
    (lines, selected_line)
}

fn detail_line(text: &str, body_width: usize, color: graticule::Color) -> Line<'static> {
    let indent = " ".repeat(JOIN_ENUMERATE_COLS * 2);
    let budget = body_width.saturating_sub(indent.width()).max(1);
    Line::from(vec![
        Span::raw(indent),
        Span::styled(fit_desc(text, budget), Style::default().fg(color)),
    ])
}

#[cfg(test)]
pub(crate) fn build_reference_lines(
    ctx: &PaletteContext,
    body_width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let sections = reference_sections(ctx);
    let (mut lines, _) = render_reference_view(&sections, body_width, theme, None, false);
    lines.push(Line::from(""));
    lines.extend(slash_lines(body_width, theme));
    lines
}

/// Build the contextual card's body lines (shared by paint and tests).
///
/// Only the `Now` rows: the card is a filter, not a catalog (ADR-0288). The
/// complete reference is [`build_reference_lines`], painted by the Help tab.
pub(crate) fn build_help_lines(
    ctx: &PaletteContext,
    body_width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let sections = build_now_sections(ctx);
    render_sections_single_column(&sections, body_width, theme)
}

/// The header subtitle: the scene (and thread, when it has a title).
///
/// ADR-0268 forbids UUID tails in chrome, so this reads the thread's authentic
/// title or says nothing extra — never a random id fragment.
fn subtitle(ctx: &PaletteContext) -> String {
    let scene = scene_title(ctx);
    match &ctx.thread_label {
        Some(title) if ctx.scene() == crate::shell::surfaces::SceneKind::Thread => {
            format!("{scene}  {title}")
        }
        _ => scene.to_string(),
    }
}

/// Render the Help dialog.
pub(crate) fn draw_help_modal(
    frame: &mut Frame,
    ctx: &PaletteContext,
    scroll: &mut usize,
    theme: &Theme,
) -> Rect {
    let geometry = ContentModalSpec::HELP;
    let body_width = modal_body_width(frame, geometry);
    let body_lines = build_help_lines(ctx, body_width, theme);

    let chrome = modal_chrome_rows(geometry.modal_spec());
    let desired_rows = (body_lines.len() as u16).saturating_add(chrome);
    let bounds = content_modal_area(frame, geometry, desired_rows);
    let f = modal_frame(frame, bounds, theme, true, true);

    let gap = " ".repeat(JOIN_ENUMERATE_COLS);
    let subtitle = subtitle(ctx);
    modal_header_parts(
        frame,
        f.header,
        &[
            HeaderPart::title("Help"),
            HeaderPart::Text {
                text: &gap,
                accent: false,
            },
            HeaderPart::Text {
                text: &subtitle,
                accent: false,
            },
        ],
        theme,
    );

    let overflows = body_lines.len() > f.body.height as usize;
    render_body(
        frame,
        f.body,
        body_lines,
        scroll,
        BodyRenderOptions::new(None, 0, false),
        theme,
    );

    if let Some(fo) = f.footer {
        let hints = footer_hints(
            fo.width as usize,
            overflows,
            !ctx.state.has_pending_interaction,
        );
        render_modal_footer(frame, fo, &hints, theme);
    }

    bounds
}

/// The footer's hints, trimmed to what the ladder can paint whole (`[INV-HELP-07]`).
///
/// The shared keycap ladder collapses an over-long footer into `F1 more`, and
/// inside this card `F1` *closes* — so an overflowed footer would print a second,
/// contradictory promise beside the dismissal it already documents. The cadence
/// is asked directly (`layout_affordances` reports `has_overflow`); nothing here
/// sniffs the painted text.
fn footer_hints(width: usize, overflows: bool, can_open_reference: bool) -> Vec<FooterHint> {
    let mut hints = Vec::with_capacity(3);
    if overflows {
        hints.push(FooterHint::secondary("↑↓", "scroll"));
    }
    if can_open_reference {
        hints.push(FooterHint::primary("→", "full help"));
    }
    hints.push(FooterHint::always("Esc/F1", "close"));

    // `Esc/F1 close` is the last thing to go: a card that does not say how to
    // leave is a trap.
    while hints.len() > 1 && nuo_ui_primitives::components::footer::footer_overflows(&hints, width)
    {
        let drop = hints
            .iter()
            .position(|h| h.priority == FooterPriority::Secondary)
            .unwrap_or(0);
        hints.remove(drop);
    }
    hints
}

#[cfg(test)]
mod tests;
