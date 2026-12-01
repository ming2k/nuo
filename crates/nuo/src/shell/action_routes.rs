//! The composer's slash routing table: one row per client-reachable meaning
//! ([ADR-0252](../../../docs/adr/0252-one-action-manifest-declared-primitives-and-compositions.md)
//! step 4, amended by
//! [ADR-0286](../../../docs/adr/0286-a-composer-spelling-names-an-operation-on-the-current-thread.md)).
//!
//! # Why this exists
//!
//! `resolve_enter` used to hold a hand-written `match` over string literals deciding what a
//! `/`-prefixed draft meant. That table was the client's **second copy** of a vocabulary
//! the server already owns — the shape ADR-0119 §2b forbids, and the one that had already
//! drifted three ways before anyone measured it.
//!
//! It could not simply be deleted, because a draft's meaning has more than one source. Two
//! of them are legitimate, and one is a refusal:
//!
//! | case | example | owner |
//! | :--- | :--- | :--- |
//! | an action the manifest declares, presented by the client | — | the manifest |
//! | a client surface over server-held state | `/models`, `/threads` | the client |
//! | a spelling the vocabulary retired | `/new`, `/dashboard` | nobody: it is refused |
//!
//! A fourth case used to sit here — a workspace view the server must not know (`/dashboard`,
//! `/close`), reachable as a client row. ADR-0287's ladder retired it: a workspace view is a
//! tab or a chord, so the spelling is refused with the gesture that owns it rather than
//! answered.
//!
//! So the table is kept, but every row states **which** of the three it is. A row that claims
//! a manifest action is checked against that declaration; a client-only row carries its
//! reason inline, so "the server has never heard of this spelling" is a visible decision
//! rather than an absence; a retired row carries the gesture that replaced it, so a removed
//! capability cannot decay into "unknown command".
//!
//! # The line the fourth case draws (ADR-0286, `[INV-CMD-14]`)
//!
//! **A composer spelling must name an operation whose subject is the current thread.**
//!
//! - `/compact`, `/fork`, `/undo`, `/role`, `/trust` take *this* thread — its history, model,
//!   role, permissions — as their argument. Remove the current thread and the command has no
//!   meaning left. They are thread-scoped by construction, and the dispatcher can execute
//!   them with no client-specific knowledge.
//! - `/new` had no subject: there was no current thread in the operation at all, it *made*
//!   one. Its only honest spelling is the gesture that already existed (`Alt-t`, the palette,
//!   the strip's `+`). Keeping the spelling meant the composer could disagree with the chord
//!   about what "create a thread" does — and it did: the composer path carried an opening
//!   prompt, the chord did not, and the *server* handled the third shape (reset in place).
//! - `/exit` had no subject either, and no server meaning: the handler emitted
//!   `AgentResponse::Exit`, a wire frame whose only content is "client, stop". A command whose
//!   payload is an instruction to the front end is a chord with extra steps.
//! - `/resume`, `/session`, `/sessions` were aliases of `/threads`, and the alias set was
//!   split across layers: the client answered `/threads` and `/sessions` locally while
//!   `/resume` and `/session` went over the wire to the same handler. One action, two
//!   mechanisms, chosen by whichever layer saw the draft first.
//!
//! # Four rules, four tests
//!
//! 1. no spelling appears twice — a duplicate is a routing ambiguity, not a preference;
//! 2. a row claiming [`RouteSource::Manifest`] names a composition whose `slash` is that
//!    very spelling;
//! 3. a retired spelling is refused *and* names its replacement, and it is not something the
//!    dispatcher would have accepted;
//! 4. a client row's spelling may not hide an alias the server declares — the drift that made
//!    `/sessions` local and `/resume` remote.

use crate::shell::input::InputAction;
use nuo_protocol::action::ActionId;

