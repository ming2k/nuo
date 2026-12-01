//! Process bootstrap for the runtime: tracing init, the session-start
//! vocabulary the harness assembles from, and the slash-command table that
//! distinguishes built-in commands from user-defined ones.
//!
//! The *command-line parser* no longer lives here: parsing is a
//! frontend concern and moved to the `nuo` binary's `cli`, which also owns help
//! text and shell completions. What remains is what the session runtime
//! itself needs to start a session and interpret slash commands.
use tracing_appender::non_blocking::WorkerGuard;

use crate::runtime::log_rotate::RetainedRollingFile;
use nuo_host::paths;

/// The CLI default control-plane port: fixed so browser clients
/// (which cannot read the discovery record) have a well-known endpoint; the
/// server falls back to an ephemeral port when it is taken.
pub const DEFAULT_SERVE_PORT: u16 = 9800;

/// The port a server binds when no `--port` was given, honouring
/// `NUO_PORT`: an isolated instance — `NUO_HOME` sandbox,
/// second user session, container — must not fight the host server over the
/// well-known port. Explicit `--port` still wins over the env var. An
/// unparsable value falls back to the well-known default (an env var is
/// ambient configuration; failing the server over a typo would be worse
/// than the collision it prevents).
pub fn env_default_port() -> u16 {
    std::env::var("NUO_PORT")
        .ok()
        .and_then(|raw| raw.trim().parse::<u16>().ok())
        .unwrap_or(DEFAULT_SERVE_PORT)
}

/// How a hosted session begins (the session-runtime half of what
/// used to be the CLI's `StartupMode`). Only the shapes the harness can
/// assemble exist here; one-shot CLI modes (`run`, `server`, `config`, …)
/// are frontend concerns and never reach a session assembly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadStart {
    /// A brand-new session.
    Fresh,
    /// A fresh session with the first prompt already queued.
    FreshWithPrompt(String),
    /// Resume a specific stored session.
    Resume(String),
    /// Open with the sessions picker over an empty carrier session.
    Picker,
}

/// Category of a slash command for grouping and visual badging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandCategory {
    Session,
    Model,
    Config,
    Tools,
    Agent,
    Automation,
    Project,
    System,
}

impl CommandCategory {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Session => "Session",
            Self::Model => "Model",
            Self::Config => "Config",
            Self::Tools => "Tools",
            Self::Agent => "Agent",
            Self::Automation => "Automation",
            Self::Project => "Project",
            Self::System => "System",
        }
    }
}

/// Rich metadata and specification for a built-in slash command.
///
/// Contains:
/// - `name`: The canonical slash-prefixed name (e.g. `"/schedule"`)
/// - `summary`: THE single prose introduction (<= 30-60 chars); used verbatim
///   in compact lists, the inspector panel, and `/help`
/// - `usage`: Syntax signatures and parameters
/// - `examples`: Concrete practical invocations with inline explanations
/// - `intent_keywords`: Synonyms and intent cues used to guess what command the user wants
/// - `category`: Logical grouping
/// - `effect`: Whether this command is an act (recorded) or a reading
///   (ephemeral) — the argument-less invocation's class (ADR-0140)
/// - `subcommands`: First-token verbs with their own introductions **and their
///   own effects**, because a verb mutates or reads independently of its parent
///   (`/jobs kill` is an act inside a reading command; `/trust status` is a
///   reading inside an act)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub name: &'static str,
    pub summary: &'static str,
    pub usage: &'static [&'static str],
    pub examples: &'static [(&'static str, &'static str)],
    pub intent_keywords: &'static [&'static str],
    pub category: CommandCategory,
    pub effect: nuo_tool::CommandEffect,
    pub verb_effect: nuo_tool::CommandEffect,
    pub subcommands: &'static [(&'static str, &'static str, nuo_tool::CommandEffect)],
}

/// Single source of truth for the built-in slash-command vocabulary.
///
/// Each entry generates a [`BuiltinCmd`] enum variant, a row in [`BuiltinCmd::ALL`]
/// and [`BuiltinCmd::SPECS`] (consumed by input completion, `/help`, inspector,
/// and the custom-command filter), and an arm of [`BuiltinCmd::from_slash`].
///
/// The dispatch `match` in `main.rs` is over `Option<BuiltinCmd>` and is kept
/// non-exhaustive (no `Some(_)` catch-all). Adding a variant here without a
/// matching handler arm is therefore a **compile error**, so completion,
/// `/help`, and dispatch can never drift — a command appears in all three or
/// the build breaks.
macro_rules! define_builtin_commands {
    ( $(
        $variant:ident = $name:literal : {
            summary: $summary:literal,
            usage: [ $( $usage:literal ),* $(,)? ],
            examples: [ $( ($ex_cmd:literal, $ex_desc:literal) ),* $(,)? ],
            intent_keywords: [ $( $kw:literal ),* $(,)? ],
            effect: { bare: $bare:ident, verb: $verb_effect:ident },
            category: $cat:ident,
            $( subcommands: [ $( ($sub_name:literal, $sub_summary:literal, $sub_effect:ident) ),* $(,)? ] ,)?
        }
    ),+ $(,)? ) => {
        /// The set of built-in slash commands. Generated from a single
        /// declarative list — see `define_builtin_commands`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum BuiltinCmd {
            $( $variant ),+
        }

        impl BuiltinCmd {
            /// Every built-in command as `(slash_name, summary)`, in
            /// declaration order.
            pub const ALL: &[(&'static str, &'static str)] = &[ $( ($name, $summary) ),+ ];

            /// Every built-in command specification with usage signatures,
            /// examples, intent keywords, declared effects, and subcommands.
            pub const SPECS: &'static [CommandSpec] = &[
                $(
                    CommandSpec {
                        name: $name,
                        summary: $summary,
                        usage: &[ $( $usage ),* ],
                        examples: &[ $( ($ex_cmd, $ex_desc) ),* ],
                        intent_keywords: &[ $( $kw ),* ],
                        category: CommandCategory::$cat,
                        effect: nuo_tool::CommandEffect::$bare,
                        verb_effect: nuo_tool::CommandEffect::$verb_effect,
                        subcommands: &subcommands![ $($($sub_name, $sub_summary, $sub_effect),*)? ],
                    }
                ),+
            ];

            /// Get the full specification for this command.
            pub fn spec(self) -> &'static CommandSpec {
                match self {
                    $( BuiltinCmd::$variant => Self::find_spec($name).expect("builtin spec exists"), )+
                }
            }

            /// Canonical slash command name (e.g. "/models").
            pub fn slash_name(self) -> &'static str {
                match self {
                    $( BuiltinCmd::$variant => $name, )+
                }
            }

            /// Find the command specification by its canonical slash name.
            pub fn find_spec(name: &str) -> Option<&'static CommandSpec> {
                Self::SPECS.iter().find(|s| s.name == name)
            }

            /// Parse a `/<name>` token into a variant, or `None` when it is
            /// not a built-in (i.e. a custom command).
            pub fn from_slash(input: &str) -> Option<Self> {
                $( if input == $name { return Some(BuiltinCmd::$variant); } )+
                Self::from_alias(input)
            }
        }
    };
}

