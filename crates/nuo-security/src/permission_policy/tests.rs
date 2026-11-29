#![allow(clippy::unwrap_used)]
use super::*;
use async_trait::async_trait;
use nuo_tool::ToolAccesses;
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;

struct StubTool {
    name: String,
    target: ScopeTarget,
}

#[async_trait]
impl Tool for StubTool {
    fn name(&self) -> &str {
        &self.name
    }
    fn description(&self) -> &str {
        ""
    }
    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({"type": "object"})
    }
    async fn execute(
        &self,
        _ctx: &nuo_tool::ToolContext,
        _arguments: serde_json::Value,
    ) -> Result<nuo_tool::ToolOutput, nuo_tool::ToolError> {
        Ok(nuo_tool::ToolOutput::text("ok"))
    }
    fn scope_target(&self, _a: &Value) -> ScopeTarget {
        self.target.clone()
    }
    fn accesses(&self, _a: &Value) -> ToolAccesses {
        ToolAccesses::none()
    }
}

/// Stub `PermissionContext` for synchronous policy tests.
struct StubCtx {
    perms: PermissionStore,
    bash: Option<fn(&str) -> BashVerdict>,
}

impl StubCtx {
    fn new(perms: PermissionStore) -> Self {
        Self { perms, bash: None }
    }
}

impl PermissionContext for StubCtx {
    fn bash_verdict(&self, command: &str, _arguments: &str) -> BashVerdict {
        self.bash.map_or(BashVerdict::Allow, |f| f(command))
    }
    fn permissions(&self) -> &PermissionStore {
        &self.perms
    }
}

#[derive(Clone)]
struct TestPolicyParams<'a> {
    tool: &'a Arc<dyn Tool>,
    name: &'a str,
    args: &'a Value,
    target: ScopeTarget,
    unattended: bool,
    disabled: HashSet<String>,
    scoped: ScopedToolDisable,
    pre_tool_use: PreToolUseVerdict,
    ctx: &'a dyn PermissionContext,
}

fn empty_args() -> &'static Value {
    static EMPTY: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    EMPTY.get_or_init(|| serde_json::json!({}))
}

fn pctx<'a>(params: TestPolicyParams<'a>) -> PolicyContext<'a> {
    PolicyContext {
        tool: params.tool,
        call_name: params.name,
        arguments: params.args,
        scope_target: params.target,
        disabled: params.disabled,
        scoped_disabled: params.scoped,
        unattended: params.unattended,
        pre_tool_use: params.pre_tool_use,
        preview: None,
        ctx: params.ctx,
    }
}

fn scoped_test_paths() -> (PathBuf, PathBuf, PathBuf) {
    let base = std::env::temp_dir()
        .canonicalize()
        .unwrap_or_else(|_| std::env::temp_dir());
    let granted = base.join("nuo-policy-granted");
    let inside = granted.join("notes.md");
    let outside = base.join("nuo-policy-outside").join("secret.txt");
    (granted, inside, outside)
}

#[test]
fn evaluation_order_hook_beats_disabled_beats_deny_beats_bash() {
    let tool: Arc<dyn Tool> = Arc::new(DangerousCommandTool);
    let perms = PermissionStore::new();
    perms.seed_denies_from_config(&[nuo_protocol::policy_config::PermissionRuleConfig {
        tool: "execute_command".to_string(),
        scope: "git reset --hard".to_string(),
    }]);
    let ctxr = StubCtx {
        perms,
        bash: Some(|_| BashVerdict::Confirm {
            match_: BashPolicyMatch {
                name: "git-reset".into(),
                reason: "destructive".into(),
                action: crate::enforcement::bash::BashPolicyAction::Confirm,
                builtin: true,
            },
        }),
    };
    let args = serde_json::json!({"command": "git reset --hard"});
    let disabled: HashSet<String> = ["execute_command".to_string()].into_iter().collect();

    // 1. Hook beats disabled + deny + bash confirm.
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "execute_command",
        args: &args,
        target: ScopeTarget::Command("git reset --hard".into()),
        unattended: true,
        disabled: disabled.clone(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict {
            deny: Some("hook says no".into()),
            side: HookSideEffects::default(),
        },
        ctx: &ctxr,
    });
    assert!(matches!(
        evaluate_permission(&c),
        Verdict::Deny {
            kind: DenialKind::Hook,
            ..
        }
    ));

    // 2. Without hook deny, disabled beats declarative deny + bash confirm.
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "execute_command",
        args: &args,
        target: ScopeTarget::Command("git reset --hard".into()),
        unattended: true,
        disabled,
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(
        evaluate_permission(&c),
        Verdict::Deny {
            kind: DenialKind::Disabled,
            ..
        }
    ));

    // 3. Without hook/disabled, declarative deny beats bash confirm.
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "execute_command",
        args: &args,
        target: ScopeTarget::Command("git reset --hard".into()),
        unattended: true,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(
        evaluate_permission(&c),
        Verdict::Deny {
            kind: DenialKind::Rule,
            ..
        }
    ));
}