/// Where a route's meaning comes from.
#[derive(Debug, Clone, Copy)]
pub enum RouteSource {
    /// Declared in the server's manifest; this row is a projection of that declaration.
    ///
    /// **No row claims one today.** ADR-0286 removed the two that did, because thread
    /// lifecycle has no composer spelling. The variant stays because it is the shape
    /// ADR-0252 §4 requires for the namespaces that follow (`queue.*`, `workspace.*`,
    /// `provider.*`): when one of them publishes a spellable composition, its row is written
    /// as this variant and `a_manifest_route_names_its_own_composition` starts checking
    /// again. Building one is a struct literal on purpose — a convenience constructor with no
    /// caller is a dead helper, and ADR-0179 `[INV-PROV-07]` says wired or deleted.
    Manifest(ActionId),
    /// The client owns the action outright. ADR-0041 `[INV-CMD-01]` keeps workspace views
    /// out of the thread vocabulary, so a spelling for one may exist here and nowhere else
    /// — but only with its reason stated.
    ClientOnly {
        /// Why this is client navigation (or a client surface) rather than a thread action.
        reason: &'static str,
    },
    /// The spelling named a capability the vocabulary removed. The row exists so the refusal
    /// can name where the capability went; it decides no admission (ADR-0041
    /// `[INV-ROUTER-01]` is the mechanism it uses).
    Retired {
        /// What to use instead, as an imperative sentence fragment.
        guidance: &'static str,
    },
}

/// What a route produces.
///
/// The wire is not a target a row can name — a spelling the table does not claim is forwarded
/// verbatim, so "send it to the server" needs no row and therefore cannot become a second
/// vocabulary ([`INV-PROV-07`](ADR-0179): wired or deleted).
#[derive(Debug, Clone, Copy)]
pub enum RouteTarget {
    /// A client action built from the draft.
    Fixed(fn(String) -> InputAction),
    /// No action: the spelling is refused with its source's guidance.
    Refused,
}

/// Whether a route accepts arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgsPolicy {
    /// Matches with or without arguments (`/models gpt-4o`).
    Any,
    /// Matches only as the whole draft. Used where an argument changes the question being
    /// asked: `/context --json` is the machine form, rendered by the server, so a client
    /// that swallowed the argument would answer a different question (ADR-0220 §7).
    ExactOnly,
}

/// One row of the routing table.
#[derive(Debug, Clone, Copy)]
pub struct Route {
    /// Accepted spellings, aliases included, canonical first. Order is documentation, and
    /// an alias cannot survive in a second list because there is no second list.
    pub spellings: &'static [&'static str],
    pub target: RouteTarget,
    pub args: ArgsPolicy,
    pub source: RouteSource,
}

impl Route {
    /// The canonical spelling (the first one).
    pub fn canonical(&self) -> &'static str {
        // `ROUTES` is a literal table, so every row has at least one spelling; the gate
        // `every_route_declares_a_spelling` fails the build's tests if that stops being
        // true, which keeps this index honest without a panic path in production.
        self.spellings.first().copied().unwrap_or("")
    }

    /// The manifest action this row projects, when it projects one.
    pub fn source_target_id(&self) -> Option<ActionId> {
        match self.source {
            RouteSource::Manifest(id) => Some(id),
            RouteSource::ClientOnly { .. } | RouteSource::Retired { .. } => None,
        }
    }

    /// The guidance a retired row prints, when it is retired.
    pub fn guidance(&self) -> Option<&'static str> {
        match self.source {
            RouteSource::Retired { guidance } => Some(guidance),
            RouteSource::Manifest(_) | RouteSource::ClientOnly { .. } => None,
        }
    }
}

/// Build a route whose action ignores the draft.
/// `/threads` — the picker, or the thread the argument names.
///
/// The argument form is the reason this row carries [`ArgsPolicy::Any`]: bare `/threads`
/// opens the picker, `/threads <id>` resumes that thread (ADR-0286 §3). Dropping the
/// argument instead — which is what a `_text`-ignoring target did — meant a documented
/// signature (`/threads <id>`) that could never reach the handler that implements it.
fn to_threads(text: String) -> InputAction {
    match text.split_whitespace().nth(1) {
        Some(id) => InputAction::OpenThreadById(id.to_string()),
        None => InputAction::OpenSessions,
    }
}
fn to_models(_text: String) -> InputAction {
    InputAction::OpenModels
}
fn to_permissions(_text: String) -> InputAction {
    InputAction::OpenPermissions
}
fn to_tools(_text: String) -> InputAction {
    InputAction::OpenTools
}
fn to_stats(_text: String) -> InputAction {
    InputAction::OpenThreadStats
}
fn to_trace(_text: String) -> InputAction {
    InputAction::OpenSessionTrace
}
fn to_context_plan(_text: String) -> InputAction {
    InputAction::OpenContextPlan
}

