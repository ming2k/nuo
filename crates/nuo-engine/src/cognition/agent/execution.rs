//! Tool-execution tail of [`Agent`] rounds: output normalization, image
//! plumbing, and the PostToolUse/PostToolUseFailure hook fire points.
use super::*;

/// Ceiling for one structured tool result. The text half already has a 64 KiB
/// cap; a JSON payload has no natural line structure, so it gets an explicit
/// byte budget of its own.
const MAX_STRUCTURED_OUTPUT_BYTES: usize = 512 * 1024;

/// Byte ceiling on one lazily-injected nested `AGENTS.md`.
const NESTED_RULES_MAX_BYTES: usize = 64 * 1024;

/// Declarative disclosure appended when a nested `AGENTS.md` exceeds the cap:
/// a fact, never an instruction ([`INV-TRUNC-01`], ADR-0093).
const NESTED_RULES_TRUNCATION_NOTICE: &str =
    "\n\n[nested AGENTS.md truncated at 64 KiB by the context budget]";

/// Resolve and admit one model-supplied path against the live workspace
/// boundary.
///
/// A **delegation**, not an implementation. The lexical pass, the canonical
/// pass, the implicit temp/skills roots, and the `~` expansion all live in
/// [`nuo_protocol::execution::resolve_contained`], which is the one containment
/// algorithm in the workspace (`[INV-SEC-14]`, `[INV-SEC-35]`).
///
/// Before this delegation the function carried its own copy of both passes,
/// written differently from the other two copies in the tree: `resolve_path` had
/// the lexical pass and no canonical one, `confined` had the canonical pass and
/// no lexical one, and this one had both but returned a different spelling. Three
/// guards, three behaviours, one rule.
///
/// The error is the typed [`nuo_protocol::execution::PathEscape`], not a
/// formatted string, so the caller can tell "you spelled an outside path" from
/// "a symlink points out" — the two have different remedies and the permission
/// prompt names the difference (`[INV-SEC-13]`).
fn admit_model_path(
    workspace_root: &std::path::Path,
    additional_roots: &[std::path::PathBuf],
    raw: &str,
) -> Result<std::path::PathBuf, nuo_protocol::execution::PathEscape> {
    let roots = nuo_protocol::execution::AdmittedRoots::new(
        workspace_root.to_path_buf(),
        additional_roots.to_vec(),
    );
    nuo_protocol::execution::resolve_contained(raw, &roots, false)
}

/// Candidate external directory resolved from an out-of-workspace model path.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CrossWorkspaceCandidate {
    /// Nearest existing directory containing the requested path (or the
    /// directory itself when the target is an existing directory).
    exact_dir: std::path::PathBuf,
    /// Optional enclosing project root above `exact_dir` (detected via common
    /// repository/manifest markers), never `/` or `$HOME` or an ancestor of the
    /// active workspace.
    project_root: Option<std::path::PathBuf>,
    /// Normalized target path requested by the tool.
    target_path: std::path::PathBuf,
}

const PROJECT_ROOT_MARKERS: &[&str] = &[
    ".git",
    ".nuo",
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "go.mod",
    "Makefile",
    "CMakeLists.txt",
    "pom.xml",
    "build.gradle",
    "settings.gradle",
    "composer.json",
    "Gemfile",
];

fn resolve_cross_workspace_candidate(
    workspace_root: &std::path::Path,
    raw: &str,
) -> Option<CrossWorkspaceCandidate> {
    let supplied = std::path::Path::new(raw);
    let candidate = if supplied.is_absolute() {
        supplied.to_path_buf()
    } else {
        workspace_root.join(supplied)
    };
    let normalized = nuo_protocol::execution::lexical_normalize(&candidate);
    let canonical_workspace =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());

    // Canonicalize the longest existing prefix so symlinks resolve to their
    // real external destination and not-yet-created writes resolve to their
    // nearest existing parent directory.
    let mut probe = normalized.as_path();
    let canonical_existing = loop {
        if let Ok(path) = std::fs::canonicalize(probe) {
            break Some(path);
        }
        match probe.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => probe = parent,
            _ => break None,
        }
    }?;

    let exact_dir = if canonical_existing.is_dir() {
        canonical_existing
    } else {
        canonical_existing.parent()?.to_path_buf()
    };

    // Never offer to admit the filesystem root `/` or a path already inside the
    // active workspace.
    if exact_dir.parent().is_none()
        || exact_dir == canonical_workspace
        || exact_dir.starts_with(&canonical_workspace)
    {
        return None;
    }

    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .map(|h| std::fs::canonicalize(&h).unwrap_or(h));

    // Walk up from `exact_dir` looking for an enclosing project root marker.
    let mut project_root = None;
    let mut cursor = exact_dir.as_path();
    while let Some(parent) = cursor.parent() {
        if cursor.parent().is_none() {
            break;
        }
        if home.as_deref() == Some(cursor) {
            break;
        }
        if canonical_workspace.starts_with(cursor) {
            break;
        }
        if PROJECT_ROOT_MARKERS
            .iter()
            .any(|marker| cursor.join(marker).exists())
        {
            if cursor != exact_dir {
                project_root = Some(cursor.to_path_buf());
            }
            break;
        }
        if parent == cursor {
            break;
        }
        cursor = parent;
    }

    Some(CrossWorkspaceCandidate {
        exact_dir,
        project_root,
        target_path: normalized,
    })
}

/// Adapter that turns a tool's context stream/progress sink into session events.
struct ChannelStreamSink {
    tx: mpsc::UnboundedSender<AgentEvent>,
    call_id: String,
}

fn event_stream_sink(tx: mpsc::UnboundedSender<AgentEvent>, call_id: String) -> ChannelStreamSink {
    ChannelStreamSink { tx, call_id }
}

impl nuo_tool::ToolStreamSink for ChannelStreamSink {
    fn emit(&self, stream: nuo_tool::ToolStream) {
        // Sink 2 of 2 (RFC-0007 §8.5): the streamed chunk a user is watching.
        // No `ToolOutput` exists yet, so `sanitize::output` cannot reach these
        // bytes — they are the reason the count is two and not one.
        //
        // Structured progress ticks carry no tool bytes, so only stdout/stderr
        // are swept; redacting a progress message would corrupt a count.
        //
        // One call site, not one per stream kind: the chunk is extracted, swept,
        // and put back in the variant it came from, so `stdout` and `stderr`
        // cannot drift into two policies.
        let stream = match stream {
            nuo_tool::ToolStream::Stdout(chunk) => {
                redact_stream_chunk(chunk, nuo_tool::ToolStream::Stdout)
            }
            nuo_tool::ToolStream::Stderr(chunk) => {
                redact_stream_chunk(chunk, nuo_tool::ToolStream::Stderr)
            }
            progress @ nuo_tool::ToolStream::Progress(_) => progress,
        };
        let _ = self.tx.send(AgentEvent::ToolStream {
            id: self.call_id.clone(),
            stream,
        });
    }
}

/// Sweep one streamed chunk and rebuild it in the variant it arrived in.
///
/// Sink 2 of 2 shares this with nothing: `redact_stream_chunk` is the *only*
/// place a `ToolStream` byte is sanitized, so the census's `sanitize::` count is
/// the number of sinks rather than the number of match arms.
fn redact_stream_chunk(
    chunk: String,
    rebuild: fn(String) -> nuo_tool::ToolStream,
) -> nuo_tool::ToolStream {
    match nuo_security::enforcement::flow::sanitize::text(&chunk) {
        Some(redacted) => rebuild(redacted),
        None => rebuild(chunk),
    }
}

/// A short "did you mean" suffix for an unknown tool call.
fn did_you_mean(names: &[String], requested: &str) -> String {
    let requested = requested.to_ascii_lowercase();
    let mut best: Option<(usize, &str)> = None;
    for name in names {
        let candidate = name.to_ascii_lowercase();
        let distance = levenshtein(&requested, &candidate);
        if distance <= 3 && best.is_none_or(|(best_distance, _)| distance < best_distance) {
            best = Some((distance, name.as_str()));
        }
    }
    match best {
        Some((_, name)) => format!(" Did you mean `{name}`?"),
        None => " Use one of the advertised tool names.".to_string(),
    }
}