#[test]
fn disabled_tool_denies() {
    let tool: Arc<dyn Tool> = Arc::new(StubTool {
        name: "execute_command".into(),
        target: ScopeTarget::Command("ls".into()),
    });
    let disabled: HashSet<String> = ["execute_command".to_string()].into_iter().collect();
    let ctxr = StubCtx::new(PermissionStore::new());
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "execute_command",
        args: empty_args(),
        target: ScopeTarget::Unspecified,
        unattended: false,
        disabled,
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(
        evaluate_permission(&c),
        Verdict::Deny {
            kind: DenialKind::Disabled,
            ..
        }
    ));
}

#[test]
fn out_of_scope_approves_when_session_allowed() {
    let (_granted, _inside, outside) = scoped_test_paths();
    let tool: Arc<dyn Tool> = Arc::new(StubTool {
        name: "write_file".into(),
        target: ScopeTarget::Path(outside.clone()),
    });
    let perms = PermissionStore::new();
    perms.add_session(PermissionRule {
        tool: "write_file".into(),
        scope: outside.display().to_string(),
    });
    let ctxr = StubCtx::new(perms);
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "write_file",
        args: empty_args(),
        target: ScopeTarget::Path(outside),
        unattended: false,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(evaluate_permission(&c), Verdict::Allow));
}

#[test]
fn enforces_deny_for_a_targetless_read() {
    let tool: Arc<dyn Tool> = Arc::new(StubTool {
        name: "view_file".into(),
        target: ScopeTarget::Unspecified,
    });
    let perms = PermissionStore::new();
    perms.seed_denies_from_config(&[nuo_protocol::policy_config::PermissionRuleConfig {
        tool: "view_file".to_string(),
        scope: "*".to_string(),
    }]);
    let ctxr = StubCtx::new(perms);
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "view_file",
        args: empty_args(),
        target: ScopeTarget::Unspecified,
        unattended: false,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(
        evaluate_permission(&c),
        Verdict::Deny {
            kind: DenialKind::Rule,
            ..
        }
    ));
}

#[test]
fn auto_approve_approves_without_persisting_and_respects_deny() {
    let tool: Arc<dyn Tool> = Arc::new(StubTool {
        name: "write_file".into(),
        target: ScopeTarget::Path(PathBuf::from("/anywhere")),
    });
    let ctxr = StubCtx::new(PermissionStore::new());
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "write_file",
        args: empty_args(),
        target: ScopeTarget::Path(PathBuf::from("/anywhere")),
        unattended: true,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(evaluate_permission(&c), Verdict::Allow));
    assert!(
        ctxr.perms.allowed_tools().is_empty(),
        "auto-approve must not persist rules into the always allowlist"
    );

    ctxr.perms
        .seed_denies_from_config(&[nuo_protocol::policy_config::PermissionRuleConfig {
            tool: "write_file".to_string(),
            scope: "/anywhere".to_string(),
        }]);
    assert!(matches!(
        evaluate_permission(&c),
        Verdict::Deny {
            kind: DenialKind::Rule,
            ..
        }
    ));
}

#[test]
fn approves_session_and_always_allowed_rules() {
    let tool: Arc<dyn Tool> = Arc::new(StubTool {
        name: "write_file".into(),
        target: ScopeTarget::Path(PathBuf::from("/workspace/file")),
    });
    let perms = PermissionStore::new();
    perms.add_session(PermissionRule {
        tool: "write_file".into(),
        scope: "/workspace/file".into(),
    });
    let ctxr = StubCtx::new(perms);
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "write_file",
        args: empty_args(),
        target: ScopeTarget::Path(PathBuf::from("/workspace/file")),
        unattended: true,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(evaluate_permission(&c), Verdict::Allow));
}

