//! The two full-screen peer surfaces: the patch review and the fleet
//! dashboard. Both paint the entire frame — including their own head band —
//! exactly as they do when they replace the transcript in production.

use graticule::Frame;
use nuo::shell::overlays::dashboard::{DashboardFocus, DashboardProps, draw_dashboard};
use nuo::shell::overlays::diff_viewer::{DiffSceneProps, draw_diff_scene};
use nuo_view::view_header::TabBarProps;

use super::super::SceneCtx;
use super::super::fixtures::{StageFixture, dashboard_console, dashboard_rows, diff_state};

/// Multi-file patch inspection: change bars, syntax tint, review state, and the
/// active tab's own badge in the head band.
pub fn diff(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    let fixture = StageFixture::running();
    let tab_bar = TabBarProps {
        active_tab: 0,
        ..fixture.tab_bar(ctx.spinner_phase)
    };
    let mut state = diff_state();
    draw_diff_scene(
        frame,
        DiffSceneProps {
            state: Some(&mut state),
            tab_bar: Some(tab_bar),
            lifecycle_status: None,
        },
        ctx.theme,
    );
}

/// The fleet: four threads across `Running`, `NeedsApproval`, `Failed` and
/// `Idle`, one of them a lineage child, plus the console receipt pane.
pub fn dashboard(frame: &mut Frame<'_>, ctx: &SceneCtx<'_>) {
    let fixture = StageFixture::running();
    let rows = dashboard_rows();
    let log = dashboard_console();
    let mut list_scroll = 0;
    let mut detail_scroll = 0;
    let tab_bar = TabBarProps {
        active_tab: 3,
        ..fixture.tab_bar(ctx.spinner_phase)
    };
    draw_dashboard(
        frame,
        DashboardProps {
            rows: &rows,
            selected: 0,
            focus: DashboardFocus::List,
            list_scroll: &mut list_scroll,
            list_follow: false,
            detail_scroll: &mut detail_scroll,
            log: &log,
            prompting: false,
            prompt_create_new: false,
            prompt_text: "",
            cursor_position: 0,
            current_session_id: "thr-8f2a10",
            show_caret: false,
            tab_bar: Some(tab_bar),
            filter: "",
            filtering: false,
            view_usage: false,
            usage_report: None,
            usage_loading: false,
            usage_scroll: 0,
            lifecycle_status: None,
        },
        ctx.theme,
    );
}
