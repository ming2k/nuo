//! Telemetry scenes: the token/round statistics and the session trace.
//!
//! Both are modals over a recessed thread. The fixtures are the protocol types
//! the server produces (`TokenSourceReport`, `RoundSummary`), not a presentation
//! shim, so the tables, the timing breakdown and the TPS arithmetic all execute
//! on data shaped like the real ledger.

use graticule::Frame;
use nuo::shell::overlays::telemetry::{draw_session_trace_modal, draw_thread_stats_modal};
use nuo::shell::surfaces::TraceView;
use nuo_view::model::layout::LayoutMap;
use nuo_view::model::selection::SelectionState;

use super::super::SceneCtx;
use super::super::fixtures::{
    StageFixture, StageParams, context_usage, round_summaries, running_transcript, token_report,
};
use nuo::shell::render::{TranscriptProps, draw_transcript, recess_backdrop, tab_body};
use nuo_ui_primitives::primitives::Recess;

/// `/stats`: the token ledger by provider/model, the cache split, and the
/// context-space readout for the live window.
pub fn thread_stats(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    recessed_transcript(frame, ctx);
    let report = token_report();
    let selection = SelectionState::default();
    let mut layout_map = LayoutMap::new();
    let mut scroll = 0usize;
    let _ = draw_thread_stats_modal(
        frame,
        &report,
        context_usage(),
        false,
        &mut scroll,
        ctx.theme,
        &selection,
        &mut layout_map,
    );
}

/// `/trace` at L1: the round list, with the durable round summary behind each
/// row (`Enter` drills into turns, `i` inspects — ADR-0263).
pub fn session_trace(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    recessed_transcript(frame, ctx);
    let report = token_report();
    let summaries = round_summaries();
    let messages = running_transcript();
    let selection = SelectionState::default();
    let mut layout_map = LayoutMap::new();
    let mut scroll = 0usize;
    let mut info_scroll = 0usize;
    let _ = draw_session_trace_modal(
        frame,
        &report,
        &summaries,
        &messages,
        context_usage(),
        0,
        &TraceView::Rounds,
        0,
        Some(super::super::fixtures::TS_BASE_MS + 41_200),
        false,
        &mut scroll,
        &mut info_scroll,
        ctx.theme,
        &selection,
        &mut layout_map,
    );
}

/// Paint the transcript a thread dialog is opened over, then dim its tab body
/// — the tab strip above stays live (ADR-0288).
fn recessed_transcript(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    let fixture = StageFixture::running();
    let selection = SelectionState::default();
    let mut layout_map = LayoutMap::new();
    let render = draw_transcript(
        frame,
        &mut layout_map,
        TranscriptProps {
            stage: fixture.stage(
                ctx.theme,
                ctx.spinner_phase,
                ctx.round_started_at,
                StageParams::default(),
            ),
            messages: &fixture.messages,
            scroll: 0,
            selection: &selection,
            cell_selection: None,
            subagent_bar: None,
            hovered_step: None,
            focused_entry: None,
            layout: nuo_view::layout::Strategy::TurnBand,
            height_cache: None,
        },
    );
    let body = tab_body(frame.area(), render.tab_bar_rect);
    recess_backdrop(frame, body, Recess::Dim, ctx.theme);
}