fn to_focus(_text: String) -> InputAction {
    InputAction::ToggleFocusPlane
}
fn to_history(_text: String) -> InputAction {
    InputAction::OpenHistory
}
fn to_queue(_text: String) -> InputAction {
    InputAction::OpenQueue
}
fn to_queue_block(_text: String) -> InputAction {
    InputAction::QueueToggleBlock
}
fn to_permissions_clear(_text: String) -> InputAction {
    InputAction::PermissionsClearAll
}
fn to_queue_clear(_text: String) -> InputAction {
    InputAction::QueueClear
}
fn to_redraw(_text: String) -> InputAction {
    InputAction::RedrawScreen
}

/// A row the client owns because it is workspace navigation or a client surface, not a thread
/// action.
const fn client(
    spellings: &'static [&'static str],
    target: fn(String) -> InputAction,
    reason: &'static str,
) -> Route {
    Route {
        spellings,
        target: RouteTarget::Fixed(target),
        args: ArgsPolicy::Any,
        source: RouteSource::ClientOnly { reason },
    }
}

/// A spelling the vocabulary retired: refused, and steered at the gesture that replaced it.
const fn retired(spellings: &'static [&'static str], guidance: &'static str) -> Route {
    Route {
        spellings,
        target: RouteTarget::Refused,
        // A refused spelling has no arguments to accept or reject: the whole draft is the
        // refusal's subject.
        args: ArgsPolicy::Any,
        source: RouteSource::Retired { guidance },
    }
}