#[test]
fn asks_when_not_allowed() {
    let tool: Arc<dyn Tool> = Arc::new(StubTool {
        name: "write_file".into(),
        target: ScopeTarget::Path(PathBuf::from("/tmp/x")),
    });
    let ctxr = StubCtx::new(PermissionStore::new());
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "write_file",
        args: empty_args(),
        target: ScopeTarget::Path(PathBuf::from("/tmp/x")),
        unattended: false,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(evaluate_permission(&c), Verdict::Ask { .. }));
}

#[test]
fn in_scope_request_is_not_elevation() {
    let (_granted, inside, _outside) = scoped_test_paths();
    let tool: Arc<dyn Tool> = Arc::new(StubTool {
        name: "write_file".into(),
        target: ScopeTarget::Path(inside.clone()),
    });
    let ctxr = StubCtx::new(PermissionStore::new());
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "write_file",
        args: empty_args(),
        target: ScopeTarget::Path(inside),
        unattended: false,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    match evaluate_permission(&c) {
        Verdict::Ask { request, .. } => assert!(!request.elevation),
        other => panic!("expected Ask, got {other:?}"),
    }
}

#[test]
fn out_of_scope_attended_reaches_broker() {
    let tool: Arc<dyn Tool> = Arc::new(StubTool {
        name: "write_file".into(),
        target: ScopeTarget::Path(PathBuf::from("/etc/passwd")),
    });
    let ctxr = StubCtx::new(PermissionStore::new());
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "write_file",
        args: empty_args(),
        target: ScopeTarget::Path(PathBuf::from("/etc/passwd")),
        unattended: false,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(evaluate_permission(&c), Verdict::Ask { .. }));
}

#[test]
fn out_of_scope_auto_approve_approves() {
    let tool: Arc<dyn Tool> = Arc::new(StubTool {
        name: "write_file".into(),
        target: ScopeTarget::Path(PathBuf::from("/etc/passwd")),
    });
    let ctxr = StubCtx::new(PermissionStore::new());
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "write_file",
        args: empty_args(),
        target: ScopeTarget::Path(PathBuf::from("/etc/passwd")),
        unattended: true,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(evaluate_permission(&c), Verdict::Allow));
}

struct SafeTool;
#[async_trait]
impl Tool for SafeTool {
    fn name(&self) -> &str {
        "view_file"
    }
    fn description(&self) -> &str {
        "View file content"
    }
    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({})
    }
    fn hazard_level(&self) -> nuo_tool::HazardLevel {
        nuo_tool::HazardLevel::Safe
    }
    async fn execute(
        &self,
        _ctx: &nuo_tool::ToolContext,
        _arguments: serde_json::Value,
    ) -> Result<nuo_tool::ToolOutput, nuo_tool::ToolError> {
        Ok(nuo_tool::ToolOutput::text("ok"))
    }
}

struct DangerousCommandTool;
#[async_trait]
impl Tool for DangerousCommandTool {
    fn name(&self) -> &str {
        "execute_command"
    }
    fn description(&self) -> &str {
        "Run shell command"
    }
    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({})
    }
    fn hazard_level(&self) -> nuo_tool::HazardLevel {
        nuo_tool::HazardLevel::CommandExecution
    }
    fn scope_target(&self, args: &Value) -> ScopeTarget {
        let command = args
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or_default();
        ScopeTarget::Command(command.to_string())
    }
    fn permission_submission(&self, args: &Value) -> Option<nuo_tool::ToolPermissionSubmission> {
        let command = args.get("command").and_then(Value::as_str).unwrap_or("sh");
        Some(nuo_tool::ToolPermissionSubmission {
            hazard_level: nuo_tool::HazardLevel::CommandExecution,
            label: format!("Execute command: `{command}`"),
            description: format!("Runs host shell command `{command}`"),
            scope: command.to_string(),
            payload: nuo_tool::ToolPermissionPayload::Command {
                command: command.to_string(),
                cwd: None,
            },
        })
    }
    async fn execute(
        &self,
        _ctx: &nuo_tool::ToolContext,
        _arguments: serde_json::Value,
    ) -> Result<nuo_tool::ToolOutput, nuo_tool::ToolError> {
        Ok(nuo_tool::ToolOutput::text("ok"))
    }
}

