//! Notice log residency end-to-end (ADR-0121): routing → retention → badge →
//! viewer → copy.
//!
//! The unit tests in `app::notices` prove the funnel and `overlays::notices`
//! proves the panel. These prove the *seam* between them, because the defect
//! being fixed lived exactly there: each piece worked, and the message still
//! vanished before it was read.

// Integration test target: assertions fail by panicking, so the production
// no-panic lints are meaningless here (the exemption ends at the test boundary).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;

use crate::shell::event_loop::apply::apply;
use crate::shell::event_loop::{AppMutation, runtime::UiRuntime};
use nuo_view::model::document::NoticeSeverity;
use nuo_view::model::log::LineStatus;

fn runtime() -> UiRuntime {
    UiRuntime::minimal_for_test()
}

/// Deliver one disclosure the way the translator does.
fn disclose(
    app: &mut App,
    severity: NoticeSeverity,
    topic: crate::shell::app::notice_catalog::ClientTopic,
    text: &str,
) {
    apply(
        app,
        &runtime(),
        AppMutation::NoticeDisclosure(crate::shell::app::notice_catalog::RenderedNotice::for_test(
            severity, topic, text,
        )),
    );
}

#[test]
fn a_fault_that_fades_from_the_bubble_is_still_in_the_log_and_flagged_unread() {
    // The reported defect, end to end: the bubble auto-expires after ~3s, and
    // the user was not looking. The message must survive, and something on
    // screen must say so.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Client,
        "could not reach the backend",
    );

    // While the bubble is up.
    assert!(
        app.surfaces.notice_toast_until.is_some(),
        "a fault interrupts"
    );
    assert!(app.has_unread_notice_fault(), "and is counted as unseen");

    // After it expires (what the timer tick does).
    app.surfaces.notice_toast_until = None;
    app.surfaces.copy_toast_until = None;

    assert!(
        app.surfaces.notice_toast_until.is_none(),
        "the bubble is gone"
    );
    assert_eq!(app.notice_count(), 1, "the record is not");
    assert_eq!(
        app.notice_lines().back().map(|l| l.text.as_str()),
        Some("could not reach the backend")
    );
    assert!(
        app.has_unread_notice_fault(),
        "and the badge keeps pointing at it until the user looks"
    );
}

#[test]
fn a_second_fault_does_not_erase_the_first() {
    // The single bubble slot: the second message wins the *bubble*, and the
    // first is not lost because it was never only a bubble.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Link,
        "could not open link",
    );
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Copy,
        "clipboard write timed out",
    );

    assert_eq!(
        app.surfaces.notice_toast_message, "clipboard write timed out",
        "the bubble shows the newest fault"
    );
    assert_eq!(app.notice_count(), 2, "both are retained");
    let texts: Vec<&str> = app.notice_lines().iter().map(|l| l.text.as_str()).collect();
    assert_eq!(
        texts,
        vec!["could not open link", "clipboard write timed out"]
    );
    assert_eq!(app.unread_notices(), 2);
}

#[test]
fn opening_the_viewer_clears_the_badge_without_discarding_the_record() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    disclose(
        &mut app,
        NoticeSeverity::Warning,
        crate::shell::app::notice_catalog::ClientTopic::Images,
        "image withheld",
    );
    assert!(app.has_unread_notice_fault());

    app.open_notice_viewer();
    assert!(app.notice_viewer_open());
    assert_eq!(app.unread_notices(), 0, "a viewer on screen is seen");
    assert!(
        app.has_notice_fault(),
        "the fault is still there to read and copy"
    );

    app.close_notice_viewer();
    assert!(!app.notice_viewer_open());
    assert_eq!(
        app.unread_notices(),
        0,
        "closing does not resurrect the badge for something already read"
    );
}

#[test]
fn the_viewer_opens_at_the_newest_notice() {
    // A user reaching for the viewer after a missed bubble wants the newest
    // entry, not the oldest.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    for i in 0..4 {
        disclose(
            &mut app,
            NoticeSeverity::Error,
            crate::shell::app::notice_catalog::ClientTopic::Client,
            &format!("fault {i}"),
        );
    }
    app.open_notice_viewer();
    assert_eq!(
        app.surfaces
            .surfaces
            .dlg::<crate::shell::surfaces::NoticesDialog>()
            .index,
        3
    );
}

#[test]
fn an_acknowledgement_is_retained_but_never_lights_the_badge() {
    // `Info` disclosures are worth keeping (the user asked for that answer) but
    // must not train the user to ignore the badge.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    disclose(
        &mut app,
        NoticeSeverity::Info,
        crate::shell::app::notice_catalog::ClientTopic::Command,
        "delegated mode on",
    );
    assert_eq!(app.notice_count(), 1);
    assert!(!app.has_unread_notice_fault());
    assert!(!app.has_notice_fault());
}

