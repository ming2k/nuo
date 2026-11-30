//! Session, thread, and role commands.

use super::super::record::{
    record_ack, record_command, record_command_with_duration, record_error,
};
use super::super::session_ops::{
    fork_current_session, restore_session_runtime, start_fresh_session_with_role,
    supersede_for_session_switch, switch_role_in_place,
};
use crate::handlers::handlers_slash::SlashEnv;
use crate::runtime::thread_driver::send_harness_state_for_session;
use crate::transport::thread_view::{build_sessions_overview, short_session_id};
use nuo_persistence::thread::ThreadSession;
use nuo_protocol::{AgentResponse, CommandResult, LoopStatus};

pub(crate) async fn role(mut env: SlashEnv<'_>, name: &str, args: &str, parts: &[&str]) {
    let SlashEnv {
        resp_tx, session, ..
    } = env;
    // `/role [id] [--new]` (ADR-0254):
    // With no argument, list available built-in and global custom roles.
    // With an id, hot-swap the active role profile on the current thread in
    // place; pass `--new` / `-n` to start a fresh thread with that role.
    let target = parts.get(1).map(|s| s.trim()).filter(|s| !s.is_empty());
    match target {
        None => {
            let roles_config = nuo_persistence::roles::RolesConfig::load();
            let mut lines = Vec::new();

            let current = session
                .active_role()
                .await
                .or_else(|| session.role())
                .unwrap_or_else(|| "developer".to_string());
            let ws_str = session
                .workspace_root()
                .map(|r| format!(" ({})", r.display()))
                .unwrap_or_default();
            lines.push(format!("Active role: `{current}`{ws_str}\n"));

            lines.push("Available roles:".to_string());
            lines.push("  Built-in roles:".to_string());
            for preset in nuo_protocol::MainAgentRole::ALL {
                lines.push(format!(
                    "    • `{}` — {}",
                    preset.as_str(),
                    preset.description()
                ));
            }

            if !roles_config.is_empty() {
                lines.push(String::new());
                lines.push("  User roles (~/.config/nuo/roles.toml):".to_string());
                for (id, p) in &roles_config.roles {
                    let desc = p.description.as_deref().unwrap_or(p.name.as_str());
                    let mcp_info =
                        if !p.admit_mcp.is_empty() && p.admit_mcp != vec!["*".to_string()] {
                            format!(" [mcp: {}]", p.admit_mcp.join(", "))
                        } else {
                            String::new()
                        };
                    let tools_info = if !p.tools.is_empty() && p.tools != vec!["*".to_string()] {
                        format!(" [tools: {}]", p.tools.join(", "))
                    } else {
                        String::new()
                    };
                    lines.push(format!("    • `{id}`{tools_info}{mcp_info} — {desc}"));
                }
            }

            lines.push(String::new());
            lines.push(
                "Usage: `/role <id>` to switch roles in place on this thread, or `/role <id> --new` to start a fresh thread."
                    .to_string(),
            );

            record_command(
                session,
                resp_tx,
                name,
                args,
                CommandResult::Text(lines.join("\n")),
            )
            .await;
        }
        Some(role_id) => {
            let role_id_owned = match nuo_persistence::roles::canonical_role_id(role_id) {
                Ok(role) => role,
                Err(error) => {
                    record_error(session, resp_tx, name, args, error).await;
                    return;
                }
            };
            let role_id = role_id_owned.as_str();
            let force_new = parts.iter().any(|&p| p == "--new" || p == "-n");
            if force_new {
                let current_workspace = session.workspace();
                start_fresh_session_with_role(&mut env, role_id, current_workspace, name, args)
                    .await;
            } else {
                switch_role_in_place(&mut env, role_id, name, args).await;
            }
        }
    }
}