/// Resolve the effect of a typed invocation.
///
/// This is **the only place a command's class is decided at runtime**, and it is
/// the analogue of `RoundEvent::class`: one function, adjacent to the vocabulary,
/// exhaustive over what the vocabulary can express.
///
/// - `parts[0]` is the command word *with* its leading slash; `parts[1]`, when
///   present, is the first argument token (the verb). Aliases resolve here,
///   because `from_slash` is the vocabulary's single owner (ADR-0119 §2b).
/// - A name outside the built-in vocabulary — an application-registered handler,
///   a project command prompt, the retired `/btw` steering — is
///   [`nuo_tool::CommandEffect::Mutation`]. Extension code may have mutated anything, and a
///   missing record is unrecoverable while a spurious one is only noisy.
///
/// `/role` is why `effect: { bare, verb }` has no default: the bare invocation
/// lists roles (a reading), while a role id switches identity and capability
/// in place (an act; pass `--new` to start a fresh thread) — and user role ids
/// are dynamic, so no verb table can enumerate them (ADR-0254).
pub fn effect_for(parts: &[&str]) -> nuo_tool::CommandEffect {
    match parts.first().and_then(|name| BuiltinCmd::from_slash(name)) {
        Some(cmd) => cmd.effect_for(parts.get(1).copied()),
        None => nuo_tool::CommandEffect::Mutation,
    }
}

impl BuiltinCmd {
    /// This command's declared effect for the argument-less invocation.
    pub fn effect(self) -> nuo_tool::CommandEffect {
        self.spec().effect
    }

    /// This command's effect given the first argument token, if any.
    ///
    /// A declared verb uses its own declaration; an undeclared argument falls
    /// back to the command's own `effect`, which states what the handler's `_`
    /// arm does (`/jobs whatever` lists jobs, so `/jobs`'s `verb` is `Reading`
    /// even though `kill` mutates).
    pub fn effect_for(self, sub: Option<&str>) -> nuo_tool::CommandEffect {
        let spec = self.spec();
        match sub {
            Some(sub) => spec
                .subcommands
                .iter()
                .find(|(name, _, _)| *name == sub)
                .map_or(spec.verb_effect, |(_, _, effect)| *effect),
            None => spec.effect,
        }
    }
}

/// Helper behind `define_builtin_commands!`: an omitted `subcommands: […]`
/// entry becomes an empty slice instead of a macro syntax error.
macro_rules! subcommands {
    () => { &[] as &[(&'static str, &'static str, nuo_tool::CommandEffect)] };
    ( $($name:literal, $summary:literal, $effect:ident),* $(,)? ) => {
        &( [ $( ($name, $summary, nuo_tool::CommandEffect::$effect) ),* ] )
            as &[(&'static str, &'static str, nuo_tool::CommandEffect)]
    };
}