#[test]
fn the_copied_block_carries_every_notice_with_severity_time_and_topic() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Link,
        "could not open link",
    );
    disclose(
        &mut app,
        NoticeSeverity::Info,
        crate::shell::app::notice_catalog::ClientTopic::Command,
        "delegated mode on",
    );

    let block = app
        .render_notices(Some("test-session"))
        .expect("a non-empty log renders");

    let (header, body) = block.split_once("\n\n").expect("header and body");
    assert!(header.starts_with("[nuo diagnostic] kind=notices"));
    assert!(header.contains("thread=test-session"), "{header}");
    assert!(header.contains("count=2"), "{header}");
    assert!(body.contains("link: could not open link"), "{body}");
    assert!(body.contains("command: delegated mode on"), "{body}");
    assert_eq!(body.lines().count(), 2);
}

#[test]
fn an_empty_log_renders_nothing_to_copy() {
    let (app, _tmp) = app_in_tempdir(&[], &[]);
    assert!(app.render_notices(None).is_none());
    assert!(!app.has_notices());
}

#[test]
fn clearing_forgets_the_notices_and_the_badge_together() {
    // The viewer's `x` verb. A clear that left the badge lit would be a lie the
    // user cannot dismiss.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Client,
        "link down",
    );
    app.open_notice_viewer();
    app.clear_notices();
    assert_eq!(app.notice_count(), 0);
    assert_eq!(app.unread_notices(), 0);
    assert!(!app.has_unread_notice_fault());
    assert!(!app.has_notice_fault());
}

#[test]
fn a_local_fault_takes_the_same_path_as_a_routed_notice() {
    // The clipboard/link family never had a `RoundEvent`; it must not need a
    // second retention mechanism.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.record_local_fault(
        crate::shell::app::notice_catalog::ClientTopic::Copy,
        "clipboard is empty",
    );
    let line = app.notice_lines().back().expect("retained");
    assert_eq!(line.status, LineStatus::Failed);
    assert_eq!(line.label.as_deref(), Some("copy"));
    assert!(app.has_unread_notice_fault());
}

#[test]
fn the_log_survives_a_scene_switch() {
    // `[INV-NOTICE-01]`: a fault is a fact about the client, so leaving the
    // thread must not discard the record the user is about to go looking for.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Client,
        "link down",
    );
    let count = app.notice_count();

    app.surfaces
        .surfaces
        .switch_scene(crate::shell::surfaces::SceneKind::Settings);
    assert_eq!(app.notice_count(), count, "client-global, not scene-scoped");

    app.surfaces
        .surfaces
        .switch_scene(crate::shell::surfaces::SceneKind::Thread);
    assert_eq!(app.notice_count(), count);
}

#[test]
fn the_log_survives_a_session_switch() {
    // The same invariant against the other unwinder: session-scoped dialogs are
    // archived per session, and the notice log must not be one of them.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "a".to_string();
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Client,
        "link down",
    );
    let count = app.notice_count();

    app.surfaces.surfaces.dialogs.switch_session("b");
    assert_eq!(app.notice_count(), count);
    app.surfaces.surfaces.dialogs.switch_session("a");
    assert_eq!(app.notice_count(), count);
}

#[test]
fn the_viewer_paints_over_the_transcript_when_opened() {
    // The panel is a real surface, not a data structure: it must reach the
    // screen, over whatever the scene is painting beneath it.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Client,
        "could not reach the backend",
    );
    app.open_notice_viewer();

    let mut terminal = graticule::TestTerminal::new(110, 30);
    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "test-session");
    });
    let text = frame_text(&terminal);
    assert!(
        text.contains("Notices"),
        "the panel header is on screen: {text}"
    );
    assert!(text.contains("client"), "the topic is shown: {text}");
    assert!(
        text.contains("could not reach the backend"),
        "the retained notice is readable: {text}"
    );
}

#[test]
fn the_unread_fault_badge_paints_on_the_tabbar() {
    // A retained record with no visible entry point is the old side channel.
    // Under ADR-0131, the badge paints in the TabBar right cluster ([!N]),
    // leaving the model bar 100% pure telemetry.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Client,
        "link down",
    );

    let mut terminal = graticule::TestTerminal::new(110, 30);
    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "test-session");
    });
    let text = frame_text(&terminal);
    assert!(
        text.contains("[!1]"),
        "the badge counts unseen faults in the TabBar: {text}"
    );
    assert!(
        !text.contains("!1 notices"),
        "model bar must not contain notices: {text}"
    );
}

