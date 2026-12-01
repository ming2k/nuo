//! Routing-table invariants ([`INV-VERB-03`], ADR-0252 step 4; [`INV-CMD-14`], ADR-0286).
//!
//! These are the tests that make the table a *projection* of the manifest and of the
//! dispatcher's vocabulary rather than a second copy of either: the manifest half is checked
//! against the declaration, the client half is checked for not hiding an alias the server
//! declares, and the retired half is checked for not stealing a live command.

use super::*;
use nuo_server::composition::startup::{BuiltinCmd, command_catalog};
use nuo_server::composition::thread_actions;

/// No spelling is claimed by two rows.
///
/// A duplicate is a routing ambiguity — whichever row happens to be first wins, and which
/// one that is depends on table order, which is exactly the kind of silent preference
/// ADR-0119 §2b's drift came from.
#[test]
fn no_spelling_is_routed_twice() {
    let mut owner: std::collections::BTreeMap<&'static str, &'static str> =
        std::collections::BTreeMap::new();
    for route in ROUTES {
        for spelling in route.spellings {
            if let Some(previous) = owner.insert(spelling, route.canonical()) {
                panic!(
                    "[INV-VERB-03] (ADR-0252): `{spelling}` is claimed by both `{previous}` and \
                     `{}`",
                    route.canonical()
                );
            }
        }
    }
}

/// Every route declares at least one spelling, and the canonical one is first.
#[test]
fn every_route_declares_a_spelling() {
    for route in ROUTES {
        assert!(
            !route.spellings.is_empty(),
            "[INV-VERB-03]: a route with no spelling can never match"
        );
        assert_eq!(
            route.canonical(),
            route.spellings[0],
            "`canonical()` must be the first spelling, not a separate field"
        );
        assert!(
            route.canonical().starts_with('/'),
            "[INV-VERB-03]: `{}` is not spelled as a slash command",
            route.canonical()
        );
    }
}

/// A row that claims a manifest action names a composition whose `slash` is that spelling.
///
/// The bidirectional check. If it fails, either the manifest row is wrong or the
/// declaration moved — both are drift, and both are silent without this test.
#[test]
fn a_manifest_route_names_its_own_composition() {
    let mut claimed = 0usize;
    for route in ROUTES {
        let RouteSource::Manifest(id) = route.source else {
            continue;
        };
        claimed += 1;
        let composition = thread_actions::NAMESPACE
            .composition(id)
            .unwrap_or_else(|| {
                panic!(
                    "[INV-VERB-03] (ADR-0252): `{}` claims manifest action `{id}`, which \
                     `thread.*` does not declare",
                    route.canonical()
                )
            });
        assert_eq!(
            composition.slash,
            Some(route.spellings[0]),
            "[INV-VERB-03] (ADR-0252): `{}` routes to `{id}`, but that composition is spelled \
             {:?} in the manifest",
            route.spellings[0],
            composition.slash
        );
        // An alias must not shadow a *different* composition's canonical spelling; the
        // duplicate check above covers collisions, and this covers the semantic half: an
        // alias is the same action, so it must resolve to the same declaration.
        for alias in &route.spellings[1..] {
            assert_ne!(
                thread_actions::NAMESPACE
                    .composition_for_slash(alias)
                    .map(|c| c.id),
                Some(id),
                "`{alias}` is an alias of `{id}`, so the manifest must not also spell `{id}` \
                 that way"
            );
        }
    }
    // ADR-0286 removed the last spellable composition (thread lifecycle), so this gate is
    // currently satisfied by having nothing to check. It stays because the rule outlives the
    // namespace: `queue.*`, `workspace.*` and `provider.*` follow the same pattern, and the
    // moment one of them declares a `slash`, an unprojected spelling is a dead row.
    let _ = claimed;
}

/// Every manifest composition that carries a `slash` is reachable from the composer.
///
/// A declaration with no way to reach it is a dead row, and a client that offers completion
/// for it would advertise an action it cannot invoke.
#[test]
fn every_slash_composition_has_a_route() {
    for composition in thread_actions::COMPOSITIONS {
        let Some(slash) = composition.slash else {
            continue;
        };
        let route = route_for(slash, slash).unwrap_or_else(|| {
            panic!(
                "[INV-VERB-03] (ADR-0252): composition `{}` is spelled `{slash}` but no route \
                 claims it",
                composition.id
            )
        });
        assert_eq!(
            route.source_target_id(),
            Some(composition.id),
            "`{slash}` resolves to a different action than the one it declares"
        );
    }
}

/// A client-only row states why the server must not know it.
///
/// ADR-0041 `[INV-CMD-01]` keeps workspace views out of the thread vocabulary. That is an
/// allowance, and an allowance without a reason is indistinguishable from an oversight.
#[test]
fn a_client_only_route_states_its_reason() {
    for route in ROUTES {
        if let RouteSource::ClientOnly { reason } = route.source {
            assert!(
                !reason.trim().is_empty(),
                "[INV-CMD-01] (ADR-0041): `{}` is client-owned with no stated reason",
                route.canonical()
            );
        }
    }
}