/// The routing table.
///
/// Ordered by the four sources, which is also the order of the reasoning: what the manifest
/// declares, what the client owns and the server must not know, what the client presents over
/// server-held state, and what is gone.
///
/// There is deliberately **no** manifest row today. ADR-0286 removed the last one: thread
/// lifecycle (`thread.start_fresh`, `thread.end_foreground`) lost its composer spelling, and
/// the mechanism that keeps a row honest is still here for the namespaces that follow
/// (ADR-0252 §6). `every_slash_composition_has_a_route` therefore asserts nothing today and
/// becomes meaningful the moment a composition declares a `slash` again — which is the point:
/// it fails then if nobody added the row.
pub static ROUTES: &[Route] = &[
    // ── Client surfaces over server-held state (ADR-0252 `Authority::Surface`) ──────
    //
    // The server owns the state, the client owns the surface. The spelling is admitted by the
    // dispatcher too, so a client with no such surface still gets an answer.
    client(
        &["/threads"],
        to_threads,
        "the picker is a client dialog and the resume is a client subscribe; the rows come \
         from a query (ADR-0128). The argument form is honoured, not dropped (ADR-0286 §3)",
    ),
    client(
        &["/models"],
        to_models,
        "the server owns the state, the client owns the picker surface",
    ),
    Route {
        spellings: &["/permissions clear"],
        target: RouteTarget::Fixed(to_permissions_clear),
        args: ArgsPolicy::ExactOnly,
        source: RouteSource::ClientOnly {
            reason: "a bulk revocation is a client management surface over this thread's rules",
        },
    },
    client(
        &["/permissions"],
        to_permissions,
        "the server owns the rules, the client owns the manager surface",
    ),
    client(
        &["/tools"],
        to_tools,
        "the server owns the registry, the client owns the surface",
    ),
    client(
        &["/stats"],
        to_stats,
        "a reading projected into a client overlay",
    ),
    client(
        &["/trace"],
        to_trace,
        "a reading projected into a client overlay",
    ),
    // ── A reading whose argument changes the question ─────────────────────────────
    Route {
        spellings: &["/context"],
        target: RouteTarget::Fixed(to_context_plan),
        // Bare `/context` is the inspector. Every variant — `--json`, or any future
        // subcommand — stays a slash command: the machine form is rendered by the server,
        // and a client that swallowed the argument would answer a different question
        // (ADR-0220 §7).
        args: ArgsPolicy::ExactOnly,
        source: RouteSource::ClientOnly {
            reason: "bare /context opens the inspector; with arguments the machine form is \
                     the server's to render (ADR-0220 §7)",
        },
    },
    // ── This thread's own client state ────────────────────────────────────────────
    //
    // ADR-0287's ladder asks what a spelling's *subject* is, and ADR-0292 asks that a name
    // belong to exactly one surface. Focus, prompt history, the outbox and the painting all
    // answer about the thread the draft is typed into, so they are admitted even though the
    // server never sees them: the draft is client-resident (ADR-0247), the queue is a client
    // surface over a server-held outbox, and the focus plane is the client's alone
    // (ADR-0145).
    client(
        &["/focus"],
        to_focus,
        "focus crossing is client state; the server has no focus plane (ADR-0145)",
    ),
    client(
        &["/history"],
        to_history,
        "prompt history is client-resident; the server never sees the draft (ADR-0247)",
    ),
    Route {
        spellings: &["/queue block"],
        target: RouteTarget::Fixed(to_queue_block),
        args: ArgsPolicy::ExactOnly,
        source: RouteSource::ClientOnly {
            reason: "the pause latch is a client command mirrored to the server",
        },
    },
    Route {
        spellings: &["/queue clear"],
        target: RouteTarget::Fixed(to_queue_clear),
        args: ArgsPolicy::ExactOnly,
        source: RouteSource::ClientOnly {
            reason: "the outbox is a client surface; clearing it is a client command",
        },
    },
    client(
        &["/queue"],
        to_queue,
        "the outbox is a client surface over a server-held queue",
    ),
    client(
        &["/redraw"],
        to_redraw,
        "a full repaint is client presentation state; the server has no terminal",
    ),
    // ── Retired spellings: refused, and steered at the gesture (ADR-0286) ──────────
    //
    // A refusal is not a silent no-op: the draft is handed back untouched (`[INV-CMD-03]`'s
    // recovery rule, applied to the case where nothing ran) and the notice names the chord.
    // These rows are the only place a removed capability is still spelled, which is what
    // makes "what happened to /new?" answerable without a changelog hunt.
    retired(
        &["/new", "/thread"],
        "creating a thread is a gesture, not a command: press Alt-t (or Ctrl-Shift-p → New Thread)",
    ),
    retired(
        &["/exit"],
        "exit the client with Ctrl-c (or Ctrl-Shift-p → Quit); to end this thread, use Ctrl-Shift-p → \
         Kill Thread",
    ),
    retired(
        &["/resume", "/session", "/sessions"],
        "browse and resume with /threads, or press Alt-s to open the picker",
    ),
    // ── Client chrome: the tab, the client's own surfaces, the host ────────────────
    //
    // ADR-0287 draws the line at the *scope ladder*: a spelling may serve this thread, its
    // session, or its project — and nothing else. These name the viewport (another tab kind),
    // the client's own log and keymap, the host's networking, or the account's telemetry, so
    // they are refused with the chord or palette row that owns them.
    retired(
        &["/dashboard"],
        "the dashboard is another tab, not this thread: press Alt-0 (or Ctrl-Shift-p -> Go to)",
    ),
    retired(
        &["/settings", "/config"],
        "settings are a workspace tab: press Alt-, (or Ctrl-Shift-p -> Settings)",
    ),
    retired(
        &["/close"],
        "closing a tab is a viewport gesture: press Alt-w",
    ),
    retired(
        &["/notices", "/logs"],
        "the notice log is the client's, not the thread's: press Alt-o",
    ),
    retired(
        &["/port", "/ports", "/share"],
        "host networking is not a thread operation (ADR-0045 [INV-CMD-02]): open the port palette \
         from Ctrl-Shift-p",
    ),
    retired(
        &["/help"],
        "the keymap and the command index live in the help card: press F1 (or Alt-h)",
    ),
    retired(
        &["/usage"],
        "usage is account-wide, not this thread's: open it from Ctrl-Shift-p. The thread's own \
         accounting is /stats",
    ),
    retired(
        &["/quota", "/quotas"],
        "provider quotas belong to the account: open the dashboard from Ctrl-Shift-p",
    ),
    retired(
        &["/connections"],
        "provider credentials are host-wide, not this thread's: open Connections from \
         Ctrl-Shift-p (or the model picker's add-connection row)",
    ),
    // ── Project plumbing: a browser with a palette twin, and a CLI verb ───────────
    //
    // ADR-0289: the ladder's top rung is the *session*. `/skills` and `/mcp` are
    // browsers whose palette rows open the same dialogs, and `/init` writes files — which is
    // what `nuo init` is for, not a sentence about a thread.
    retired(
        &["/skills"],
        "the skill catalog and its trust state are a palette surface: Ctrl-Shift-p -> Skills",
    ),
    retired(
        &["/mcp"],
        "MCP servers are a palette surface: Ctrl-Shift-p -> MCP",
    ),
    retired(
        &["/init", "/setup"],
        "scaffolding .nuo/ writes files, so it is a shell verb: run `nuo init [dir]`",
    ),
    // ── Project trust: a manager dialog, not a spelling ─────────────────────────────
    //
    // ADR-0290: `/trust` and `/untrust` were the only way to see or change the project's
    // asset-domain decisions, and they were composer spellings for a project question. The
    // capability moved to a thread-scoped dialog; the spellings move here, and typing one
    // now points at the surface the operator actually needs.
    retired(
        &["/trust"],
        "trust is managed in the Workspace Trust dialog: Ctrl-Shift-p -> Workspace Trust",
    ),
    retired(
        &["/untrust"],
        "revoking every grant is a verb in the Workspace Trust dialog: Ctrl-Shift-p -> \
         Workspace Trust, then `r`",
    ),
    retired(
        &["/clear", "/reset"],
        "clearing in place was retired in favour of a fresh thread: press Alt-t, which keeps \
         this thread on disk",
    ),
    // ── No client surface: forwarded by absence ───────────────────────────────────
    // `/compact`, `/undo`, `/fork`, `/role`, `/trust`, `/search`, … carry no client
    // surface and are dispatched by the server. They are deliberately **not listed**: an
    // unclaimed spelling is forwarded verbatim, which is what ADR-0119 §2 established
    // (admission belongs to the dispatcher, never to the frontend). Listing them would
    // recreate the second copy this module exists to remove, and a row for one would need
    // a target that does nothing — the dead-variant shape ADR-0179 forbids.
];