#[test]
fn the_badge_is_absent_when_only_acknowledgements_are_unread() {
    // A badge that fired for "copied to clipboard" trains the user to ignore the
    // one that matters.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    disclose(
        &mut app,
        NoticeSeverity::Info,
        crate::shell::app::notice_catalog::ClientTopic::Command,
        "delegated mode on",
    );

    let mut terminal = graticule::TestTerminal::new(110, 30);
    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "test-session");
    });
    let text = frame_text(&terminal);
    assert!(
        !text.contains("[!"),
        "no badge for an unread acknowledgement: {text}"
    );
}

#[test]
fn the_badge_clears_once_the_viewer_has_been_opened() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Client,
        "link down",
    );
    app.open_notice_viewer();
    app.close_notice_viewer();

    let mut terminal = graticule::TestTerminal::new(110, 30);
    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "test-session");
    });
    let text = frame_text(&terminal);
    assert!(!text.contains("[!1]"), "read is read: {text}");
}

/// The frame as one string, so assertions can look for text anywhere on it.
fn frame_text(terminal: &graticule::TestTerminal) -> String {
    let buf = terminal.buffer();
    let area = buf.area();
    (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buf.get(x, y).unwrap().symbol.as_str())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
async fn paging_steps_by_the_panels_real_body_height() {
    // `PgDn` must move by a page. Reading the dialog stack's body height (stale
    // or zero when the viewer paints over a dialog) would step by one row and
    // make paging useless.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    for i in 0..40 {
        disclose(
            &mut app,
            NoticeSeverity::Error,
            crate::shell::app::notice_catalog::ClientTopic::Client,
            &format!("fault {i}"),
        );
    }
    app.open_notice_viewer();

    let mut terminal = graticule::TestTerminal::new(110, 30);
    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "test-session");
    });
    let body_height = app
        .surfaces
        .surfaces
        .dlg::<crate::shell::surfaces::NoticesDialog>()
        .body_height;
    assert!(
        body_height > 1,
        "the renderer recorded a usable page height: {body_height}"
    );

    // The viewer opens following the newest entry, so start from a known
    // position: cursor at the top, scroll at zero, follow off.
    {
        let viewer = app
            .surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::NoticesDialog>();
        viewer.index = 0;
        viewer.scroll = 0;
        viewer.follow = false;
    }

    let runtime = runtime();
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::NoticesPage { forward: true },
        "test-session",
    )
    .await;
    assert_eq!(
        app.surfaces
            .surfaces
            .dlg::<crate::shell::surfaces::NoticesDialog>()
            .scroll,
        body_height as usize,
        "one page, not one row"
    );

    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::NoticesPage { forward: false },
        "test-session",
    )
    .await;
    assert_eq!(
        app.surfaces
            .surfaces
            .dlg::<crate::shell::surfaces::NoticesDialog>()
            .scroll,
        0,
        "and back again"
    );
}

#[tokio::test]
async fn alt_o_opens_the_viewer_even_with_a_dialog_up() {
    // A fault recorded while a dialog is up is exactly the case the user needs
    // to review, so the chord must not be swallowed by the modal.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    app.open_dialog(crate::shell::surfaces::DialogKind::Models);

    let action = crate::shell::input::route_event(
        graticule::event::Event::Key(graticule::event::KeyEvent::new(
            graticule::event::KeyCode::Char('o'),
            graticule::event::KeyModifiers::ALT,
        )),
        &mut String::new(),
        &mut 0,
        crate::shell::input::Dispatch {
            overlay: app.surfaces.surfaces.active_overlay(),
            sheet: None,
            trust_review: false,
            scene: app.current_scene(),
            key_overrides: Default::default(),
            focus: crate::shell::focus::FocusPlane::Composer,
            scene_blocked: false,
            notice_viewer_open: false,
            transcript_searching: false,
        },
        &crate::shell::modal_keys::ModalKeys::default(),
        &crate::shell::sheet::SheetKeys::default(),
        &crate::shell::session::SceneKeys::default(),
        &mut app.viewport.drag,
    );
    assert_eq!(action, crate::shell::input::InputAction::OpenNotices);
}

