use super::*;
use std::time::Duration;
use tempfile::tempdir;

#[tokio::test]
async fn test_mcp_watcher_ignores_non_mcp_workspace_config() {
    let tmp = tempdir().unwrap();
    let ws_root = tmp
        .path()
        .canonicalize()
        .unwrap_or_else(|_| tmp.path().to_path_buf());
    let dot_nuo = ws_root.join(".nuo");
    std::fs::create_dir_all(&dot_nuo).unwrap();

    let cfg_file = dot_nuo.join("config.toml");
    std::fs::write(&cfg_file, "[workspace]\nadditional_roots = [\"../foo\"]\n").unwrap();

    let sec_file = tmp.path().join("workspace_security.json");
    let security = Arc::new(WorkspaceSecurityStore::load_from(sec_file));

    let agent = Arc::new(Agent::new(
        Arc::new(nuo_engine::NoProvider),
        vec![],
        nuo_protocol::AgentIdentity::default(),
    ));
    let mcp = Arc::new(McpRuntime::start_background(
        Default::default(),
        agent.dynamic_tool_sink(),
    ));

    let (resp_tx, mut resp_rx) = mpsc::unbounded_channel();
    let hub = nuo_host::FsWatcher::new(Duration::from_millis(50)).unwrap();
    let cancel = tokio_util::sync::CancellationToken::new();
    let watcher_task = spawn_mcp_config_watcher(
        mcp,
        Some(ws_root.clone()),
        security,
        resp_tx,
        "test-session".to_string(),
        &hub,
        cancel.clone(),
    );

    // Give watcher thread a moment to initialize inotify
    tokio::time::sleep(Duration::from_millis(100)).await;

    // Modify .nuo/config.toml with non-MCP content
    std::fs::write(&cfg_file, "[workspace]\nadditional_roots = [\"../bar\"]\n").unwrap();

    // Wait for debounce window (500ms + margin)
    let notice = tokio::time::timeout(Duration::from_millis(800), resp_rx.recv()).await;

    // Should NOT receive any TrustChanged warning
    if let Ok(Some(AgentResponse::Round {
        scope:
            nuo_protocol::RoundScope::Session {
                event: RoundEvent::Notice(n),
            },
        ..
    })) = notice
    {
        panic!(
            "Unexpected notice for non-MCP config modification: {:?}",
            n.title
        );
    }

    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(2), watcher_task)
        .await
        .expect("mcp watcher must exit on cancel")
        .expect("mcp watcher must not panic");
    assert_eq!(hub.watched_path_count(), 0);
}

#[tokio::test]
async fn test_mcp_watcher_warns_on_untrusted_workspace_mcp() {
    let tmp = tempdir().unwrap();
    let ws_root = tmp
        .path()
        .canonicalize()
        .unwrap_or_else(|_| tmp.path().to_path_buf());
    let dot_nuo = ws_root.join(".nuo");
    std::fs::create_dir_all(&dot_nuo).unwrap();

    let sec_file = tmp.path().join("workspace_security.json");
    let security = Arc::new(WorkspaceSecurityStore::load_from(sec_file));

    let agent = Arc::new(Agent::new(
        Arc::new(nuo_engine::NoProvider),
        vec![],
        nuo_protocol::AgentIdentity::default(),
    ));
    let mcp = Arc::new(McpRuntime::start_background(
        Default::default(),
        agent.dynamic_tool_sink(),
    ));

    let (resp_tx, mut resp_rx) = mpsc::unbounded_channel();
    let hub = nuo_host::FsWatcher::new(Duration::from_millis(50)).unwrap();
    let cancel = tokio_util::sync::CancellationToken::new();
    let watcher_task = spawn_mcp_config_watcher(
        mcp,
        Some(ws_root.clone()),
        security,
        resp_tx,
        "test-session".to_string(),
        &hub,
        cancel.clone(),
    );

    // Give watcher thread a moment to initialize
    tokio::time::sleep(Duration::from_millis(600)).await;

    // Write an MCP server into .nuo/mcp.json
    let mcp_json = dot_nuo.join("mcp.json");
    std::fs::write(
        &mcp_json,
        r#"{"mcpServers": {"test": {"command": "echo", "args": ["hello"]}}}"#,
    )
    .unwrap();

    // Should receive TrustChanged warning
    let mut got_warning = false;
    while let Ok(Some(resp)) =
        tokio::time::timeout(Duration::from_millis(3000), resp_rx.recv()).await
    {
        if let AgentResponse::Round {
            scope:
                nuo_protocol::RoundScope::Session {
                    event: RoundEvent::Notice(n),
                },
            ..
        } = resp
            && n.kind == nuo_tool::NoticeKind::TrustChanged
        {
            got_warning = true;
            break;
        }
    }
    assert!(
        got_warning,
        "Expected TrustChanged warning for untrusted workspace MCP"
    );

    cancel.cancel();
    let _ = tokio::time::timeout(Duration::from_secs(2), watcher_task).await;
    assert_eq!(hub.watched_path_count(), 0);
}

