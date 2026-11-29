//! Settings → Web Search / Web Reader wiring.
//!
//! These tests pin the *client half* of the vendor surface: that the panel is
//! generated from the capability catalog (so a newly declared vendor appears
//! without a shell edit), and that each row the panel offers turns into the one
//! revisioned `AgentRequest` the server's handler expects. The server half
//! (persisting the choice, resolving the credential, hot-swapping the shared
//! config) is covered by `nuo-server`'s `handlers_websearch` tests.

use super::*;
use crate::shell::client::ClientOutbound;

/// A settings snapshot advertising the real catalog, as the server publishes it.
fn web_view(
    provider: nuo_protocol::WebSearchProvider,
    reader: nuo_protocol::WebReaderProvider,
    revision: u64,
) -> nuo_protocol::WebSearchConfigView {
    nuo_protocol::WebSearchConfigView {
        revision,
        provider,
        reader,
        timeout_secs: 20,
        searxng_url: None,
        search_credential: nuo_protocol::WebCredentialStatus::Stored,
        reader_credential: nuo_protocol::WebCredentialStatus::Stored,
        capabilities: nuo_protocol::web_provider_capabilities(),
    }
}

/// An app in the Settings scene with a captured outbound channel and a
/// published web snapshot.
fn settings_app(view: nuo_protocol::WebSearchConfigView) -> App {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.link.tx = new_test_channel();
    app.surfaces.websearch_config = Some(view);
    app.switch_scene(crate::shell::surfaces::SceneKind::Settings);
    app.surfaces.config_focus = crate::shell::overlays::ConfigFocus::Detail;
    app
}

/// Drain the outbound channel and return the one `AgentRequest` it carries.
fn single_request(rx: &mut mpsc::UnboundedReceiver<ClientOutbound>) -> AgentRequest {
    let outbound = rx.try_recv().expect("one intent must be sent");
    let ClientOutbound::Request { request, .. } = outbound else {
        panic!("expected a Request frame, got {outbound:?}");
    };
    assert!(
        rx.try_recv().is_err(),
        "a settings edit must emit exactly one intent"
    );
    request
}

fn update_of(request: AgentRequest) -> nuo_protocol::WebSearchConfigUpdate {
    let AgentRequest::UpdateWebSearchConfig(update) = request else {
        panic!("expected UpdateWebSearchConfig, got {request:?}");
    };
    *update
}

/// The provider row's dropdown is *derived from the capability catalog*, so a
/// vendor added to `nuo-protocol` appears here with no shell change. That is
/// what makes "the panel can select it" and "the runtime can build it" the same
/// list.
#[test]
fn the_provider_row_lists_every_advertised_search_vendor() {
    let mut app = settings_app(web_view(
        nuo_protocol::WebSearchProvider::Exa,
        nuo_protocol::WebReaderProvider::Disabled,
        3,
    ));
    app.surfaces.config_category = crate::shell::overlays::ConfigCategory::WebSearch as usize;
    app.surfaces.config_detail_index = 0;

    crate::shell::event_loop::actions::handle_config_activate(&mut app);

    let (dropdown, _anchor) = app
        .surfaces
        .config_dropdown
        .as_ref()
        .expect("activating the provider row opens its dropdown");
    assert_eq!(
        dropdown.context.as_deref(),
        Some("websearch_provider"),
        "the confirmation handler keys on this context"
    );

    let ids: Vec<&str> = dropdown.items.iter().map(|item| item.id.as_str()).collect();
    for vendor in [
        "exa",
        "parallel",
        "duckduckgo",
        "searxng",
        "tavily",
        "bocha",
        "serper",
        "brave",
        "deepseek",
    ] {
        assert!(
            ids.contains(&vendor),
            "the panel must offer `{vendor}`: {ids:?}"
        );
    }
    assert_eq!(
        ids.last().copied(),
        Some("disabled"),
        "`disabled` is always the final, explicit choice"
    );
}