/// A refusal names where the capability went, and the pairing of source and target is exact.
///
/// Two things are being locked. First, a `Retired` row with no guidance would swallow the
/// draft with no explanation, which is the failure `[INV-ROUTER-01]` exists to prevent.
/// Second, the two halves of "refused" live in two enums (`RouteSource::Retired` and
/// `RouteTarget::Refused`), so a row that sets only one of them must fail here rather than
/// resolve by accident.
#[test]
fn a_refusal_names_its_replacement() {
    let mut refusals = 0usize;
    for route in ROUTES {
        let is_retired = matches!(route.source, RouteSource::Retired { .. });
        let is_refused = matches!(route.target, RouteTarget::Refused);
        assert_eq!(
            is_retired,
            is_refused,
            "[INV-CMD-14] (ADR-0286): `{}` is retired={is_retired} but refused={is_refused}; \
             the source and the target must agree",
            route.canonical()
        );
        if let RouteSource::Retired { guidance } = route.source {
            refusals += 1;
            assert!(
                !guidance.trim().is_empty(),
                "[INV-ROUTER-01] (ADR-0041): `{}` is retired with no guidance",
                route.canonical()
            );
        }
    }
    assert!(
        refusals > 0,
        "[INV-CMD-14]: no row is retired, so this test certifies nothing"
    );
}

/// A retired spelling must not be one the dispatcher would have accepted.
///
/// This is the half that keeps the client from stealing a live command: if the vocabulary
/// still admits the name, refusing it locally makes the TUI disagree with every other
/// client, which is the exact defect that motivated moving admission to the server
/// (ADR-0119 §2).
#[test]
fn a_retired_spelling_is_not_admitted_by_the_dispatcher() {
    for route in ROUTES {
        if !matches!(route.source, RouteSource::Retired { .. }) {
            continue;
        }
        for spelling in route.spellings {
            assert!(
                BuiltinCmd::from_slash(spelling).is_none(),
                "[INV-CMD-14] (ADR-0286): `{spelling}` is refused by the client but admitted by \
                 the dispatcher; the refusal would be a TUI-only opinion"
            );
        }
    }
}

/// A client row may not hide an alias the server declares.
///
/// The measured defect this closes: `/threads` and `/sessions` were answered locally while
/// `/resume` and `/session` — aliases of the same command, declared in the same table —
/// travelled over the wire. Same action, two mechanisms, chosen by which layer saw the draft
/// first, and invisible until someone typed the wrong spelling. ADR-0119 §2b's
/// "one owner" rule, applied to the alias axis.
#[test]
fn a_route_covers_every_alias_of_the_command_it_presents() {
    let catalog = command_catalog(&[]);
    assert!(
        !catalog.aliases.is_empty(),
        "the catalog declares no aliases at all: this gate would certify nothing"
    );
    for alias in &catalog.aliases {
        let Some(route) = route_for(&alias.target, &alias.target) else {
            // The target has no client surface, so the alias is forwarded verbatim to the
            // dispatcher — one mechanism, no drift possible.
            continue;
        };
        assert!(
            route.spellings.contains(&alias.name.as_str()),
            "[INV-VERB-03] (ADR-0252) / [INV-CMD-14] (ADR-0286): `{}` is a declared alias of \
             `{}`, but the row that presents that command does not claim it. The alias would \
             then travel to the dispatcher while the canonical spelling answered locally.",
            alias.name,
            alias.target
        );
    }
}

/// Every row is reachable through `resolve`, and no live spelling silently falls through to
/// the dispatcher by accident.
#[test]
fn every_claimed_spelling_resolves_inside_the_table() {
    for route in ROUTES {
        for spelling in route.spellings {
            match resolve(spelling) {
                InputAction::SendSlash(text) => panic!(
                    "[INV-VERB-03]: `{spelling}` is claimed by a row but resolved to \
                     SendSlash({text})"
                ),
                InputAction::RetiredSlash { draft, .. } => assert_eq!(
                    draft, *spelling,
                    "the refusal must hand back the draft that was typed"
                ),
                _ => {}
            }
        }
    }
}

/// An unclaimed spelling is forwarded verbatim rather than reinterpreted.
///
/// This is ADR-0119 §2 as an assertion: admission belongs to the dispatcher. A typo must
/// reach the server and be rejected there, not become a client-side guess.
#[test]
fn an_unclaimed_spelling_is_forwarded_verbatim() {
    assert!(matches!(
        resolve("/modles"),
        InputAction::SendSlash(text) if text == "/modles"
    ));
    // And a known-but-surfaceless command takes the same path, which is why the table
    // does not need to list it.
    assert!(matches!(
        resolve("/compact now"),
        InputAction::SendSlash(text) if text == "/compact now"
    ));
}