fn levenshtein(left: &str, right: &str) -> usize {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![0usize; right.len() + 1];
    for (i, left_char) in left.iter().enumerate() {
        current[0] = i + 1;
        for (j, right_char) in right.iter().enumerate() {
            let substitution = previous[j] + usize::from(left_char != right_char);
            current[j + 1] = substitution.min(previous[j + 1] + 1).min(current[j] + 1);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right.len()]
}

/// The I/O facts the synchronous policy chain needs, resolved once per call.
///
/// Everything here costs something the chain must not pay for: hooks spawn
/// processes and may park on a human; a preview may run a subprocess and is
/// bounded by `nuo_tool::PREVIEW_TIMEOUT`; the disable masks live behind mutexes
/// that must not be held across an `await`. Collecting them first is what lets
/// [`nuo_security::evaluate_permission`] be a total, pure, uninterrupted read
/// (`[INV-SEC-12]`).
pub(crate) struct PolicyFacts {
    pre_tool_use: crate::runtime::hooks::PreToolUseVerdict,
    preview: Option<nuo_tool::PreviewResult>,
    disabled: std::collections::HashSet<String>,
    scoped_disabled: nuo_security::ScopedToolDisable,
}

impl Agent {
    /// Resolve the policy chain's inputs for one call.
    async fn resolve_policy_facts(
        &self,
        call: &nuo_tool::ToolCall,
        tool: &Arc<dyn nuo_tool::Tool>,
        arguments: &serde_json::Value,
    ) -> PolicyFacts {
        // Hooks first: a hook that denies should not pay for a preview, and a
        // scoped-disable it emits must be visible to the gates that follow.
        let pre_tool_use = self
            .hooks()
            .check_pre_tool_use(
                call.name.as_str(),
                arguments,
                &self.hook_session_id(),
                self.hook_cwd().as_deref(),
            )
            .await;
        let preview = if pre_tool_use.deny.is_some() {
            None
        } else {
            tokio::time::timeout(nuo_tool::PREVIEW_TIMEOUT, tool.preview(arguments))
                .await
                .unwrap_or_else(|_| {
                    tracing::debug!(
                        tool = %call.name,
                        "tool preview timed out; continuing without a diff"
                    );
                    None
                })
        };
        // Snapshot the masks so every gate reads one coherent view of them.
        let disabled = self
            .tools
            .disabled_tools
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let scoped_disabled = self
            .tools
            .scoped_disabled_tools
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        // Apply hook scoped-disables for subsequent calls in this round before
        // running the pure permission evaluator.
        self.apply_scoped_disables(&pre_tool_use.side.scoped_disables);
        PolicyFacts {
            pre_tool_use,
            preview,
            disabled,
            scoped_disabled,
        }
    }
}

/// Keep a failed call's final progress tick in its model-facing detail.
///
/// The stream tick is ephemeral and may have been throttled; the error detail is
/// durable and is what a later reader sees when diagnosing where the call
/// stopped.
fn attach_last_progress(
    output: ToolOutput,
    progress: Option<nuo_tool::ToolProgress>,
) -> ToolOutput {
    let Some(progress) = progress else {
        return output;
    };
    let line = format!("Last progress: {}", progress.render());
    match output {
        ToolOutput::Error { message, detail } => ToolOutput::Error {
            message,
            detail: Some(match detail {
                Some(detail) if !detail.is_empty() => format!("{detail}\n{line}"),
                _ => line,
            }),
        },
        other => other,
    }
}

/// Bound and validate the structured half of a tool result.
///
/// Kept outside `execute_tool` so the call sequence (resolve → permission →
/// journal → timeout → finalize) stays readable and within the source-size
/// ceiling.
fn finalize_output(
    call: &ToolCall,
    entry: &crate::tool_snapshot::ToolSnapshotEntry,
    output: ToolOutput,
) -> ToolOutput {
    if let Some(value) = output.structured_value()
        && serde_json::to_vec(value)
            .map(|bytes| bytes.len() > MAX_STRUCTURED_OUTPUT_BYTES)
            .unwrap_or(false)
    {
        return ToolOutput::Error {
            message: format!(
                "Tool `{}` returned a structured payload larger than {} KiB",
                call.name,
                MAX_STRUCTURED_OUTPUT_BYTES / 1024
            ),
            detail: Some(
                "Return a bounded summary in `content` and keep large data in an artifact the \
                 model can read by path."
                    .to_string(),
            ),
        };
    }

    if let Some(error) = &entry.output_error {
        ToolOutput::Error {
            message: format!("Tool `{}` has an invalid output schema", call.name),
            detail: Some(error.clone()),
        }
    } else if let Some(schema) = &entry.output {
        match output.structured_value() {
            Some(value) => match schema.validate(value) {
                Ok(()) => output,
                Err(reason) => ToolOutput::Error {
                    message: format!("Tool `{}` returned invalid structured output", call.name),
                    detail: Some(reason),
                },
            },
            None => ToolOutput::Error {
                message: format!(
                    "Tool `{}` declares an output schema but returned no structured value",
                    call.name
                ),
                detail: None,
            },
        }
    } else {
        output
    }
}

impl Agent {
    /// Fire PostToolUse (success) or PostToolUseFailure (error) hooks and append
    /// any injected context as hidden user messages (ADR-0025). No-op when the
    /// registry is empty, which is the common case (subagents, tests, no
    /// `[hooks]` config).
    pub(crate) async fn run_post_tool_hooks(
        &self,
        call: &ToolCall,
        result: &ToolOutput,
        duration_ms: u64,
        messages: &mut Vec<Message>,
    ) {
        let registry = self.hooks();
        if registry.is_empty() {
            return;
        }
        let summary = result.to_text();
        let session_id = self.hook_session_id();
        let cwd = self.hook_cwd();
        let is_error = result.is_error();
        let injected = if is_error {
            registry
                .run_post_tool_use_failure(
                    call.name.as_str(),
                    &summary,
                    &session_id,
                    cwd.as_deref(),
                )
                .await
        } else {
            registry
                .run_post_tool_use(
                    call.name.as_str(),
                    &summary,
                    duration_ms,
                    &session_id,
                    cwd.as_deref(),
                )
                .await
        };
        let kind = if is_error {
            InjectionKind::Hook(HookEventKind::PostToolUseFailure)
        } else {
            InjectionKind::Hook(HookEventKind::PostToolUse)
        };
        for context in injected {
            messages.push(crate::runtime::message::hidden_user(kind, context));
        }
    }

    /// Whether a tool call's [`ScopeTarget`] is [`ScopeTarget::Unspecified`] —
    /// i.e. the tool declares no locatable target (a pure read/search like
    /// `read`, `search_text`). Used to classify a turn as read-only for the
    /// turn-hook streak counter. An unknown tool name reads as `true`
    /// (unspecified), matching the trait default.
    pub(crate) fn tool_target_is_unspecified(&self, name: &str, arguments: &str) -> bool {
        let value =
            serde_json::from_str::<serde_json::Value>(arguments).unwrap_or(serde_json::Value::Null);
        match self.current_tool_snapshot().find(name) {
            Some(entry) => matches!(
                entry.tool.scope_target(&value),
                nuo_tool::ScopeTarget::Unspecified
            ),
            None => true,
        }
    }

    /// Fire user-configured `Turn` hooks at the turn boundary and fold any
    /// `Inject` context into hidden user messages. `Deny` is already discarded
    /// by [`HookRegistry::run_turn`], so a turn hook cannot abort the round.
    /// `ScopeTools` disables are applied to the scoped mask.
    pub(super) async fn run_turn_hooks(
        &self,
        messages: &mut Vec<Message>,
        state: &RoundState,
        turn: usize,
    ) {
        let registry = self.hooks();
        if registry.is_empty() {
            return;
        }
        let side = registry
            .run_turn(
                self.round_count(),
                turn,
                state.consecutive_readonly_turns,
                &self.hook_session_id(),
                self.hook_cwd().as_deref(),
            )
            .await;
        for context in side.injected {
            messages.push(crate::runtime::message::hidden_user(
                InjectionKind::Hook(HookEventKind::Turn),
                context,
            ));
        }
        self.apply_scoped_disables(&side.scoped_disables);
    }

    /// Fire `TurnStart` hooks at the start of each ReAct
    /// turn (after tools are prepared, before the next model completion) and
    /// fold any `Inject` context into hidden user messages. `Deny` is already
    /// discarded by [`HookRegistry::run_turn_start`], so this hook
    /// cannot abort the round. `ScopeTools` disables are applied to the scoped
    /// mask. The symmetric partner of [`Self::run_turn_hooks`].
    pub(super) async fn run_turn_start_hooks(
        &self,
        messages: &mut Vec<Message>,
        state: &RoundState,
        turn: usize,
    ) {
        let registry = self.hooks();
        if registry.is_empty() {
            return;
        }
        let side = registry
            .run_turn_start(
                self.round_count(),
                turn,
                state.consecutive_readonly_turns,
                &self.hook_session_id(),
                self.hook_cwd().as_deref(),
            )
            .await;
        for context in side.injected {
            messages.push(crate::runtime::message::hidden_user(
                InjectionKind::Hook(HookEventKind::TurnStart),
                context,
            ));
        }
        self.apply_scoped_disables(&side.scoped_disables);
    }

    /// Fire `PermissionRequest` hooks at the moment the agent is about to block
    /// on a permission decision. Observe-only: hooks run for side effects (the
    /// canonical use is a fire-and-forget notification so the user notices the
    /// agent is parked); outcomes are ignored by the registry. No-op without a
    /// `[hooks]` config.
    async fn fire_permission_request_hooks(&self, request: &nuo_tool::PermissionRequest) {
        let registry = self.hooks();
        if registry.is_empty() {
            return;
        }
        registry
            .run_permission_request(request, &self.hook_session_id(), self.hook_cwd().as_deref())
            .await;
    }

    /// Fire `UserQuestion` hooks at the moment the agent is about to block on
    /// an `ask_user` question. Observe-only, same contract as
    /// [`Self::fire_permission_request_hooks`].
    async fn fire_user_question_hooks(&self, request: &nuo_tool::UserQuestionRequest) {
        let registry = self.hooks();
        if registry.is_empty() {
            return;
        }
        registry
            .run_user_question(request, &self.hook_session_id(), self.hook_cwd().as_deref())
            .await;
    }

    /// The opt-in hard-stop gate (ADR-0018). Called once per continuing ReAct
    /// turn with the count of turns already run in this round. Returns
    /// `ControlFlow::Break` only when a finite `hard_stop_turns` budget was
    /// configured and `turns` has reached it — the caller converts that into
    /// a terminal `HarnessError` via [`Self::hard_stop_error`]. The default
    /// budget (`0`) keeps the round uncapped, exactly matching ADR-0009.
    ///
    pub(super) fn check_hard_stop(&self, turns: usize) -> std::ops::ControlFlow<()> {
        let budget = self.get_hard_stop_turns();
        if budget > 0 && turns >= budget {
            std::ops::ControlFlow::Break(())
        } else {
            std::ops::ControlFlow::Continue(())
        }
    }

    /// Terminal error surfaced when an opt-in `hard_stop_turns` budget is
    /// exhausted. Echoes the configured budget so the user can tell this apart
    /// from a normal completion in the transcript. The review itself never
    /// produces this — only an explicit user-configured budget does.
    pub(super) fn hard_stop_error(&self) -> HarnessError {
        let budget = self.get_hard_stop_turns();
        HarnessError::Other(format!(
            "Agent stopped: the configured hard-stop budget of {budget} ReAct \
             turns was reached. This budget is opt-in (`hard_stop_turns`); \
             raise it or set it to 0 (the default) for an uncapped round."
        ))
    }

    /// Emit a [`AgentEvent::TodosUpdated`] snapshot whenever a tool mutates
    /// the task list (`todo` full-replace or surgical edit; the legacy
    /// `write_todos`/`update_todo`/`todo_update` names predate and
    /// match only so persisted prompts replaying them still refresh the
    /// panel).
    /// The TUI stores the snapshot and re-renders the sticky panel above the
    /// input box.
    pub(super) fn emit_todos_change<F>(&self, call: &ToolCall, on_event: &mut F)
    where
        F: FnMut(AgentEvent) + Send,
    {
        if matches!(
            call.name.as_str(),
            "todo" | "write_todos" | "update_todo" | "todo_update"
        ) {
            on_event(AgentEvent::TodosUpdated(self.todos()));
        }
    }

    async fn execute_ask_user(
        &self,
        call: &ToolCall,
        event_tx: &mpsc::UnboundedSender<AgentEvent>,
    ) -> ToolOutput {
        let args: serde_json::Value = match serde_json::from_str(&call.arguments) {
            Ok(v) => v,
            Err(e) => {
                return ToolOutput::Text(format!("Invalid ask_user arguments: {}", e));
            }
        };
        let questions: Vec<UserQuestion> = match serde_json::from_value(
            args.get("questions")
                .cloned()
                .unwrap_or(serde_json::Value::Null),
        ) {
            Ok(q) => q,
            Err(e) => {
                return ToolOutput::Text(format!("Invalid ask_user questions: {}", e));
            }
        };
        if !(1..=5).contains(&questions.len()) {
            return ToolOutput::Text(
                "ask_user requires between one and five questions.".to_string(),
            );
        }
        for (i, q) in questions.iter().enumerate() {
            if !(2..=4).contains(&q.options.len()) {
                return ToolOutput::Text(format!(
                    "ask_user question {} requires between two and four options.",
                    i + 1
                ));
            }
        }

        let request = UserQuestionRequest {
            id: format!("ask_user_{}", uuid::Uuid::new_v4()),
            questions,
            origin: None,
        };

        // Posture gate: an ask_user call only parks when a human
        // channel exists. Autonomous sessions (headless no-TTY, CI, subagents
        // with `allow_user_interaction: false`) never fabricate a user —
        // they settle by the configured fallback policy, labeled as such.
        let posture = self.human_posture();
        if posture == nuo_protocol::human_request::HumanChannelPosture::Autonomous {
            return match self.autonomous_fallback_policy() {
                nuo_protocol::human_request::AutonomousFallbackPolicy::FailClosed => {
                    self.control
                        .human_broker
                        .metrics_note_refused(HumanRequestKind::Question);
                    ToolOutput::Text(
                        "ask_user is unavailable: no human channel is attached to this \
                         session, so nobody can answer. Resolve the ambiguity yourself — \
                         choose the safest option, state the assumption in your reply, and \
                         continue. Do not call ask_user again this turn."
                            .to_string(),
                    )
                }
                nuo_protocol::human_request::AutonomousFallbackPolicy::RecommendedLabeled => {
                    // Take each question's first option — the schema's
                    // "recommended" convention — and label the source so the
                    // model can never mistake it for a human decision.
                    let answers: Vec<Vec<String>> = request
                        .questions
                        .iter()
                        .map(|q| {
                            q.options
                                .first()
                                .map(|opt| vec![opt.label.clone()])
                                .unwrap_or_default()
                        })
                        .collect();
                    let reply = UserQuestionReply {
                        request_id: request.id.clone(),
                        answers,
                    };
                    let settled = self.control.human_broker.settle_by_policy_owned(
                        request.id.clone(),
                        HumanReply::Question(Some(reply.clone())),
                        nuo_protocol::human_request::AutonomousFallbackPolicy::RecommendedLabeled,
                    );
                    debug_assert!(settled, "policy settlement on a fresh request must succeed");
                    let _ = settled;
                    let output = serde_json::to_string_pretty(&reply.answers)
                        .unwrap_or_else(|_| format!("{:?}", reply.answers));
                    ToolOutput::Text(format!(
                        "[answered by policy, not by user] No human channel is attached. \
                         Each question was answered with its first (recommended) option \
                         per the session's autonomous fallback policy:\n{}",
                        output
                    ))
                }
            };
        }

        let receiver = self
            .control
            .human_broker
            .park(request.id.clone(), HumanRequestKind::Question);
        tracing::info!(questions = request.questions.len(), "asking user");
        let _ = event_tx.send(AgentEvent::UserQuestionRequest(request.clone()));
        // Observe-only interrupt hook: fire notifications (desktop/bell) so the
        // user notices the agent is blocked on their input. No-op without
        // `[hooks]`. Outcomes are ignored — this never gates the question.
        let parked_at = std::time::Instant::now();
        self.fire_user_question_hooks(&request).await;

        let settled = receiver.await.ok().map(|s| s.reply);
        let reply = match settled {
            Some(HumanReply::Question(reply)) => reply,
            // Channel closed without a settlement (agent teardown) or a
            // mismatched kind (harness bug): treat as cancel.
            _ => None,
        };
        // Charge the human-thinking pause to the round so the exit gate can
        // subtract it for an honest tokens/sec.
        self.book_pause(parked_at.elapsed().as_millis() as u64);
        match reply {
            Some(reply) => {
                let output = serde_json::to_string_pretty(&reply.answers)
                    .unwrap_or_else(|_| format!("{:?}", reply.answers));
                ToolOutput::Text(format!(
                    "User answered the question(s). Selected option labels:\n{}",
                    output
                ))
            }
            None => {
                ToolOutput::Text("User cancelled the question; no answer was provided.".to_string())
            }
        }
    }

    /// Park a runtime-input request for a supervised command and await the
    /// operator's reply. Called by the command tool's examiner (through the
    /// [`InputHandler`] this type implements) when a run of the command is
    /// detected waiting on an input channel. Emits [`AgentEvent::StdinRequest`];
    /// the TUI shows an inline input panel and the reply travels back via
    /// [`Self::reply_input`].
    ///
    /// Returns `Some(line)` with the operator's input, or `None` if no human
    /// channel exists or the operator cancelled (the caller then kills the
    /// command → `ShellTermination::InputUnanswered`).
    async fn collect_runtime_input(
        &self,
        prompt: &nuo_tool::InputPrompt,
        event_tx: &mpsc::UnboundedSender<AgentEvent>,
    ) -> Option<String> {
        // Posture gate: with no human channel there is nobody to type
        // into the panel; do not park.
        if self.human_posture() == HumanChannelPosture::Autonomous {
            self.control
                .human_broker
                .metrics_note_refused(HumanRequestKind::Stdin);
            tracing::info!("autonomous posture: runtime input refused");
            return None;
        }
        let request = InputRequest {
            id: format!("input_{}", uuid::Uuid::new_v4()),
            command: prompt.command.clone(),
            prompt: prompt.prompt.clone(),
            secret: prompt.secret,
        };
        let receiver = self
            .control
            .human_broker
            .park(request.id.clone(), HumanRequestKind::Stdin);
        tracing::info!(
            secret = prompt.secret,
            "requesting operator input for a command waiting on input"
        );
        let _ = event_tx.send(AgentEvent::StdinRequest(request));
        let settled = receiver.await.ok().map(|s| s.reply);
        match settled {
            Some(HumanReply::Stdin(Some(reply))) if !reply.text.is_empty() => Some(reply.text),
            _ => None,
        }
    }

    /// Decide the [`InputContract`](nuo_tool::InputContract) for a command
    /// call (before spawn). The three-way decision, in order:
    ///
    /// 1. **Model stdin** (opt-in): `allow_model_stdin` on AND the model
    ///    supplied a `stdin` arg → `Prefilled{model}`.
    /// 2. **Pre-spawn refusal / supervision**: the interactive classifier
    ///    matched. Under unattended (or `skip_interactive_input`), or when the
    ///    platform cannot fully supervise (`input_supervision()` is not
    ///    `Supervised`), seal stdin — the command fails fast with the
    ///    classifier's non-interactive remedy. Otherwise supervise.
    /// 3. **Sealed** (default hard floor): everything else.
    ///
    /// `arguments` is the raw JSON tool arguments.
    pub(super) fn decide_command_input(&self, arguments: &str) -> nuo_tool::InputContract {
        // (α) opt-in model stdin.
        if self.allow_model_stdin()
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(arguments)
            && let Some(data) = v.get("stdin").and_then(|s| s.as_str())
            && !data.is_empty()
        {
            return nuo_tool::InputContract::Prefilled {
                data: data.to_string(),
            };
        }
        let command = serde_json::from_str::<serde_json::Value>(arguments)
            .ok()
            .and_then(|v| {
                v.get("command")
                    .and_then(|c| c.as_str())
                    .map(str::to_string)
            })
            .unwrap_or_default();
        if let Some(kind) = nuo_security::enforcement::shell::classify(&command) {
            // No human is reachable, the operator opted out, or the platform
            // cannot fully supervise (no terminal, or no reliable wait
            // detection): seal stdin so the command fails fast with a
            // non-interactive remedy instead of hanging or misfiring.
            if self.unattended()
                || self.skip_interactive_input()
                || nuo_host::supervised::input_supervision()
                    != nuo_host::supervised::InputSupervision::Supervised
            {
                return nuo_tool::InputContract::Sealed;
            }
            return nuo_tool::InputContract::Supervised {
                expectation: Some(nuo_security::enforcement::shell::expectation(
                    &command, kind,
                )),
            };
        }
        nuo_tool::InputContract::Sealed
    }

    /// Load the nested `AGENTS.md` files above a successfully read path.
    ///
    /// The root `AGENTS.md` is already part of the fixed project-rules
    /// section. A subtree's rules are only relevant once the model enters that
    /// subtree, so this is the lazy counterpart: walk from the read path's
    /// directory up to (but excluding) the workspace root, inject each unseen
    /// `AGENTS.md` once, and remember the path for the rest of the session.
    ///
    /// The message states **facts** — this directory has these rules — and stops
    /// there. It does not instruct the model to obey them: authority is a
    /// `Rank` property of the instruction region, not something a hidden user
    /// message can grant itself ([INV-CTXSRC-04], ADR-0226).
    pub(crate) fn inject_nested_project_rules(
        &self,
        call: &ToolCall,
        result: &ToolOutput,
        messages: &mut Vec<Message>,
    ) {
        if call.name != "read" || result.is_error() {
            return;
        }
        let Some(root) = self.workspace_root() else {
            return;
        };
        let Some(raw) = serde_json::from_str::<serde_json::Value>(&call.arguments)
            .ok()
            .and_then(|value| {
                value
                    .get("path")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string)
            })
        else {
            return;
        };
        if nuo_tool::is_virtual_path(&raw) {
            return;
        }
        let additional = self.additional_workspace_roots();
        let Ok(resolved) = admit_model_path(&root, &additional, &raw) else {
            return;
        };
        let mut directory = if resolved.is_dir() {
            resolved.as_path()
        } else {
            resolved.parent().unwrap_or(resolved.as_path())
        };

        let root = nuo_protocol::execution::lexical_normalize(&root);
        let mut injected = 0usize;
        while directory.starts_with(&root) && directory != root && injected < 8 {
            let rules_path = directory.join("AGENTS.md");
            if rules_path.is_file() {
                let already_loaded = {
                    let mut loaded = self
                        .context
                        .loaded_project_rules
                        .lock()
                        .unwrap_or_else(|error| error.into_inner());
                    !loaded.insert(rules_path.clone())
                };
                if !already_loaded && let Ok(text) = std::fs::read_to_string(&rules_path) {
                    let mut text = text;
                    if text.len() > NESTED_RULES_MAX_BYTES {
                        let mut cut = NESTED_RULES_MAX_BYTES;
                        while cut > 0 && !text.is_char_boundary(cut) {
                            cut -= 1;
                        }
                        text.truncate(cut);
                        text.push_str(NESTED_RULES_TRUNCATION_NOTICE);
                    }
                    let relative = rules_path
                        .strip_prefix(&root)
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_else(|_| rules_path.to_string_lossy().into_owned());
                    // Facts only: which directory's rules these are. The
                    // instruction to obey them is not this message's to give —
                    // a hidden user message carries the asset, and `Rank`
                    // placement decides authority ([INV-CTXSRC-04], ADR-0226).
                    let envelope = nuo_tool::Envelope::new(nuo_tool::Tag::ProjectRules)
                        .attr("path", relative.clone())
                        .attr("ref", format!("@{relative}"))
                        .body(text)
                        .neutralize_terminators()
                        .render();
                    messages.push(crate::runtime::message::hidden_user_with_reason(
                        InjectionKind::ProjectRulesDelta,
                        relative,
                        envelope,
                    ));
                    injected += 1;
                }
            }
            let Some(parent) = directory.parent() else {
                break;
            };
            directory = parent;
        }
    }

    /// Whether a call may run while the provider stream is still open.
    ///
    /// Only a read-only tool with no user prompt and no control-flow effect is
    /// eligible. A read has no side effect, so starting it against a response
    /// that is later discarded (truncated stream, retry) is safe: the result is
    /// dropped and re-read. Mutating tools still wait for stream validation.
    ///
    /// A call the confined cross-workspace gate would park is **not** eligible,
    /// even though it is read-only: the speculative path runs with a dropped
    /// event channel (see `EarlyTools`), so the prompt it emits would reach
    /// nobody and the round would sit in `EarlyTools::finish` forever. Such a
    /// call runs through ordinary dispatch instead, where the operator sees the
    /// request and can answer it.
    pub(crate) fn early_tool_eligible(&self, call: &ToolCall) -> bool {
        if call.id.is_empty() || call.name.is_empty() {
            return false;
        }
        let Ok(arguments) = serde_json::from_str::<serde_json::Value>(&call.arguments) else {
            return false;
        };
        let snapshot = self.current_tool_snapshot();
        let Some(entry) = snapshot.find(&call.name) else {
            return false;
        };
        let tool = &entry.tool;
        // Only the shipped local read capabilities are eligible. A custom or
        // dynamic tool that merely *declares* ReadOnly is not assumed bounded:
        // an arbitrary test/plugin read can await a gate forever, and early
        // dispatch would then hold the turn open after the stream ended.
        let bounded_read = matches!(
            tool.builtin(),
            Some(
                nuo_tool::BuiltinTool::Read
                    | nuo_tool::BuiltinTool::FindFiles
                    | nuo_tool::BuiltinTool::SearchText
                    | nuo_tool::BuiltinTool::CodeQuery
                    | nuo_tool::BuiltinTool::RecallMemory
            )
        ) && tool.risk_profile() == nuo_tool::RiskProfile::ReadOnly
            && !tool.requires_user()
            && !tool.spawns_subagent()
            && !tool.affects_control_flow()
            && matches!(
                tool.scope_target(&arguments),
                nuo_tool::ScopeTarget::Unspecified
            );
        if !bounded_read {
            return false;
        }
        // `[INV-SEC-28]` parity with `execute_tool`'s gate: the same union says
        // whether this call is path-bound at all, and the same "outside every
        // admitted root" test says whether that gate would park.
        let declares_path = !tool.accesses(&arguments).0.is_empty();
        !(self.is_confined()
            && (declares_path || tool.path_bound())
            && self.unadmitted_path_argument(&call.arguments).is_some())
    }

    /// The `path` argument of a call whose target lies outside every root this
    /// session already admits, with the refusal detail from [`admit_model_path`].
    ///
    /// `None` means the call needs no cross-workspace decision: no `path`
    /// argument, a virtual path, no workspace root to be outside of, or a
    /// target that is already admitted. This is the single statement of *which
    /// call parks a human*, read by both consumers — the boundary gate below
    /// (whether to prompt) and [`Self::early_tool_eligible`] (whether a
    /// speculative start would park where nobody can answer).
    fn unadmitted_path_argument(&self, arguments: &str) -> Option<(String, String)> {
        let raw = serde_json::from_str::<serde_json::Value>(arguments)
            .ok()?
            .get("path")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|path| !path.is_empty())?
            .to_string();
        if nuo_tool::is_virtual_path(&raw) {
            return None;
        }
        let root = self.workspace_root()?;
        let detail = admit_model_path(&root, &self.additional_workspace_roots(), &raw).err()?;
        Some((raw, detail.to_string()))
    }

    /// Enforce the workspace path boundary for a path-bearing tool call.
    ///
    /// When the target path lies outside the admitted roots:
    /// - Under autonomous posture or unattended mode, fails closed without
    ///   widening the boundary.
    /// - Under an interactive session, prompts the operator to grant
    ///   cross-workspace access to the external directory either for the
    ///   current session (non-persistent) or persisted to `.nuo/config.toml`
    ///   (with `ExWorkspace` trust updated automatically).
    async fn check_or_prompt_model_path_boundary(
        &self,
        call: &ToolCall,
        tool: &Arc<dyn Tool>,
        event_tx: &mpsc::UnboundedSender<AgentEvent>,
    ) -> Option<ToolOutput> {
        // Fast path: already admitted (no lock, no park).
        self.unadmitted_path_argument(&call.arguments)?;
        let root = self.workspace_root()?;

        // Serialize concurrent cross-workspace prompts in the same batch so
        // parallel tool calls into the same external directory only ask once.
        let _gate = self.context.cross_workspace_gate.lock().await;
        // Re-decide under the gate: a sibling call may have been granted this
        // directory between the fast path above and this point, in which case
        // the operator must not be asked again.
        let (raw, detail) = self.unadmitted_path_argument(&call.arguments)?;

        // Fail closed when no human can decide or when running unattended
        // (`--auto-approve` must not silently imply `--unconfined`).
        if self.unattended() || self.human_posture() == HumanChannelPosture::Autonomous {
            if self.human_posture() == HumanChannelPosture::Autonomous {
                self.control
                    .human_broker
                    .metrics_note_refused(HumanRequestKind::Permission);
            }
            return Some(ToolOutput::Error {
                message: format!(
                    "Refused `{}`: the path is outside this session's admitted workspace.",
                    call.name
                ),
                detail: Some(format!(
                    "{detail}. Use a workspace-relative path, add the directory under \
                     [workspace].additional_roots in .nuo/config.toml, or run with /confinement off."
                )),
            });
        }

        let Some(candidate) = resolve_cross_workspace_candidate(&root, &raw) else {
            return Some(ToolOutput::Error {
                message: format!(
                    "Refused `{}`: the path is outside this session's admitted workspace.",
                    call.name
                ),
                detail: Some(format!(
                    "{detail}. That location cannot be admitted as an external workspace root."
                )),
            });
        };

        let primary_dir = candidate
            .project_root
            .as_ref()
            .unwrap_or(&candidate.exact_dir);
        let description = format!(
            "Tool `{}` wants to access `{}` outside the current workspace.\n\
             Allow cross-workspace access to `{}`?",
            call.name,
            candidate.target_path.display(),
            primary_dir.display(),
        );
        let request = nuo_tool::PermissionRequest {
            id: format!("permission_{}", uuid::Uuid::new_v4()),
            tool: call.name.clone(),
            label: "Cross-workspace access".to_string(),
            description,
            arguments: call.arguments.clone(),
            scope: candidate.exact_dir.display().to_string(),
            suggested_scope: candidate
                .project_root
                .as_ref()
                .map(|p| p.display().to_string()),
            elevation: true,
            one_off: false,
            origin: None,
            hazard: Some(nuo_tool::HazardLevel::from(tool.risk_profile())),
            submission: None,
            preview: None,
        };

        let receiver = self
            .control
            .human_broker
            .park(request.id.clone(), HumanRequestKind::Permission);
        let parked_at = std::time::Instant::now();
        tracing::info!(
            tool = %request.tool,
            scope = %request.scope,
            suggested = ?request.suggested_scope,
            "cross-workspace access requested"
        );
        let _ = event_tx.send(AgentEvent::PermissionRequest(request.clone()));
        self.fire_permission_request_hooks(&request).await;
        let decision = match receiver.await.ok().map(|s| s.reply) {
            Some(HumanReply::Permission(decision)) => decision,
            _ => PermissionDecision::Reject,
        };
        self.book_pause(parked_at.elapsed().as_millis() as u64);

        match decision {
            PermissionDecision::Session | PermissionDecision::Once => {
                let target_dir = primary_dir.clone();
                tracing::info!(
                    tool = %call.name,
                    dir = %target_dir.display(),
                    "cross-workspace access granted for current session (non-persistent)"
                );
                self.admit_additional_workspace_root(target_dir);
                None
            }
            PermissionDecision::Always => {
                let target_dir = primary_dir.clone();
                self.admit_additional_workspace_root(target_dir.clone());
                self.record_cross_workspace_grant(&root);
                None
            }
            PermissionDecision::AlwaysExact => {
                let target_dir = candidate.exact_dir.clone();
                self.admit_additional_workspace_root(target_dir.clone());
                self.record_cross_workspace_grant(&root);
                None
            }
            PermissionDecision::Reject => {
                tracing::info!(
                    tool = %call.name,
                    path = %candidate.target_path.display(),
                    "cross-workspace access denied by operator"
                );
                Some(ToolOutput::Error {
                    message: format!(
                        "Refused `{}`: cross-workspace access to `{}` was denied.",
                        call.name,
                        primary_dir.display()
                    ),
                    detail: Some(format!(
                        "{detail}. The operator declined to grant cross-workspace access."
                    )),
                })
            }
        }
    }

    /// Record an approved cross-workspace grant in the workspace trust plane
    /// **without writing project configuration** (`[INV-SEC-10]`).
    ///
    /// This used to call `Config::add_project_additional_root`, which rewrote
    /// `<workspace>/.nuo/config.toml` from inside a tool-call handler and then
    /// attested `TrustDomain::ExWorkspace` on its own — the enforcement path
    /// performing an admission, which is the phase inversion RFC-0007 §5.1
    /// forbids. Three concrete consequences, all of them the reason a census row
    /// existed for this:
    ///
    /// - a tool-call handler decided that *a file in the repository* should
    ///   change, and which line of it;
    /// - the attestation it wrote was computed over content it had just mutated,
    ///   so the digest it recorded described its own edit rather than a reviewed
    ///   state;
    /// - and the write was not atomic with the attestation, so an interrupted
    ///   approval left a persisted root that no trust state vouched for.
    ///
    /// The grant is now **what the user answered**: this session's admitted set,
    /// plus a durable trust decision for the `Always` variants. A width that
    /// outlives the session is authored by the user in `.nuo/config.toml` — the
    /// configuration plane's job, not a handler's — which is the rule §5.7.4
    /// already gives the `/trust` sub-modes.
    fn record_cross_workspace_grant(&self, workspace_root: &std::path::Path) {
        let store = nuo_persistence::workspace_security::WorkspaceSecurityStore::load();
        match store.trust_domain(workspace_root, nuo_protocol::TrustDomain::ExWorkspace) {
            Ok(_) => {
                if let Ok(mut snap) = self.context.workspace_security.lock() {
                    snap.ex_workspace = nuo_protocol::WorkspaceTrustState::Trusted;
                }
            }
            Err(err) => {
                tracing::warn!(
                    workspace = %workspace_root.display(),
                    error = %err,
                    "failed to record the cross-workspace grant in the trust plane"
                );
            }
        }
    }

    /// Build the per-call context every tool receives.
    fn tool_context(&self, call_id: &str, cancel: &CancellationToken) -> nuo_tool::ToolContext {
        let mut context = nuo_tool::ToolContext::new(call_id)
            .with_session_id(self.hook_session_id())
            .with_cancel_token(cancel.clone());
        let mut roots = Vec::new();
        if let Some(root) = self.workspace_root() {
            roots.push(root);
        }
        roots.extend(self.additional_workspace_roots());
        if !roots.is_empty() {
            context = context.with_workspace_roots(roots);
        }
        context
    }

    pub(crate) async fn execute_tool(
        &self,
        call: &ToolCall,
        event_tx: &mpsc::UnboundedSender<AgentEvent>,
        cancel: &CancellationToken,
    ) -> ToolOutput {
        // A child token isolates this call: a timeout cancels the tool's own
        // work without cancelling the whole turn, while a turn cancellation
        // still propagates down into the tool.
        let call_cancel = cancel.child_token();
        if call_cancel.is_cancelled() {
            return ToolOutput::Error {
                message: format!("Tool `{}` was cancelled before it started", call.name),
                detail: None,
            };
        }
        // ADR-0166: the call id is the call's identity — there is no second,
        // dispatch-local id to thread alongside it.
        let call_id = call.id.as_str();
        // Dispatch against the request snapshot, never the live registry: a
        // tool added after the request was advertised is not callable, and a
        // tool removed after it was advertised still resolves to the exact
        // implementation the model saw.
        let snapshot = self.current_tool_snapshot();
        let entry = match snapshot.find(&call.name) {
            Some(entry) => entry,
            None => {
                return ToolOutput::Error {
                    message: format!(
                        "Tool `{}` is not advertised in this request and cannot be called.",
                        call.name
                    ),
                    detail: Some(did_you_mean(&snapshot.names(), &call.name)),
                };
            }
        };
        let tool: Arc<dyn Tool> = Arc::clone(&entry.tool);

        // One argument boundary for every tool: parse, coerce, validate against
        // the compiled schema captured with the snapshot.
        if let Some(error) = &entry.input_error {
            return ToolOutput::Error {
                message: format!("Tool `{}` has an invalid schema", call.name),
                detail: Some(error.clone()),
            };
        }
        let Some(input_schema) = &entry.input else {
            return ToolOutput::Error {
                message: format!("Tool `{}` has no input schema", call.name),
                detail: None,
            };
        };
        let arguments = match input_schema.prepare(&call.arguments) {
            Ok(prepared) => prepared.value,
            Err(reason) => {
                return ToolOutput::Error {
                    message: format!("Invalid arguments for tool `{}`", call.name),
                    detail: Some(reason),
                };
            }
        };

        // Workspace boundary gate. When a confined session's path-bearing tool
        // targets a path outside the admitted roots, prompt the operator for
        // session-scoped (non-persistent) or `.nuo/config.toml`-persisted
        // cross-workspace access (failing closed under autonomous/unattended).
        // `--unconfined` / `/confinement off` sessions skip this gate by design.
        //
        // `[INV-SEC-28]`: the gate is a **union**, not an opt-in. A tool is
        // path-bound if it declares any file access *or* overrides
        // `path_bound()`. The conjunction below used to read only the override,
        // so a tool that declared `accesses()` and forgot the flag had no path
        // gate at all — and the doc comment claimed an architecture test that
        // did not exist (`[INV-SEC-34]`).
        let declares_path = !tool.accesses(&arguments).0.is_empty();
        if self.is_confined()
            && (declares_path || tool.path_bound())
            && let Some(violation) = self
                .check_or_prompt_model_path_boundary(call, &tool, event_tx)
                .await
        {
            return violation;
        }

        // Pure synchronous permission evaluation (`[INV-SEC-12]`).
        let target = tool.scope_target(&arguments);
        let facts = self.resolve_policy_facts(call, &tool, &arguments).await;
        let pctx = nuo_security::permission_policy::PolicyContext {
            tool: &tool,
            call_name: call.name.as_str(),
            arguments: &arguments,
            scope_target: target.clone(),
            disabled: facts.disabled,
            scoped_disabled: facts.scoped_disabled,
            unattended: self.unattended(),
            pre_tool_use: facts.pre_tool_use,
            preview: facts.preview,
            ctx: self, // Agent: PermissionContext
        };

        match nuo_security::evaluate_permission(&pctx) {
            nuo_security::permission_policy::Verdict::Allow => {}
            nuo_security::permission_policy::Verdict::Deny { output, kind } => {
                // The kind is the audit value: which gate refused, in a stable
                // spelling, without parsing the rendered message.
                tracing::debug!(
                    tool = %call.name,
                    denial = kind.as_str(),
                    "tool call denied by policy"
                );
                return output;
            }
            nuo_security::permission_policy::Verdict::Ask { request, rule } => {
                if self.unattended() {
                    // Under auto-approve mode, missing authority is auto-approved
                    // in-flight without persisting a rule to `PermissionStore`.
                } else {
                    // The single interactive-park path. Both the broker (a
                    // write/execute the user must approve) and the bash
                    // dangerous-command confirm reach here; `request.one_off`
                    // distinguishes them. Fill the request id, emit, fire
                    // observe hooks, await the user's decision.
                    let one_off = request.one_off;
                    let request = nuo_tool::PermissionRequest {
                        id: format!("permission_{}", uuid::Uuid::new_v4()),
                        ..*request
                    };
                    // Posture gate: permissions fail closed when no
                    // human channel exists — a missing human cannot grant
                    // authority. (Delegated sessions reach this arm only with
                    // an interactive watcher attached, so this is the belt to
                    // that braces.)
                    if self.human_posture() == HumanChannelPosture::Autonomous {
                        self.control
                            .human_broker
                            .metrics_note_refused(HumanRequestKind::Permission);
                        tracing::warn!(
                            tool = %request.tool,
                            "autonomous posture: permission refused (fail closed)"
                        );
                        return permission_required_output(&request);
                    }
                    let receiver = self
                        .control
                        .human_broker
                        .park(request.id.clone(), HumanRequestKind::Permission);
                    let parked_at = std::time::Instant::now();
                    tracing::info!(tool = %request.tool, scope = %request.scope, one_off, "permission requested");
                    let _ = event_tx.send(AgentEvent::PermissionRequest(request.clone()));
                    self.fire_permission_request_hooks(&request).await;
                    let decision = match receiver.await.ok().map(|s| s.reply) {
                        Some(HumanReply::Permission(decision)) => decision,
                        _ => PermissionDecision::Reject,
                    };
                    // Charge the human-thinking pause to the round so the exit
                    // gate can subtract it for an honest tokens/sec.
                    self.book_pause(parked_at.elapsed().as_millis() as u64);
                    let preferred_rule = nuo_security::PermissionRule {
                        tool: rule.tool.clone(),
                        scope: request
                            .suggested_scope
                            .clone()
                            .unwrap_or_else(|| rule.scope.clone()),
                    };
                    match decision {
                        PermissionDecision::Once => {
                            tracing::info!(tool = %tool.name(), decision = "once", "permission granted for single invocation");
                        }
                        PermissionDecision::Session => {
                            tracing::info!(tool = %tool.name(), scope = %preferred_rule.scope, decision = "session", "permission granted for current session");
                            self.context.permissions.add_session(preferred_rule);
                        }
                        PermissionDecision::Always => {
                            if one_off {
                                // A bash dangerous-command confirm: honour the
                                // grant for this one call but do NOT persist it.
                                // A dangerous-command confirmation is sharper
                                // than ordinary tool permission and must stay
                                // one-off unless the user writes an explicit
                                // `[bash_policy.rules] action = "allow"` override.
                                tracing::info!(
                                    tool = %tool.name(),
                                    decision = "always",
                                    "one-off permission granted (not persisted)"
                                );
                            } else {
                                tracing::info!(
                                    tool = %tool.name(),
                                    scope = %preferred_rule.scope,
                                    decision = "always",
                                    "permission granted permanently for role & workspace"
                                );
                                self.context.permissions.add_always(preferred_rule);
                            }
                        }
                        PermissionDecision::AlwaysExact => {
                            if one_off {
                                tracing::info!(
                                    tool = %tool.name(),
                                    decision = "always_exact",
                                    "one-off permission granted (not persisted)"
                                );
                            } else {
                                tracing::info!(
                                    tool = %tool.name(),
                                    scope = %rule.scope,
                                    decision = "always_exact",
                                    "exact permission granted permanently for role & workspace"
                                );
                                self.context.permissions.add_always(rule);
                            }
                        }
                        PermissionDecision::Reject => {
                            tracing::warn!(tool = %tool.name(), "permission denied");
                            return ToolOutput::PermissionDenied {
                                tool: tool.name().to_string(),
                            };
                        }
                    }
                }
            }
        }

        if call.name == "ask_user" {
            if !self.execution_policy().allow_human_interaction {
                return ToolOutput::Text(
                    "ask_user is forbidden by ExecutionPolicy: delegated child agents operating in ephemeral scratchpads cannot directly interact with the human user. Report findings or blockers to your parent agent."
                        .to_string(),
                );
            }
            if self.unattended() {
                return ToolOutput::Text(
                    "ask_user is unavailable: this session is running in auto-approve mode and no human \
                     is reachable to answer. Resolve the ambiguity yourself — pick the most \
                     reasonable default and proceed."
                        .to_string(),
                );
            }
            return self.execute_ask_user(call, event_tx).await;
        }

        // Input contract decision (before spawn), for command tools:
        //   1. opt-in model input (α): `allow_model_stdin` on AND the model
        //      supplied a `stdin` arg → Prefilled{model}.
        //   2. pre-spawn refusal / runtime supervision: the interactive
        //      classifier matched → Sealed (unattended / skip / no platform
        //      terminal) or Supervised (a controlled terminal + examiner).
        //   3. sealed (default hard floor): everything else.
        // For other tools, Sealed is always correct (they ignore input).
        let input = if call.name == "execute_command" {
            self.decide_command_input(&call.arguments)
        } else {
            nuo_tool::InputContract::default()
        };

        // The Subagent / ToolStream events carry the same id as the up-front
        // `ToolCall` event because ADR-0166 made them one value: `ToolCall.id`.
        // Workspace effect journal (ADR-0125): capture before the mutation.
        //
        // This bracket is deliberately *inside* the permission chain's success
        // path and *outside* the tool invocation: an uncaptured mutation must
        // never run, and a mutation that runs must always be completed. Both
        // halves are skipped wholesale when no journal is installed.
        let journal = self.workspace_journal();
        let pending_write = match journal.as_ref() {
            Some(journal) => {
                let thread_id = self.hook_session_id();
                let round_id = self.round_count().to_string();
                let turn_id = self.current_turn().to_string();
                // Dense seq per call: the journal's ordering unit is the
                // observation, and a batch of parallel calls must not collide.
                let seq = crate::runtime::workspace_journal::next_seq(&round_id, &turn_id, call_id);
                let coordinates = crate::runtime::CallCoordinates {
                    thread_id: &thread_id,
                    round_id: &round_id,
                    turn_id: &turn_id,
                    call_id,
                    seq,
                };
                let journal_arguments = serde_json::to_string(&arguments).unwrap_or_default();
                match crate::runtime::journal_begin(
                    journal.as_ref(),
                    self.workspace_root().as_deref(),
                    coordinates,
                    tool.as_ref(),
                    &journal_arguments,
                )
                .await
                {
                    Ok(pending) => Some((journal, pending)),
                    Err(error) => {
                        // Veto: an uncaptured mutation would be silently
                        // irreversible, which is the failure this exists to
                        // prevent.
                        return ToolOutput::Error {
                            message: format!(
                                "Refused to run `{}`: its effects could not be \
                                 recorded, so the change would not be reversible. {error}",
                                call.name
                            ),
                            detail: Some(
                                "The workspace journal is the only record of what a tool \
                                 changed. Without it /undo would claim more than it can do."
                                    .to_string(),
                            ),
                        };
                    }
                }
            }
            None => None,
        };

        let parent_call_id = call_id.to_string();
        let stream_call_id = call_id.to_string();
        let stream_tx = event_tx.clone();
        let mut on_stream = move |stream: ToolStream| {
            let _ = stream_tx.send(AgentEvent::ToolStream {
                id: stream_call_id.clone(),
                stream,
            });
        };
        // Per-invocation input supervisor: captures this call's event channel so
        // the command tool's examiner can park a detected input wait on the
        // operator. Built here (not at factory time) because it is bound to the
        // live event stream of this call.
        let input_supervisor = AgentInputSupervisor {
            agent: self,
            event_tx: event_tx.clone(),
        };
        let call_ctx = self
            .tool_context(call_id, &call_cancel)
            .with_stream_sink(Arc::new(event_stream_sink(
                event_tx.clone(),
                call_id.to_string(),
            )));
        let invocation = nuo_tool::ToolInvocation {
            call_id,
            arguments: &arguments,
            input,
            input_handler: Some(&input_supervisor),
        };
        let execution = tool.execute_streaming(
            &call_ctx,
            invocation,
            Box::new(|event| {
                let _ = event_tx.send(AgentEvent::Subagent {
                    parent_call_id: parent_call_id.clone(),
                    event,
                });
            }),
            &mut on_stream,
        );
        let output = match tool.timeout() {
            Some(budget) => match tokio::time::timeout(budget, execution).await {
                Ok(result) => result,
                Err(_) => {
                    // Make the dropped future's work actually stop:
                    // blocking-pool readers and protocol clients observe this
                    // token and abort/cancel their in-flight operation.
                    call_cancel.cancel();
                    Err(nuo_tool::ToolError::timeout(tool.name()))
                }
            },
            None => execution.await,
        }
        .unwrap_or_else(|err| ToolOutput::Error {
            message: err.to_string(),
            detail: None,
        });

        // Second half of the journal bracket: observe post-images and complete
        // the write-ahead rows. Runs on *both* success and failure because a tool
        // that errored halfway may still have written bytes — leaving the row
        // unconfirmed would make those bytes permanently un-undoable.
        if let Some((journal, pending)) = pending_write {
            crate::runtime::journal_finish(journal.as_ref(), pending).await;
        }

        // Finalize first: schema validation may itself turn a nominally
        // successful output into an error, and that error should still carry
        // the last observed progress position.
        let output = finalize_output(call, entry.as_ref(), output);
        attach_last_progress(output, call_ctx.last_progress())
    }

    /// Single-call wrapper that forwards channel events to a mutable callback.
    /// Used by text-fallback paths (one tool call at a time).
    ///
    /// Cancellation-aware: if `cancel` fires while the tool is in flight, a
    /// cooperatively-cancellable tool (a subagent) is given a bounded grace
    /// period to drain and return its terminal result — the interrupted
    /// result is carried in [`SingleToolOutcome`] so the caller can record the
    /// partial work before ending the round. A non-cancellable tool keeps the
    /// historical fast path: its in-flight call is paired with a terminal
    /// [`AgentEvent::ToolCancelled`] and the outcome reports no result.
    pub(crate) async fn execute_tool_evented<F>(
        &self,
        call: &ToolCall,
        cancel: &CancellationToken,
        on_event: &mut F,
    ) -> Result<SingleToolOutcome, HarnessError>
    where
        F: FnMut(AgentEvent) + Send,
    {
        let call_id = call.id.as_str();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let fut = self.execute_tool(call, &tx, cancel);
        tokio::pin!(fut);
        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    let cancellable = self.tools.tool_manager
                        .find(&call.name)
                        .is_some_and(|sourced| sourced.tool.supports_cooperative_cancel());
                    if !cancellable {
                        while let Ok(event) = rx.try_recv() {
                            on_event(event);
                        }
                        on_event(AgentEvent::ToolCancelled {
                            id: call_id.to_string(),
                            name: call.name.clone(),
                        });
                        return Ok(SingleToolOutcome {
                            result: None,
                            interrupted: true,
                        });
                    }
                    // Cooperative drain: signal the tool, then race its
                    // future against a bounded grace period. The subagent stops
                    // at its next safe boundary and returns its partial
                    // transcript as a terminal result.
                    if let Some(entry) = self.current_tool_snapshot().find(&call.name) {
                        entry.tool.request_cancel(call_id);
                    }
                    let grace = tokio::time::sleep(SUBAGENT_DRAIN_GRACE);
                    tokio::pin!(grace);
                    loop {
                        tokio::select! {
                            biased;
                            _ = &mut grace => {
                                while let Ok(event) = rx.try_recv() {
                                    on_event(event);
                                }
                                on_event(AgentEvent::ToolCancelled {
                                    id: call_id.to_string(),
                                    name: call.name.clone(),
                                });
                                return Ok(SingleToolOutcome {
                                    result: None,
                                    interrupted: true,
                                });
                            }
                            event = rx.recv() => {
                                if let Some(event) = event {
                                    on_event(event);
                                }
                            }
                            result = &mut fut => {
                                while let Ok(event) = rx.try_recv() {
                                    on_event(event);
                                }
                                return Ok(SingleToolOutcome {
                                    result: Some(result),
                                    interrupted: true,
                                });
                            }
                        }
                    }
                }
                event = rx.recv() => {
                    if let Some(event) = event {
                        on_event(event);
                    }
                }
                result = &mut fut => {
                    while let Ok(event) = rx.try_recv() {
                        on_event(event);
                    }
                    return Ok(SingleToolOutcome {
                        result: Some(result),
                        interrupted: false,
                    });
                }
            }
        }
    }

    /// Resolve `call`'s tool (resolved → dynamic fallback) and return its
    /// declared [`ToolAccesses`]. Used by the scheduler to arbitrate which
    /// calls of a batch may run concurrently. A tool that can't be resolved
    /// yields [`ToolAccesses::none`] (freely parallel) — it will report its
    /// own "not found" error inside `execute_tool`; there's no point
    /// serializing an error.
    pub(crate) fn accesses_for_call(&self, call: &ToolCall) -> nuo_tool::ToolAccesses {
        let snapshot = self.current_tool_snapshot();
        match snapshot.find(&call.name) {
            Some(entry) => {
                let value = serde_json::from_str::<serde_json::Value>(&call.arguments)
                    .unwrap_or(serde_json::Value::Null);
                entry.tool.accesses(&value)
            }
            None => nuo_tool::ToolAccesses::none(),
        }
    }
}

