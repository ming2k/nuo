//! The one slash-discovery catalog (ADR-0292).
//!
//! The product has three executable slash owners and one discovery surface:
//!
//! - `action_routes::ROUTES` — what the composer intercepts client-side;
//! - `Composition.slash` — what the action manifest declares;
//! - `BuiltinCmd::ALL` + `BuiltinCmd::ALIASES` — what the server dispatches;
//! - `ConsoleVerb::ALL` — what the dashboard console accepts.
//!
//! This module projects those declarations into one list. It is **not** a
//! dispatcher and not a fourth vocabulary: every entry names the declaration
//! that owns it, and an entry with no reach is a bug the gates reject. The
//! palette reads [`spellings_for`] instead of a `CommandSpec.slash` field; the
//! Help reference reads [`all`] for its Slash section.

use std::sync::LazyLock;

use crate::shell::action_routes::{ROUTES, Route, RouteSource};
use crate::shell::input::InputAction;
use crate::shell::keymap::{CommandId, find_command};
use crate::shell::overlays::dashboard::ConsoleVerb;
use nuo_protocol::action::ActionId;
use nuo_server::composition::startup::BuiltinCmd;
use nuo_server::composition::thread_actions::COMPOSITIONS;

/// Who gives a spelling its meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlashOwner {
    /// A composition declared by the action manifest.
    Manifest(ActionId),
    /// A server built-in, canonical or alias target.
    Builtin(BuiltinCmd),
    /// A client-owned workspace route with no server meaning.
    Client(CommandId),
    /// A dashboard-console verb; never a composer spelling.
    Console(ConsoleVerb),
}

/// Where a spelling is accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlashReach {
    /// `action_routes::ROUTES` intercepts it before the wire.
    ComposerRoute,
    /// The server's built-in dispatcher answers it.
    ServerBuiltin,
    /// The dashboard console parser answers it.
    DashboardConsole,
}

/// One discoverable slash spelling.
#[derive(Debug, Clone)]
pub struct SlashEntry {
    pub spelling: &'static str,
    /// Exactly one canonical spelling per owner; aliases are `false`.
    pub canonical: bool,
    pub owner: SlashOwner,
    pub reach: Vec<SlashReach>,
    pub summary: &'static str,
    /// The client command this spelling belongs to, when one exists.
    pub command: Option<CommandId>,
}

impl SlashEntry {
    fn add_reach(&mut self, reach: SlashReach) {
        if !self.reach.contains(&reach) {
            self.reach.push(reach);
        }
    }
}

/// Every catalogued spelling, canonical entries first within each owner group.
pub fn all() -> &'static [SlashEntry] {
    static ALL: LazyLock<Vec<SlashEntry>> = LazyLock::new(build);
    &ALL
}

/// Canonical spellings only, in declaration order.
pub fn canonical_spellings() -> Vec<&'static str> {
    all()
        .iter()
        .filter(|entry| entry.canonical)
        .map(|entry| entry.spelling)
        .collect()
}

/// Every spelling that belongs to `command`, canonical first.
pub fn spellings_for(command: CommandId) -> Vec<&'static str> {
    let mut entries: Vec<&SlashEntry> = all()
        .iter()
        .filter(|entry| entry.command == Some(command))
        .collect();
    entries.sort_by_key(|entry| !entry.canonical);
    entries.into_iter().map(|entry| entry.spelling).collect()
}

/// The spelling a surface prints beside a command, when one exists.
pub fn primary_for(command: CommandId) -> Option<&'static str> {
    spellings_for(command).into_iter().next()
}