define_builtin_commands! {
    Models = "/models" : {
        summary: "Switch the active model (context preserved)",
        usage: ["/models"],
        examples: [("/models", "Open model selector modal")],
        intent_keywords: ["model", "llm", "switch", "provider", "gpt", "claude", "gemini", "deepseek", "change-model"],
        effect: { bare: Mutation, verb: Mutation },
        category: Model,
    },
    Connections = "/connections" : {
        summary: "Manage LLM provider connections",
        usage: ["/connections"],
        examples: [("/connections", "Open provider connection manager")],
        intent_keywords: ["connection", "provider", "api-key", "auth", "endpoint", "credentials", "token", "login"],
        effect: { bare: Mutation, verb: Mutation },
        category: Model,
    },
    Tools = "/tools" : {
        summary: "Manage session tools (enable/disable)",
        usage: ["/tools"],
        examples: [("/tools", "Open tool management overlay")],
        intent_keywords: ["tools", "tool", "function", "bash", "toggle", "disable", "enable", "mcp-tools"],
        effect: { bare: Mutation, verb: Mutation },
        category: Tools,
    },
    Mcp = "/mcp" : {
        summary: "Manage MCP servers (status, reconnect)",
        usage: ["/mcp"],
        examples: [("/mcp", "Inspect and manage MCP servers")],
        intent_keywords: ["mcp", "server", "protocol", "context", "reconnect", "mcp-server"],
        effect: { bare: Mutation, verb: Mutation },
        category: Tools,
    },
    Compact = "/compact" : {
        summary: "Compact older rounds into durable context memory",
        usage: ["/compact"],
        examples: [("/compact", "Trigger immediate thread compaction")],
        intent_keywords: ["compact", "compress", "summarize", "prune", "truncate", "shrink", "clean-context", "context"],
        effect: { bare: Mutation, verb: Mutation },
        category: Session,
    },
    Language = "/language" : {
        summary: "Declare the language the agent answers in",
        usage: ["/language", "/language <tag>", "/language off"],
        examples: [
            ("/language zh-CN", "Answer in Simplified Chinese for the rest of the session"),
            ("/language", "Show the declared language"),
            ("/language off", "Stop declaring one; the model follows its own judgement"),
        ],
        intent_keywords: ["language", "locale", "lingua", "chinese", "english", "japanese", "中文", "回答语言", "语言"],
        effect: { bare: Reading, verb: Mutation },
        category: Session,
    },
    New = "/new" : {
        summary: "Start a new session, keeping history",
        usage: ["/new"],
        examples: [("/new", "Start a fresh session")],
        intent_keywords: ["clear", "reset", "clean", "restart", "fresh", "cls", "wipe", "blank", "new-session"],
        // Mints a thread: a durable topology change that can never be a row in the thread
        // it creates (ADR-0252 §2).
        effect: { bare: SessionControl, verb: SessionControl },
        category: Session,
    },
    Permissions = "/permissions" : {
        summary: "Show or clear always-allowed tool rules",
        usage: ["/permissions", "/permissions clear"],
        examples: [("/permissions", "Show active permission rules"), ("/permissions clear", "Clear process-local auto-allow rules")],
        intent_keywords: ["permission", "allow", "rule", "policy", "security", "approve", "always-allow", "grant"],
        effect: { bare: Reading, verb: Reading },
        category: Config,
        subcommands: [
            ("clear", "Clear all always-allowed tool rules", Mutation),
        ],
    },
    AutoApprove = "/auto-approve" : {
        summary: "Toggle auto-approve mode (skip interactive permission prompts)",
        usage: ["/auto-approve", "/auto-approve on", "/auto-approve off"],
        examples: [("/auto-approve on", "Enable auto-approve mode"), ("/auto-approve off", "Return to interactive confirmation mode")],
        intent_keywords: ["auto-approve", "unattended", "auto", "autopilot", "yolo", "delegate", "autonomous", "headless", "skip-confirm", "bypass"],
        effect: { bare: Mutation, verb: Mutation },
        category: Automation,
        subcommands: [
            ("on", "Auto-approve tool permissions without prompting (not persisted to allowlist)", Mutation),
            ("off", "Return to interactive confirmation mode", Mutation),
        ],
    },
    Confinement = "/confinement" : {
        summary: "Toggle workspace filesystem confinement (confine file tools to workspace)",
        usage: ["/confinement", "/confinement on", "/confinement off"],
        examples: [
            ("/confinement on", "Enable workspace confinement (restrict file tools to workspace)"),
            ("/confinement off", "Disable workspace confinement (allow full host filesystem access)"),
        ],
        intent_keywords: ["confinement", "confined", "unconfine", "unconfined", "jail", "escape", "sandbox"],
        effect: { bare: Mutation, verb: Mutation },
        category: Automation,
        subcommands: [
            ("on", "Enable workspace confinement (confine file tools to workspace)", Mutation),
            ("off", "Disable confinement (allow full host filesystem access)", Mutation),
        ],
    },
    Role = "/role" : {
        summary: "Switch agent role in place (identity and capability)",
        usage: [
            "/role",
            "/role <id>",
            "/role <id> --new",
        ],
        examples: [
            ("/role developer", "Switch to developer role in place"),
            ("/role ops", "Switch to ops role (systems & remote operations)"),
            ("/role philosophist --new", "Start a fresh thread with the philosophist role"),
        ],
        intent_keywords: [
            "role", "preset", "mode", "identity", "developer", "philosophist", "ops",
            "switch", "switch-role",
        ],
        effect: { bare: Reading, verb: Mutation },
        category: Agent,
        subcommands: [
            ("developer", "the default developer role (full native engineering capabilities)", Mutation),
            ("ops", "system administration, infrastructure maintenance & remote operations", Mutation),
            ("philosophist", "philosophical inquiry & reflection", Mutation),
        ],
    },
    Search = "/search" : {
        summary: "Semantic search over session history",
        usage: ["/search <query>"],
        examples: [("/search auth token handling", "Find past discussions on authentication")],
        intent_keywords: ["search", "find", "query", "grep", "history", "lookup", "recall", "past-messages"],
        effect: { bare: Reading, verb: Reading },
        category: Session,
    },
    Threads = "/threads" : {
        summary: "Browse or resume past threads",
        usage: ["/threads", "/threads <id>"],
        examples: [("/threads", "Open interactive thread picker"), ("/threads 0195", "Resume thread matching prefix")],
        intent_keywords: ["threads", "thread", "sessions", "session", "resume", "continue", "history", "list", "reopen", "browse", "switch-thread"],
        // Bare `/threads` is a listing; `/threads <id>` resumes — a topology change, so the
        // verb class is `SessionControl`, not `Mutation` (ADR-0252 §2).
        effect: { bare: Reading, verb: SessionControl },
        category: Session,
    },
    Fork = "/fork" : {
        summary: "Fork the active branch into a new cursor (round/turn granular)",
        usage: ["/fork", "/fork <round>", "/fork <round>.<turn>"],
        examples: [
            ("/fork", "Branch at head and switch the current view to it"),
            ("/fork 2", "Branch from the conclusion of Round 2"),
            ("/fork 2.1", "Branch after Turn 1 of Round 2"),
        ],
        intent_keywords: ["fork", "branch", "clone", "duplicate", "split", "copy-thread", "aside", "side", "btw"],
        // Inserts a branch cursor and switches the view to it: the same shape as `/new`
        // (ADR-0252 §2) — an act for audit, never a row in the branch it creates.
        effect: { bare: SessionControl, verb: SessionControl },
        category: Session,
    },
    Tree = "/tree" : {
        summary: "Visual DAG thread tree and branch navigation",
        usage: ["/tree"],
        examples: [("/tree", "Open interactive DAG thread tree")],
        intent_keywords: ["tree", "dag", "branch", "branches", "lineage", "timeline", "history-tree", "checkout"],
        effect: { bare: Reading, verb: Reading },
        category: Session,
    },
    Diff = "/diff" : {
        summary: "View what this thread changed, grouped by reversibility",
        usage: ["/diff"],
        examples: [("/diff", "Show reversible, irreversible, and unknown changes")],
        intent_keywords: ["diff", "changes", "modified", "patch", "git-diff", "review-changes"],
        effect: { bare: Reading, verb: Reading },
        category: Session,
    },
    Undo = "/undo" : {
        summary: "Undo the last round's reversible file changes",
        usage: ["/undo"],
        examples: [("/undo", "Restore files to their pre-round content")],
        intent_keywords: ["undo", "revert", "rollback", "back", "pop", "discard-turn"],
        effect: { bare: Mutation, verb: Mutation },
        category: Session,
    },
    Stats = "/stats" : {
        summary: "View context token accounting and thread stats",
        usage: ["/stats"],
        examples: [("/stats", "Open thread stats overlay")],
        intent_keywords: ["stats", "tokens", "context", "thread-stats", "tps", "streaming-rate"],
        effect: { bare: Reading, verb: Reading },
        category: Session,
    },
    Context = "/context" : {
        summary: "Show the measured context plan: every block, its cost, and prefix drift",
        usage: ["/context", "/context --json", "/context rebase"],
        examples: [
            ("/context", "Show the context plan table"),
            ("/context --json", "Emit the plan as JSON"),
            ("/context rebase", "Adopt the current workspace files as the thread's next frozen context epoch"),
        ],
        intent_keywords: ["context", "prompt", "blocks", "tokens", "drift", "cache", "prefix", "instructions", "baseline", "rebase"],
        effect: { bare: Reading, verb: Reading },
        category: Session,
        subcommands: [
            ("rebase", "Adopt the current workspace files as the thread's next frozen context epoch", Mutation),
        ],
    },
    Trace = "/trace" : {
        summary: "Inspect session execution trace and latency waterfall",
        usage: ["/trace"],
        examples: [("/trace", "Open session execution trace overlay")],
        intent_keywords: ["trace", "waterfall", "latency", "ttft", "tps", "profiler", "execution"],
        effect: { bare: Reading, verb: Reading },
        category: Session,
    },
    Usage = "/usage" : {
        summary: "Cross-session token usage statistics overlay",
        usage: ["/usage"],
        examples: [("/usage", "Open the usage statistics overlay")],
        intent_keywords: ["usage", "stats", "statistics", "tokens", "tokens-per-day", "daily", "consumption", "spend"],
        effect: { bare: Reading, verb: Reading },
        category: System,
    },
    Quotas = "/quotas" : {
        summary: "Provider quota pool and allowance dashboard",
        usage: ["/quotas", "/quotas <provider>"],
        examples: [("/quotas", "Open provider quota dashboard"), ("/quotas google-antigravity", "Inspect Google Antigravity quotas")],
        intent_keywords: ["quota", "quotas", "allowance", "capacity", "antigravity", "limits", "balance"],
        effect: { bare: Reading, verb: Reading },
        category: System,
    },
    Jobs = "/jobs" : {
        summary: "Inspect and manage background processes and sub-subagents",
        usage: ["/jobs", "/jobs kill <id>", "/jobs logs <id>"],
        examples: [
            ("/jobs", "List all active and recent background jobs"),
            ("/jobs kill job_01a2b3c4", "Terminate a running background job"),
            ("/jobs logs job_01a2b3c4", "Show tail logs for a background job"),
        ],
        intent_keywords: ["jobs", "job", "background", "process", "task", "tasks", "running", "kill", "ps", "async"],
        effect: { bare: Reading, verb: Reading },
        category: Automation,
        subcommands: [
            ("kill", "Terminate an active background job", Mutation),
            ("logs", "Show recent stdout/stderr output of a background job", Reading),
        ],
    },
    Skills = "/skills" : {
        summary: "Browse available skills and view trust status",
        usage: ["/skills", "/skills list", "/skills status"],
        examples: [("/skills", "List available skills"), ("/skills status", "Show skills health and trust state")],
        intent_keywords: ["skills", "skill", "capabilities", "extensions"],
        effect: { bare: Reading, verb: Reading },
        category: Tools,
        subcommands: [
            ("list", "List discovered project and user skills", Reading),
            ("status", "Show skills health and trust state", Reading),
        ],
    },
    Init = "/init" : {
        summary: "Scaffold a project-local .nuo/ config tree",
        usage: ["/init [path]"],
        examples: [("/init", "Initialize .nuo in current directory")],
        intent_keywords: ["init", "scaffold", "bootstrap", "create-config"],
        effect: { bare: Mutation, verb: Mutation },
        category: Project,
    },
    Trust = "/trust" : {
        summary: "Trust, refuse, or inspect project-authored asset domains",
        usage: ["/trust", "/trust [all|instructions|ex-workspace|mcp|skills|hooks|status|revoke|deny]"],
        examples: [
            ("/trust", "Trust every present project asset domain"),
            ("/trust instructions", "Trust project instructions and AGENTS.md"),
            ("/trust ex-workspace", "Trust project external workspace roots"),
            ("/trust mcp", "Trust project MCP definitions only"),
            ("/trust skills", "Trust project skills only"),
            ("/trust hooks", "Trust project hooks only"),
            ("/trust status", "Show trust state for every asset domain"),
            ("/trust revoke", "Revoke every asset-domain grant for this workspace"),
            ("/trust deny", "Refuse the current content of every domain awaiting review"),
            ("/trust deny instructions", "Refuse AGENTS.md without revoking other grants"),
        ],
        intent_keywords: ["trust", "authorize", "deny", "refuse", "asset-trust", "project-assets", "security"],
        effect: { bare: Mutation, verb: Mutation },
        category: Project,
        subcommands: [
            ("all", "Trust every present project asset domain", Mutation),
            ("instructions", "Trust project instructions and AGENTS.md", Mutation),
            ("ex-workspace", "Trust project external workspace roots", Mutation),
            ("mcp", "Trust project MCP definitions only", Mutation),
            ("skills", "Trust project skills only", Mutation),
            ("hooks", "Trust project hooks only", Mutation),
            ("status", "Show trust state for every asset domain", Reading),
            ("revoke", "Revoke every asset-domain grant", Mutation),
            ("deny", "Refuse the current content so it stops being asked about", Mutation),
        ],
    },
    Untrust = "/untrust" : {
        summary: "Revoke every project asset grant for this workspace",
        usage: ["/untrust"],
        examples: [("/untrust", "Revoke all project asset trust")],
        intent_keywords: ["untrust", "revoke", "asset-trust"],
        effect: { bare: Mutation, verb: Mutation },
        category: Project,
    },
    Export = "/export" : {
        summary: "Export thread to clipboard as Markdown",
        usage: ["/export"],
        examples: [("/export", "Copy thread markdown to clipboard")],
        intent_keywords: ["export", "copy", "share", "clipboard", "markdown", "dump", "save"],
        effect: { bare: Reading, verb: Reading },
        category: Session,
    },
    Retry = "/retry" : {
        summary: "Retry last failed model request",
        usage: ["/retry"],
        examples: [("/retry", "Retry last request")],
        intent_keywords: ["retry", "again", "resend", "redo", "re-run"],
        effect: { bare: Mutation, verb: Mutation },
        category: Session,
    },
    Help = "/help" : {
        summary: "Show available commands and keybindings",
        usage: ["/help [topic]"],
        examples: [("/help", "Open help guide"), ("/help sessions", "Show help for /sessions")],
        intent_keywords: ["help", "man", "docs", "guide", "info", "usage", "?", "shortcuts", "keybindings"],
        effect: { bare: Reading, verb: Reading },
        category: System,
    },
    Exit = "/exit" : {
        summary: "Exit the program",
        usage: ["/exit"],
        examples: [("/exit", "Exit application")],
        intent_keywords: ["exit", "quit", "q", "leave", "bye", "shutdown"],
        effect: { bare: SessionControl, verb: SessionControl },
        category: System,
    },
}

