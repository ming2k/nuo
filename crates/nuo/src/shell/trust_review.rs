//! Thread-scene workspace-trust review surface.
//!
//! When a thread's workspace carries project-authored contributions awaiting a
//! human decision — `Quarantined`, `Changed`, or `Expired` per
//! [`nuo_protocol::WorkspaceSecuritySnapshot::domains_needing_review`] from the
//! durable `WorkspaceSecurityStore` — the thread scene paints this surface **in
//! place of its body**, beneath the normal two-tier head band.
//!
//! # Why it is a body, not an interstitial
//!
//! This surface used to own the entire terminal: it painted a black frame and
//! returned early from the render pass, so the tab bar, the scene bar and every
//! global navigation chord's destination were invisible and unreachable. That
//! was defensible while a workspace-wide trust decision could only mean "there
//! is nothing here yet", and it became a defect the moment the shell grew
//! multiple tabs and full-screen scenes: `Alt+1..9`, `Alt+w` and `Alt+,` are
//! resolved *above* the surface's keyboard claim, so the keys moved the user to
//! another tab while the screen stayed black on the old one.
//!
//! The review now replaces exactly the part of the view it governs — the thread
//! body under the head band: pure-black backdrop, one centered card, no
//! transcript, no composer. The tab strip and scene bar above stay live, which
//! is how a user parks an undecided workspace and comes back to it.
//!
//! # Why it cannot be bypassed
//!
//! The decision is mandatory. There is no `Esc`, no "skip", and no catch-all
//! key: every key the surface does not name is swallowed (`InputAction::None`),
//! never translated into a refusal. That closes the two defects the previous
//! shape shipped:
//!
//! - `Esc` was labelled `skip` but *durably denied every offered asset* — an
//!   irreversible security decision behind the one gesture every terminal user
//!   reads as "close this dialog";
//! - every unbound key (`j`, `Tab`, an arrow-left, a stray letter) fell through
//!   a `_ => Cancel` arm and did the same thing silently.
//!
//! Leaving without deciding is therefore only possible by leaving the *thread*
//! (closing its tab, or switching away), and the pending decision is stored on
//! that thread, so coming back restores it. The only process-level exit is the
//! global force-quit chord, which is the operator's escape hatch on every
//! surface (including the startup picker).
//!
//! # The two verbs
//!
//! [`TrustReviewVerb`] is closed: grant the ticked assets (a refusal is recorded
//! for the unticked ones), or refuse all of them. There is no third answer and
//! no free-text row, so the state machine has nothing to parse: the outcome is a
//! [`TrustReviewOutcome`] carrying the wire `TrustDecision` and the exact domain
//! list. The previous shape synthesized an `ask_user` request and mapped option
//! labels back to domains, which needed a reserved request id to keep a
//! question no server ever parked from reaching the reply path.
use graticule::{Alignment, Block, Color, Frame, Line, Modifier, Paragraph, Rect, Span, Style};
use nuo_protocol::{TrustDecision, TrustDomain, WorkspaceSecuritySnapshot};
use nuo_ui_primitives::components::keycap::{AffordanceIntent, KeyAffordance, layout_affordances};
use nuo_ui_primitives::components::options::{ChoiceMarker, ChoiceStyle, push_wrapped_styled};
use nuo_ui_primitives::components::overflow::{Overflow, fit_with};
use nuo_ui_primitives::components::path::tilde_shorten;
use nuo_ui_primitives::components::row::{ListRow, RowGroup, RowStyledAtom};
use nuo_ui_primitives::design::{MODAL_INNER_H_PADDING, MODAL_INNER_V_PADDING};
use nuo_ui_primitives::elevation::{ElevationArchetype, border_type_for_glyphs};
use nuo_ui_primitives::primitives::contrast_fg;
use nuo_view::trust_gate::{self, TrustDomainView, TrustReviewVerb};
use unicode_width::UnicodeWidthStr;

use crate::shell::render::Theme;

pub(crate) mod reconcile;

/// The widest the card ever gets, in columns.
///
/// This is a compact **card measure** (`56` outer columns -> `50` inner body
/// columns after `CARD_H_PADDING` on each side), not a full-width slab or a
/// fraction of the viewport. Fifty inner columns fit every headline, every
/// domain row (name + status column), the verb band and the footer hints
/// without stretching the decision across the whole terminal.
const PANEL_MAX_WIDTH: u16 = 56;

/// Minimum columns kept clear between the card and the body's edges, so the
/// centered card never touches the viewport frame.
const PANEL_H_MARGIN: u16 = 4;

/// Inner horizontal padding inside the elevated card (each side).
const CARD_H_PADDING: u16 = MODAL_INNER_H_PADDING;

/// Inner vertical padding inside the elevated card (top and bottom).
const CARD_V_PADDING: u16 = MODAL_INNER_V_PADDING;

