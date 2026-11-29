use super::*;

impl Agent {
    /// Execute any tool calls carried by `response`, emitting events and
    /// appending tool results to `messages`. The single dispatch point of the
    /// streaming ReAct loop, so the dispatch contract — repeated-call guard,
    /// up-front `ToolCall` events, concurrent execution with FIFO-ordered
    /// results, and pursuit/mode updates — lives in exactly one place.
    ///
    /// `text_streamed` is true when the response text was already streamed to
    /// the UI, so a recognised text-fallback tool call retracts it with an
    /// `AssistantDiscard`. Returns `true` when a tool-carrying ReAct turn ran
    /// (the caller should loop again), `false` when the round is complete.
    ///
    /// `cancel` makes tool execution cooperative: if the turn is interrupted
    /// mid-flight, cooperatively-cancellable calls (subagents) are drained and
    /// their partial results recorded into `messages` before this returns
    /// `Err(HarnessError::Interrupted)` — so interrupted subagent work survives
    /// into the persisted transcript. Every other already-announced
    /// [`AgentEvent::ToolCall`] is paired with a terminal
    /// [`AgentEvent::ToolCancelled`] before this returns.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn dispatch_tool_calls<F>(
        self: &Arc<Self>,
        response: &Message,
        messages: &mut Vec<Message>,
        state: &mut RoundState,
        text_streamed: bool,
        cancel: &CancellationToken,
        on_event: &mut F,
        early_results: &std::collections::HashMap<String, (ToolOutput, u64)>,
    ) -> Result<bool, HarnessError>
    where
        F: FnMut(AgentEvent) + Send,
    {
        // Native tool calls (OpenAI-style function calling). An empty list is
        // treated as "no tool calls" so we fall through to the text fallback.
        if let Some(tool_calls) = response
            .tool_calls
            .as_ref()
            .filter(|calls| !calls.is_empty())
        {
            // The four-stage pipeline (see `dispatch_pipeline`):
            //   1. preflight — turn classification, checkpoint-replay scan,
            //      doom-guard check, up-front ToolCall events, short-circuits;
            //   2. prepare — the per-call gate sequence, evaluated in-task
            //      inside `execute_tool` (never serialised across the batch);
            //   3. schedule — concurrent execution through the ToolScheduler;
            //   4. finalize — input-ordered recording, post-tool hooks, nudge.
            let prepared = self
                .dispatch_preflight(tool_calls, messages, state, on_event, early_results)
                .await;
            let outcome = if prepared.exec_indices.is_empty() {
                None
            } else {
                let exec_calls: Vec<ToolCall> = prepared
                    .exec_indices
                    .iter()
                    .map(|&i| tool_calls[i].clone())
                    .collect();
                Some(
                    self.schedule_tool_calls(&exec_calls, cancel, on_event)
                        .await?,
                )
            };
            return self
                .dispatch_finalize(tool_calls, prepared, outcome, messages, state, on_event)
                .await;
        }

        // Text-based fallback: any provider may emit a JSON tool call as text.
        if let Some(call) = crate::tool_call::parse_text_tool_call(&response.content) {
            if text_streamed {
                on_event(AgentEvent::AssistantDiscard);
            }
            tracing::debug!(tool = %call.name, "tool call (text fallback)");
            crate::tool_call::attach_fallback_tool_call(messages, &call);
            // Classify + feed this turn to the guard, mirroring the native
            // path. The text-fallback emits one call per turn, so a read-only
            // turn is exactly "this single call is read-tier". Without this the
            // guard would never see text-fallback turns and a model on such a
            // provider could loop with zero coverage.
            let all_read = self.tool_target_is_unspecified(&call.name, &call.arguments);
            if all_read {
                state.consecutive_readonly_turns =
                    state.consecutive_readonly_turns.saturating_add(1);
            } else {
                state.consecutive_readonly_turns = 0;
            }
            let checkpoint_replay = state.is_checkpoint_replay(&call);
            if checkpoint_replay {
                on_event(AgentEvent::Notice(
                    AgentNotice::new(
                        NoticeKind::CheckpointReplay,
                        NoticeSeverity::Warning,
                        "Completed tool call not repeated",
                        NoticeSource::Harness,
                    )
                    .with_body(
                        "The retried model request repeated a tool call that already completed. \
                         The checkpointed result remains authoritative; the tool was not run again.",
                    )
                ));
            }
            // Pre-dispatch trajectory check, mirroring the native path: catch a repeat
            // *before* the text-fallback tool runs.
            let trajectory_action = if checkpoint_replay {
                nuo_security::enforcement::guard::GuardAction::Continue
            } else {
                state
                    .guards
                    .check_trajectory_ahead(&[(call.name.as_str(), call.arguments.as_str())])
            };
            let trajectory_message: Option<String> = match &trajectory_action {
                nuo_security::enforcement::guard::GuardAction::Block { message, .. } => {
                    tracing::warn!(
                        tool = %call.name,
                        args = %call.arguments,
                        "text-fallback call blocked by trajectory guard before execution"
                    );
                    Some(message.clone())
                }
                _ => None,
            };
            // ADR-0166: the fallback call carries its own minted id; every
            // event and the persisted result read that one value.
            on_event(AgentEvent::ToolCall {
                id: call.id.clone(),
                name: call.name.clone(),
                arguments: call.arguments.clone(),
            });
            // Signature-level loop guard: short-circuit a blocked call before it
            // executes (ADR-0036). Same contract as the native path — the model
            // gets an explanatory error instead of the content. Covers any tool
            // masked by either the read-loop guard or the doom guard above.
            let guard_blocked = state.guards.is_blocked(&call.name, &call.arguments);
            let result = if checkpoint_replay {
                tracing::warn!(
                    tool = %call.name,
                    args = %call.arguments,
                    "provider retry repeated a completed text-fallback tool call"
                );
                let output = ToolOutput::Text(format!(
                    "[retry checkpoint] This exact {} call already completed before the \
                     provider retry. Its result is present earlier in the conversation and \
                     remains authoritative. The tool was not executed again.",
                    call.name,
                ));
                on_event(AgentEvent::ToolResult {
                    id: call.id.clone(),
                    name: call.name.clone(),
                    output: output.to_text(),
                    structured: output.clone(),
                    duration_ms: 0,
                });
                output
            } else if guard_blocked {
                tracing::warn!(
                    tool = %call.name,
                    args = %call.arguments,
                    "text-fallback call blocked by turn-loop guard signature mask"
                );
                on_event(AgentEvent::Notice(
                    AgentNotice::new(
                        NoticeKind::NudgeInjected,
                        NoticeSeverity::Warning,
                        "Blocked repeating tool call",
                        NoticeSource::TurnGuard,
                    )
                    .with_body(format!(
                        "A tool call ({}) was blocked by the loop guard — it is a repeat \
                         of a call already issued this round. Use the result already in \
                         context, or try a different call.",
                        call.name,
                    )),
                ));
                let output = ToolOutput::Text(format!(
                    "[loop guard] This call ({}) is blocked for the rest of the turn \
                     because it was a repeat of one already issued this round. Re-running it \
                     cannot help: the result is already in context above. Act on it now \
                     (use what you already have, try a *different* command/file/query), or, \
                     if you cannot proceed, say so explicitly or call `abort`.",
                    call.name,
                ));
                on_event(AgentEvent::ToolResult {
                    id: call.id.clone(),
                    name: call.name.clone(),
                    output: output.to_text(),
                    structured: output.clone(),
                    duration_ms: 0,
                });
                output
            } else {
                let outcome = self.execute_tool_evented(&call, cancel, on_event).await?;
                if outcome.interrupted {
                    // Record a drained result (an interrupted subagent's partial
                    // transcript) before ending the round as interrupted.
                    if let Some(result) = outcome.result {
                        let duration_ms = std::time::Instant::now().elapsed().as_millis() as u64;
                        self.record_tool_result(
                            ToolResultRecord {
                                call: &call,
                                result: &result,
                                duration_ms,
                                checkpoint_replay,
                                emit_event: true,
                            },
                            messages,
                            state,
                            on_event,
                        );
                    }
                    return Err(HarnessError::Interrupted);
                }
                match outcome.result {
                    Some(result) => result,
                    // Defensive: a non-interrupted outcome must carry a
                    // result — the executor guarantees it. Surface an
                    // internal error rather than panicking the harness.
                    None => {
                        return Err(HarnessError::Other(
                            "internal error: non-interrupted tool outcome lost its result"
                                .to_string(),
                        ));
                    }
                }
            };
            if !checkpoint_replay && !guard_blocked {
                state.remember_completed_tool(&call);
            }
            let duration_ms = std::time::Instant::now().elapsed().as_millis() as u64;
            self.record_tool_result(
                ToolResultRecord {
                    call: &call,
                    result: &result,
                    duration_ms,
                    checkpoint_replay,
                    emit_event: true,
                },
                messages,
                state,
                on_event,
            );
            if !checkpoint_replay {
                self.run_post_tool_hooks(&call, &result, duration_ms, messages)
                    .await;
            }
            if let Some(message) = trajectory_message {
                messages.push(crate::runtime::message::hidden_user(
                    InjectionKind::LoopReviewNudge,
                    message,
                ));
            }
            return Ok(true);
        }

        Ok(false)
    }

    /// Account for, surface, and persist a single tool result.
    pub(crate) fn record_tool_result<F>(
        &self,
        record: ToolResultRecord<'_>,
        messages: &mut Vec<Message>,
        state: &mut RoundState,
        on_event: &mut F,
    ) where
        F: FnMut(AgentEvent) + Send,
    {
        let ToolResultRecord {
            call,
            result,
            duration_ms,
            checkpoint_replay,
            emit_event,
        } = record;
        // ADR-0166: the call id is the call's identity — events, the journal,
        // and the persisted `tool_call_id` all read the same value.
        let call_id = call.id.as_str();
        // Sink 1 of 2 (RFC-0007 §8.5). Both the transcript row and the spool
        // file are rendered from the value produced below, so scrubbing the value
        // covers both; scrubbing after formatting would need a second site that
        // would drift.
        //
        // `[INV-SEC-30]`: the sweep is exhaustive over `ToolOutput`, so a new
        // variant cannot ship unscrubbed.
        let scrubbed = nuo_security::enforcement::flow::sanitize::output(result);
        let result = scrubbed.as_ref().unwrap_or(result);
        let text = result.to_text();
        // Cost attribution: a subagent's true token consumption can be 100x
        // the byte-estimate of its final summary, so accumulate the real
        // `TokenUsage` it reported. For every other tool the byte-estimate
        // remains the only signal we have.
        if checkpoint_replay {
            // The short checkpoint reference is new model-visible context,
            // but the original tool (especially a subagent) did no new work, so
            // do not attribute its nested usage a second time.
            state.token_usage.total_tokens += pressure::estimate_string_tokens(&text);
        } else if let Some((_sub_messages, sub_usage)) = result.subagent_payload() {
            state.token_usage.total_tokens += sub_usage.total_tokens;
            state.token_usage.prompt_tokens += sub_usage.prompt_tokens;
            state.token_usage.completion_tokens += sub_usage.completion_tokens;
            // The subagent's output tokens are in the numerator above; fold its
            // own generation time into the denominator too, so the round's
            // throughput stays scoped-consistent (no inflated tok/s for
            // delegating rounds). Tool execution inside the subagent is already
            // excluded from this figure.
            state.generation_ms = state
                .generation_ms
                .saturating_add(result.subagent_generation_ms());
            // Still count the summary bytes that the parent model will
            // actually re-read on the next turn.
            state.token_usage.total_tokens += pressure::estimate_string_tokens(&text);
        } else {
            state.token_usage.total_tokens += pressure::estimate_string_tokens(&text);
        }
        tracing::info!(
            tool = %call.name,
            duration_ms,
            bytes = text.len(),
            checkpoint_replay,
            "tool result"
        );
        if !checkpoint_replay {
            self.emit_todos_change(call, on_event);
        }
        if emit_event {
            on_event(AgentEvent::ToolResult {
                id: call_id.to_string(),
                name: call.name.clone(),
                output: text.clone(),
                structured: result.clone(),
                duration_ms,
            });
        }
        // For subagent results, attach the nested transcript as `children` on
        // the persisted Tool-role message so resume can rebuild the subagent
        // view without a live event stream. The nested `Message`s already
        // self-contain their own tool_calls / tool_call_id / children, so
        // arbitrarily deep subagent trees round-trip through session.json.
        // Sidecar `subagent_meta` captures what the live event stream knew but
        // the bare transcript cannot reconstruct on resume: duration, the
        // task description, the toolset size, and explicit failed /
        // interrupted flags. The subagent result text is built by
        // `subagent_result_text`, which appends a deterministic
        // role-reanchoring note at this single choke point (see its doc for
        // the "role bleed" rationale). For non-subagent results the plain header
        // is used unchanged.
        let tool_message = match result.subagent_payload() {
            Some((sub_messages, _)) => {
                let meta = crate::message::SubagentMeta {
                    duration_ms: Some(duration_ms),
                    failed: result.is_error(),
                    interrupted: result.subagent_interrupted(),
                    ..Default::default()
                };
                Message::tool_result(
                    call,
                    subagent_result_text(
                        &call.name,
                        &text,
                        result.is_error(),
                        result.subagent_interrupted(),
                    ),
                )
                .with_children(sub_messages.to_vec())
                .with_subagent_meta(meta)
            }
            None => format_tool_result_message(call, result, &text),
        };
        messages.push(tool_message);

        // Image peel-out (mirrors opencode's OpenAI-Chat lowering). The tool
        // message only carries text (OpenAI Chat Completions requires tool
        // content to be a string), so the actual image is injected as a
        // follow-up user-role message with the image attached — the same
        // channel paste-up uses. The provider serialises it to `image_url`
        // (OpenAI-compat) / `inline_data` (Google), letting the model see the
        // pixels. A short textual link ties the two messages together.
        match result {
            ToolOutput::Image { mime, data } => {
                messages.push(crate::runtime::message::tool_image(
                    &call.name,
                    mime.clone(),
                    data.clone(),
                ));
            }
            ToolOutput::Media { parts, .. } => {
                for part in parts {
                    if let nuo_tool::tool_output::MediaPart::Image { mime, data } = part {
                        messages.push(crate::runtime::message::tool_image(
                            &call.name,
                            mime.clone(),
                            data.clone(),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
}

/// Ceiling for unbounded generic tool text (`Text` / `Matches` from external
/// or unbounded tools that lack tight internal byte pagination).
///
/// Structured variants (`Code`, `Listing`, `Patch`, `WebSearch`, `WebArticle`,
/// `Subagent`) and self-bounded built-in tools (`read`, `code_query`,
/// `find_files`, plus `search_text` line/byte caps) apply their own budgets
/// internally and bypass this fallback.
const GENERIC_TOOL_MAX_OUTPUT_CHARS: usize = 64 * 1024;

/// Errors are model-facing observations too. A verbose MCP error or a
/// deserializer echoing a large argument blob must not be exempt from the
/// context budget just because it took the failure path.
const GENERIC_TOOL_MAX_ERROR_CHARS: usize = 8 * 1024;

/// Target character window kept when tail-folding an oversized generic output.
const GENERIC_TOOL_FOLD_PREVIEW_CHARS: usize = 16 * 1024;

/// Spool files are written once per oversized tool result. The name is
/// content-addressed only as a prefix; a random-looking process/sequence suffix
/// avoids two sessions overwriting (or symlink-attacking) each other's file.
fn write_spool_file(bytes: &[u8]) -> std::path::PathBuf {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQUENCE: AtomicU64 = AtomicU64::new(0);

    let short_hash = nuo_tool::vfs_short_hash(bytes);
    let spool_dir = nuo_tool::spool_root_dir();
    let _ = std::fs::create_dir_all(&spool_dir);
    secure_spool_dir(&spool_dir);
    let spool_file = spool_dir.join(format!(
        "{short_hash}-{}-{}.log",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(&spool_file) {
        Ok(mut file) => {
            if file.write_all(bytes).is_err() {
                let _ = std::fs::remove_file(&spool_file);
            }
        }
        Err(_) => {
            // A name collision is not fatal for the model: the folded preview is
            // still returned, just without a full-output path.
        }
    }
    if SEQUENCE.load(Ordering::Relaxed).is_multiple_of(16) {
        sweep_spool(&spool_dir);
    }
    spool_file
}

#[cfg(unix)]
fn secure_spool_dir(dir: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
fn secure_spool_dir(_dir: &std::path::Path) {}

/// Keep the process-private spool from becoming an unbounded RAM disk.
///
/// The directory lives on `/dev/shm` where available, so leaving every
/// oversized result forever is a memory leak with a filesystem API. Entries
/// older than seven days, and the oldest entries above a 512 MiB total, are
/// removed. Runs opportunistically while writing a new spool file.
fn sweep_spool(dir: &std::path::Path) {
    use std::time::{Duration, SystemTime};

    const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
    const MAX_BYTES: u64 = 512 * 1024 * 1024;

    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    let mut files: Vec<(std::path::PathBuf, u64, SystemTime)> = Vec::new();
    let mut total = 0u64;
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        total = total.saturating_add(metadata.len());
        files.push((
            entry.path(),
            metadata.len(),
            metadata.modified().unwrap_or(now),
        ));
    }
    files.sort_by_key(|(_, _, modified)| *modified);
    for (path, len, modified) in files {
        let expired = now.duration_since(modified).unwrap_or_default() > MAX_AGE;
        if (expired || total > MAX_BYTES) && std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

fn spool_and_fold_generic_output(call: &ToolCall, text: &str) -> Message {
    let spool_file = write_spool_file(text.as_bytes());

    let head_len = GENERIC_TOOL_FOLD_PREVIEW_CHARS / 4;
    let tail_len = (GENERIC_TOOL_FOLD_PREVIEW_CHARS * 3) / 4;
    let head_part: String = text.chars().take(head_len).collect();
    let tail_part: String = text
        .chars()
        .rev()
        .take(tail_len)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let middle_chars = text.chars().count().saturating_sub(head_len + tail_len);
    let middle_kb = (middle_chars as f64) / 1024.0;
    let middle_lines = text
        .lines()
        .count()
        .saturating_sub(head_part.lines().count() + tail_part.lines().count());

    let middle_text: String = text.chars().skip(head_len).take(middle_chars).collect();
    let salient = nuo_tool::extract_salient_signatures(&middle_text, 3);
    let salient_section = if !salient.is_empty() {
        let mut s = format!(". {} salient signature(s) detected:\n", salient.len());
        for (rel_line, sig) in salient {
            s.push_str(&format!(">> [line +{rel_line}]: {sig}\n"));
        }
        s
    } else {
        String::new()
    };

    let banner = if middle_lines > 1 {
        if salient_section.is_empty() {
            format!(
                "--- [Middle {middle_lines} lines ({middle_kb:.1} KB) omitted to protect context budget] ---"
            )
        } else {
            format!(
                "--- [Middle {middle_lines} lines ({middle_kb:.1} KB) omitted to protect context budget{salient_section}---]"
            )
        }
    } else {
        format!(
            "--- [Middle {middle_chars} characters ({middle_kb:.1} KB) omitted to protect context budget] ---"
        )
    };

    let spool_path_str = spool_file.display().to_string();
    let stub_content = nuo_tool::tool_result_header::render_with_note(
        &call.name,
        &format!("{head_part}\n\n{banner}\n\n{tail_part}"),
        &format!("- Spool File: \"{spool_path_str}\""),
    );
    Message::tool_result(call, stub_content)
}

pub(crate) fn format_tool_result_message(
    call: &ToolCall,
    result: &ToolOutput,
    text: &str,
) -> Message {
    match result {
        ToolOutput::Shell {
            truncated: true,
            stdout,
            stderr,
            exit,
            ..
        } => {
            // Store raw un-truncated shell output in the ephemeral session spool
            // while passing the bounded tail-heavy log preview to the model.
            let raw_full = nuo_tool::tool_output::shell_inner_text(stdout, stderr, *exit);
            let spool_file = write_spool_file(raw_full.as_bytes());
            let spool_path_str = spool_file.display().to_string();
            let message_content = nuo_tool::tool_result_header::render_with_note(
                &call.name,
                text,
                &format!("- Spool File: \"{spool_path_str}\""),
            );
            Message::tool_result(call, message_content)
        }
        // Structured and self-budgeted tools (read pagination, directory listings,
        // patches, web search/reader, subagent transcripts, errors, images, shell
        // runs already within budget) must NEVER be sliced at SHELL_MAX_OUTPUT_CHARS.
        ToolOutput::Shell {
            truncated: false, ..
        }
        | ToolOutput::Code { .. }
        | ToolOutput::Listing { .. }
        | ToolOutput::Patch { .. }
        | ToolOutput::WebSearch { .. }
        | ToolOutput::WebArticle { .. }
        | ToolOutput::Subagent { .. }
        | ToolOutput::Image { .. } => {
            Message::tool_result(call, nuo_tool::tool_result_header::render(&call.name, text))
        }
        ToolOutput::Error { .. } | ToolOutput::PermissionDenied { .. } => {
            if text.len() <= GENERIC_TOOL_MAX_ERROR_CHARS {
                Message::tool_result(call, nuo_tool::tool_result_header::render(&call.name, text))
            } else {
                spool_and_fold_generic_output(call, text)
            }
        }
        ToolOutput::Text(_)
        | ToolOutput::Matches { .. }
        | ToolOutput::Structured { .. }
        | ToolOutput::Media { .. } => {
            let self_bounded_tool =
                matches!(call.name.as_str(), "read" | "code_query" | "find_files");
            if self_bounded_tool || text.len() <= GENERIC_TOOL_MAX_OUTPUT_CHARS {
                Message::tool_result(call, nuo_tool::tool_result_header::render(&call.name, text))
            } else {
                spool_and_fold_generic_output(call, text)
            }
        }
    }
}