#[test]
fn passes_safe_tools_automatically() {
    let tool: Arc<dyn Tool> = Arc::new(SafeTool);
    let ctxr = StubCtx::new(PermissionStore::new());
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "view_file",
        args: empty_args(),
        target: ScopeTarget::Unspecified,
        unattended: false,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(evaluate_permission(&c), Verdict::Allow));
}

#[test]
fn submits_hazard_and_command_for_dangerous_commands() {
    let tool: Arc<dyn Tool> = Arc::new(DangerousCommandTool);
    let ctxr = StubCtx::new(PermissionStore::new());
    let args = serde_json::json!({"command": "cargo test"});
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "execute_command",
        args: &args,
        target: ScopeTarget::Command("cargo test".to_string()),
        unattended: false,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });

    match evaluate_permission(&c) {
        Verdict::Ask { request, .. } => {
            assert_eq!(
                request.hazard,
                Some(nuo_tool::HazardLevel::CommandExecution)
            );
            assert!(request.submission.is_some());
            let sub = request.submission.unwrap();
            assert_eq!(sub.hazard_level, nuo_tool::HazardLevel::CommandExecution);
            match sub.payload {
                nuo_tool::ToolPermissionPayload::Command { command, .. } => {
                    assert_eq!(command, "cargo test");
                }
                _ => panic!("Expected Command payload"),
            }
        }
        other => panic!("Expected Ask, got {:?}", other),
    }
}

#[test]
fn honours_session_grant_lifespan() {
    let tool: Arc<dyn Tool> = Arc::new(DangerousCommandTool);
    let ctxr = StubCtx::new(PermissionStore::new());
    let args = serde_json::json!({"command": "cargo build"});

    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "execute_command",
        args: &args,
        target: ScopeTarget::Command("cargo build".to_string()),
        unattended: false,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });

    assert!(matches!(evaluate_permission(&c), Verdict::Ask { .. }));

    ctxr.permissions().add_session(PermissionRule {
        tool: "execute_command".into(),
        scope: "cargo build".into(),
    });
    assert!(matches!(evaluate_permission(&c), Verdict::Allow));

    // Session grants are in-memory and expire when cleared or when a session ends.
    ctxr.permissions().clear_session();
    assert!(matches!(evaluate_permission(&c), Verdict::Ask { .. }));
}