impl BuiltinCmd {
    /// Backward-compatible aliases for renamed commands. Unlike the legacy
    /// behaviour, aliases are **first-class completion candidates** (see
    /// `CommandAlias` in `nuo-protocol`): typing `/set` offers a `setup`
    /// row that stays `/setup` when selected — the alias is only resolved to
    /// its target at dispatch time. They remain absent from
    /// [`BuiltinCmd::ALL`] so `/help` keeps listing canonical names only.
    fn from_alias(input: &str) -> Option<Self> {
        Self::ALIASES
            .iter()
            .find(|(alias, _)| *alias == input)
            .map(|(_, cmd)| *cmd)
    }

    /// Every backward-compatible alias, in one table.
    ///
    /// The discovery catalog reads this table so an alias cannot be visible in
    /// one surface and missing in another. Aliases are never canonical rows.
    pub const ALIASES: &'static [(&'static str, BuiltinCmd)] = &[
        // `/resume`, `/session`, and `/sessions` map to `/threads` (ADR-0043).
        ("/resume", BuiltinCmd::Threads),
        ("/session", BuiltinCmd::Threads),
        ("/sessions", BuiltinCmd::Threads),
        // `/unattended`, `/auto`, `/delegate`, `/autopilot`, `/yolo` map to `/auto-approve`.
        ("/unattended", BuiltinCmd::AutoApprove),
        ("/auto", BuiltinCmd::AutoApprove),
        ("/delegate", BuiltinCmd::AutoApprove),
        ("/autopilot", BuiltinCmd::AutoApprove),
        ("/yolo", BuiltinCmd::AutoApprove),
        // `/unconfine`, `/unconfined`, `/jail`, `/escape` map to `/confinement`.
        ("/unconfine", BuiltinCmd::Confinement),
        ("/unconfined", BuiltinCmd::Confinement),
        ("/jail", BuiltinCmd::Confinement),
        ("/escape", BuiltinCmd::Confinement),
        // `/setup` was documented and completed while the TUI kept its own
        // catalog copy, but never resolved here. The catalog has one owner now,
        // and this is the owner that decides admission.
        ("/setup", BuiltinCmd::Init),
    ];
}

