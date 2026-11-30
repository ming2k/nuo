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
    assert_eq!(suggest_command("/compact"), Some("/compact"));
}

#[test]
fn distant_words_get_no_suggestion() {
    // A pasted path or an unrelated word must not be nudged onto a command.
    for typed in ["/etc/hosts", "/shrug", "/zzz", "/x"] {
        assert_eq!(suggest_command(typed), None, "{typed}");
    }
}

/// `[INV-CMD-14]` (ADR-0286): a slash spelling must name an operation whose
/// *subject* is the current thread. Creating a thread has no subject, and
/// quitting the client names no thread at all, so neither can be a command.
///
/// The legacy `sessions`/`session`/`resume` spellings were aliases of
/// `/threads` that the client routed locally while the server routed them
/// over the wire — one action, two mechanisms, decided by which layer saw
/// the draft first. `/threads` is now the only spelling.
#[test]
fn retired_lifecycle_spellings_are_not_admitted() {
    for cmd in [
        "/new",
        "/thread",
        "/exit",
        "/resume",
        "/session",
        "/sessions",
    ] {
        assert!(
            BuiltinCmd::from_slash(cmd).is_none(),
            "{cmd} is retired: it must not resolve to a command (ADR-0286)"
        );
        assert!(
            !BuiltinCmd::ALL.iter().any(|(name, _)| *name == cmd),
            "{cmd} must not be listed as a built-in"
        );
    }
    assert_eq!(
        BuiltinCmd::from_slash("/threads"),
        Some(BuiltinCmd::Threads),
        "/threads is the one surviving spelling of the threads surface"
    );
    assert!(BuiltinCmd::ALL.iter().any(|(name, _)| *name == "/threads"));
}

/// A retired spelling must not survive as a *suggestion target* either: a
/// trigger word pointing at a name the dispatcher rejects produces a
/// completion row that cannot be accepted.
#[test]
fn no_trigger_word_suggests_a_retired_spelling() {
    for (trigger, target, _) in TRIGGER_WORD_SUGGESTIONS {
        assert!(
            BuiltinCmd::from_slash(target).is_some(),
            "trigger /{trigger} suggests {target}, which the dispatcher does not admit"
        );
    }
    assert!(suggest_for_trigger("clear").is_none());
    assert!(suggest_for_trigger("reset").is_none());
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