/// A reduced input event the review surface acts on.
///
/// Its own enum so the state machine has no coupling to the terminal input
/// layer: tests construct actions directly, and the event loop is the one place
/// that translates `InputAction` → [`TrustReviewAction`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustReviewAction {
    /// Move the row cursor up (wraps).
    Up,
    /// Move the row cursor down (wraps).
    Down,
    /// Toggle the pointed-at row (multi-row gates only).
    Toggle,
    /// Move the decision focus to the previous verb (wraps).
    VerbPrev,
    /// Move the decision focus to the next verb (wraps).
    VerbNext,
    /// Commit the focused verb.
    Submit,
}

/// The resolved decision, ready to be sent as `TrustWorkspace`.
///
/// One type, one wire decision, one domain list: the direction of the decision
/// and the assets it names are stated together, so a refusal can never travel
/// in a field that means "grant".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustReviewOutcome {
    /// What the user decided.
    pub decision: TrustDecision,
    /// The domains the decision names. For a grant these are the ticked rows;
    /// for a refusal, every offered row.
    pub domains: Vec<TrustDomain>,
}

/// Where the surface is in its own lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The question is open and answerable.
    Review,
    /// A decision is with the server. The rows are not answerable until the
    /// republished snapshot resolves the gate or reports a failure: cancelling
    /// here used to refuse the assets that were just granted, so the outcome
    /// depended on which frame reached the store first.
    Submitting,
}

/// The runtime state of one thread's workspace-trust review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustReviewState {
    /// Every asset awaiting a decision, in `TrustDomain::ALL` order. Captured at
    /// mount rather than re-derived: a decision is about these rows, and a later
    /// snapshot that moved must resolve the gate rather than silently change the
    /// question under the user's cursor.
    rows: Vec<TrustDomainView>,
    /// Parallel to `rows`: whether that asset is ticked. A grant names the
    /// ticked rows; the unticked ones are refused by the server.
    ticked: Vec<bool>,
    /// The row cursor. Meaningless when `rows.len() <= 1` (one asset is a
    /// binary decision, so the row is neither selectable nor advertised as a
    /// list).
    highlight: usize,
    /// Which verb a confirm will commit.
    verb: TrustReviewVerb,
    /// The workspace the decision applies to, tilde-shortened. Painted only
    /// when the offered set crosses the project boundary.
    root: String,
    phase: Phase,
    /// The server's attestation outcome for the last submitted decision:
    /// `Some(message)` when the grant could not be persisted. Rendered where
    /// the submitting state was, so a failed confirmation is an actionable
    /// message instead of a silent loop of the same dialog.
    attestation_error: Option<String>,
    /// `true` when mounted by the `NUO_FORCE_TRUST_REVIEW` acceptance fixture,
    /// which paints an extra banner (the decision persists against the real
    /// workspace).
    acceptance: bool,
}

impl TrustReviewState {
    /// Build a review surface from a snapshot awaiting a decision. Returns
    /// `None` when nothing does — [`trust_gate::needs_review`] is authoritative.
    pub fn mounted(snapshot: &WorkspaceSecuritySnapshot) -> Option<Self> {
        Self::build(snapshot, false)
    }

    /// Build an acceptance fixture: a synthesized snapshot with every domain
    /// awaiting review, so the full composition can be inspected without
    /// preparing a workspace.
    ///
    /// The synthesis is deterministic — a snapshot with every domain awaiting
    /// review always produces rows — and the `expect` states that invariant
    /// rather than handling a case that cannot occur.
    #[allow(clippy::expect_used)]
    pub fn acceptance_fixture() -> Self {
        let mut snapshot = WorkspaceSecuritySnapshot::new("/tmp/nuo-acceptance");
        snapshot.mcp = nuo_protocol::WorkspaceTrustState::Quarantined;
        snapshot.skills = nuo_protocol::WorkspaceTrustState::Quarantined;
        snapshot.hooks = nuo_protocol::WorkspaceTrustState::Quarantined;
        snapshot.instructions = nuo_protocol::WorkspaceTrustState::Quarantined;
        snapshot.ex_workspace = nuo_protocol::WorkspaceTrustState::Quarantined;
        snapshot.user_assets = nuo_protocol::WorkspaceTrustState::Quarantined;
        Self::build(&snapshot, true).expect("every domain awaiting review must mount")
    }

    fn build(snapshot: &WorkspaceSecuritySnapshot, acceptance: bool) -> Option<Self> {
        let rows = trust_gate::domain_rows(snapshot);
        if rows.is_empty() {
            return None;
        }
        // Every offered asset starts ticked: the gate asks "may this load?", and
        // a user who presses `Enter` without reading should get the content the
        // workspace was authored with, not a silently empty session. The
        // *refusal* is a separate verb, so this default can never be mistaken
        // for a refusal.
        let ticked = vec![true; rows.len()];
        Some(Self {
            rows,
            ticked,
            highlight: 0,
            verb: TrustReviewVerb::Trust,
            root: tilde_shorten(std::path::Path::new(&snapshot.root)),
            phase: Phase::Review,
            attestation_error: None,
            acceptance,
        })
    }