/// Trigger-word → command suggestions ("did you mean …"), the
/// **presentation-only** counterpart of `BuiltinCmd::from_alias`.
///
/// Each row is `(trigger, target_slash, reason)`:
///
/// - `trigger` — a bare word the user might type after `/` (no slash, no
///   arguments). It is **never parsed as a command**: unlike a `from_alias`
///   alias it does not dispatch, does not accept arguments, and is invisible
///   to every consumer of [`BuiltinCmd::ALL`] — it only produces a completion
///   popup row pointing at the real command.
/// - `target_slash` — the canonical built-in (leading slash) the suggestion
///   accepts to; it must resolve through [`BuiltinCmd::from_slash`].
/// - `reason` — the one-line hint shown next to the target in the popup.
///
/// This is the place to catch retired commands, common synonyms, and foreign
/// idioms and steer them onto the supported vocabulary without growing the
/// executable surface. Adding a row here is all it takes: completion reads
/// the table through [`suggest_for_trigger`].
pub const TRIGGER_WORD_SUGGESTIONS: &[(&str, &str, &str)] = &[
    // `/clear` used to wipe the live transcript in place — a destructive,
    // data-losing gesture. It is retired in favour of `/new`, which opens a
    // fresh session and keeps the old one on disk. Steer the muscle memory.
    (
        "clear",
        "/new",
        "Clearing in place is gone: /new starts a fresh session and keeps this one",
    ),
    (
        "reset",
        "/new",
        "/new starts a fresh session, keeping the current one in history",
    ),
    (
        "continue",
        "/threads",
        "/threads picks the thread up where it left off",
    ),
    // `/btw` (aside) was retired in favour of causal session forks
    // (ADR-0058 §4). Steer the habit onto `/fork`, which now subsumes it.
    (
        "btw",
        "/fork",
        "Side inquiries are now first-class session forks: /fork branches at head",
    ),
    (
        "aside",
        "/fork",
        "/fork opens the old aside as a real, switchable session branch",
    ),
    (
        "side",
        "/fork",
        "/fork opens the old side view as a real, switchable session branch",
    ),
];

/// Resolve a bare word typed after `/` into a "did you mean" suggestion from
/// [`TRIGGER_WORD_SUGGESTIONS`]. Returns `(target_slash, reason)` for an exact
/// match, `None` otherwise. Exact-match only: a partial trigger (`/cle`) is
/// still prose-in-progress, and a non-trigger word is an unknown command.
pub fn suggest_for_trigger(word: &str) -> Option<(&'static str, &'static str)> {
    TRIGGER_WORD_SUGGESTIONS
        .iter()
        .find(|(trigger, _, _)| *trigger == word)
        .map(|(_, target, reason)| (*target, *reason))
}