/// The route for a draft, or `None` when nothing claims it.
///
/// `whole_draft` is the trimmed text; `cmd` is its first token. Two parameters rather than
/// one because [`ArgsPolicy::ExactOnly`] compares them, and deriving `cmd` here would make
/// the caller's own split and this one able to disagree.
pub fn route_for(cmd: &str, whole_draft: &str) -> Option<&'static Route> {
    ROUTES.iter().find(|route| {
        route.spellings.iter().any(|spelling| {
            if spelling.contains(' ') {
                // A multi-word spelling is matched as a prefix of the whole
                // draft, never as the first token: `/queue block` is one verb,
                // not `/queue` with the argument `block`.
                whole_draft
                    .strip_prefix(spelling)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
                    && accepts(route, whole_draft)
            } else {
                *spelling == cmd && accepts(route, whole_draft)
            }
        })
    })
}

fn accepts(route: &Route, whole_draft: &str) -> bool {
    match route.args {
        ArgsPolicy::Any => true,
        ArgsPolicy::ExactOnly => route.spellings.contains(&whole_draft),
    }
}

/// Resolve a `/`-prefixed draft into the action it means.
///
/// A spelling no row claims is forwarded verbatim: the dispatcher is the single admission
/// point (ADR-0119 §2), so a typo is rejected by the authority rather than reinterpreted
/// here.
pub fn resolve(text: &str) -> InputAction {
    let trimmed = text.trim();
    let cmd = trimmed.split_once(' ').map_or(trimmed, |(cmd, _)| cmd);
    let Some(route) = route_for(cmd, trimmed) else {
        return InputAction::SendSlash(text.to_string());
    };
    match (route.target, route.guidance()) {
        (RouteTarget::Fixed(build), _) => build(text.to_string()),
        (RouteTarget::Refused, Some(guidance)) => InputAction::RetiredSlash {
            draft: text.to_string(),
            guidance,
        },
        // A row that refuses without guidance would swallow the draft with no explanation;
        // `a_refusal_names_its_replacement` fails the build's tests instead of letting this
        // arm decide.
        (RouteTarget::Refused, None) => InputAction::SendSlash(text.to_string()),
    }
}

#[cfg(test)]
pub mod tests;
