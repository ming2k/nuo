//! Workspace trust manager modal — where the project's asset domains are seen and changed.
//!
//! This is the *manager*; [`nuo_view::trust_gate`] also drives the **review**, which is a
//! different surface for the same model: the review is an interrupt (it mounts when the gate
//! owes a decision and cannot be dismissed), while this is a browse surface opened from the
//! palette (ADR-0290).
//!
//! It exists because `/trust` and `/untrust` were the only way to see or change these
//! decisions, and they were composer spellings for something that belongs to the *project*,
//! not to the conversation. The vocabulary rule left them nowhere to live; this is where.
//!
//! # What it reads, and what it does not
//!
//! The rows come from the thread instance's `WorkspaceSecuritySnapshot` — the same value the
//! harness publishes on every boundary — so opening the dialog costs no round trip, and every
//! decision re-renders from the next snapshot. `g` grants the selected domain for the current
//! content, `d` refuses it, `r` revokes every grant for the workspace. All three travel as
//! typed requests; nothing here parses or formats a command.

use graticule::{Frame, Line};

use super::common::{placeholder, selectable_row};
use crate::shell::render::Theme;
use nuo_ui_primitives::primitives::{
    ContentModalSpec, FooterHint, SCROLL_EDGE_MARGIN, content_modal_area, keyvocab,
    modal_chrome_rows, modal_frame, modal_header, render_body, render_modal_footer,
};
use nuo_view::trust_gate::{TrustDomainStanding, TrustStanding};

/// Draw the workspace trust manager.
///
/// `snapshot` is the foreground thread's security snapshot; `None` means the thread is not
/// attached yet, and the body says so rather than pretending every domain is absent.
pub fn draw_workspace_trust(
    frame: &mut Frame,
    snapshot: Option<&nuo_protocol::WorkspaceSecuritySnapshot>,
    modal_index: usize,
    scroll: &mut usize,
    theme: &Theme,
    workspace_root: Option<&str>,
) -> graticule::Rect {
    let geometry = ContentModalSpec::WORKSPACE_TRUST;
    let rows: Vec<TrustDomainStanding> = snapshot
        .map(nuo_view::trust_gate::domain_standing)
        .unwrap_or_default();
    let content_lines = if rows.is_empty() {
        1
    } else {
        rows.len() as u16
    };
    let desired = content_lines + modal_chrome_rows(geometry.modal_spec());
    let area = content_modal_area(frame, geometry, desired);
    let f = modal_frame(frame, area, theme, true, true);

    modal_header(frame, f.header, "Workspace Trust", theme);

    let mut body: Vec<Line> = Vec::new();
    if rows.is_empty() {
        body.push(placeholder(
            "Waiting for this thread's security snapshot.",
            false,
            theme.muted(),
        ));
    } else {
        let body_w = f.body.width as usize;
        for (i, row) in rows.iter().enumerate() {
            // The hint names what the verbs would do to *this* row, so the footer keys do
            // not have to be memorized against an empty column. The trailing token is the
            // standing itself — a fact about the domain, painted whether or not the row can be
            // changed (the `●`/`○` mark is what carries actionability).
            let hint = match row.standing {
                TrustStanding::Trusted => "d refuses",
                TrustStanding::Denied => "g grants",
                TrustStanding::Pending(_) => "g / d decides",
                TrustStanding::Absent => "nothing declared",
            };
            body.push(selectable_row(
                i,
                modal_index,
                row.label,
                hint,
                row.standing.is_actionable(),
                row.standing.token(),
                row.standing.token(),
                body_w,
                theme,
            ));
        }
    }

    let follow = if rows.is_empty() {
        None
    } else {
        Some(modal_index)
    };
    render_body(
        frame,
        f.body,
        body,
        scroll,
        nuo_ui_primitives::primitives::BodyRenderOptions::new(follow, SCROLL_EDGE_MARGIN, false),
        theme,
    );

    if let Some(fo) = f.footer {
        let workspace_free = workspace_root.is_none();
        let hints: &[FooterHint] = if rows.is_empty() {
            &[FooterHint::always(
                crate::shell::keymap::Key::ESC.display(),
                "close",
            )]
        } else if workspace_free {
            // A workspace-free thread has no project grants to revoke; offering `r` would
            // advertise a no-op.
            &[
                FooterHint::navigation(keyvocab::ARROWS_UD, "select"),
                FooterHint::primary("g", "grant"),
                FooterHint::secondary("d", "refuse"),
                FooterHint::always(crate::shell::keymap::Key::ESC.display(), "close"),
            ]
        } else {
            &[
                FooterHint::navigation(keyvocab::ARROWS_UD, "select"),
                FooterHint::primary("g", "grant"),
                FooterHint::secondary("d", "refuse"),
                FooterHint::secondary("r", "revoke all"),
                FooterHint::always(crate::shell::keymap::Key::ESC.display(), "close"),
            ]
        };
        render_modal_footer(frame, fo, hints, theme);
    }
    area
}