fn build() -> Vec<SlashEntry> {
    let mut entries: Vec<SlashEntry> = Vec::new();

    // 1. Client routes and manifest routes. A route whose spelling is also a
    //    server builtin keeps the builtin as owner (the client route is an
    //    intercept, not a second meaning) and gains both reaches.
    for route in ROUTES {
        let command = route_command(route);
        for (index, spelling) in route.spellings.iter().copied().enumerate() {
            let canonical = index == 0;
            let (owner, reach, summary) = match route.source {
                RouteSource::Manifest(id) => (
                    SlashOwner::Manifest(id),
                    SlashReach::ComposerRoute,
                    summary_for(spelling, command),
                ),
                // A refusal is not a spelling: the catalog advertises what a user may type
                // and get an answer from, and the guidance a retired row carries belongs to
                // the refusal path, not to discovery (ADR-0286 §4, ADR-0287's ladder).
                RouteSource::Retired { .. } => continue,
                RouteSource::ClientOnly { .. } => match builtin_for_spelling(spelling) {
                    Some(builtin) => (
                        SlashOwner::Builtin(builtin),
                        SlashReach::ServerBuiltin,
                        builtin.spec().summary,
                    ),
                    None => {
                        let Some(command) = command else {
                            // A client route with no command cannot be owned;
                            // the catalog gate fails before this can ship.
                            continue;
                        };
                        (
                            SlashOwner::Client(command),
                            SlashReach::ComposerRoute,
                            summary_for(spelling, Some(command)),
                        )
                    }
                },
            };
            let mut reach = vec![reach];
            if matches!(owner, SlashOwner::Builtin(_)) {
                reach.push(SlashReach::ComposerRoute);
            }
            merge(
                &mut entries,
                SlashEntry {
                    spelling,
                    canonical,
                    owner,
                    reach,
                    summary,
                    command,
                },
            );
        }
    }

    // 2. Manifest compositions that have no client route (the wire still
    //    accepts them; the catalog must not hide them).
    for composition in COMPOSITIONS {
        let Some(spelling) = composition.slash else {
            continue;
        };
        merge(
            &mut entries,
            SlashEntry {
                spelling,
                canonical: true,
                owner: SlashOwner::Manifest(composition.id),
                reach: vec![SlashReach::ServerBuiltin],
                summary: summary_for(spelling, None),
                command: None,
            },
        );
    }

    // 3. Built-in canonical names.
    for (spelling, summary) in BuiltinCmd::ALL {
        let Some(cmd) = BuiltinCmd::from_slash(spelling) else {
            continue;
        };
        merge(
            &mut entries,
            SlashEntry {
                spelling,
                canonical: true,
                owner: SlashOwner::Builtin(cmd),
                reach: vec![SlashReach::ServerBuiltin],
                summary,
                command: command_for_builtin(cmd),
            },
        );
    }

    // 4. Built-in aliases: visible, never canonical, never a second owner.
    for (spelling, target) in BuiltinCmd::ALIASES {
        merge(
            &mut entries,
            SlashEntry {
                spelling,
                canonical: false,
                owner: SlashOwner::Builtin(*target),
                reach: vec![SlashReach::ServerBuiltin],
                summary: target.spec().summary,
                command: command_for_builtin(*target),
            },
        );
    }

    // 5. The dashboard console's own verbs. These are not composer spellings:
    //    the reach says where they work.
    for verb in ConsoleVerb::ALL {
        merge(
            &mut entries,
            SlashEntry {
                spelling: verb.spelling(),
                canonical: true,
                owner: SlashOwner::Console(verb),
                reach: vec![SlashReach::DashboardConsole],
                summary: verb.help_line(),
                command: None,
            },
        );
    }

    // Canonical first, then aliases; declaration order within each group.
    entries.sort_by_key(|entry| !entry.canonical);
    entries
}

/// Merge a new entry into the catalog, keyed by spelling.
fn merge(entries: &mut Vec<SlashEntry>, incoming: SlashEntry) {
    let Some(existing) = entries
        .iter_mut()
        .find(|entry| entry.spelling == incoming.spelling)
    else {
        entries.push(incoming);
        return;
    };
    for reach in incoming.reach {
        existing.add_reach(reach);
    }
    existing.canonical |= incoming.canonical;
    // Manifest wins over builtin, builtin wins over client. The owner states
    // where the spelling's meaning comes from, not which layer intercepted it.
    existing.owner = match (existing.owner, incoming.owner) {
        (SlashOwner::Manifest(id), _) => SlashOwner::Manifest(id),
        (_, SlashOwner::Manifest(id)) => SlashOwner::Manifest(id),
        (SlashOwner::Builtin(cmd), _) => SlashOwner::Builtin(cmd),
        (_, SlashOwner::Builtin(cmd)) => SlashOwner::Builtin(cmd),
        (owner, _) => owner,
    };
    if incoming.command.is_some() {
        existing.command = incoming.command;
    }
}