#[tokio::test]
async fn test_mcp_watcher_user_config_does_not_trigger_workspace_warning() {
    let tmp = tempdir().unwrap();
    // Simulate a workspace root containing user config directory
    let ws_root = tmp
        .path()
        .canonicalize()
        .unwrap_or_else(|_| tmp.path().to_path_buf());
    let user_config_file = nuo_host::paths::get().agent_config_file();

    let sec_file = tmp.path().join("workspace_security.json");
    let security = Arc::new(WorkspaceSecurityStore::load_from(sec_file));

    let agent = Arc::new(Agent::new(
        Arc::new(nuo_engine::NoProvider),
        vec![],
        nuo_protocol::AgentIdentity::default(),
    ));
    let mcp = Arc::new(McpRuntime::start_background(
        Default::default(),
        agent.dynamic_tool_sink(),
    ));

    let (resp_tx, mut resp_rx) = mpsc::unbounded_channel();
    // If workspace_root is the parent of user_config_file (e.g. $HOME)
    let home_root = user_config_file
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or(ws_root);

    let hub = nuo_host::FsWatcher::new(Duration::from_millis(50)).unwrap();
    let cancel = tokio_util::sync::CancellationToken::new();
    let watcher_task = spawn_mcp_config_watcher(
        mcp,
        Some(home_root),
        security,
        resp_tx,
        "test-session".to_string(),
        &hub,
        cancel.clone(),
    );

    tokio::time::sleep(Duration::from_millis(100)).await;

    // Verify that no spurious TrustChanged notice is emitted
    let notice = tokio::time::timeout(Duration::from_millis(300), resp_rx.recv()).await;
    if let Ok(Some(AgentResponse::Round {
        scope:
            nuo_protocol::RoundScope::Session {
                event: RoundEvent::Notice(n),
            },
        ..
    })) = notice
        && n.kind == nuo_tool::NoticeKind::TrustChanged
    {
        panic!("User config modification must not trigger TrustChanged warning!");
    }

    cancel.cancel();
    let _ = tokio::time::timeout(Duration::from_secs(2), watcher_task).await;
    assert_eq!(hub.watched_path_count(), 0);
}