pub(crate) async fn search(
    env: SlashEnv<'_>,
    cmd: &str,
    name: &str,
    args: &str,
    _parts: &[&str],
    start_instant: std::time::Instant,
) {
    let SlashEnv {
        resp_tx, session, ..
    } = env;
    let query = cmd.strip_prefix("/search").unwrap_or("").trim();
    if query.is_empty() {
        record_command(
            session,
            resp_tx,
            name,
            args,
            CommandResult::Text("Usage: /search <query>".to_string()),
        )
        .await;
    } else {
        // Lexical ranking over the live transcript + command ledger.
        // The embedding-index machinery (persisted vectors from a
        // hash-based mock provider) was real cost with no semantics;
        // until a real embedding provider exists, `/search` is
        // deterministic lexical scoring over the in-memory transcript
        // — no index file, no rewrite per search.
        let messages = session.full_transcript().await;
        let commands = session.commands().await;
        let hits = crate::runtime::search_lexical::search(query, &messages, &commands, 5);
        let hits = hits
            .into_iter()
            .map(|hit| nuo_protocol::SearchHit {
                text: hit.text,
                score: hit.score,
            })
            .collect::<Vec<_>>();
        if hits.is_empty() {
            record_command(
                session,
                resp_tx,
                name,
                args,
                CommandResult::Text("No matching messages in this session.".to_string()),
            )
            .await;
        } else {
            record_command_with_duration(
                session,
                resp_tx,
                name,
                args,
                CommandResult::Search {
                    query: query.to_string(),
                    hits,
                },
                Some(start_instant.elapsed().as_millis() as u64),
            )
            .await;
        }
    }
}

/// `/threads` — list, or resume the thread whose id prefix matches.
///
/// `[INV-CMD-14]` (ADR-0286): this is the **only** threads spelling the
/// dispatcher admits. `/sessions`, `/session` and `/resume` were aliases of this
/// command, and the client routed `/sessions` locally while the other two came
/// over the wire — one action with two mechanisms, decided by which layer saw
/// the draft first. The alias family is gone; the argument slot is this
/// command's own.
pub(crate) async fn threads(env: SlashEnv<'_>, name: &str, args: &str, parts: &[&str]) {
    match parts.get(1).copied() {
        // `/threads <id>` — the same flow the picker's Enter key drives. The
        // retired "resume the most recent thread" guess is gone: without an id
        // this is a listing, never a switch.
        Some(id) => open_thread(env, name, args, id).await,
        // Bare `/threads`: open the picker.
        None => {
            let overview_fut = build_sessions_overview(env.session);
            let record_fut = record_command(
                env.session,
                env.resp_tx,
                name,
                args,
                CommandResult::Text(String::new()),
            );
            let (overview, ()) = tokio::join!(overview_fut, record_fut);
            let _ = env.resp_tx.send(AgentResponse::ThreadsOverview(overview));
            let _ = env.resp_tx.send(AgentResponse::OpenThreadsPanel);
        }
    }
}