/// The reader axis is its own panel fed by the reader half of the catalog, so
/// the hosted scrapers are selectable without touching the search list.
#[test]
fn the_reader_row_lists_every_advertised_reader_vendor() {
    let mut app = settings_app(web_view(
        nuo_protocol::WebSearchProvider::Exa,
        nuo_protocol::WebReaderProvider::Jina,
        3,
    ));
    app.surfaces.config_category = crate::shell::overlays::ConfigCategory::WebReader as usize;
    app.surfaces.config_detail_index = 0;

    crate::shell::event_loop::actions::handle_config_activate(&mut app);

    let (dropdown, _anchor) = app
        .surfaces
        .config_dropdown
        .as_ref()
        .expect("activating the reader row opens its dropdown");
    assert_eq!(dropdown.context.as_deref(), Some("websearch_reader"));
    let ids: Vec<&str> = dropdown.items.iter().map(|item| item.id.as_str()).collect();
    for vendor in ["jina", "firecrawl", "deepseek"] {
        assert!(
            ids.contains(&vendor),
            "the panel must offer `{vendor}`: {ids:?}"
        );
    }
    assert!(!ids.contains(&"serper"), "axes do not share a vendor list");
}

/// The token row opens the one-field editor bound to
/// `web_credential:<axis>:<provider>`; submitting it must send the credential
/// for **that** vendor and axis, carrying the revision the panel rendered.
#[tokio::test]
async fn submitting_the_token_editor_sends_a_revisioned_credential_update() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut app = settings_app(web_view(
        nuo_protocol::WebSearchProvider::Serper,
        nuo_protocol::WebReaderProvider::Disabled,
        7,
    ));
    app.link.tx = tx;
    app.surfaces.config_category = crate::shell::overlays::ConfigCategory::WebSearch as usize;
    // Row 2 of the search panel is the capability-specific field: a fixed
    // endpoint means a token, which is the branch Serper takes.
    app.surfaces.config_detail_index = 2;

    crate::shell::event_loop::actions::handle_config_activate(&mut app);
    assert_eq!(
        app.provider_editor.editor_target.as_deref(),
        Some("web_credential:search:serper"),
        "the editor target names the axis and the exact vendor id"
    );

    app.composer.input = "  s-1  ".to_string();
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &crate::shell::event_loop::UiRuntime::minimal_for_test(),
        crate::shell::input::InputAction::SubmitModelEditor,
        "s1",
    )
    .await;

    let update = update_of(single_request(&mut rx));
    assert_eq!(update.expected_revision, 7, "compare-and-swap revision");
    let credential = update.credential.expect("a credential update");
    assert_eq!(credential.axis, nuo_protocol::WebProviderAxis::Search);
    assert_eq!(credential.provider_id, "serper");
    assert_eq!(credential.value, "s-1", "the value is trimmed");
    assert!(
        update.provider.is_none() && update.reader.is_none(),
        "a credential write must not also change behavior"
    );
    assert!(app.composer.input.is_empty(), "the composer is released");
    assert_eq!(app.provider_editor.editor_target, None);
}

/// The reader axis reaches the same credential path with `reader` as the axis.
#[tokio::test]
async fn submitting_the_reader_token_editor_carries_the_reader_axis() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut app = settings_app(web_view(
        nuo_protocol::WebSearchProvider::Exa,
        nuo_protocol::WebReaderProvider::Firecrawl,
        2,
    ));
    app.link.tx = tx;
    app.surfaces.config_category = crate::shell::overlays::ConfigCategory::WebReader as usize;
    app.surfaces.config_detail_index = 2;

    crate::shell::event_loop::actions::handle_config_activate(&mut app);
    assert_eq!(
        app.provider_editor.editor_target.as_deref(),
        Some("web_credential:reader:firecrawl")
    );

    app.composer.input = "fc-1".to_string();
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &crate::shell::event_loop::UiRuntime::minimal_for_test(),
        crate::shell::input::InputAction::SubmitModelEditor,
        "s1",
    )
    .await;

    let credential = update_of(single_request(&mut rx))
        .credential
        .expect("a reader credential update");
    assert_eq!(credential.axis, nuo_protocol::WebProviderAxis::Reader);
    assert_eq!(credential.provider_id, "firecrawl");
    assert_eq!(credential.value, "fc-1");
}