fn summary_for(spelling: &str, command: Option<CommandId>) -> &'static str {
    if let Some(builtin) = builtin_for_spelling(spelling) {
        return builtin.spec().summary;
    }
    if let Some(command) = command
        && let Some(spec) = find_command(command)
    {
        return spec.description;
    }
    "client workspace route"
}

fn builtin_for_spelling(spelling: &str) -> Option<BuiltinCmd> {
    BuiltinCmd::from_slash(spelling)
}

/// The command a route executes, projected from its declared action.
fn route_command(route: &Route) -> Option<CommandId> {
    let crate::shell::action_routes::RouteTarget::Fixed(target) = route.target else {
        // A refused row executes nothing, so it projects no command.
        return None;
    };
    command_for_action(target(String::new()))
}

fn command_for_action(action: InputAction) -> Option<CommandId> {
    Some(match action {
        InputAction::PaletteToggle => CommandId::CommandPalette,
        InputAction::NavigateDashboard => CommandId::NavigateDashboard,
        InputAction::NavigateSettings => CommandId::NavigateSettings,
        InputAction::CreateNewSession => CommandId::NewThread,
        InputAction::CloseTab => CommandId::CloseTab,
        InputAction::OpenSessions => CommandId::OpenSessions,
        InputAction::OpenModels => CommandId::OpenModels,
        InputAction::OpenConnections => CommandId::OpenConnections,
        InputAction::OpenPermissions => CommandId::OpenPermissions,
        InputAction::OpenTools => CommandId::OpenTools,
        InputAction::OpenUsage => CommandId::OpenUsage,
        InputAction::OpenQuotas => CommandId::OpenQuotas,
        InputAction::OpenThreadStats => CommandId::OpenThreadStats,
        InputAction::OpenSessionTrace => CommandId::OpenSessionTrace,
        InputAction::OpenContextPlan => CommandId::OpenContextPlan,
        InputAction::OpenMcp => CommandId::OpenMcp,
        InputAction::OpenSkills => CommandId::OpenSkills,
        InputAction::OpenNotices => CommandId::OpenNotices,
        InputAction::OpenPortPalette => CommandId::OpenPortShare,
        InputAction::OpenHelp => CommandId::OpenHelp,
        InputAction::OpenQueue => CommandId::OpenQueue,
        InputAction::OpenHistory => CommandId::HistorySearch,
        InputAction::ToggleFocusPlane => CommandId::ToggleFocusPlane,
        InputAction::QueueToggleBlock => CommandId::ToggleQueueBlock,
        InputAction::QueueClear => CommandId::ClearQueue,
        InputAction::RedrawScreen => CommandId::RedrawScreen,
        InputAction::PermissionsClearAll => CommandId::PermissionsClearAll,
        _ => return None,
    })
}