/// Switch the hosted session to the thread `target` names (an id or an id
/// prefix), publishing the whole replaced document so a resume looks like a
/// resume in every client.
async fn open_thread(mut env: SlashEnv<'_>, name: &str, args: &str, target: &str) {
    let SlashEnv {
        agent,
        resp_tx,
        session,
        lifecycle,
        provider_for_task,
        ref mut provider_usage,
        ..
    } = env;
    let Some(id) = resolve_thread_target(session, target).await else {
        record_error(
            session,
            resp_tx,
            name,
            args,
            format!("No thread matches `{target}`."),
        )
        .await;
        return;
    };
    let current_id = session.id().await;
    if current_id == id {
        let status = if lifecycle.is_running().await {
            LoopStatus::Running
        } else {
            LoopStatus::Idle
        };
        send_harness_state_for_session(resp_tx, &current_id, agent, session, status).await;
        return;
    }
    supersede_for_session_switch(lifecycle, agent, resp_tx).await;
    match session.open(&id).await {
        Ok(()) => {
            // Full restore of the session-scoped runtime the bootstrap skipped
            // in Picker mode: todos, disabled tools, round counter, and
            // ThreadStart hooks. Opening a prior session is a resume.
            restore_session_runtime(
                session,
                agent,
                resp_tx,
                nuo_protocol::HookStartSource::Resume,
            )
            .await;
            let transcript = crate::transport::serve::sync_buffer::project_transcript_for_wire(
                session.full_transcript().await,
            );
            let _ = resp_tx.send(AgentResponse::ConversationReplaced {
                // `[INV-TAB-13]`: the id being left addresses the tab.
                previous_id: current_id.clone(),
                thread_id: session.id().await,
                messages: transcript,
                commands: session.commands().await,
                round_interrupts: session.round_interrupts().await,
            });
            // The live provider tracks the opened session's own provider pin
            // (or the global default).
            crate::handlers::handlers_provider::reapply_session_selection(
                env.config,
                agent,
                provider_for_task,
                session,
                resp_tx,
                provider_usage,
            )
            .await;
            record_command(
                session,
                resp_tx,
                name,
                args,
                CommandResult::Text(format!(
                    "Opened thread {}.",
                    short_session_id(&session.id().await)
                )),
            )
            .await;
            send_harness_state_for_session(
                resp_tx,
                &session.id().await,
                agent,
                session,
                LoopStatus::Idle,
            )
            .await;
        }
        Err(error) => {
            record_error(session, resp_tx, name, args, error).await;
        }
    }
}

/// Resolve a thread id or unambiguous id prefix to a stored thread id.
///
/// An exact id always wins. A prefix that matches more than one thread is
/// ambiguous and resolves to nothing: silently picking the first match would
/// resume a thread the operator cannot see, which is the same class of defect as
/// dropping the argument entirely.
pub(crate) async fn resolve_thread_target(session: &ThreadSession, target: &str) -> Option<String> {
    let ids = build_sessions_overview(session)
        .await
        .into_iter()
        .map(|row| row.id);
    resolve_target_from_ids(ids, target)
}

/// Match `target` against a set of thread ids: exact first, then an unambiguous prefix.
///
/// An exact id wins outright — it is the only reading that cannot be a coincidence, even when
/// it happens to be a prefix of a *different* thread's id. A prefix matching more than one
/// thread resolves to nothing: silently picking the first would resume a thread the operator
/// cannot see, which is the same class of defect as dropping the argument.
pub(crate) fn resolve_target_from_ids(
    ids: impl Iterator<Item = String>,
    target: &str,
) -> Option<String> {
    let ids: Vec<String> = ids.collect();
    if let Some(exact) = ids.iter().find(|id| id.as_str() == target) {
        return Some(exact.clone());
    }
    let mut prefixes = ids.into_iter().filter(|id| id.starts_with(target));
    let first = prefixes.next()?;
    if prefixes.next().is_some() {
        return None;
    }
    Some(first)
}

pub(crate) async fn fork(env: SlashEnv<'_>, name: &str, args: &str, _parts: &[&str]) {
    let SlashEnv {
        resp_tx, session, ..
    } = env;
    fork_current_session(session, resp_tx, name, args).await;
}

pub(crate) async fn tree(env: SlashEnv<'_>, name: &str, args: &str, _parts: &[&str]) {
    let SlashEnv {
        resp_tx, session, ..
    } = env;
    let tree = session.tree().await;
    let _ = resp_tx.send(AgentResponse::ThreadTreeSnapshot {
        thread_id: session.id().await,
        tree: tree.clone(),
    });
    let _ = resp_tx.send(AgentResponse::OpenTreePanel);
    record_ack(
        session,
        resp_tx,
        name,
        args,
        format!(
            "Session DAG Tree has {} nodes and {} branch leaves.",
            tree.entries.len(),
            tree.leaves().len()
        ),
    )
    .await;
}