#[tokio::test]
async fn test_user_assets_zero_bypass_and_ttl_lifecycle() {
    use nuo_persistence::db::workspace_trust::TrustEffect;
    use nuo_persistence::user_assets::UserAssetLedger;
    use nuo_persistence::workspace_security::{aggregate_user_assets, project_user_asset};
    use nuo_protocol::security::AssetSpec;
    use nuo_protocol::{UserAsset, UserAssetAxis, WorkspaceTrustState};

    let tmp = tempfile::tempdir().unwrap();
    let handle = nuo_persistence::db::PersistenceHandle::spawn(tmp.path().join("assets.db"), None);
    let ledger = UserAssetLedger::for_handle(handle);

    let asset = UserAsset::new(UserAssetAxis::Mcp, "sqlite_audit");
    let spec_v1 = AssetSpec::Process {
        command: vec!["uvx".into(), "mcp-server-sqlite".into()],
        env: std::collections::BTreeMap::new(),
    };
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    };

    // 1. Zero implicit trust: an asset with no decision is quarantined.
    assert!(ledger.decisions().unwrap().is_empty());
    assert_eq!(
        project_user_asset(None, &spec_v1.fingerprint(), now()),
        WorkspaceTrustState::Quarantined
    );

    // 2. A grant carries the 30-day lease and projects as trusted.
    ledger
        .decide(&asset, &spec_v1, TrustEffect::Granted)
        .unwrap();
    let rows = ledger.decisions().unwrap();
    assert_eq!(
        project_user_asset(Some(&rows[0]), &spec_v1.fingerprint(), now()),
        WorkspaceTrustState::Trusted
    );
    assert!(rows[0].expires_at_s > now());

    // 3. Changing the command on the same asset turns a grant into `Changed`.
    let spec_v2 = AssetSpec::Process {
        command: vec![
            "uvx".into(),
            "mcp-server-sqlite".into(),
            "--read-only".into(),
        ],
        env: std::collections::BTreeMap::new(),
    };
    assert_eq!(
        project_user_asset(Some(&rows[0]), &spec_v2.fingerprint(), now()),
        WorkspaceTrustState::Changed,
        "a decision for different content does not transfer"
    );

    // 4. Re-deciding restores trust.
    ledger
        .decide(&asset, &spec_v2, TrustEffect::Granted)
        .unwrap();
    let rows = ledger.decisions().unwrap();
    assert_eq!(
        project_user_asset(Some(&rows[0]), &spec_v2.fingerprint(), now()),
        WorkspaceTrustState::Trusted
    );

    // 5. A lapsed lease projects as expired.
    assert_eq!(
        project_user_asset(
            Some(&rows[0]),
            &spec_v2.fingerprint(),
            rows[0].expires_at_s + 1
        ),
        WorkspaceTrustState::Expired
    );

    // 6. The plane's aggregate reflects a pending review even with others settled.
    let declared = vec![(asset.domain(), spec_v2.fingerprint())];
    assert_eq!(
        aggregate_user_assets(&declared, &rows, now()),
        WorkspaceTrustState::Trusted
    );
    assert_eq!(
        aggregate_user_assets(&declared, &rows, rows[0].expires_at_s + 1),
        WorkspaceTrustState::Expired
    );

    // 7. The snapshot aggregate is display-only and still total.
    let mut snapshot = nuo_protocol::WorkspaceSecuritySnapshot::new("workspace-free");
    assert_eq!(snapshot.aggregate(), WorkspaceTrustState::Absent);
    snapshot.user_assets = WorkspaceTrustState::Quarantined;
    assert_eq!(snapshot.aggregate(), WorkspaceTrustState::Quarantined);
    snapshot.user_assets = WorkspaceTrustState::Trusted;
    assert_eq!(snapshot.aggregate(), WorkspaceTrustState::Trusted);
}

#[tokio::test]
async fn test_ops_role_assembles_with_full_operational_toolset() {
    struct HeadlessProbe;
    #[async_trait::async_trait]
    impl crate::UiBridge for HeadlessProbe {
        async fn copy_to_clipboard(&self, _text: &str) -> Result<crate::CopyOutcome, String> {
            Err("probe: headless".to_string())
        }
    }

    let base_identity = nuo_protocol::AgentIdentity::new("ops", "system operator");
    let ops_profile = nuo_protocol::AgentRoleProfile::ops();
    let params = BootstrapParams {
        human_channel: None,
        identity: base_identity,
        preset: ops_profile,
        ui: Arc::new(HeadlessProbe),
        startup: ThreadStart::Fresh,
        project_root: None,
        role: Some("ops".to_string()),
        unattended: false,
        confined: false,
        teardown_token: None,
        shared_config: None,
        shared_provider_usage: None,
        shared_fs_watcher: None,
        phase_sink: None,
    };
    let boot = assemble(params).await.expect("ops assemble succeeds");
    assert_eq!(boot.session.role().as_deref(), Some("ops"));
    assert!(boot.session.workspace().is_none());

    let tool_names: std::collections::HashSet<String> = boot
        .agent
        .installed_tools()
        .into_iter()
        .map(|t| t.name().to_string())
        .collect();

    // Host system and remote operational capabilities must be admitted:
    assert!(
        tool_names.contains("execute_command"),
        "ops must have execute_command"
    );
    assert!(tool_names.contains("read"), "ops must have read");
    assert!(tool_names.contains("edit_text"), "ops must have edit_text");
    assert!(
        tool_names.contains("write_file"),
        "ops must have write_file"
    );
    assert!(
        tool_names.contains("find_files"),
        "ops must have find_files"
    );
    assert!(
        tool_names.contains("search_text"),
        "ops must have search_text"
    );
    assert!(tool_names.contains("read_url"), "ops must have read_url");
    assert!(
        tool_names.contains("search_web"),
        "ops must have search_web"
    );
    assert!(
        tool_names.contains("spawn_agent"),
        "ops must have spawn_agent"
    );

    // AST-level code parsing and dialog memory are excluded by design:
    assert!(
        !tool_names.contains("code_query"),
        "ops must not have code_query"
    );
    assert!(
        !tool_names.contains("recall_memory"),
        "ops must not have recall_memory"
    );
}