fn command_for_builtin(cmd: BuiltinCmd) -> Option<CommandId> {
    Some(match cmd {
        BuiltinCmd::Models => CommandId::OpenModels,
        BuiltinCmd::Tools => CommandId::OpenTools,
        BuiltinCmd::Permissions => CommandId::OpenPermissions,
        BuiltinCmd::Stats => CommandId::OpenThreadStats,
        BuiltinCmd::Trace => CommandId::OpenSessionTrace,
        BuiltinCmd::Context => CommandId::OpenContextPlan,
        BuiltinCmd::Threads => CommandId::OpenSessions,
        BuiltinCmd::Fork => CommandId::ForkThread,
        BuiltinCmd::Tree => CommandId::OpenTree,
        // Server-only commands (compact, undo, role, search, trust, …) have no
        // client CommandId; they are still catalogued with their builtin owner.
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spelling_has_one_entry_and_a_reach() {
        let mut seen = std::collections::BTreeSet::new();
        for entry in all() {
            assert!(
                seen.insert(entry.spelling),
                "spelling {} appears twice",
                entry.spelling
            );
            assert!(
                !entry.reach.is_empty(),
                "{} is advertised with no dispatcher",
                entry.spelling
            );
            assert!(
                !entry.summary.is_empty(),
                "{} has no summary",
                entry.spelling
            );
        }
    }

    #[test]
    fn every_live_client_route_is_catalogued() {
        for route in ROUTES {
            // A retired row is a refusal, not a spelling: it is deliberately absent from a
            // catalog whose job is to advertise what can be typed (ADR-0287).
            if matches!(route.source, RouteSource::Retired { .. }) {
                continue;
            }
            for spelling in route.spellings {
                assert!(
                    all().iter().any(|entry| entry.spelling == *spelling),
                    "route {spelling} missing from the catalog"
                );
            }
        }
    }

    #[test]
    fn retired_spellings_are_never_advertised() {
        for route in ROUTES {
            let RouteSource::Retired { .. } = route.source else {
                continue;
            };
            for spelling in route.spellings {
                assert!(
                    !all().iter().any(|entry| entry.spelling == *spelling),
                    "{spelling} is retired and must not be advertised"
                );
            }
        }
    }

    #[test]
    fn every_builtin_and_alias_is_catalogued() {
        for (spelling, _) in BuiltinCmd::ALL {
            let entry = all()
                .iter()
                .find(|entry| entry.spelling == *spelling)
                .unwrap_or_else(|| panic!("builtin {spelling} missing"));
            assert!(entry.canonical, "builtin {spelling} must be canonical");
            assert!(entry.reach.contains(&SlashReach::ServerBuiltin));
        }
        for (spelling, _) in BuiltinCmd::ALIASES {
            let entry = all()
                .iter()
                .find(|entry| entry.spelling == *spelling)
                .unwrap_or_else(|| panic!("alias {spelling} missing"));
            assert!(!entry.canonical, "alias {spelling} must not be canonical");
        }
    }

    #[test]
    fn the_added_client_routes_are_catalogued() {
        for spelling in [
            "/focus",
            "/history",
            "/queue",
            "/queue block",
            "/queue clear",
            "/permissions clear",
            "/redraw",
        ] {
            let entry = all()
                .iter()
                .find(|entry| entry.spelling == spelling)
                .unwrap_or_else(|| panic!("{spelling} missing"));
            assert!(entry.canonical, "{spelling} must be canonical");
            assert!(
                entry.reach.contains(&SlashReach::ComposerRoute),
                "{spelling} must be a composer route"
            );
        }
    }

    #[test]
    fn dead_composer_spellings_are_not_advertised() {
        for spelling in ["/send", "/steer"] {
            assert!(
                !all().iter().any(|entry| entry.spelling == spelling),
                "{spelling} has no dispatcher and must not be advertised"
            );
        }
        for spelling in ["/kill", "/interrupt", "/suspend"] {
            let entry = all()
                .iter()
                .find(|entry| entry.spelling == spelling)
                .unwrap_or_else(|| panic!("{spelling} missing"));
            assert!(
                entry.reach.contains(&SlashReach::DashboardConsole),
                "{spelling} is console-only"
            );
            assert!(
                !entry.reach.contains(&SlashReach::ComposerRoute),
                "{spelling} must not claim a composer route"
            );
        }
    }

    #[test]
    fn lifecycle_spellings_are_refused_rather_than_catalogued() {
        // ADR-0286: creating or ending a thread has no subject, so the vocabulary retired
        // the spellings. The catalog must not resurrect them by listing a refusal.
        for spelling in ["/new", "/thread", "/exit", "/dashboard", "/usage", "/setup"] {
            assert!(
                !all().iter().any(|entry| entry.spelling == spelling),
                "{spelling} is retired and must not be advertised"
            );
        }
    }

    #[test]
    fn command_lookup_returns_canonical_first() {
        // `NewThread` is chord-only now (ADR-0286), so its spelling list is empty rather
        // than pointing at a refusal.
        assert!(spellings_for(CommandId::NewThread).is_empty());
        assert_eq!(primary_for(CommandId::OpenSessions), Some("/threads"));
        assert_eq!(
            primary_for(CommandId::OpenPermissions),
            Some("/permissions")
        );
    }

    #[test]
    fn console_verbs_never_claim_a_composer_route() {
        for entry in all()
            .iter()
            .filter(|entry| matches!(entry.owner, SlashOwner::Console(_)))
        {
            assert_eq!(entry.reach, vec![SlashReach::DashboardConsole]);
        }
    }
}