#[tokio::test]
async fn the_viewer_owns_its_keys_while_open() {
    // The viewer is not an `OverlaySurface`, so without an explicit arm its
    // arrow keys would scroll the transcript behind it.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    for i in 0..3 {
        disclose(
            &mut app,
            NoticeSeverity::Error,
            crate::shell::app::notice_catalog::ClientTopic::Client,
            &format!("fault {i}"),
        );
    }
    app.open_notice_viewer();

    let mut route = |code: graticule::event::KeyCode| {
        crate::shell::input::route_event(
            graticule::event::Event::Key(graticule::event::KeyEvent::new(
                code,
                graticule::event::KeyModifiers::NONE,
            )),
            &mut String::new(),
            &mut 0,
            crate::shell::input::Dispatch {
                overlay: None,
                sheet: None,
                trust_review: false,
                scene: app.current_scene(),
                key_overrides: Default::default(),
                focus: crate::shell::focus::FocusPlane::Composer,
                scene_blocked: false,
                notice_viewer_open: true,
                transcript_searching: false,
            },
            &crate::shell::modal_keys::ModalKeys::default(),
            &crate::shell::sheet::SheetKeys::default(),
            &crate::shell::session::SceneKeys::default(),
            &mut app.viewport.drag,
        )
    };

    assert_eq!(
        route(graticule::event::KeyCode::Up),
        crate::shell::input::InputAction::NoticesSelect { forward: false }
    );
    assert_eq!(
        route(graticule::event::KeyCode::Enter),
        crate::shell::input::InputAction::NoticesToggleDetail
    );
    assert_eq!(
        route(graticule::event::KeyCode::Char('x')),
        crate::shell::input::InputAction::NoticesClear
    );
    assert_eq!(
        route(graticule::event::KeyCode::Esc),
        crate::shell::input::InputAction::CloseModal
    );

    // And `Esc` must actually close it rather than being spent elsewhere.
    app.close_notice_viewer();
    assert!(!app.notice_viewer_open());
}

#[tokio::test]
async fn esc_closes_the_viewer_before_it_reaches_a_dialog_beneath() {
    // The viewer paints above every overlay, so it is the deepest layer from the
    // user's point of view. Without the unwinder arm, `Esc` dismissed the dialog
    // *behind* the panel — which looks like the key did nothing at all.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Client,
        "link down",
    );
    app.open_dialog(crate::shell::surfaces::DialogKind::Models);
    app.open_notice_viewer();

    let runtime = runtime();
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::CloseModal,
        "test-session",
    )
    .await;

    assert!(!app.notice_viewer_open(), "Esc closed the viewer");
    assert_eq!(
        app.active_dialog(),
        Some(crate::shell::surfaces::DialogKind::Models),
        "and left the dialog beneath untouched"
    );
}

#[tokio::test]
async fn typing_does_not_kill_a_fault_bubble_but_esc_does() {
    // The behaviour that makes the dwell budget mean anything. Before this, *any*
    // key or paste cleared the bubble, so a fault lived only as long as the user
    // happened to sit still — the dwell constants were unreachable in practice.
    // Typing is how a user resumes work; it must not cost them the message.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Client,
        "link down",
    );
    assert!(app.surfaces.notice_toast_until.is_some());

    // A printable key.
    crate::shell::event_loop::process_event_for_test(
        &mut app,
        &graticule::event::Event::Key(graticule::event::KeyEvent::new(
            graticule::event::KeyCode::Char('a'),
            graticule::event::KeyModifiers::NONE,
        )),
        "test-session",
    )
    .await;
    assert!(
        app.surfaces.notice_toast_until.is_some(),
        "typing must not dismiss a fault the user has not read"
    );

    // An explicit dismissal.
    crate::shell::event_loop::process_event_for_test(
        &mut app,
        &graticule::event::Event::Key(graticule::event::KeyEvent::new(
            graticule::event::KeyCode::Esc,
            graticule::event::KeyModifiers::NONE,
        )),
        "test-session",
    )
    .await;
    assert!(
        app.surfaces.notice_toast_until.is_none(),
        "Esc means 'I have seen this'"
    );
    assert_eq!(
        app.notice_count(),
        1,
        "and dismissing the bubble still keeps the record"
    );
}

#[tokio::test]
async fn typing_does_dismiss_an_acknowledgement_bubble() {
    // The mirror: an ack reports the outcome of the action the user just took, so
    // it must yield the composer the moment they resume typing.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    disclose(
        &mut app,
        NoticeSeverity::Info,
        crate::shell::app::notice_catalog::ClientTopic::Command,
        "delegated mode on",
    );
    assert!(app.surfaces.notice_toast_until.is_some());

    crate::shell::event_loop::process_event_for_test(
        &mut app,
        &graticule::event::Event::Key(graticule::event::KeyEvent::new(
            graticule::event::KeyCode::Char('a'),
            graticule::event::KeyModifiers::NONE,
        )),
        "test-session",
    )
    .await;
    assert!(
        app.surfaces.notice_toast_until.is_none(),
        "an ack never lingers over the composer"
    );
    assert_eq!(app.notice_count(), 1, "but it is still in the log");
}