#[tokio::test]
async fn test_philosophist_role_assembles_with_only_philosophist_tools() {
    struct HeadlessProbe;
    #[async_trait::async_trait]
    impl crate::UiBridge for HeadlessProbe {
        async fn copy_to_clipboard(&self, _text: &str) -> Result<crate::CopyOutcome, String> {
            Err("probe: headless".to_string())
        }
    }

    let base_identity = nuo_protocol::AgentIdentity::new("philosophist", "philosopher");
    let profile = nuo_protocol::AgentRoleProfile::philosophist();
    let params = BootstrapParams {
        human_channel: None,
        identity: base_identity,
        preset: profile,
        ui: Arc::new(HeadlessProbe),
        startup: ThreadStart::Fresh,
        project_root: None,
        role: Some("philosophist".to_string()),
        unattended: false,
        confined: true,
        teardown_token: None,
        shared_config: None,
        shared_provider_usage: None,
        shared_fs_watcher: None,
        phase_sink: None,
    };
    let boot = assemble(params)
        .await
        .expect("philosophist assemble succeeds");
    assert_eq!(boot.session.role().as_deref(), Some("philosophist"));
    assert!(boot.session.workspace().is_none());

    let tool_names: std::collections::HashSet<String> = boot
        .agent
        .installed_tools()
        .into_iter()
        .map(|t| t.name().to_string())
        .collect();

    assert!(
        tool_names.contains("read_url"),
        "philosophist must have read_url"
    );
    assert!(
        tool_names.contains("search_web"),
        "philosophist must have search_web"
    );
    assert!(
        tool_names.contains("recall_memory"),
        "philosophist must have recall_memory"
    );

    // System operations and fs tools must NOT be admitted to philosophist:
    assert!(
        !tool_names.contains("execute_command"),
        "philosophist must not have execute_command"
    );
    assert!(
        !tool_names.contains("read"),
        "philosophist must not have read"
    );
    assert!(
        !tool_names.contains("edit_text"),
        "philosophist must not have edit_text"
    );
    assert!(
        !tool_names.contains("write_file"),
        "philosophist must not have write_file"
    );
    assert!(
        !tool_names.contains("find_files"),
        "philosophist must not have find_files"
    );
    assert!(
        !tool_names.contains("search_text"),
        "philosophist must not have search_text"
    );
    assert!(
        !tool_names.contains("spawn_agent"),
        "philosophist must not have spawn_agent"
    );
}