    /// `true` when this surface was mounted by the acceptance env var.
    pub fn acceptance(&self) -> bool {
        self.acceptance
    }

    /// `true` while a decision is with the server.
    pub fn submitting(&self) -> bool {
        self.phase == Phase::Submitting
    }

    /// The server's attestation outcome for the last submitted decision, if it
    /// failed. `Some` also implies `!submitting`: the round-trip resolved, so
    /// the surface is answerable again.
    pub fn attestation_error(&self) -> Option<&str> {
        self.attestation_error.as_deref()
    }

    /// Record a failed trust round-trip: clears the in-flight state so the
    /// decision resumes, keeping the gate mounted with the cause on screen.
    pub fn note_attestation_error(&mut self, message: String) {
        self.phase = Phase::Review;
        self.attestation_error = Some(message);
    }

    /// The offered assets, in display order.
    pub fn rows(&self) -> &[TrustDomainView] {
        &self.rows
    }

    /// Which rows are ticked, parallel to [`Self::rows`].
    pub fn ticked(&self) -> &[bool] {
        &self.ticked
    }

    /// The row cursor, clamped to the offered rows.
    pub fn highlight(&self) -> usize {
        self.highlight.min(self.rows.len().saturating_sub(1))
    }

    /// The verb a confirm will commit.
    pub fn verb(&self) -> TrustReviewVerb {
        self.verb
    }

    /// Whether the gate offers a choice *between* assets. One asset is a binary
    /// decision, so `Space` is not advertised and a checkbox is not painted —
    /// and, because the state machine agrees, it cannot be toggled either.
    pub fn offers_asset_choice(&self) -> bool {
        self.rows.len() > 1
    }

    /// Whether the workspace path is worth a line.
    ///
    /// A project-scoped decision happens inside the directory the user just
    /// opened, so the path is zero information and costs a line. It becomes
    /// load-bearing exactly when the offered set crosses the project boundary — a
    /// user-global asset is on the list, and "is this my project or my whole
    /// machine?" is the question that decides it.
    pub fn shows_workspace(&self) -> bool {
        !self.root.is_empty()
            && self
                .rows
                .iter()
                .any(|row| row.domain == TrustDomain::UserAssets)
    }

    /// Every offered domain, in display order.
    pub fn offered_domains(&self) -> Vec<TrustDomain> {
        self.rows.iter().map(|row| row.domain).collect()
    }

    /// Apply one action. Returns `Some(outcome)` only when the action **commits
    /// a decision**; every other action (navigation, toggling, an in-flight
    /// press) returns `None` and leaves the surface mounted.
    ///
    /// There is deliberately no `Cancel`: a review that can be dismissed without
    /// naming an answer is a review that gets dismissed unread.
    pub fn apply(&mut self, action: TrustReviewAction) -> Option<TrustReviewOutcome> {
        if self.phase == Phase::Submitting {
            return None;
        }
        match action {
            TrustReviewAction::Up => self.move_row(false),
            TrustReviewAction::Down => self.move_row(true),
            TrustReviewAction::Toggle => self.toggle_row(),
            TrustReviewAction::VerbPrev => self.move_verb(false),
            TrustReviewAction::VerbNext => self.move_verb(true),
            TrustReviewAction::Submit => return self.commit(),
        }
        None
    }

    fn move_row(&mut self, forward: bool) {
        let count = self.rows.len();
        if count <= 1 {
            return;
        }
        self.highlight = if forward {
            (self.highlight() + 1) % count
        } else {
            (self.highlight() + count - 1) % count
        };
    }

    fn toggle_row(&mut self) {
        // A one-row gate is a binary decision, not a selection: `Space` there
        // would be a live toggle for behaviour the footer never advertises, and
        // ticking it off would silently turn a grant into ... nothing.
        if !self.offers_asset_choice() {
            return;
        }
        let idx = self.highlight();
        if let Some(ticked) = self.ticked.get_mut(idx) {
            *ticked = !*ticked;
        }
    }

    fn move_verb(&mut self, forward: bool) {
        let all = TrustReviewVerb::ALL;
        let count = all.len();
        let current = all.iter().position(|verb| *verb == self.verb).unwrap_or(0);
        let next = if forward {
            (current + 1) % count
        } else {
            (current + count - 1) % count
        };
        self.verb = all[next];
    }

    fn commit(&mut self) -> Option<TrustReviewOutcome> {
        let (decision, domains) = match self.verb {
            TrustReviewVerb::Decline => (TrustDecision::Deny, self.offered_domains()),
            TrustReviewVerb::Trust => {
                let granted: Vec<TrustDomain> = self
                    .rows
                    .iter()
                    .zip(&self.ticked)
                    .filter(|(_, ticked)| **ticked)
                    .map(|(row, _)| row.domain)
                    .collect();
                if granted.is_empty() {
                    // Granting nothing is not a decision, and it is certainly
                    // not a refusal: the user has a verb for that. Stay put and
                    // let the consequence line say what an unticked row means.
                    return None;
                }
                (TrustDecision::Grant, granted)
            }
        };
        self.phase = Phase::Submitting;
        Some(TrustReviewOutcome { decision, domains })
    }
}