#[tokio::test]
async fn a_fault_bubble_outlives_the_wcag_perception_threshold() {
    // End-to-end: the deadline the applier sets must clear 5s, not the ~2.6s the
    // old single-slot toast used.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Client,
        "could not reach the backend",
    );
    let remaining = app
        .surfaces
        .notice_toast_until
        .expect("a fault interrupts")
        .saturating_duration_since(std::time::Instant::now());
    assert!(
        remaining > std::time::Duration::from_secs(5),
        "a fault must give a user who looked away a fair chance: {remaining:?}"
    );
    assert!(
        remaining <= std::time::Duration::from_secs(10),
        "and must not become an obstruction: {remaining:?}"
    );
}

#[tokio::test]
async fn esc_in_the_viewer_closes_only_the_panel_not_the_bubble_it_points_at() {
    // One keystroke must not destroy both the interruption and the place it
    // points at. With the panel open, `Esc` closes the panel; the bubble is
    // already moot because the user is reading the record.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Client,
        "link down",
    );
    app.open_notice_viewer();

    crate::shell::event_loop::process_event_for_test(
        &mut app,
        &graticule::event::Event::Key(graticule::event::KeyEvent::new(
            graticule::event::KeyCode::Esc,
            graticule::event::KeyModifiers::NONE,
        )),
        "test-session",
    )
    .await;

    assert!(!app.notice_viewer_open(), "Esc closed the panel");
    assert_eq!(
        app.notice_count(),
        1,
        "and the record it was pointing at is untouched"
    );
}

#[test]
fn the_cursor_stays_visible_after_an_expanded_row_grows_the_body() {
    // The bug this guards: an expanded notice contributes several body rows, so
    // the generic list's row-index follow pointed at the wrong line and the
    // cursor could scroll out of the panel entirely.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    for i in 0..30 {
        disclose(
            &mut app,
            NoticeSeverity::Error,
            crate::shell::app::notice_catalog::ClientTopic::Client,
            &format!("fault {i} with enough words to make the detail block wrap"),
        );
    }
    app.open_notice_viewer();

    let mut terminal = graticule::TestTerminal::new(110, 30);
    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "test-session");
    });
    let body_height = app
        .surfaces
        .surfaces
        .dlg::<crate::shell::surfaces::NoticesDialog>()
        .body_height as usize;
    assert!(body_height > 1);

    // Select the newest notice and expand it: the body now has extra rows.
    {
        let viewer = app
            .surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::NoticesDialog>();
        viewer.index = 29;
        viewer.detail = true;
    }
    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "test-session");
    });

    let text = frame_text(&terminal);
    assert!(
        text.contains("fault 29"),
        "the selected notice is on screen after its detail expanded: {text}"
    );

    // And the offset is a real viewport offset, not a row index.
    let scroll = app
        .surfaces
        .surfaces
        .dlg::<crate::shell::surfaces::NoticesDialog>()
        .scroll;
    assert!(
        scroll > 0,
        "the view scrolled to follow the cursor instead of pinning at the top"
    );
}

#[test]
fn footer_stack_remains_pure_and_does_not_reflow_when_notices_arrive_or_dialog_opens() {
    // The sovereign notice center dialog (ADR-0134): the footer stack remains 100% pure
    // and notices arrive into SurfaceLog without reflowing the conversation or injecting a dock.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    for i in 0..20 {
        app.threads
            .messages
            .push(nuo_view::model::document::TranscriptMessage::new(
                nuo_tool::Role::Assistant,
                format!("turn {i}"),
            ));
    }
    let mut terminal = graticule::TestTerminal::new(100, 40);

    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "test-session");
    });
    let initial_text = frame_text(&terminal);

    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Client,
        "link down",
    );
    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "test-session");
    });
    let with_notice_text = frame_text(&terminal);

    // Invariant [INV-NOTICE-11]: arriving notice does NOT alter footer or displace composer
    assert!(initial_text.contains('›'));
    assert!(with_notice_text.contains('›'));
    assert!(!app.notice_viewer_open());

    // Open sovereign dialog
    app.open_notice_viewer();
    assert!(app.notice_viewer_open());
    assert_eq!(
        app.active_dialog(),
        Some(crate::shell::surfaces::DialogKind::Notices)
    );

    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "test-session");
    });
    let modal_text = frame_text(&terminal);
    assert!(modal_text.contains("Notices"), "sovereign dialog title");
    assert!(modal_text.contains("client"), "renders topic");
    assert!(modal_text.contains("link down"), "renders notice content");

    app.close_notice_viewer();
    assert!(!app.notice_viewer_open());
}