/// A `UserSupplied` endpoint is one slot on `WebConfig`, but the editor target
/// is per vendor. Submitting must write that slot for **any** such vendor —
/// regression guard for a literal `web_endpoint:searxng` comparison, which
/// would have fallen through to the connection-editor branch and created a
/// connection named after the provider.
#[tokio::test]
async fn submitting_a_user_supplied_endpoint_editor_writes_the_endpoint_slot() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut app = settings_app(web_view(
        nuo_protocol::WebSearchProvider::Searxng,
        nuo_protocol::WebReaderProvider::Disabled,
        4,
    ));
    app.link.tx = tx;
    app.surfaces
        .surfaces
        .present_sheet(crate::shell::surfaces::SheetKind::ModelEditor);
    app.provider_editor.editor_target = Some("web_endpoint:searxng".to_string());
    app.composer.input = " http://localhost:8080/search ".to_string();

    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &crate::shell::event_loop::UiRuntime::minimal_for_test(),
        crate::shell::input::InputAction::SubmitModelEditor,
        "s1",
    )
    .await;

    let update = update_of(single_request(&mut rx));
    assert_eq!(update.expected_revision, 4);
    assert_eq!(
        update.searxng_url.as_deref(),
        Some("http://localhost:8080/search")
    );
    assert!(update.credential.is_none());
}

/// The timeout row is the one shared knob; clicking it steps 5s at a time and
/// wraps at the panel's ceiling instead of emitting an out-of-range value.
#[tokio::test]
async fn the_timeout_row_steps_and_wraps_within_the_panel_ceiling() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut app = settings_app(web_view(
        nuo_protocol::WebSearchProvider::Exa,
        nuo_protocol::WebReaderProvider::Disabled,
        5,
    ));
    app.link.tx = tx;
    app.surfaces.config_category = crate::shell::overlays::ConfigCategory::WebSearch as usize;
    app.surfaces.config_detail_index = 1;

    crate::shell::event_loop::actions::handle_config_activate(&mut app);
    let update = update_of(single_request(&mut rx));
    assert_eq!(update.timeout_secs, Some(25), "20s steps to 25s");
    assert_eq!(update.expected_revision, 5);

    // At the ceiling the step wraps rather than growing without bound.
    app.surfaces.websearch_config = Some(web_view(
        nuo_protocol::WebSearchProvider::Exa,
        nuo_protocol::WebReaderProvider::Disabled,
        6,
    ));
    if let Some(view) = app.surfaces.websearch_config.as_mut() {
        view.timeout_secs = 120;
    }
    crate::shell::event_loop::actions::handle_config_activate(&mut app);
    let update = update_of(single_request(&mut rx));
    assert_eq!(update.timeout_secs, Some(5));
}

/// Entering the panel asks the server for the authoritative snapshot: the
/// client never invents a vendor list, a revision, or a readiness verdict.
#[test]
fn entering_the_settings_scene_queries_the_authoritative_snapshot() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut app = settings_app(web_view(
        nuo_protocol::WebSearchProvider::Exa,
        nuo_protocol::WebReaderProvider::Disabled,
        0,
    ));
    app.link.tx = tx;

    crate::shell::event_loop::actions::enter_scene(
        &mut app,
        crate::shell::surfaces::SceneKind::Settings,
        &crate::shell::event_loop::UiRuntime::minimal_for_test(),
    );

    let request = single_request(&mut rx);
    assert!(
        matches!(request, AgentRequest::QueryWebSearchConfig),
        "the panel opens on a query, not on a guessed snapshot: {request:?}"
    );
}