/// Nearest built-in name for a mistyped `/<word>` — the "Did you mean …?" half
/// of the unknown-command error.
///
/// This is **diagnostics, not dispatch**: nothing here is ever executed or
/// offered in the completion popup. It exists because a `/`-prefixed draft is a
/// command by definition (the client no longer downgrades one into a prompt), so
/// a typo must come back as an error that names the intended command rather
/// than as a bare rejection the user has to decode.
///
/// Two passes, cheapest first:
///
/// 1. **Prefix** — the typed stem is a prefix of a built-in (`/perm` →
///    `/permissions`). This is what a truncated-at-Enter typo looks like.
/// 2. **Edit budget** — a single edit for short names, two for longer ones, so
///    transpositions (`/modles`) and dropped/extra letters (`/permisions`)
///    still resolve. Ties break on the shorter name.
pub fn suggest_command(typed: &str) -> Option<&'static str> {
    let typed = typed.strip_prefix('/').unwrap_or(typed);
    // One letter matches half the vocabulary; require a real stem.
    if typed.len() < 3 {
        return None;
    }
    if let Some(name) = BuiltinCmd::ALL
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| name.trim_start_matches('/').starts_with(typed))
        .min_by_key(|name| name.len())
    {
        return Some(name);
    }
    let budget = if typed.len() <= 5 { 1 } else { 2 };
    BuiltinCmd::ALL
        .iter()
        .map(|(name, _)| (edit_distance(typed, name.trim_start_matches('/')), *name))
        .filter(|(distance, _)| *distance <= budget)
        .min_by_key(|(distance, name)| (*distance, name.len()))
        .map(|(_, name)| name)
}

/// Levenshtein distance over `char`s. Small strings only (command names), so the
/// plain two-row DP is the right size of tool.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0usize; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        current[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let substitution = prev[j] + usize::from(ca != cb);
            // `current[j]` is already `distance(a[..=i], b[..=j])`'s delete term.
            current[j + 1] = substitution.min(prev[j + 1] + 1).min(current[j] + 1);
        }
        std::mem::swap(&mut prev, &mut current);
    }
    prev[b.len()]
}

/// Build the frontend-neutral command catalog published by the server during
/// attach. Built-ins, compatibility aliases, trigger steering, and trusted
/// project commands all originate here so TUI and Web never maintain their
/// own command vocabulary.
pub fn command_catalog(custom: &[(String, String)]) -> nuo_tool::CommandCatalog {
    let mut commands = BuiltinCmd::SPECS
        .iter()
        .map(|spec| nuo_tool::CommandSpec {
            name: spec.name.to_string(),
            summary: spec.summary.to_string(),
            usage: spec
                .usage
                .iter()
                .map(|usage| (*usage).to_string())
                .collect(),
            examples: spec
                .examples
                .iter()
                .map(|(command, description)| nuo_tool::CommandExample {
                    command: (*command).to_string(),
                    description: (*description).to_string(),
                })
                .collect(),
            intent_keywords: spec
                .intent_keywords
                .iter()
                .map(|keyword| (*keyword).to_string())
                .collect(),
            category: Some(spec.category.label().to_string()),
            effect: spec.effect,
            verb_effect: spec.verb_effect,
            subcommands: {
                let mut subs: Vec<nuo_tool::CommandSubcommandSpec> = spec
                    .subcommands
                    .iter()
                    .map(|(name, summary, effect)| nuo_tool::CommandSubcommandSpec {
                        name: (*name).to_string(),
                        summary: (*summary).to_string(),
                        effect: *effect,
                    })
                    .collect();
                if spec.name == "/role" {
                    // A user role id is an act, exactly like a built-in role id:
                    // it switches identity, capability and workspace. It carries
                    // the command's `verb` effect rather than the `bare` one,
                    // which is the whole reason `effect` has two fields.
                    let user_roles = nuo_persistence::roles::RolesConfig::load();
                    for (id, p) in user_roles.roles {
                        if !subs.iter().any(|s| s.name == id) {
                            let desc = p.description.as_deref().unwrap_or(p.name.as_str());
                            subs.push(nuo_tool::CommandSubcommandSpec {
                                name: id,
                                summary: desc.to_string(),
                                effect: BuiltinCmd::Role.effect_for(Some("")),
                            });
                        }
                    }
                }
                subs
            },
        })
        .collect::<Vec<_>>();
    commands.extend(custom.iter().map(|(name, summary)| nuo_tool::CommandSpec {
        name: name.clone(),
        summary: summary.clone(),
        usage: vec![name.clone()],
        examples: Vec::new(),
        intent_keywords: Vec::new(),
        category: Some("Project".to_string()),
        // A project command prompt dispatches a model turn: an act, the
        // same over-recording default `effect_for` applies to any name
        // outside the built-in vocabulary.
        effect: nuo_tool::CommandEffect::Mutation,
        verb_effect: nuo_tool::CommandEffect::Mutation,
        subcommands: Vec::new(),
    }));

    nuo_tool::CommandCatalog {
        commands,
        aliases: [
            ("/resume", "/threads"),
            ("/session", "/threads"),
            ("/sessions", "/threads"),
            ("/unattended", "/auto-approve"),
            ("/auto", "/auto-approve"),
            ("/delegate", "/auto-approve"),
            ("/autopilot", "/auto-approve"),
            ("/yolo", "/auto-approve"),
            ("/unconfine", "/confinement"),
            ("/unconfined", "/confinement"),
            ("/jail", "/confinement"),
            ("/escape", "/confinement"),
            ("/setup", "/init"),
        ]
        .into_iter()
        .map(|(name, target)| nuo_tool::CommandAlias {
            name: name.to_string(),
            target: target.to_string(),
        })
        .collect(),
        suggestions: TRIGGER_WORD_SUGGESTIONS
            .iter()
            .map(|(trigger, target, reason)| nuo_tool::CommandSuggestion {
                trigger: (*trigger).to_string(),
                target: (*target).to_string(),
                reason: (*reason).to_string(),
            })
            .collect(),
    }
}