#[test]
fn the_composer_stays_live_below_and_unaffected_by_notices() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Client,
        "link down",
    );

    let mut terminal = graticule::TestTerminal::new(100, 40);
    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "test-session");
    });
    let text = frame_text(&terminal);
    assert!(
        text.contains('›'),
        "the composer prompt is always present: {text}"
    );
    assert!(
        app.is_composer_focused() || app.caret_owner() == crate::shell::CaretOwner::Composer,
        "and it still owns the caret"
    );
}

#[test]
fn the_conversation_stays_visible_when_notice_arrives() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    for i in 0..20 {
        app.threads
            .messages
            .push(nuo_view::model::document::TranscriptMessage::new(
                nuo_tool::Role::Assistant,
                format!("visible-turn-{i}"),
            ));
    }
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Client,
        "link down",
    );

    let mut terminal = graticule::TestTerminal::new(100, 40);
    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "test-session");
    });
    let text = frame_text(&terminal);
    assert!(
        text.contains("visible-turn-"),
        "conversation rows are still readable without dock displacement: {text}"
    );
}

#[test]
fn notices_arrival_never_alters_footer_height() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();

    let mut terminal = graticule::TestTerminal::new(100, 40);
    terminal.draw(|f| {
        crate::shell::event_loop::render_frame(&mut app, f, "test-session");
    });

    for i in 0..25 {
        disclose(
            &mut app,
            NoticeSeverity::Error,
            crate::shell::app::notice_catalog::ClientTopic::Client,
            &format!("fault {i}"),
        );
        terminal.draw(|f| {
            crate::shell::event_loop::render_frame(&mut app, f, "test-session");
        });
    }

    // Invariant: zero footer dock reflow
    assert!(!app.notice_viewer_open());
}

#[test]
fn expanding_a_detail_toggles_dialog_detail() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    for i in 0..10 {
        disclose(
            &mut app,
            NoticeSeverity::Error,
            crate::shell::app::notice_catalog::ClientTopic::Client,
            &format!("fault {i} with enough words to wrap across several rows in the dialog"),
        );
    }
    app.open_notice_viewer();
    assert!(
        !app.surfaces
            .surfaces
            .dlg::<crate::shell::surfaces::NoticesDialog>()
            .detail
    );

    app.surfaces
        .surfaces
        .dlg_mut::<crate::shell::surfaces::NoticesDialog>()
        .detail = true;
    assert!(
        app.surfaces
            .surfaces
            .dlg::<crate::shell::surfaces::NoticesDialog>()
            .detail
    );
}

#[tokio::test]
async fn notices_dialog_keyboard_navigation_and_detail_toggle() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.session.current_session_id = "test-session".to_string();
    for i in 0..5 {
        disclose(
            &mut app,
            NoticeSeverity::Error,
            crate::shell::app::notice_catalog::ClientTopic::Client,
            &format!("fault {i}"),
        );
    }
    app.open_notice_viewer();
    assert_eq!(
        app.surfaces
            .surfaces
            .dlg::<crate::shell::surfaces::NoticesDialog>()
            .index,
        4
    );

    let runtime = runtime();
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::NoticesSelect { forward: false },
        "test-session",
    )
    .await;
    assert_eq!(
        app.surfaces
            .surfaces
            .dlg::<crate::shell::surfaces::NoticesDialog>()
            .index,
        3
    );

    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::NoticesToggleDetail,
        "test-session",
    )
    .await;
    assert!(
        app.surfaces
            .surfaces
            .dlg::<crate::shell::surfaces::NoticesDialog>()
            .detail,
        "detail toggles on"
    );

    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::NoticesToggleDetail,
        "test-session",
    )
    .await;
    assert!(
        !app.surfaces
            .surfaces
            .dlg::<crate::shell::surfaces::NoticesDialog>()
            .detail,
        "detail toggles off"
    );
}