/// Paint the review surface into `area`: the pure-black backdrop and the
/// centered decision card.
///
/// `area` is the thread scene's body — everything beneath the head band — so the
/// surface can never paint over the tab strip or the scene bar. The caller mounts
/// its pointer barrier over the same rect ([`crate::shell::render`]
/// `draw_trust_review_body`), which is why this returns nothing: the body, not
/// the card, is the region that must be inert.
pub fn draw_trust_review(f: &mut Frame<'_>, area: Rect, state: &TrustReviewState, theme: &Theme) {
    // Full-bleed pure dark backdrop: distinct from `theme.surface()` (the chat
    // surface) so the body cannot be mistaken for a live transcript, and flat so
    // the card's elevated step reads as the only object on it.
    f.render_widget(
        &mut Block::default().style(Style::default().bg(theme.backdrop)),
        area,
    );

    let width = panel_width(area);
    let h_pad = card_h_padding(width);
    let body_width = width.saturating_sub(2 * h_pad) as usize;
    let card_bg = theme.panel();

    let mut sections = Sections {
        context: context_lines(state, theme, body_width, card_bg),
        title: title_lines(state, theme, body_width, card_bg),
        headline: headline_lines(state, theme, body_width, card_bg),
        rows: row_lines(state, theme, body_width),
        verbs: verb_lines(state, theme, body_width),
        consequence: consequence_lines(state, theme, body_width, card_bg),
        footer: footer_lines(state, theme, body_width, card_bg),
    };

    let fits =
        |line_count: usize, v_pad: u16| -> bool { line_count as u16 + 2 * v_pad <= area.height };

    // The degradation ladder, in the order it gives things up. The invariant it
    // protects is the one thing a decision cannot lose: **the answer and every
    // row it is about**. A plain `Paragraph` in a too-tall rect clips the bottom
    // off, and here the bottom is the footer — so a security decision could be
    // painted with no visible key to commit it and no visible statement of what
    // was ticked. That is the worst possible failure for this surface, and the
    // app's own minimum (44x12) hit it with six assets.
    //
    // Each rung is a complete attempt: separators first (sections become
    // adjacent; the band and the tones still separate them), then the context
    // line (acceptance banner, failure cause, workspace path), then the
    // consequence line, then the headline. Within a rung the card's own vertical
    // padding is yielded before the rung below is taken, because on a body of
    // exactly the decision's height the padding is all that is left to give.
    let mut chosen = None;
    for (drop_context, drop_consequence, drop_headline) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (true, true, true),
    ] {
        if drop_context {
            sections.context.clear();
        }
        if drop_consequence {
            sections.consequence.clear();
        }
        if drop_headline {
            sections.headline.clear();
        }
        // Separators are the first thing to go, not the last: they cost a row
        // each and say nothing the band and the tones do not already say.
        for separators in [true, false] {
            let lines = sections.join(body_width, card_bg, separators);
            if fits(lines.len(), CARD_V_PADDING) {
                chosen = Some((lines, CARD_V_PADDING));
                break;
            }
            if fits(lines.len(), 0) {
                chosen = Some((lines, 0));
                break;
            }
        }
        if chosen.is_some() {
            break;
        }
    }
    let Some((lines, v_pad)) = chosen else {
        draw_decision_too_small(f, area, state.rows().len(), width, theme);
        return;
    };

    let card_height = (lines.len() as u16 + 2 * v_pad).min(area.height);
    let panel = centered_panel(area, width, card_height);
    let inner = paint_card_chrome(f, panel, h_pad, v_pad, theme, card_bg);

    f.render_widget(
        &mut Paragraph::new(lines)
            .alignment(Alignment::Left)
            .style(Style::default().bg(card_bg)),
        inner,
    );
}

/// State the geometry instead of painting a decision the body cannot hold.
///
/// The one thing this surface must never do is answer a question it could not
/// show: a partially painted card means the user decides about rows they cannot
/// see, and a card whose footer fell off the bottom means a mandatory decision
/// with no visible key to commit it. So below the decision's own height the body
/// says so — the same contract the app applies to its whole frame
/// ([`nuo_ui_primitives::design::below_minimum`]), scoped to what this card
/// needs.
fn draw_decision_too_small(
    f: &mut Frame<'_>,
    area: Rect,
    asset_count: usize,
    width: u16,
    theme: &Theme,
) {
    let body_width = width.saturating_sub(2 * card_h_padding(width)) as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();
    push_wrapped_styled(
        &mut lines,
        "",
        "",
        trust_gate::GATE_TITLE,
        Style::default()
            .fg(theme.brand())
            .add_modifier(Modifier::BOLD),
        body_width,
    );
    push_wrapped_styled(
        &mut lines,
        "",
        "",
        &format!(
            "{asset_count} assets need a decision, which does not fit this viewport. Resize the terminal to review them."
        ),
        Style::default().fg(theme.warn()),
        body_width,
    );
    let height = (lines.len() as u16).min(area.height);
    let panel = centered_panel(area, width, height);
    f.render_widget(&mut Paragraph::new(lines).alignment(Alignment::Left), panel);
}

