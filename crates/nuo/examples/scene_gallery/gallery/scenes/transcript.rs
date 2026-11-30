//! Transcript-shaped scenes: the stream, its focus lift, and the workspace
//! trust review that replaces the stream body when a decision is pending.
//!
//! All three go through `draw_transcript` / `draw_trust_review_body`, the exact
//! entry points the event loop calls, and paint the composer and model bar from
//! the stage's resolved paint contract rather than from the base palette.

use graticule::Frame;
use nuo::shell::composer::{
    ComposerDrawOptions, ComposerProps, ComposerText, draw_composer_with_options,
};
use nuo::shell::composer_hints::ComposerHints;
use nuo::shell::render::{
    FocusPlane, ModelBarKeys, ModelBarProps, TranscriptProps, draw_model_bar, draw_transcript,
};
use nuo::shell::trust_review::TrustReviewState;
use nuo_view::model::layout::{InteractiveTarget, InteractiveTargetKind, LayoutMap};
use nuo_view::model::selection::SelectionState;

use super::super::SceneCtx;
use super::super::fixtures::{MODEL, PROVIDER, StageFixture, StageParams};

/// A live round: three-tier head band with a breathing running tab and an
/// attention tab, every terminal tool-step state, the breathing activity strip,
/// the model bar and a focused composer with a caret.
pub fn running(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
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
                StageParams {
                    activity: "running",
                    input: INPUT_TEXT,
                    focus_plane: FocusPlane::Composer,
                    ..StageParams::default()
                },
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
    paint_footer(
        frame,
        &mut layout_map,
        &render,
        &selection,
        FooterMode::focused(INPUT_TEXT, INPUT_CARET),
        48_200,
        142_000_000,
    );
}

/// The same exchange with the keyboard on the transcript: whole-frame focus
/// lift, gutter marker, one hovered collapsed step, the queue and tasks bars,
/// and an unfocused composer.
pub fn browse(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    let fixture = StageFixture::browsing();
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
                StageParams {
                    activity: "running",
                    focus_plane: FocusPlane::Transcript,
                    can_back: true,
                    unattended: true,
                    ..StageParams::default()
                },
            ),
            messages: &fixture.messages,
            scroll: 0,
            selection: &selection,
            cell_selection: None,
            subagent_bar: None,
            hovered_step: Some(2),
            focused_entry: Some(InteractiveTarget {
                message_idx: 6,
                block_idx: 0,
                kind: InteractiveTargetKind::ToolStep,
            }),
            layout: nuo_view::layout::Strategy::TurnBand,
            height_cache: None,
        },
    );
    paint_footer(
        frame,
        &mut layout_map,
        &render,
        &selection,
        FooterMode::binary(),
        154_000,
        418_000_000,
    );
}

/// The workspace trust review as the thread body: the shared head band and
/// scene bar stay on screen, the footer stack is deliberately empty, and the
/// decision card is the only thing in the body (ADR-0270).
///
/// The state is the production acceptance fixture: a synthesized snapshot with
/// every domain awaiting review, which is the composition the acceptance run
/// exercises.
pub fn trust_review(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    let fixture = StageFixture::running();
    let review = TrustReviewState::acceptance_fixture();
    let stage = fixture.stage(
        ctx.theme,
        ctx.spinner_phase,
        ctx.round_started_at,
        StageParams {
            activity: "",
            focus_plane: FocusPlane::Composer,
            ..StageParams::default()
        },
    );
    let (_render, _body) = nuo::shell::render::draw_trust_review_body(frame, &stage, &review);
}

const INPUT_TEXT: &str = "Check Paper light contrast as well";
const INPUT_CARET: usize = 34;

/// How the footer slot is painted under the transcript.
enum FooterMode<'a> {
    /// A focused composer with a visible caret over `input`.
    Focused { input: &'a str, caret: usize },
    /// An unfocused composer with no caret and no ghost text.
    Idle,
}

impl FooterMode<'_> {
    fn focused(input: &str, caret: usize) -> FooterMode<'_> {
        FooterMode::Focused { input, caret }
    }

    fn binary() -> FooterMode<'static> {
        FooterMode::Idle
    }
}

/// Paint the composer and model bar into the footer slot of the *same* frame the
/// transcript just laid out.
///
/// The theme comes from the render's resolved paint contract, never from the
/// base palette: while the transcript plane owns the keyboard the whole frame is
/// lifted, and a footer painted from the base palette would sit on the wrong
/// page. That is the defect this parameter exists to make unreachable.
fn paint_footer(
    frame: &mut Frame<'_>,
    layout_map: &mut LayoutMap,
    render: &nuo::shell::render::StageRender,
    selection: &SelectionState,
    mode: FooterMode<'_>,
    context_tokens: usize,
    cost_nano_usd: u64,
) {
    let footer_theme = render.paint.theme();
    let (input, byte_cursor, focused, show_caret) = match mode {
        FooterMode::Focused { input, caret } => (input, caret, true, true),
        FooterMode::Idle => ("", 0, false, false),
    };
    if render.input_rect.height > 0 {
        let mut input_scroll = 0;
        draw_composer_with_options(
            ComposerProps {
                frame,
                input_rect: render.input_rect,
                theme: footer_theme,
                layout_map,
                input_scroll: &mut input_scroll,
                selection,
            },
            ComposerText { input, byte_cursor },
            ComposerDrawOptions {
                focused,
                show_caret,
                follow_caret: true,
                record: false,
                image_count: 0,
                paste_count: 0,
                hints: ComposerHints::default(),
                ghost_text: None,
            },
        );
    }
    if render.hint_rect.height > 0 {
        draw_model_bar(
            frame,
            render.hint_rect,
            ModelBarProps {
                current_model: MODEL,
                model_label: Some("Claude Sonnet 4.5"),
                model_available: true,
                provider_name: Some(PROVIDER),
                reasoning_effort: Some("high"),
                context_tokens: Some(context_tokens),
                context_window: 200_000,
                cost_nano_usd: Some(cost_nano_usd),
            },
            footer_theme,
            ModelBarKeys::default(),
        );
    }
}