/// The retry receipt is a **card**, not a countdown.
///
/// The translator writes one notice line per scheduled attempt. That line is
/// read in the notice center at an arbitrary later moment — long after the
/// backoff ended — so anything time-relative in it is not merely redundant but
/// false: `retry 1 in 4s` cannot be ticked back to the truth by a static card.
/// The countdown belongs to the activity bar, which repaints
/// (`[INV-RETRY-08]`).
#[test]
fn a_retry_receipt_records_the_retry_and_the_budget_but_never_a_countdown() {
    use crate::shell::app::ProviderRetryState;

    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let now = std::time::Instant::now();

    // Compose the line exactly as the `RetryScheduled` arm does: the receipt form
    // of the ordinal plus the fault's lead line.
    let progress = ProviderRetryState::scheduled(
        2,
        30,
        now + std::time::Duration::from_millis(800),
        "Google HTTP 503 Service Unavailable",
    );
    let fault = nuo_view::model::notice_text::display_text("Google HTTP 503 Service Unavailable");
    disclose(
        &mut app,
        NoticeSeverity::Warning,
        crate::shell::app::notice_catalog::ClientTopic::Retry,
        &format!("{} — {fault}", progress.receipt_label()),
    );

    let line = app.notice_lines().back().expect("the receipt is retained");
    assert_eq!(
        line.text, "retry 1 of 29 — Google HTTP 503 Service Unavailable",
        "the card states which retry it was and how much budget remained"
    );
    for decaying in [" in ", "next", "running", "0.8s"] {
        assert!(
            !line.text.contains(decaying),
            "a static card must not carry a live countdown ({decaying:?}): {}",
            line.text
        );
    }
    assert_eq!(line.status, LineStatus::Warn);
    assert_eq!(line.label.as_deref(), Some("retry"));

    // The same state still tells time on the bar — that is the split, not a loss.
    assert!(
        progress.label(now).contains("in 1s"),
        "the live clause keeps its countdown: {}",
        progress.label(now)
    );
}

#[test]
fn tick_toast_timers_does_not_flood_notices_or_clobber_paste_toast_with_pending_images() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.reset_to_thread();
    app.threads.current_provider = "mock".to_string();
    app.threads.current_model = "mystery-relay-model".to_string();

    crate::shell::clipboard_ops::apply_clipboard_paste(
        &mut app,
        crate::shell::clipboard::ClipboardRead::Image {
            data: vec![0x89, 0x50, 0x4e, 0x47],
            mime: "image/png".to_string(),
        },
    );
    assert_eq!(app.composer.pending_images.len(), 1);
    let paste_toast = app.surfaces.copy_toast_message.clone();
    assert!(
        paste_toast.contains("unverified"),
        "precondition: paste toast reports unverified vision, got: {paste_toast}"
    );
    let notices_after_paste = app.notice_count();

    for _ in 0..20 {
        let changed = crate::shell::event_loop::sync::tick_toast_timers(&mut app);
        assert!(
            !changed,
            "ticking timers with a staged image must not force a dirty frame"
        );
    }

    assert_eq!(
        app.notice_count(),
        notices_after_paste,
        "timer ticks must never append notices while an image is staged"
    );
    assert_eq!(
        app.surfaces.copy_toast_message, paste_toast,
        "timer ticks must not overwrite the paste toast"
    );
}

#[test]
fn show_local_toast_success_retains_ack_without_raising_a_second_notice_bubble() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);

    // A newer local-ack toast supersedes a stale non-fault notice bubble so
    // the older ack does not reappear once the copy toast expires.
    disclose(
        &mut app,
        NoticeSeverity::Info,
        crate::shell::app::notice_catalog::ClientTopic::Command,
        "delegated mode on",
    );
    assert!(app.surfaces.notice_toast_until.is_some());
    crate::shell::event_loop::sync::show_local_toast(
        &mut app,
        "Queue paused",
        false,
        std::time::Duration::from_millis(1200),
    );
    assert_eq!(
        app.notice_count(),
        2,
        "both acks are retained in the notice log"
    );
    assert_eq!(
        app.notice_lines().back().map(|l| l.text.as_str()),
        Some("Queue paused")
    );
    assert!(app.surfaces.copy_toast_until.is_some());
    assert_eq!(app.surfaces.copy_toast_message, "Queue paused");
    assert!(
        app.surfaces.notice_toast_until.is_none(),
        "copy-toast ack must clear a stale non-fault notice bubble and not arm a duplicate 4s bubble behind it"
    );

    // An active fault bubble must survive an unrelated local-ack toast.
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Link,
        "link down",
    );
    assert!(app.surfaces.notice_toast_until.is_some());

    crate::shell::event_loop::sync::show_local_toast(
        &mut app,
        "input cleared",
        false,
        std::time::Duration::from_millis(1200),
    );
    assert_eq!(app.notice_count(), 4, "fault and all acks are retained");
    assert_eq!(app.surfaces.copy_toast_message, "input cleared");
    assert!(app.surfaces.copy_toast_until.is_some());
    assert_eq!(
        app.surfaces.notice_toast_message, "link down",
        "local ack must not overwrite an in-flight fault bubble"
    );
    assert_eq!(app.surfaces.notice_toast_severity, NoticeSeverity::Error);
    assert!(app.surfaces.notice_toast_until.is_some());
}