/// Paint the card surface and return the inner content rect.
///
/// Under `Chromatic` (TrueColor / 256-color), the card is borderless and
/// separated from the backdrop purely by its elevated `theme.panel()` fill plus
/// `h_pad` / `v_pad` breathing room. Under `Structured` / `Hybrid`, where
/// background luminance steps are unavailable, an explicit bounding box frames
/// the card while keeping the exact same `inner.width`.
fn paint_card_chrome(
    f: &mut Frame<'_>,
    panel: Rect,
    h_pad: u16,
    v_pad: u16,
    theme: &Theme,
    card_bg: Color,
) -> Rect {
    match theme.elevation {
        ElevationArchetype::Chromatic => {
            f.render_widget(
                &mut Block::default().style(Style::default().bg(card_bg)),
                panel,
            );
            Rect {
                x: panel.x + h_pad,
                y: panel.y + v_pad,
                width: panel.width.saturating_sub(2 * h_pad),
                height: panel.height.saturating_sub(2 * v_pad),
            }
        }
        ElevationArchetype::Structured | ElevationArchetype::Hybrid => {
            if v_pad > 0 && panel.height >= 3 && panel.width >= 3 {
                let border_type = match theme.elevation {
                    ElevationArchetype::Structured => border_type_for_glyphs(&theme.glyphs),
                    _ => graticule::BorderType::Plain,
                };
                let mut block = Block::default()
                    .borders(graticule::Borders::ALL)
                    .border_type(border_type)
                    .border_style(Style::default().fg(theme.text))
                    .style(Style::default().fg(theme.text).bg(card_bg));
                let framed = block.inner(panel);
                f.render_widget(&mut block, panel);
                let inner_h_pad = h_pad.saturating_sub(1);
                Rect {
                    x: framed.x + inner_h_pad,
                    y: framed.y,
                    width: framed.width.saturating_sub(2 * inner_h_pad),
                    height: framed.height,
                }
            } else {
                f.render_widget(
                    &mut Block::default().style(Style::default().bg(card_bg)),
                    panel,
                );
                Rect {
                    x: panel.x + h_pad,
                    y: panel.y + v_pad,
                    width: panel.width.saturating_sub(2 * h_pad),
                    height: panel.height.saturating_sub(2 * v_pad),
                }
            }
        }
    }
}

fn blank_card_line(body_width: usize, card_bg: Color) -> Line<'static> {
    if card_bg == Color::Reset || body_width == 0 {
        Line::default()
    } else {
        Line::from(Span::styled(
            " ".repeat(body_width),
            Style::default().bg(card_bg),
        ))
    }
}

/// The card's sections, in paint order.
struct Sections {
    /// Context above the title: acceptance mode, a failed attestation, the
    /// workspace path. Never the decision.
    context: Vec<Line<'static>>,
    /// The surface's name (and the in-flight notice).
    title: Vec<Line<'static>>,
    /// Why the gate is open.
    headline: Vec<Line<'static>>,
    /// The ticked assets.
    rows: Vec<Line<'static>>,
    /// The two verbs, one of which owns the confirm key.
    verbs: Vec<Line<'static>>,
    /// What an unticked row means.
    consequence: Vec<Line<'static>>,
    /// The keys that answer the question.
    footer: Vec<Line<'static>>,
}

impl Sections {
    /// Concatenate with exactly one blank row between adjacent sections.
    ///
    /// A blank row rather than a rule: the sections are already distinct
    /// surfaces and tones, so a line glyph would spend a row to restate a
    /// boundary the background step already draws — and would read as a table
    /// header where there is no table. An empty section contributes nothing,
    /// including no separator.
    fn join(&self, body_width: usize, card_bg: Color, separators: bool) -> Vec<Line<'static>> {
        let mut out: Vec<Line<'static>> = Vec::new();
        for section in [
            &self.context,
            &self.title,
            &self.headline,
            &self.rows,
            &self.verbs,
            &self.consequence,
            &self.footer,
        ] {
            if section.is_empty() {
                continue;
            }
            if separators && !out.is_empty() {
                out.push(blank_card_line(body_width, card_bg));
            }
            out.extend(section.iter().cloned());
        }
        out
    }
}