/// Per-invocation [`InputHandler`](nuo_tool::InputHandler): bridges the
/// command tool's runtime examiner back into the agent's human-input channel.
/// Constructed in [`Agent::execute_tool`] for the duration of one call, so it
/// captures that call's event channel and emits the TUI's input panel request
/// on the right stream.
struct AgentInputSupervisor<'a> {
    agent: &'a Agent,
    event_tx: mpsc::UnboundedSender<AgentEvent>,
}

#[async_trait::async_trait]
impl nuo_tool::InputHandler for AgentInputSupervisor<'_> {
    async fn resolve(&self, prompt: nuo_tool::InputPrompt) -> Option<String> {
        self.agent
            .collect_runtime_input(&prompt, &self.event_tx)
            .await
    }
}

#[cfg(test)]
mod path_boundary_tests {
    use super::{admit_model_path, resolve_cross_workspace_candidate};
    use std::path::Path;

    struct ScratchDir(tempfile::TempDir);

    impl std::ops::Deref for ScratchDir {
        type Target = Path;

        fn deref(&self) -> &Self::Target {
            self.0.path()
        }
    }

    impl AsRef<Path> for ScratchDir {
        fn as_ref(&self) -> &Path {
            self.0.path()
        }
    }

    /// A scratch root outside the platform temp directory. The production
    /// policy deliberately admits temp paths, so a tempdir fixture cannot
    /// exercise a lexical escape. Anchored under the workspace root's
    /// gitignored `/target/test-scratch` and cleaned up on drop.
    fn scratch(tag: &str) -> ScratchDir {
        let repo_target = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .expect("manifest has a workspace-root ancestor")
            .join("target/test-scratch/path-boundary");
        std::fs::create_dir_all(&repo_target).unwrap();
        let dir = tempfile::Builder::new()
            .prefix(&format!("{tag}-"))
            .tempdir_in(&repo_target)
            .unwrap();
        ScratchDir(dir)
    }