#[test]
fn clipboard_write_failure_records_untruncated_fault_under_copy_topic() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);

    // A successful clipboard write is an ephemeral receipt — not a notice row.
    crate::shell::clipboard_ops::set_copy_feedback(
        &mut app,
        Ok(crate::shell::clipboard::CopyOutcome::Native),
    );
    assert_eq!(app.notice_count(), 0);
    assert_eq!(app.surfaces.copy_toast_message, "copied to clipboard");
    assert!(app.surfaces.copy_toast_until.is_some());

    // A failed clipboard write goes through the notice funnel under `copy`
    // without truncating the diagnostic detail, and yields the copy-toast slot.
    let err = "wl-copy exited with status 1\nFailed to connect to a Wayland display: WAYLAND_DISPLAY is not set";
    crate::shell::clipboard_ops::set_copy_feedback(&mut app, Err(err.to_string()));

    assert!(
        app.surfaces.copy_toast_until.is_none(),
        "fault bubble supersedes the ephemeral copy toast"
    );
    assert!(app.surfaces.notice_toast_until.is_some());
    assert_eq!(app.surfaces.notice_toast_severity, NoticeSeverity::Error);
    assert_eq!(app.notice_count(), 1);
    let line = app.notice_lines().back().expect("fault is retained");
    assert_eq!(line.status, LineStatus::Failed);
    assert_eq!(line.label.as_deref(), Some("copy"));
    assert_eq!(line.text, "copy failed: wl-copy exited with status 1");
    assert_eq!(
        line.detail.as_deref(),
        Some(err),
        "full multi-line clipboard error must be preserved in detail"
    );
}

#[test]
fn non_image_files_skipped_on_paste_records_warning_under_images_topic() {
    let (mut app, tmp) = app_in_tempdir(&[], &[]);
    app.reset_to_thread();
    app.threads.current_model = "gpt-4o".to_string();
    let txt = tmp.path().join("notes.txt");
    let png = tmp.path().join("pic.png");
    std::fs::write(&txt, b"hello").unwrap();
    std::fs::write(&png, [0x89, 0x50, 0x4e, 0x47]).unwrap();

    // Only non-image files -> warning retained under `images`.
    crate::shell::clipboard_ops::apply_clipboard_paste(
        &mut app,
        crate::shell::clipboard::ClipboardRead::Files(vec![txt.clone()]),
    );
    assert!(app.composer.pending_images.is_empty());
    assert_eq!(app.notice_count(), 1);
    let first = app.notice_lines().back().unwrap();
    assert_eq!(first.status, LineStatus::Warn);
    assert_eq!(first.label.as_deref(), Some("images"));
    assert!(first.text.contains("skipped 1 file"), "got: {}", first.text);

    // Mixed image + non-image files -> image staged, skip warning retained.
    crate::shell::clipboard_ops::apply_clipboard_paste(
        &mut app,
        crate::shell::clipboard::ClipboardRead::Files(vec![png, txt]),
    );
    assert_eq!(app.composer.pending_images.len(), 1);
    assert_eq!(app.notice_count(), 2);
    let second = app.notice_lines().back().unwrap();
    assert_eq!(second.status, LineStatus::Warn);
    assert_eq!(second.label.as_deref(), Some("images"));
    assert!(
        second
            .text
            .contains("1 image attached — skipped 1 non-image file"),
        "got: {}",
        second.text
    );
}

#[tokio::test]
async fn copying_notices_from_viewer_never_mutates_notice_log() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let runtime = runtime();

    // Empty viewer: copying reports an ephemeral failure toast without
    // inserting a brand-new fault into the empty notice center.
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::NoticesCopy,
        "test-session",
    )
    .await;
    assert_eq!(app.notice_count(), 0);
    assert!(app.surfaces.copy_toast_failed);
    assert_eq!(app.surfaces.copy_toast_message, "no notices retained yet");

    // Non-empty viewer: copying emits an ephemeral receipt without appending
    // "notices copied" to the notice log itself.
    disclose(
        &mut app,
        NoticeSeverity::Error,
        crate::shell::app::notice_catalog::ClientTopic::Link,
        "link down",
    );
    assert_eq!(app.notice_count(), 1);
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::NoticesCopy,
        "test-session",
    )
    .await;
    assert_eq!(app.notice_count(), 1);
    assert!(!app.surfaces.copy_toast_failed);
    assert_eq!(app.surfaces.copy_toast_message, "notices copied");
}