/// Context above the title: the acceptance banner, a failed attestation, and
/// the workspace path when it disambiguates. Every one of these is *context*,
/// never the decision.
fn context_lines(
    state: &TrustReviewState,
    theme: &Theme,
    body_width: usize,
    card_bg: Color,
) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();

    if state.acceptance() {
        push_wrapped_styled(
            &mut lines,
            "",
            "",
            "Acceptance mode (NUO_FORCE_TRUST_REVIEW) — this decision persists against the real workspace.",
            Style::default()
                .fg(theme.warn())
                .bg(card_bg)
                .add_modifier(Modifier::BOLD),
            body_width,
        );
        lines.push(blank_card_line(body_width, card_bg));
    }

    if let Some(error) = state.attestation_error() {
        push_wrapped_styled(
            &mut lines,
            "",
            "",
            "Trust was not applied",
            Style::default()
                .fg(theme.err())
                .bg(card_bg)
                .add_modifier(Modifier::BOLD),
            body_width,
        );
        push_wrapped_styled(
            &mut lines,
            "",
            "",
            error,
            Style::default().fg(theme.err()).bg(card_bg),
            body_width,
        );
    }

    if state.shows_workspace() {
        push_wrapped_styled(
            &mut lines,
            "",
            "",
            &state.root,
            Style::default().fg(theme.dim()).bg(card_bg),
            body_width,
        );
    }

    lines
}

/// The surface's name. Not bracketed — brackets are this product's badge and
/// count slots.
fn title_lines(
    state: &TrustReviewState,
    theme: &Theme,
    body_width: usize,
    card_bg: Color,
) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    push_wrapped_styled(
        &mut lines,
        "",
        "",
        trust_gate::GATE_TITLE,
        Style::default()
            .fg(theme.brand())
            .bg(card_bg)
            .add_modifier(Modifier::BOLD),
        body_width,
    );
    // While a decision is in flight the card keeps its identity and states the
    // one thing that is true: the wait.
    if state.submitting() {
        push_wrapped_styled(
            &mut lines,
            "",
            "",
            "Applying trust settings…",
            Style::default()
                .fg(theme.running())
                .bg(card_bg)
                .add_modifier(Modifier::BOLD),
            body_width,
        );
    }
    lines
}

/// Why the gate is open — one line per reason class present, and nothing else.
fn headline_lines(
    state: &TrustReviewState,
    theme: &Theme,
    body_width: usize,
    card_bg: Color,
) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let headline = trust_gate::headline(&state.rows);
    if headline.is_empty() {
        return lines;
    }
    push_wrapped_styled(
        &mut lines,
        "",
        "",
        &headline,
        Style::default().fg(theme.fg()).bg(card_bg),
        body_width,
    );
    lines
}

/// The decision band: one row per offered asset, name left, status right.
fn row_lines(state: &TrustReviewState, theme: &Theme, body_width: usize) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    // A submitted decision is in flight: the rows are no longer answerable, so
    // they are not painted at all rather than painted and ignored.
    if state.submitting() || body_width == 0 {
        return lines;
    }
    let multi = state.offers_asset_choice();
    for (idx, (row, ticked)) in state.rows().iter().zip(state.ticked()).enumerate() {
        lines.push(render_row(
            row,
            RowPoint {
                highlighted: multi && idx == state.highlight(),
                ticked: *ticked,
            },
            multi,
            theme,
            body_width,
        ));
    }
    lines
}

/// Whether a row is pointed at and ticked.
#[derive(Clone, Copy)]
struct RowPoint {
    highlighted: bool,
    ticked: bool,
}