#[tokio::test]
async fn test_session_teardown_releases_shared_fs_watcher_and_mcp_runtime() {
    struct HeadlessProbe;
    #[async_trait::async_trait]
    impl crate::UiBridge for HeadlessProbe {
        async fn copy_to_clipboard(&self, _text: &str) -> Result<crate::CopyOutcome, String> {
            Err("probe: headless".to_string())
        }
    }

    let tmp_a = tempdir().unwrap();
    let tmp_b = tempdir().unwrap();
    std::fs::create_dir_all(tmp_a.path().join(".nuo/skills")).unwrap();
    std::fs::create_dir_all(tmp_b.path().join(".nuo/skills")).unwrap();

    // Single shared FsWatcher hub (simulating ThreadRegistry's server-wide hub, ADR-0278).
    let hub = nuo_host::FsWatcher::new(Duration::from_millis(50)).unwrap();
    assert_eq!(hub.watched_path_count(), 0);
    assert_eq!(hub.total_ref_count(), 0);

    let cancel_a = tokio_util::sync::CancellationToken::new();
    let cancel_b = tokio_util::sync::CancellationToken::new();

    let mk_params = |root: PathBuf, cancel: tokio_util::sync::CancellationToken| BootstrapParams {
        human_channel: None,
        identity: nuo_protocol::AgentIdentity::new("test", "teardown probe"),
        preset: nuo_protocol::AgentRoleProfile::ops(),
        ui: Arc::new(HeadlessProbe),
        startup: ThreadStart::Fresh,
        project_root: Some(root),
        role: None,
        unattended: false,
        confined: true,
        teardown_token: Some(cancel),
        shared_config: None,
        shared_provider_usage: None,
        shared_fs_watcher: Some(hub.clone()),
        phase_sink: None,
    };

    let boot_a = assemble(mk_params(tmp_a.path().to_path_buf(), cancel_a.clone()))
        .await
        .expect("assemble session A");
    let refs_after_a = hub.total_ref_count();
    assert!(
        refs_after_a > 0,
        "session A must register watches on the shared hub"
    );

    let boot_b = assemble(mk_params(tmp_b.path().to_path_buf(), cancel_b.clone()))
        .await
        .expect("assemble session B");
    assert!(
        hub.total_ref_count() > refs_after_a,
        "session B must add its own refcounted watches onto the same hub"
    );

    // Tear down session A via its cancellation token; session B's watches remain.
    cancel_a.cancel();
    drop(boot_a);

    let mut dropped_a = false;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(25)).await;
        if hub.total_ref_count() <= refs_after_a {
            dropped_a = true;
            break;
        }
    }
    assert!(
        dropped_a,
        "session A's watches must be released promptly on cancel (remaining refs: {})",
        hub.total_ref_count()
    );

    // Tear down session B; hub must return to zero watched paths and zero refs ([INV-WATCH-02], [INV-WATCH-03]).
    cancel_b.cancel();
    drop(boot_b);

    let mut all_released = false;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(25)).await;
        if hub.watched_path_count() == 0 && hub.total_ref_count() == 0 {
            all_released = true;
            break;
        }
    }
    assert!(
        all_released,
        "all watches must be released after all sessions tear down (paths={}, refs={})",
        hub.watched_path_count(),
        hub.total_ref_count()
    );
}

#[tokio::test]
async fn test_mcp_watcher_cancel_releases_arc_mcp_runtime() {
    let tmp = tempdir().unwrap();
    let ws_root = tmp.path().to_path_buf();
    std::fs::create_dir_all(ws_root.join(".nuo")).unwrap();

    let security = Arc::new(WorkspaceSecurityStore::load_from(
        tmp.path().join("workspace_security.json"),
    ));
    let agent = Arc::new(Agent::new(
        Arc::new(nuo_engine::NoProvider),
        vec![],
        nuo_protocol::AgentIdentity::default(),
    ));
    let mcp = Arc::new(McpRuntime::start_background(
        Default::default(),
        agent.dynamic_tool_sink(),
    ));
    let mcp_weak = Arc::downgrade(&mcp);

    let hub = nuo_host::FsWatcher::new(Duration::from_millis(50)).unwrap();
    let cancel = tokio_util::sync::CancellationToken::new();
    let (resp_tx, _resp_rx) = mpsc::unbounded_channel();

    let watcher_task = spawn_mcp_config_watcher(
        Arc::clone(&mcp),
        Some(ws_root),
        security,
        resp_tx,
        "test-mcp-drop".to_string(),
        &hub,
        cancel.clone(),
    );
    let refresh_task =
        nuo_engine::dynamic::spawn_refresh(McpCatalog::new(Arc::clone(&mcp)), cancel.clone());

    // Drop our local strong reference; background tasks still hold Arc<McpRuntime>.
    drop(mcp);
    assert!(
        mcp_weak.upgrade().is_some(),
        "McpRuntime stays alive while session tasks run"
    );

    // Cancel session token: both watcher and periodic refresh must exit and drop Arc<McpRuntime>.
    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(2), watcher_task)
        .await
        .expect("mcp watcher must exit on cancel")
        .expect("mcp watcher must not panic");
    if let Some(handle) = refresh_task {
        tokio::time::timeout(Duration::from_secs(2), handle)
            .await
            .expect("mcp refresh must exit on cancel")
            .expect("mcp refresh must not panic");
    }

    assert!(
        mcp_weak.upgrade().is_none(),
        "McpRuntime must drop completely once session tasks exit ([INV-WATCH-03])"
    );
    assert_eq!(hub.watched_path_count(), 0);
}