    #[test]
    fn relative_paths_inside_the_workspace_are_admitted() {
        let root = scratch("inside");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/lib.rs"), "fn main() {}").unwrap();
        assert!(admit_model_path(&root, &[], "src/lib.rs").is_ok());
        assert!(admit_model_path(&root, &[], "./src/../src/lib.rs").is_ok());
    }

    #[test]
    fn lexical_escapes_are_refused() {
        let root = scratch("lexical");
        assert!(admit_model_path(&root, &[], "../outside.txt").is_err());
        assert!(admit_model_path(&root, &[], "/etc/passwd").is_err());
    }

    #[test]
    fn additional_roots_are_admitted() {
        let root = scratch("primary");
        let extra = scratch("extra");
        std::fs::write(extra.join("notes.md"), "notes").unwrap();
        assert!(
            admit_model_path(
                &root,
                &[extra.to_path_buf()],
                &extra.join("notes.md").to_string_lossy()
            )
            .is_ok()
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlink_escapes_are_refused() {
        let root = scratch("symlink-root");
        let outside = scratch("symlink-outside");
        std::fs::write(outside.join("secret"), "secret").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("escape")).unwrap();
        assert!(admit_model_path(&root, &[], "escape/secret").is_err());
    }

    #[test]
    fn cross_workspace_candidate_detects_project_root_and_exact_dir() {
        let root = scratch("cw-primary");
        let external_repo = scratch("cw-external-repo");
        std::fs::create_dir_all(external_repo.join(".git")).unwrap();
        std::fs::create_dir_all(external_repo.join("src/nested")).unwrap();
        let file = external_repo.join("src/nested/lib.rs");
        std::fs::write(&file, "pub fn ok() {}").unwrap();

        let candidate =
            resolve_cross_workspace_candidate(&root, &file.to_string_lossy()).expect("candidate");
        assert_eq!(
            candidate.exact_dir,
            std::fs::canonicalize(external_repo.join("src/nested")).unwrap()
        );
        assert_eq!(
            candidate.project_root,
            Some(std::fs::canonicalize(&external_repo).unwrap())
        );

        // A file directly in the repo root has exact_dir == repo root and project_root == None.
        let top_file = external_repo.join("README.md");
        std::fs::write(&top_file, "hi").unwrap();
        let top_candidate =
            resolve_cross_workspace_candidate(&root, &top_file.to_string_lossy()).unwrap();
        assert_eq!(
            top_candidate.exact_dir,
            std::fs::canonicalize(&external_repo).unwrap()
        );
        assert_eq!(top_candidate.project_root, None);

        // Filesystem root `/` is never offered as a cross-workspace root.
        assert!(resolve_cross_workspace_candidate(&root, "/").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn cross_workspace_candidate_follows_symlink_escape() {
        let root = scratch("cw-sym-primary");
        let outside = scratch("cw-sym-outside");
        std::fs::write(outside.join("secret.txt"), "top secret").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();

        let candidate = resolve_cross_workspace_candidate(&root, "link/secret.txt").unwrap();
        assert_eq!(
            candidate.exact_dir,
            std::fs::canonicalize(&outside).unwrap()
        );
    }
}