/// Paint one decision row: marker, name, and the status column.
///
/// A checkbox only appears when the gate offers a choice of assets. One asset is
/// a binary decision — the *verb* is the answer — so a checkbox there would be a
/// control with nothing to control.
fn render_row(
    row: &TrustDomainView,
    point: RowPoint,
    multi_select: bool,
    theme: &Theme,
    body_width: usize,
) -> Line<'static> {
    // The pointed-at row rides one luminance step above the resting band, so the
    // cursor and the selection are two signals: bright band = "you are here",
    // filled box = "this one is included".
    //
    // On a palette with no luminance ladder (`Structured`: every background is
    // `Reset`, so `selected()` and `raised()` are the same value) that step is
    // invisible, and the cursor would be an artifact of the state machine rather
    // than something a user can see. The archetype's own cursor vocabulary is
    // reverse video — the same one `ChoiceOptionRow` and `Theme::selection_style`
    // fall back to — so the band is raised with a modifier instead of a color.
    let no_ladder = theme.selected() == theme.raised();
    let band_highlight = point.highlighted && !no_ladder;
    let bg = if band_highlight {
        theme.selected()
    } else {
        theme.raised()
    };
    // Everything painted on a reverse-video cursor row must agree, or half the
    // line would invert and the other half would not.
    let cursor_modifier = if point.highlighted && no_ladder {
        Modifier::REVERSE
    } else {
        Modifier::empty()
    };
    let marker = if multi_select {
        ChoiceMarker::Checkbox
    } else {
        ChoiceMarker::None
    };
    let fg = if band_highlight {
        contrast_fg(bg)
    } else {
        theme.fg()
    };
    let style = ChoiceStyle {
        bg,
        fg,
        dim: if band_highlight {
            contrast_fg(bg)
        } else {
            theme.muted()
        },
    };

    // On the pointed-at band the marker and the status join the row's own
    // contrast pair; the `ok`/`dim` tones are calibrated against the resting
    // band and would sink into a highlighted one.
    let marker_style = if band_highlight {
        Style::default()
            .bg(bg)
            .fg(contrast_fg(bg))
            .add_modifier(Modifier::BOLD)
    } else if point.highlighted {
        Style::default()
            .bg(bg)
            .fg(theme.ok())
            .add_modifier(Modifier::BOLD | cursor_modifier)
    } else if point.ticked {
        Style::default()
            .bg(bg)
            .fg(theme.ok())
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().bg(bg).fg(theme.dim())
    };
    let label_style = if point.highlighted {
        Style::default()
            .bg(bg)
            .fg(fg)
            .add_modifier(Modifier::BOLD | cursor_modifier)
    } else {
        Style::default().bg(bg).fg(fg)
    };
    let status_style = Style::default().bg(bg).fg(if band_highlight {
        style.dim
    } else {
        row.status.tone(theme)
    });

    // The two fields share one row with a hard budget, so one of them has to
    // degrade when they cannot both fit whole. Which one is a semantic choice,
    // not a layout accident:
    //
    // - the **status** is a closed vocabulary of one-word tokens, so a truncated
    //   one reads as a *different* status (`new` clipped to `ne` is not an
    //   abbreviation, it is a word that does not exist);
    // - the **path** abbreviates legibly (`.nuo/config.toml` -> `.nuo/conf…`),
    //   and the row still names the asset family.
    //
    // So the label yields first, and only when there is not even room for a
    // readable label does the status drop — the row then keeps its name and the
    // card's headline still states why the gate is open.
    let gutter = nuo_ui_primitives::components::row::GUTTER;
    let marker_width =
        nuo_ui_primitives::components::options::style_marker_width(marker, point.ticked);
    let gap = if marker == ChoiceMarker::None { 0 } else { 1 };
    let status = row.status.token();
    let status_width = status.width();
    let fixed = gutter + marker_width + gap + nuo_ui_primitives::components::row::GROUP_GAP;
    let label_budget = body_width.saturating_sub(fixed + status_width);
    // A label squeezed below its overflow strategy's own floor says nothing true,
    // so at that point the status yields instead and the name survives whole-ish.
    let (label_text, show_status) = if label_budget >= Overflow::End.min_width() {
        (
            fit_with(
                row.label,
                label_budget,
                Overflow::End,
                theme.glyphs.ellipsis,
            )
            .text,
            true,
        )
    } else {
        (
            fit_with(
                row.label,
                body_width.saturating_sub(gutter + marker_width + gap),
                Overflow::End,
                theme.glyphs.ellipsis,
            )
            .text,
            false,
        )
    };

    // Marker and name are *one* field — the marker qualifies the name — so they
    // share a group and one column of air.
    let mut line = ListRow::new(style, body_width).group(
        RowGroup::fixed()
            .styled(
                RowStyledAtom {
                    text: style.marker_glyph(marker, point.ticked).to_string(),
                    style: marker_style,
                },
                0,
            )
            .styled(
                RowStyledAtom {
                    text: label_text,
                    style: label_style,
                },
                gap,
            ),
    );
    if show_status {
        line = line.group(RowGroup::trailing().styled(
            RowStyledAtom {
                text: status.to_string(),
                style: status_style,
            },
            0,
        ));
    }
    line.finish()
}

/// The two verbs as one band: the focused one is filled, the other rests on the
/// raised band. The confirm key commits whichever is filled.
fn verb_lines(state: &TrustReviewState, theme: &Theme, body_width: usize) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    if state.submitting() || body_width == 0 {
        return lines;
    }
    let resting = theme.raised();
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut used = 0usize;
    for (idx, verb) in TrustReviewVerb::ALL.iter().copied().enumerate() {
        if idx > 0 {
            spans.push(Span::styled(
                "  ",
                Style::default().bg(resting).fg(theme.muted()),
            ));
            used += 2;
        }
        let focused = verb == state.verb();
        // A decline is a destructive verb: focused, it takes the error tone, the
        // same contrast pair the permission sheet's reject button uses.
        //
        // A palette that cannot fill (Structured / VT100 / monochrome, where every
        // color is `Reset`) degrades to **reverse video**, the archetype's own
        // focus vocabulary ([`Theme::focus_style`], [`Theme::selection_style`]).
        // Filling with `brand()` there would paint `Reset` on `Reset` and leave
        // the two verbs distinguishable only by bold weight — the same defect the
        // row cursor had.
        let text = format!(" {} ", verb.label());
        used += text.width();
        let style = if focused {
            if theme.elevation.is_chromatic() {
                let bg = match verb {
                    TrustReviewVerb::Trust => theme.brand(),
                    TrustReviewVerb::Decline => theme.err(),
                };
                Style::default()
                    .bg(bg)
                    .fg(contrast_fg(bg))
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().add_modifier(Modifier::REVERSE | Modifier::BOLD)
            }
        } else {
            Style::default().bg(resting).fg(theme.muted())
        };
        spans.push(Span::styled(text, style));
    }
    if used < body_width {
        spans.push(Span::styled(
            " ".repeat(body_width - used),
            Style::default().bg(resting),
        ));
    }
    lines.push(Line::from(spans));
    lines
}