/// Initialise file-based tracing for the process.
///
/// A TUI cannot log to stdout (it would corrupt the display), so tracing
/// always writes to a **file** under the XDG state directory:
/// `$XDG_STATE_HOME/nuo/log/nuo.log` (daily-rotated, so each calendar
/// day rolls into its own file).
///
/// # Verbosity
///
/// `NUO_LOG` controls the level. Recognised values:
/// - `off` — disable tracing entirely (no file, no guard).
/// - `error` / `warn` / `info` / `debug` / `trace` — global level.
/// - _unrecognised / unset_ — defaults to `info`.
///
/// `RUST_LOG` still takes precedence per-target when set (e.g.
/// `RUST_LOG=nuo=debug,server=trace`), because
/// `EnvFilter::try_from_default_env` is consulted first. This keeps the
/// familiar `RUST_LOG` ergonomics for fine-grained filtering while giving a
/// sane always-on default out of the box.
///
/// The returned guard flushes the non-blocking writer on drop and must live
/// for the whole process (main binds it to a local).
pub fn init_tracing() -> Option<WorkerGuard> {
    // Level via NUO_LOG; "off" disables tracing entirely.
    let level = std::env::var("NUO_LOG").unwrap_or_else(|_| String::from("info"));
    if level.eq_ignore_ascii_case("off") {
        return None;
    }

    // Resolve the XDG state log directory and create it lazily.
    let dir = paths::get().log_dir();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        // Last-resort: never block startup over logging. Drop to stderr-free
        // no-op by returning None; diagnostics are impossible from a TUI anyway.
        eprintln!("nuo: could not create log dir {}: {e}", dir.display());
        return None;
    }

    let (writer, guard) = tracing_appender::non_blocking(RetainedRollingFile::new(
        dir.clone(),
        "nuo.log",
        crate::runtime::log_rotate::retention_from_env(),
    ));

    // Per-target RUST_LOG wins; otherwise apply the NUO_LOG level to the
    // nuo crates and keep everything else quiet.
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        let l = level.to_ascii_lowercase();
        let lvl = matches!(l.as_str(), "error" | "warn" | "info" | "debug" | "trace")
            .then_some(l.as_str())
            .unwrap_or("info");
        tracing_subscriber::EnvFilter::new(format!("nuo={lvl},protocol={lvl},server={lvl}"))
    });
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .init();
    tracing::info!(log_dir = %dir.display(), level = %level, "nuo tracing initialised");
    Some(guard)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every documented alias must actually resolve here.
    ///
    /// `/setup` did not: it was listed in `docs/reference/commands.md` and (in a
    /// hand-maintained client copy of the catalog) completed in the popup, yet
    /// this table — the only one that admits anything — had no arm for it. The
    /// alias is now declared in the same file as the vocabulary it belongs to.
    #[test]
    fn documented_aliases_all_resolve() {
        for (alias, target) in [
            ("/resume", "/threads"),
            ("/session", "/threads"),
            ("/sessions", "/threads"),
            ("/unattended", "/auto-approve"),
            ("/auto", "/auto-approve"),
            ("/delegate", "/auto-approve"),
            ("/autopilot", "/auto-approve"),
            ("/yolo", "/auto-approve"),
            ("/unconfine", "/confinement"),
            ("/unconfined", "/confinement"),
            ("/jail", "/confinement"),
            ("/escape", "/confinement"),
            ("/setup", "/init"),
        ] {
            let resolved = BuiltinCmd::from_slash(alias)
                .unwrap_or_else(|| panic!("documented alias {alias} is not admitted"));
            assert_eq!(
                resolved.slash_name(),
                target,
                "{alias} must resolve to {target}"
            );
        }
    }

    #[test]
    fn mistyped_commands_resolve_to_the_intended_builtin() {
        // Transposition, dropped letter, and truncation are the three ways a
        // command name is actually mistyped at a keyboard.
        assert_eq!(suggest_command("/modles"), Some("/models"));
        assert_eq!(suggest_command("/permisions"), Some("/permissions"));
        assert_eq!(suggest_command("/permi"), Some("/permissions"));
        // Already-valid names and prose never get redirected: this is a
        // diagnostic for names the dispatcher has *already* rejected.
        assert_eq!(suggest_command("/help"), Some("/help"));
    }

    #[test]
    fn distant_words_get_no_suggestion() {
        // A pasted path or an unrelated word must not be nudged onto a command.
        for typed in ["/etc/hosts", "/shrug", "/zzz", "/x"] {
            assert_eq!(suggest_command(typed), None, "{typed}");
        }
    }

    #[test]
    fn threads_is_canonical_and_sessions_resume_resolve_as_aliases() {
        assert_eq!(
            BuiltinCmd::from_slash("/threads"),
            Some(BuiltinCmd::Threads)
        );
        assert_eq!(
            BuiltinCmd::from_slash("/sessions"),
            Some(BuiltinCmd::Threads)
        );
        assert_eq!(BuiltinCmd::from_slash("/resume"), Some(BuiltinCmd::Threads));
        assert!(!BuiltinCmd::ALL.iter().any(|(name, _)| *name == "/resume"));
        assert!(!BuiltinCmd::ALL.iter().any(|(name, _)| *name == "/sessions"));
        assert!(BuiltinCmd::ALL.iter().any(|(name, _)| *name == "/threads"));
    }

    #[test]
    fn dashboard_and_settings_are_purged_from_builtin_commands() {
        // ADR-0041 [INV-CMD-01]: Workspace views are purged from the slash
        // command registry — they are client navigation, not thread commands.
        for cmd in ["/dashboard", "/settings", "/host", "/config"] {
            assert!(
                BuiltinCmd::from_slash(cmd).is_none(),
                "{cmd} must not resolve to a slash command"
            );
            assert!(
                !BuiltinCmd::ALL.iter().any(|(name, _)| *name == cmd),
                "{cmd} must not be present in BuiltinCmd::ALL"
            );
        }

        let catalog = command_catalog(&[]);
        assert!(
            !catalog
                .commands
                .iter()
                .any(|s| s.name == "/dashboard" || s.name == "/settings"),
            "catalog commands must not contain /dashboard or /settings"
        );
        assert!(
            !catalog.aliases.iter().any(|a| a.name == "/host"
                || a.name == "/config"
                || a.target == "/dashboard"
                || a.target == "/settings"),
            "catalog aliases must not reference /dashboard or /settings"
        );
    }

    #[test]
    fn trigger_words_never_execute() {
        // The retired `/clear` and friends are steering words, not commands:
        // none of them parse through dispatch, land in completion's canonical
        // list, or collide with a real built-in.
        for (trigger, _, _) in crate::composition::startup::TRIGGER_WORD_SUGGESTIONS {
            let slashed = format!("/{trigger}");
            assert!(
                BuiltinCmd::from_slash(&slashed).is_none(),
                "trigger word {slashed} must not resolve to a command"
            );
            assert!(
                !BuiltinCmd::ALL.iter().any(|(name, _)| *name == slashed),
                "trigger word {slashed} must not shadow a built-in"
            );
        }
        // …and `/clear` in particular is gone from the executable surface.
        assert!(BuiltinCmd::from_slash("/clear").is_none());
    }

    #[test]
    fn trigger_word_suggestions_point_at_real_commands() {
        // Every suggestion target must resolve to a listed built-in and carry
        // an explanation, so the popup never steers to a dead or cryptic row.
        for (trigger, target, reason) in crate::composition::startup::TRIGGER_WORD_SUGGESTIONS {
            assert!(
                BuiltinCmd::from_slash(target).is_some(),
                "suggestion target {target} for trigger /{trigger} is not a command"
            );
            assert!(
                BuiltinCmd::ALL.iter().any(|(name, _)| name == target),
                "suggestion target {target} for trigger /{trigger} is not a listed built-in"
            );
            assert!(
                !reason.is_empty(),
                "trigger /{trigger} must explain the steer"
            );
        }
        // The lookup itself: exact, bare-word only.
        assert_eq!(
            crate::composition::startup::suggest_for_trigger("clear").map(|(t, _)| t),
            Some("/new")
        );
        assert_eq!(
            crate::composition::startup::suggest_for_trigger("continue").map(|(t, _)| t),
            Some("/threads")
        );
        assert!(crate::composition::startup::suggest_for_trigger("cle").is_none());
        assert!(crate::composition::startup::suggest_for_trigger("new").is_none());
        assert!(crate::composition::startup::suggest_for_trigger("").is_none());
    }

    #[test]
    fn retired_aside_words_steer_to_fork() {
        // The `/btw` aside substrate is gone (ADR-0058 §4); its vocabulary must
        // steer onto `/fork` rather than dead-end as an unknown command.
        for word in ["btw", "aside", "side"] {
            assert_eq!(
                crate::composition::startup::suggest_for_trigger(word).map(|(target, _)| target),
                Some("/fork"),
                "/{word} must steer to /fork"
            );
        }
    }

    #[test]
    fn command_specs_are_complete_and_non_empty() {
        assert_eq!(BuiltinCmd::SPECS.len(), BuiltinCmd::ALL.len());
        for spec in BuiltinCmd::SPECS {
            assert!(
                spec.name.starts_with('/'),
                "command name must start with slash: {}",
                spec.name
            );
            assert!(
                !spec.summary.is_empty(),
                "summary must not be empty for {}",
                spec.name
            );
            // Single-prose-field invariant: summaries carry the whole
            // introduction now, so they must be self-sufficient.
            assert!(
                spec.summary.chars().count() >= 12,
                "summary is too short to stand alone for {}: {}",
                spec.name,
                spec.summary
            );
            // Subcommand declarations must be unique per command: duplicates
            // would render as two completion rows with the same insert text.
            let mut seen_subs = std::collections::HashSet::new();
            for (sub_name, sub_summary, _effect) in spec.subcommands {
                assert!(
                    seen_subs.insert(*sub_name),
                    "duplicate subcommand '{}' on {}",
                    sub_name,
                    spec.name
                );
                assert!(
                    !sub_summary.is_empty(),
                    "subcommand summary must not be empty for {} {}",
                    spec.name,
                    sub_name
                );
            }
            assert!(
                !spec.usage.is_empty(),
                "usage must not be empty for {}",
                spec.name
            );
            assert!(
                !spec.intent_keywords.is_empty(),
                "intent keywords must not be empty for {}",
                spec.name
            );
            assert!(
                !spec.category.label().is_empty(),
                "category label must not be empty for {}",
                spec.name
            );

            // Spec lookup matches
            let found = BuiltinCmd::find_spec(spec.name).expect("find_spec must locate command");
            assert_eq!(found.name, spec.name);
            assert_eq!(found.summary, spec.summary);
        }
    }

    /// The docs-sync gate (the markdown drift this replaces could only be
    /// caught by a human): `docs/reference/commands.md`'s built-in command
    /// table must list exactly `BuiltinCmd::ALL` — no phantom commands, no
    /// undocumented ones. Hidden aliases (`/config` → `/settings`) are
    /// explicitly *not* advertised, so the doc must not list them either.
    #[test]
    fn commands_reference_table_matches_builtin_registry() {
        let Ok(doc) = std::fs::read_to_string("../../docs/reference/commands.md") else {
            // The doc lives at the workspace root; running from another
            // cwd (e.g. an installed crate) skips rather than fails.
            eprintln!("commands.md not reachable from this cwd; skipping");
            return;
        };
        // Only the *main* built-in command table is the advertised surface:
        // the block of table rows between "## Built-in commands" and the
        // next "##"/"###" heading. Later tables (trigger-word suggestions,
        // per-command detail tables) are deliberately out of scope.
        let mut in_table = false;
        let mut documented: Vec<String> = Vec::new();
        for line in doc.lines() {
            if line.starts_with("## ") {
                in_table = line.trim() == "## Built-in commands";
                continue;
            }
            if line.starts_with("###") {
                in_table = false;
                continue;
            }
            if !in_table || !line.starts_with('|') {
                continue;
            }
            let Some(start) = line.find('`') else {
                continue;
            };
            let rest = &line[start + 1..];
            let Some(end) = rest.find('`') else { continue };
            let cell = &rest[..end];
            if let Some(name) = cell.split_whitespace().next()
                && name.starts_with('/')
                && !name.contains('\\')
            {
                documented.push(name.to_string());
            }
        }
        let advertised: Vec<String> = BuiltinCmd::ALL
            .iter()
            .map(|(name, _)| format!("/{}", name.trim_start_matches('/')))
            .collect();
        for cmd in &advertised {
            assert!(
                documented.contains(cmd),
                "`{cmd}` is registered (appears in completion and /help) but missing \
                 from docs/reference/commands.md's table"
            );
        }
        for cmd in &documented {
            assert!(
                advertised.contains(cmd),
                "`{cmd}` is documented but not in BuiltinCmd::ALL — a phantom \
                 entry (renamed, removed, or a hidden alias leaked into the doc)"
            );
        }
    }
}