/// A claimed spelling resolves to its action, with and without arguments, and aliases
/// resolve identically.
#[test]
fn a_claimed_spelling_resolves_with_arguments_and_aliases() {
    for (draft, expected) in [
        ("/models gpt-4o", "OpenModels"),
        ("/tools all", "OpenTools"),
        ("/threads", "OpenSessions"),
        ("/stats", "OpenThreadStats"),
    ] {
        let resolved = resolve(draft);
        assert_eq!(
            format!("{resolved:?}")
                .split(['(', ' '])
                .next()
                .unwrap_or("?"),
            expected,
            "`{draft}` resolved to {resolved:?}"
        );
    }
}

/// `/threads <id>` carries its argument; it does not silently fall back to the picker.
///
/// `[INV-VERB-03]`/ADR-0252 §4: an argument that changes the question may never be dropped.
/// The row used to ignore the draft entirely, so the documented `/threads <id>` signature
/// was unreachable from the composer.
#[test]
fn threads_carries_its_id_argument() {
    match resolve("/threads 0195ab") {
        InputAction::OpenThreadById(id) => assert_eq!(id, "0195ab"),
        other => {
            panic!("`/threads 0195ab` must resume that thread, not open the picker: got {other:?}")
        }
    }
    assert!(matches!(resolve("/threads"), InputAction::OpenSessions));
}

/// An `ArgsPolicy::ExactOnly` route rejects arguments.
///
/// The one row that needs it, asserted in both directions so the policy cannot quietly
/// become the default: `/context` opens the inspector, `/context --json` is the machine
/// form and reaches the server (ADR-0220 §7).
#[test]
fn an_exact_only_route_rejects_arguments() {
    assert!(matches!(resolve("/context"), InputAction::OpenContextPlan));
    assert!(matches!(
        resolve("/context --json"),
        InputAction::SendSlash(text) if text == "/context --json"
    ));
}

/// A multi-word row wins over its single-word parent: `/queue block` is the
/// pause verb, not "open the queue with the argument `block`".
#[test]
fn multi_word_rows_precede_their_parent_route() {
    assert!(matches!(resolve("/queue"), InputAction::OpenQueue));
    assert!(matches!(
        resolve("/queue block"),
        InputAction::QueueToggleBlock
    ));
    assert!(matches!(resolve("/queue clear"), InputAction::QueueClear));
    assert!(matches!(
        resolve("/permissions"),
        InputAction::OpenPermissions
    ));
    assert!(matches!(
        resolve("/permissions clear"),
        InputAction::PermissionsClearAll
    ));
}

/// The retired spellings that used to be lifecycle commands are refused with the gesture
/// that replaced them.
///
/// Named one by one, because "the row exists" is not the same claim as "typing `/new` now
/// tells you to press Alt-t".
#[test]
fn retired_lifecycle_spellings_point_at_their_chord() {
    for (draft, chord) in [
        ("/new", "Alt-t"),
        ("/thread", "Alt-t"),
        ("/exit", "Ctrl-c"),
        ("/resume", "/threads"),
        ("/session", "/threads"),
        ("/sessions", "/threads"),
    ] {
        match resolve(draft) {
            InputAction::RetiredSlash {
                draft: withheld,
                guidance,
            } => {
                assert_eq!(
                    withheld, draft,
                    "the refusal must hand the draft back verbatim"
                );
                assert!(
                    guidance.contains(chord),
                    "`{draft}` must steer at `{chord}`; got {guidance:?}"
                );
            }
            other => panic!("`{draft}` must be refused with guidance, got {other:?}"),
        }
    }
    // Arguments do not turn a retired spelling back into a command: `/new <prompt>` is gone
    // with the spelling, and the draft is handed back whole.
    assert!(matches!(
        resolve("/new optimize the retry loop"),
        InputAction::RetiredSlash { .. }
    ));
}

/// Chrome spellings are refused too, and each one steers at the tab or palette row that owns
/// the surface (ADR-0287's ladder): a workspace view is not this thread's subject.
#[test]
fn retired_chrome_spellings_point_at_their_surface() {
    for (draft, steer) in [
        ("/dashboard", "Alt-0"),
        ("/settings", "Alt-,"),
        ("/close", "Alt-w"),
        ("/help", "F1"),
        ("/usage", "Ctrl-Shift-p"),
        ("/quotas", "Ctrl-Shift-p"),
        ("/connections", "Ctrl-Shift-p"),
    ] {
        match resolve(draft) {
            InputAction::RetiredSlash {
                draft: withheld,
                guidance,
            } => {
                assert_eq!(withheld, draft);
                assert!(
                    guidance.contains(steer),
                    "`{draft}` must steer at `{steer}`; got {guidance:?}"
                );
            }
            other => panic!("`{draft}` must be refused with guidance, got {other:?}"),
        }
    }
}