/// What an unticked row means. Stated once, in a secondary tone, beneath the
/// band — it answers a different question than the headline does.
fn consequence_lines(
    state: &TrustReviewState,
    theme: &Theme,
    body_width: usize,
    card_bg: Color,
) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    if state.submitting() {
        return lines;
    }
    push_wrapped_styled(
        &mut lines,
        "",
        "",
        trust_gate::GATE_CONSEQUENCE,
        Style::default().fg(theme.muted()).bg(card_bg),
        body_width,
    );
    lines
}

/// The keys that answer the question — only the ones that exist, and never a
/// key that leaves without deciding.
fn footer_lines(
    state: &TrustReviewState,
    theme: &Theme,
    body_width: usize,
    card_bg: Color,
) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    if state.submitting() {
        return lines;
    }

    let mut affordances: Vec<KeyAffordance> = Vec::new();
    // The confirm key names the verb it will commit, so the footer cannot
    // promise a grant while the refusal verb is focused.
    affordances.push(KeyAffordance::with_intent_and_rank(
        "Enter",
        state.verb().key_label(),
        AffordanceIntent::Primary,
        90,
    ));
    // Two verbs always exist, so the key that walks between them always does.
    affordances.push(KeyAffordance::with_intent_and_rank(
        nuo_ui_primitives::keyvocab::ARROWS_LR,
        "verb",
        AffordanceIntent::Neutral,
        70,
    ));
    if state.offers_asset_choice() {
        affordances.push(KeyAffordance::with_intent_and_rank(
            nuo_ui_primitives::keyvocab::ARROWS_UD,
            "move",
            AffordanceIntent::Neutral,
            60,
        ));
        affordances.push(KeyAffordance::with_intent_and_rank(
            nuo_ui_primitives::keyvocab::SPACE,
            "toggle",
            AffordanceIntent::Neutral,
            50,
        ));
    }

    // Degrade by **dropping** the least important affordance, never by painting
    // `F1 more`. The shared ladder's overflow slot is a promise that `F1` opens a
    // legend listing what it hid; this surface has no such legend (F1 is the
    // global Help dialog, which cannot answer or even name the review's keys), so
    // an overflow indicator here would advertise a key that does nothing. The set
    // is finite and ordered by rank, so "keep the two keys that end the decision"
    // is a loop with a known bound rather than a legend nobody reads.
    let layout = loop {
        let layout = layout_affordances(&affordances, body_width, theme, card_bg, None);
        if !layout.has_overflow || affordances.len() <= 2 {
            break layout;
        }
        // `toggle` (rank 50) goes first, then `move` (60); the confirm key (90)
        // and the verb key (70) are the two that end a decision and never drop.
        let lowest = affordances
            .iter()
            .enumerate()
            .min_by_key(|(_, a)| a.rank)
            .map(|(idx, _)| idx)
            .unwrap_or(0);
        affordances.remove(lowest);
    };
    let mut spans = layout.spans;
    if card_bg != Color::Reset && layout.visual_width < body_width {
        spans.push(Span::styled(
            " ".repeat(body_width - layout.visual_width),
            Style::default().bg(card_bg),
        ));
    }
    lines.push(Line::from(spans));
    lines
}

/// The card's outer width: a compact measure that yields to the screen.
///
/// The measure is the design constraint and the terminal is the hard one — the
/// *opposite* of a percentage of the viewport. A percentage made the panel narrow
/// on a narrow terminal (where the prompt most needs its columns) and wide on a
/// wide one (where the eye least wants the travel). Capping at `PANEL_MAX_WIDTH`
/// (56) keeps the card compact and centered rather than spanning the full width
/// of an 80–100 column terminal, while yielding only `PANEL_H_MARGIN` when the
/// terminal is narrower.
pub(crate) fn panel_width(area: Rect) -> u16 {
    if area.width <= PANEL_H_MARGIN {
        area.width
    } else {
        (area.width - PANEL_H_MARGIN).min(PANEL_MAX_WIDTH)
    }
}

/// Horizontal inner padding (each side) for a card of outer width `panel_w`.
pub(crate) fn card_h_padding(panel_w: u16) -> u16 {
    CARD_H_PADDING.min(panel_w.saturating_sub(1) / 2)
}

/// Center a `width` × `height` panel inside `area`.
///
/// The height is the content's own: the panel is exactly as tall as what it
/// paints, then centered. Sizing to a fixed slab pinned a short prompt to the
/// top of the screen and left the bottom two-thirds black, which read as a
/// rendering bug rather than as a decision surface.
fn centered_panel(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

#[cfg(test)]
mod tests;