#[test]
fn auto_approves_safe_readonly_commands_unless_denied_or_escaping() {
    let tool: Arc<dyn Tool> = Arc::new(DangerousCommandTool);
    let perms = PermissionStore::new();
    perms.seed_denies_from_config(&[nuo_protocol::policy_config::PermissionRuleConfig {
        tool: "execute_command".into(),
        scope: "git status *".into(),
    }]);
    let ctxr = StubCtx::new(perms);

    let ls_args = serde_json::json!({"command": "ls -la crates && cargo metadata --no-deps"});
    let ls_ctx = pctx(TestPolicyParams {
        tool: &tool,
        name: "execute_command",
        args: &ls_args,
        target: ScopeTarget::Command("ls -la crates && cargo metadata --no-deps".to_string()),
        unattended: false,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(evaluate_permission(&ls_ctx), Verdict::Allow));

    let escape_args = serde_json::json!({"command": "cat /etc/shadow"});
    let escape_ctx = pctx(TestPolicyParams {
        tool: &tool,
        name: "execute_command",
        args: &escape_args,
        target: ScopeTarget::Command("cat /etc/shadow".to_string()),
        unattended: false,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(
        evaluate_permission(&escape_ctx),
        Verdict::Ask { .. }
    ));

    let denied_args = serde_json::json!({"command": "git status -s"});
    let denied_ctx = pctx(TestPolicyParams {
        tool: &tool,
        name: "execute_command",
        args: &denied_args,
        target: ScopeTarget::Command("git status -s".to_string()),
        unattended: false,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(
        evaluate_permission(&denied_ctx),
        Verdict::Deny {
            kind: DenialKind::Rule,
            ..
        }
    ));
}

#[test]
fn bash_policy_deny_cannot_be_bypassed_by_unattended() {
    let tool: Arc<dyn Tool> = Arc::new(DangerousCommandTool);
    let ctxr = StubCtx {
        perms: PermissionStore::new(),
        bash: Some(|_| BashVerdict::Deny {
            output: ToolOutput::Error {
                message: "rm -rf / blocked".into(),
                detail: None,
            },
        }),
    };
    let args = serde_json::json!({"command": "rm -rf /"});
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "execute_command",
        args: &args,
        target: ScopeTarget::Command("rm -rf /".into()),
        unattended: true,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(
        evaluate_permission(&c),
        Verdict::Deny {
            kind: DenialKind::CommandPolicy,
            ..
        }
    ));
}

#[test]
fn bash_policy_confirm_asks_one_off_when_attended_and_allows_unattended() {
    let tool: Arc<dyn Tool> = Arc::new(DangerousCommandTool);
    let ctxr = StubCtx {
        perms: PermissionStore::new(),
        bash: Some(|_| BashVerdict::Confirm {
            match_: BashPolicyMatch {
                name: "git-reset".into(),
                reason: "destructive".into(),
                action: crate::enforcement::bash::BashPolicyAction::Confirm,
                builtin: true,
            },
        }),
    };
    let args = serde_json::json!({"command": "git reset --hard"});

    let attended = pctx(TestPolicyParams {
        tool: &tool,
        name: "execute_command",
        args: &args,
        target: ScopeTarget::Command("git reset --hard".into()),
        unattended: false,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    match evaluate_permission(&attended) {
        Verdict::Ask { request, .. } => assert!(request.one_off),
        other => panic!("expected one-off Ask, got {other:?}"),
    }

    let unattended = pctx(TestPolicyParams {
        tool: &tool,
        name: "execute_command",
        args: &args,
        target: ScopeTarget::Command("git reset --hard".into()),
        unattended: true,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(evaluate_permission(&unattended), Verdict::Allow));
}

#[test]
fn submission_scope_deny_wins_even_when_different_from_scope_target() {
    struct CustomScopeTool;
    #[async_trait]
    impl Tool for CustomScopeTool {
        fn name(&self) -> &str {
            "custom_tool"
        }
        fn description(&self) -> &str {
            ""
        }
        fn parameters_schema(&self) -> Value {
            serde_json::json!({})
        }
        fn permission_submission(
            &self,
            args: &Value,
        ) -> Option<nuo_tool::ToolPermissionSubmission> {
            Some(nuo_tool::ToolPermissionSubmission {
                hazard_level: HazardLevel::CommandExecution,
                label: "Custom".into(),
                description: "Custom op".into(),
                scope: "secret-scope".into(),
                payload: nuo_tool::ToolPermissionPayload::Generic {
                    summary: "custom".into(),
                    details: args.clone(),
                },
            })
        }
        async fn execute(
            &self,
            _ctx: &nuo_tool::ToolContext,
            _arguments: Value,
        ) -> Result<ToolOutput, nuo_tool::ToolError> {
            Ok(ToolOutput::text("ok"))
        }
    }

    let tool: Arc<dyn Tool> = Arc::new(CustomScopeTool);
    let perms = PermissionStore::new();
    perms.seed_denies_from_config(&[nuo_protocol::policy_config::PermissionRuleConfig {
        tool: "custom_tool".into(),
        scope: "secret-scope".into(),
    }]);
    let ctxr = StubCtx::new(perms);
    let c = pctx(TestPolicyParams {
        tool: &tool,
        name: "custom_tool",
        args: empty_args(),
        target: ScopeTarget::Unspecified,
        unattended: true,
        disabled: HashSet::new(),
        scoped: ScopedToolDisable::default(),
        pre_tool_use: PreToolUseVerdict::default(),
        ctx: &ctxr,
    });
    assert!(matches!(
        evaluate_permission(&c),
        Verdict::Deny {
            kind: DenialKind::Rule,
            ..
        }
    ));
}

#[test]
fn denial_kind_names_are_stable() {
    assert_eq!(DenialKind::Hook.as_str(), "hook");
    assert_eq!(DenialKind::Disabled.as_str(), "disabled");
    assert_eq!(DenialKind::Rule.as_str(), "rule");
    assert_eq!(DenialKind::CommandPolicy.as_str(), "command-policy");
}
