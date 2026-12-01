//! Input completion engine tests: trigger detection, kind classification, mention ranges, slash-command completion, accept/delete/range editing.

// Integration test target: assertions fail by panicking, so the production
// no-panic lints are meaningless here (the exemption ends at the test boundary).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use nuo_view::model::layout::LayoutMap;

// `@path` completion tests

#[test]
fn mention_range_detects_at_start_of_input() {
    // Cursor at end of `@src`: range covers the whole token.
    assert_eq!(mention_range_at("@src", 4), Some((0, 4)));
}

#[test]
fn completion_anchor_aligns_slash_menu_with_composer_text_start() {
    // A `/command` replaces the whole input, so the popup hangs off the
    // start of the composer's text area — the rect's left edge plus the
    // two-column prefix (`›` prompt + gap).
    let rect = graticule::Rect::new(0, 10, 80, 3);
    let x = completion_anchor_x("/pu", 3, rect, CompletionKind::Slash);
    assert_eq!(
        x,
        rect.x + nuo_ui_primitives::design::COMPOSER_PROMPT_PREFIX_COLS as u16
    );
}

#[test]
fn completion_anchor_aligns_path_menu_with_the_at_trigger() {
    // `look at @sr` — the `@` sits at display column 8 of the input, so the
    // popup's leading edge lands 8 columns right of the text area's start.
    let rect = graticule::Rect::new(0, 10, 80, 3);
    let input = "look at @sr";
    let x = completion_anchor_x(input, input.len(), rect, CompletionKind::Path);
    assert_eq!(
        x,
        rect.x + nuo_ui_primitives::design::COMPOSER_PROMPT_PREFIX_COLS as u16 + 8
    );
}

#[test]
fn completion_anchor_follows_the_at_trigger_across_wraps() {
    // An 10-column text area (rect 14 wide minus the 2+2 composer padding)
    // wraps `wrap this @sr` after `wrap this `; the `@` starts the second
    // text row's column 0, so the popup follows it there.
    let rect = graticule::Rect::new(0, 10, 14, 4);
    let input = "wrap this @sr";
    let x = completion_anchor_x(input, input.len(), rect, CompletionKind::Path);
    assert_eq!(
        x,
        rect.x + nuo_ui_primitives::design::COMPOSER_PROMPT_PREFIX_COLS as u16
    );
}

#[test]
fn completion_anchor_keeps_column_when_token_stays_on_one_row() {
    // No wrap: the `@` at display column 10 keeps its column even on a
    // narrow-ish box, so the popup tracks the token exactly. Text budget
    // = 20 - 2 - 2 = 16 cols; `wrap this @sr` is 13 wide, fits one row.
    let rect = graticule::Rect::new(0, 10, 20, 3);
    let input = "wrap this @sr";
    let x = completion_anchor_x(input, input.len(), rect, CompletionKind::Path);
    // 2 (prefix) + 10 (token column within text).
    assert_eq!(
        x,
        rect.x + nuo_ui_primitives::design::COMPOSER_PROMPT_PREFIX_COLS as u16 + 10
    );
}

#[test]
fn completion_anchor_vertical_tracks_multiline_cursor_row() {
    // Multiline composer: 5 rows of text.
    // The trigger `@skill:skill-creator` sits on row 4.
    let rect = graticule::Rect::new(0, 10, 80, 8);
    let input = "line 0\nline 1\nline 2\nline 3\n或者按照 @skill:skill-creator";
    let anchor = completion_anchor(input, input.len(), rect, 0, CompletionKind::Path);
    // Anchor Y must be at text row 4 (rect.y + COMPOSER_TEXT_ROW_OFFSET + 4 = 10 + 1 + 4 = 15).
    assert_eq!(
        anchor.y,
        rect.y + nuo_ui_primitives::design::COMPOSER_TEXT_ROW_OFFSET + 4
    );
    // Anchor X must align with the `@` token.
    let trigger_col = graticule::cursor_column("或者按照 ", "或者按照 ".len());
    assert_eq!(
        anchor.x,
        rect.x + nuo_ui_primitives::design::COMPOSER_PROMPT_PREFIX_COLS as u16 + trigger_col as u16
    );
}

#[test]
fn completion_anchor_vertical_stays_at_composer_top_for_row_zero() {
    let rect = graticule::Rect::new(0, 10, 80, 4);
    let input = "hello @skill";
    let anchor = completion_anchor(input, input.len(), rect, 0, CompletionKind::Path);
    assert_eq!(anchor.y, rect.y);
}

#[test]
fn completion_anchor_vertical_accounts_for_scroll() {
    let rect = graticule::Rect::new(0, 10, 80, 5); // visible text lines = 5 - 3 = 2
    let input = "row 0\nrow 1\nrow 2\nrow 3 @trigger";
    // With scroll offset 2, row 3 is visible at visible row 1 (3 - 2 = 1).
    let anchor = completion_anchor(input, input.len(), rect, 2, CompletionKind::Path);
    assert_eq!(
        anchor.y,
        rect.y + nuo_ui_primitives::design::COMPOSER_TEXT_ROW_OFFSET + 1
    );
}

#[test]
fn completion_menu_renders_immediately_above_multiline_anchor() {
    let theme = Theme::default();
    let completions = vec![crate::shell::completion::Completion::whole_input(
        "@skill:skill-creator",
        "Skill Creator",
        20,
    )];
    let mut terminal = graticule::TestTerminal::new(80, 20);
    let anchor = graticule::Rect::new(10, 15, 1, 1);
    terminal.draw(|f| {
        let mut layout_map = LayoutMap::new();
        crate::shell::chrome::draw_completion_menu(
            f,
            &mut layout_map,
            None,
            &completions,
            Some(0),
            anchor,
            &theme,
        );
    });
    let buf = terminal.buffer();
    // Menu height is 1, so it must render at row anchor.y - 1 = 14.
    assert_eq!(
        buf.get(10, 14).map(|c| c.style.bg),
        Some(theme.brand()),
        "popup must render at row 14, immediately above anchor row 15"
    );
    // Row 9 (where the old composer top would have placed it) must NOT have the popup.
    assert_ne!(
        buf.get(10, 9).map(|c| c.style.bg),
        Some(theme.brand()),
        "popup must not be placed at old composer top"
    );
}

#[test]
fn completion_menu_flips_below_when_space_above_is_insufficient() {
    let theme = Theme::default();
    let completions = vec![
        crate::shell::completion::Completion::whole_input("/one", "One", 4),
        crate::shell::completion::Completion::whole_input("/two", "Two", 4),
    ];
    let mut terminal = graticule::TestTerminal::new(80, 10);
    // Anchor at row 1: space above is 1, but menu_height is 2.
    // Space below is (10 - 2) = 8 >= 2, so it flips below to anchor.bottom() = 2.
    let anchor = graticule::Rect::new(2, 1, 1, 1);
    terminal.draw(|f| {
        let mut layout_map = LayoutMap::new();
        crate::shell::chrome::draw_completion_menu(
            f,
            &mut layout_map,
            None,
            &completions,
            Some(0),
            anchor,
            &theme,
        );
    });
    let buf = terminal.buffer();
    assert_eq!(
        buf.get(2, 2).map(|c| c.style.bg),
        Some(theme.brand()),
        "popup must flip below to row 2 when space above is insufficient"
    );
}

// resolved `/command` highlight tests

#[test]
fn resolved_slash_len_matches_builtin_command_without_args() {
    assert_eq!(
        resolved_slash_command_len("/models", &test_command_catalog()),
        Some(7)
    );
    assert_eq!(
        resolved_slash_command_len("/stats", &test_command_catalog()),
        Some(6)
    );
    assert_eq!(
        resolved_slash_command_len("/trace", &test_command_catalog()),
        Some(6)
    );
}

#[test]
fn resolved_slash_len_covers_only_the_command_token_not_args() {
    // `/permissions clear` — only `/permissions` (12 bytes) is the resolved
    // command; the argument tail is excluded so the accent stops at the token.
    assert_eq!(
        resolved_slash_command_len("/permissions clear", &test_command_catalog()),
        Some(12)
    );
}

#[test]
fn resolved_slash_len_matches_custom_command() {
    let customs = vec![("/deploy".to_string(), "Deploy the app".to_string())];
    let catalog = nuo_server::composition::startup::command_catalog(&customs);
    assert_eq!(
        resolved_slash_command_len("/deploy prod", &catalog),
        Some(7)
    );
}

#[test]
fn resolved_slash_len_rejects_partial_prefix_and_unknown_commands() {
    // A bare `/` or an in-progress prefix is not yet a command.
    let catalog = test_command_catalog();
    assert_eq!(resolved_slash_command_len("/", &catalog), None);
    assert_eq!(resolved_slash_command_len("/cle", &catalog), None);
    assert_eq!(resolved_slash_command_len("/not-a-command", &catalog), None);
    // Trigger words steer to a command but are NOT commands themselves, so
    // they never earn the resolved-command accent.
    assert_eq!(resolved_slash_command_len("/clear", &catalog), None);
    assert_eq!(resolved_slash_command_len("/reset", &catalog), None);
    assert_eq!(resolved_slash_command_len("/continue", &catalog), None);
    // Plain prose and `@` mentions never highlight.
    assert_eq!(resolved_slash_command_len("hello", &catalog), None);
    assert_eq!(resolved_slash_command_len("@src/main.rs", &catalog), None);
}

/// Anti-drift: the popup and the dispatcher must agree on the vocabulary.
///
/// They diverged for real. The TUI kept a hand-written copy of the catalog, and
/// by the time it was measured it had lost `/quotas` (a built-in the dispatcher
/// admits and the menu could not complete), was missing five
/// aliases the server resolves (`/auto`, `/yolo`, `/session`, `/unconfine`,
/// `/unconfined`), and carried a `/setup` alias the server could not dispatch at
/// all. Nothing could catch that: the two lists had no shared owner.
///
/// There is one owner now (`nuo_server::composition::startup::command_catalog`). This pins
/// the consequence in both directions — every advertised name is admitted, and
/// every admitted command is advertised.
#[test]
fn completion_catalog_matches_the_dispatchers_vocabulary() {
    let catalog = test_command_catalog();
    assert!(
        !catalog.commands.is_empty(),
        "a client with an empty catalog cannot complete a command"
    );
    for spec in &catalog.commands {
        assert!(
            nuo_server::composition::startup::BuiltinCmd::from_slash(&spec.name).is_some(),
            "client advertises {} but the dispatcher does not admit it",
            spec.name
        );
    }
    for alias in &catalog.aliases {
        assert!(
            nuo_server::composition::startup::BuiltinCmd::from_slash(&alias.name).is_some(),
            "client advertises alias {} that the dispatcher does not resolve",
            alias.name
        );
    }
    // Every executable built-in is completable: a command you cannot discover
    // from the menu does not exist for practical purposes.
    for (name, _) in nuo_server::composition::startup::BuiltinCmd::ALL {
        assert!(
            catalog.recognizes(name),
            "built-in {name} is missing from the completion catalog"
        );
    }
}

/// The anchor pass is what makes "popup visible ⇒ first row selected" true:
/// with no prior highlight it seeds `Some(0)`, so the band, the details
/// flyout, and a plain Enter/Tab all land on the first candidate without
/// any prior ↓.
#[test]
fn anchor_seeds_the_first_candidate_when_the_menu_opens() {
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "/se".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    assert!(app.composer.suggestion_index.is_none());
    let completions = app.completions();
    assert!(!completions.is_empty(), "`/se` should have candidates");
    app.anchor_completion_selection(&completions);
    assert_eq!(
        app.composer.suggestion_index,
        Some(0),
        "a freshly opened menu must start highlighted on its first row"
    );
}

/// A visible menu keeps exactly one highlighted row even when the candidate
/// list shrinks under a stale index: the highlight clamps into range rather
/// than pointing past the list (which would render no band and no flyout).
#[test]
fn anchor_clamps_a_stale_highlight_into_range() {
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "/se".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    let count = completions.len();
    // Simulate a stale index from a wider list (e.g. a refine filtered
    // candidates away between keystrokes).
    app.composer.suggestion_index = Some(count + 5);
    app.anchor_completion_selection(&completions);
    assert_eq!(
        app.composer.suggestion_index,
        Some(count - 1),
        "an out-of-range highlight must clamp to the last candidate"
    );
}

/// A resolved composer (the text exactly equals a candidate) renders no
/// menu, so the anchor must clear the highlight — otherwise a lingering
/// index would keep Enter/Tab committing a command the user cannot see.
#[test]
fn anchor_clears_the_highlight_when_no_menu_is_rendered() {
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "/threads".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    // `/threads` is a real command: its exact match is the composer text.
    assert!(
        completions
            .iter()
            .any(|c| c.label == app.composer.input && c.replace_end == app.composer.input.len()),
        "`/threads` should be among its own candidates"
    );
    app.composer.suggestion_index = Some(0);
    app.anchor_completion_selection(&completions);
    assert_eq!(
        app.composer.suggestion_index, None,
        "no rendered menu must mean no highlight"
    );
}

/// Tab's re-open gesture keys off trigger text that survived Esc: a partial
/// slash command qualifies, a resolved exact command does not (its popup is
/// hidden on purpose), and plain prose never does.
#[test]
fn completion_trigger_text_present_matches_the_composer_state() {
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "/th".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    assert!(app.completion_trigger_text_present());
    app.composer.input = "/threads".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    assert!(
        !app.completion_trigger_text_present(),
        "a resolved exact command must not offer a re-open"
    );
    app.composer.input = "plain prose".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    assert!(!app.completion_trigger_text_present());
}

/// The Esc → Tab round trip, driven through the same `App` state the action
/// arms mutate (`CloseCompletion` latches the dismissal + clears the
/// highlight; `ReopenCompletion` drops the latch; the loop's anchor pass
/// re-seeds the highlight). After the round trip the menu must be visible
/// **and** carry a highlighted row again — the state the renderer needs to
/// paint the band and the details flyout.
#[test]
fn esc_then_tab_round_trip_restores_a_highlighted_menu() {
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "/se".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();

    // Frame 1: menu opens, anchor seeds the first candidate.
    let completions = app.completions();
    app.anchor_completion_selection(&completions);
    assert_eq!(app.composer.suggestion_index, Some(0));
    assert!(!app.composer.completion_dismissed);

    // Esc (CloseCompletion arm): popup hidden, highlight dropped.
    app.composer.suggestion_index = None;
    app.composer.completion_dismissed = true;
    assert!(app.completion_trigger_text_present());

    // Tab (ReopenCompletion arm): latch dropped, then the loop's post-
    // dispatch anchor re-derives candidates and re-seeds the highlight.
    app.composer.completion_dismissed = false;
    let completions = app.completions();
    app.anchor_completion_selection(&completions);
    assert_eq!(
        app.composer.suggestion_index,
        Some(0),
        "the reopened menu must land already selected"
    );
}

#[test]
fn mention_range_detects_inline_after_whitespace() {
    // `look at @src`: the `@` follows a space, so the range starts at the
    // `@` and ends at the cursor.
    assert_eq!(mention_range_at("look at @src", 12), Some((8, 12)));
}

#[test]
fn mention_range_rejects_email_style_at() {
    // `user@host` — the char before `@` is non-whitespace, so no mention.
    assert_eq!(mention_range_at("user@host", 9), None);
}

#[test]
fn mention_range_rejects_whitespace_between_at_and_cursor() {
    // `@src foo`: the cursor sits after a space, walking back crosses
    // whitespace before reaching `@`, so no mention.
    assert_eq!(mention_range_at("@src foo", 8), None);
}

#[test]
fn mention_range_rejects_cursor_before_at() {
    // Cursor before the `@`: nothing to walk back to.
    assert_eq!(mention_range_at("look @src", 4), None);
}

#[test]
fn mention_range_handles_multibyte_before_at() {
    // `😀😁 @x` — the `@` is preceded by an ASCII space, so we detect it
    // even when multibyte chars appear earlier in the input.
    let s = "😀😁 @x";
    // Byte offset of the cursor at end (after `x`).
    let cursor_byte = s.len();
    let at_byte = s.find('@').unwrap();
    assert_eq!(
        mention_range_at(s, cursor_byte),
        Some((at_byte, cursor_byte))
    );
}

/// `Shift+D` on a custom provider must STAGE the deletion (open the confirm
/// overlay with default focus = Cancel) rather than deleting immediately. This
/// is the core guarantee of the new confirm overlay: `stage_provider_delete`
/// only mutates overlay state — it never enqueues an `AgentRequest` (that is
/// `confirm_provider_delete`'s job).
#[test]
fn delete_provider_stages_overlay_without_deleting() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_dialog(crate::shell::surfaces::DialogKind::Connections);
    let custom = |id: &str| nuo_protocol::ProviderPickerRow {
        id: id.to_string(),
        name: id.to_string(),
        model: "m".to_string(),
        models: vec!["m".to_string()],
        model_info: Vec::new(),
        builtin: false,
        protocol: String::new(),
        base_url: String::new(),
        key_ready: true,
        provider: String::new(),
        headers: Default::default(),
        last_used_ms: None,
        auth: Default::default(),
    };
    app.surfaces.provider_picker = nuo_protocol::ProviderPickerSnapshot {
        default_id: "my-custom".to_string(),
        rows: vec![custom("my-custom")],
    };
    app.surfaces.modal_index = 0;

    app.stage_provider_delete();

    // The deletion is staged, not dispatched.
    assert_eq!(
        app.surfaces.pending_provider_delete.as_deref(),
        Some("my-custom"),
        "Shift+D stages the provider id without deleting"
    );
    // Default focus is Cancel (the safe choice) so a reflexive Enter cancels.
    assert_eq!(
        app.surfaces.provider_delete_focus,
        crate::shell::ProviderDeleteChoice::Cancel,
        "confirm overlay defaults to Cancel focus"
    );
}

/// Built-in providers are not deletable: `Shift+D` on one is a no-op (the
/// overlay must not open, nothing staged).
#[test]
fn delete_provider_ignores_builtin() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.open_dialog(crate::shell::surfaces::DialogKind::Connections);
    let builtin = |id: &str| nuo_protocol::ProviderPickerRow {
        id: id.to_string(),
        name: id.to_string(),
        model: "m".to_string(),
        models: vec!["m".to_string()],
        model_info: Vec::new(),
        builtin: true,
        protocol: String::new(),
        base_url: String::new(),
        key_ready: true,
        provider: String::new(),
        headers: Default::default(),
        last_used_ms: None,
        auth: Default::default(),
    };
    app.surfaces.provider_picker = nuo_protocol::ProviderPickerSnapshot {
        default_id: "kimi-code".to_string(),
        rows: vec![builtin("kimi-code")],
    };
    app.surfaces.modal_index = 0;

    app.stage_provider_delete();

    assert!(
        app.surfaces.pending_provider_delete.is_none(),
        "built-in provider is never staged for deletion"
    );
}

#[test]
fn accept_slash_completion_does_not_append_trailing_space() {
    // Accepting a slash-command completion must splice the bare label with
    // NO trailing space. A trailing `/pursue ` would immediately match the
    // subcommand prefix and re-trigger the completion menu — the opposite
    // of "Enter/Tab finishes the completion". The user opts into subcommand
    // discovery by typing a space themselves.
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "/thr".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    let idx = completions
        .iter()
        .position(|c| c.label == "/threads")
        .expect("/threads in candidates");
    app.accept_completion(idx);
    // The label is spliced verbatim — no trailing space.
    assert_eq!(app.composer.input, "/threads");
    assert_eq!(app.composer.cursor_position, "/threads".chars().count());
    // A slash accept is a terminal commit: the popup must stay hidden and
    // no subcommand menu may fire. This holds for BOTH Tab and Enter since
    // both route through accept_completion for slash commands.
    assert!(
        app.composer.completion_dismissed,
        "slash accept must latch dismissal"
    );
    assert!(app.composer.suggestion_index.is_none(), "highlight cleared");
    assert!(
        app.completions()
            .iter()
            .all(|c| !c.label.starts_with("/pursue ")),
        "subcommand menu must not fire after accepting a slash completion"
    );
}

#[test]
fn accept_path_dir_completion_stays_live_for_descend() {
    // Two-stage completion: bare `@` offers `@file:` (and `@skill:`).
    // Accepting `@file:` stays live and descends into Stage 2 project files/dirs.
    // Further accepting `@file:src/` stays live and descends into directory contents.
    let (mut app, _tmp) = app_in_tempdir(&["src/main.rs", "src/util.rs"], &["src"]);
    app.composer.input = "@".to_string();
    app.composer.cursor_position = 1;
    let completions = app.completions();
    // Stage 1: namespace candidate `@file:`.
    let file_ns_idx = completions
        .iter()
        .position(|c| c.label == "@file:")
        .expect("@file: namespace in Stage 1 candidates");
    app.accept_completion(file_ns_idx);
    assert!(
        !app.composer.completion_dismissed,
        "namespace accept must stay live for Stage 2"
    );
    assert_eq!(app.composer.input, "@file:");

    // Stage 2: directory candidate (`@file:src/`).
    let completions = app.completions();
    let dir_idx = completions
        .iter()
        .position(|c| c.label == "@file:src/")
        .expect("src/ directory in Stage 2 candidates");
    app.accept_completion(dir_idx);
    // Directory accept must NOT latch dismissal — descend continues.
    assert!(
        !app.composer.completion_dismissed,
        "directory accept must stay live for descend"
    );
    assert_eq!(app.composer.input, "@file:src/");

    // Stage 2: file candidate (`@file:src/main.rs`).
    let completions = app.completions();
    let file_idx = completions
        .iter()
        .position(|c| c.label == "@file:src/main.rs")
        .expect("src/main.rs in directory candidates");
    app.accept_completion(file_idx);
    assert!(
        app.composer.completion_dismissed,
        "terminal file accept must latch dismissal"
    );
    assert_eq!(app.composer.input, "@file:src/main.rs ");
}

#[test]
fn two_stage_skill_completion_descends_and_terminates() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.composer.input = "@".to_string();
    app.composer.cursor_position = 1;
    let completions = app.completions();
    let skill_ns_idx = completions
        .iter()
        .position(|c| c.label == "@skill:")
        .expect("@skill: in Stage 1 candidates");

    // Accepting @skill: is a drilldown into Stage 2:
    app.accept_completion(skill_ns_idx);
    assert!(
        !app.composer.completion_dismissed,
        "@skill: namespace accept must stay live for Stage 2 skills"
    );
    assert_eq!(app.composer.input, "@skill:");

    // Simulate backend skill arrival for Stage 2
    let item = nuo_tool::InputCompletion {
        label: "@skill:rust-expert".to_string(),
        description: "Expert Rust developer".to_string(),
        insert_text: "@skill:rust-expert ".to_string(),
        replace_start: 0,
        replace_end: 7,
        kind: nuo_tool::InputCompletionKind::PathExplicit,
        alias_of: None,
        command: None,
    };
    app.apply_backend_completions(
        0,
        app.composer.input.clone(),
        app.composer.cursor_position,
        vec![item],
    );

    let completions = app.completions();
    assert_eq!(completions.len(), 1);
    assert_eq!(completions[0].label, "@skill:rust-expert");

    // Accepting a terminal skill item completes and dismisses
    app.accept_completion(0);
    assert_eq!(app.composer.input, "@skill:rust-expert ");
    assert!(
        app.composer.completion_dismissed,
        "terminal skill accept must latch dismissal"
    );
}

#[test]
fn bare_at_query_does_not_pass_through_to_stage2_content() {
    // Typing `@wright` (no namespace committed) must NOT surface any
    // Stage-2 skill/file content. The server engine returns nothing for a bare
    // query that is not a namespace prefix; the composer mirrors that.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.composer.input = "@wright".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();

    let completions = app.completions();
    assert!(
        completions.is_empty(),
        "bare @wright must not leak Stage-2 content, got {:?}",
        completions.iter().map(|c| &c.label).collect::<Vec<_>>()
    );

    // Stage-2 content IS reachable — but only after the namespace is committed.
    app.composer.input = "@skill:wright".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let item = nuo_tool::InputCompletion {
        label: "@skill:wright-plan-authoring".to_string(),
        description: "Author and write wright plan.toml manifests".to_string(),
        insert_text: "@skill:wright-plan-authoring ".to_string(),
        replace_start: 0,
        replace_end: app.composer.input.chars().count(),
        kind: nuo_tool::InputCompletionKind::PathExplicit,
        alias_of: None,
        command: None,
    };
    app.apply_backend_completions(
        0,
        app.composer.input.clone(),
        app.composer.cursor_position,
        vec![item],
    );

    let completions = app.completions();
    assert_eq!(completions.len(), 1);
    assert_eq!(completions[0].label, "@skill:wright-plan-authoring");

    app.accept_completion(0);
    assert_eq!(app.composer.input, "@skill:wright-plan-authoring ");
    assert!(
        app.composer.completion_dismissed,
        "accepting a terminal skill completion must latch dismissal"
    );
}

#[test]
fn accept_path_file_completion_is_terminal_and_formats_canonical() {
    // Project file accepts are terminal canonical mentions: selecting a file
    // formats it as `@file:path `, appends a trailing space, and latches
    // the dismissal flag so the popup stays closed while typing resumes.
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    app.composer.input = "@file:Ca".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let completions = app.completions();
    let idx = completions
        .iter()
        .position(|c| c.label == "@file:Cargo.toml")
        .expect("Cargo.toml in candidates");
    app.accept_completion(idx);
    // Canonical entity mention format `@file:... `
    assert_eq!(app.composer.input, "@file:Cargo.toml ");
    assert!(
        app.composer.completion_dismissed,
        "file accept must be terminal (latch dismissal)"
    );
}

#[test]
fn accept_path_file_completion_inline_preserves_surrounding_text() {
    // An inline `@mention` mid-sentence: accepting a file formats it as `@file:path`
    // and splices the canonical mention in place, preserving surrounding prose.
    let (mut app, _tmp) = app_in_tempdir(&["Cargo.toml"], &[]);
    // Cursor sits right after the `@file:Cargo` token, inside the mention.
    // `look at @file:Cargo please`: `look at ` is 8 chars, `@file:Cargo` is 11 → cursor
    // at char index 19 sits just past the `o`.
    app.composer.input = "look at @file:Cargo please".to_string();
    app.composer.cursor_position = 19;
    let completions = app.completions();
    let idx = completions
        .iter()
        .position(|c| c.label == "@file:Cargo.toml")
        .expect("Cargo.toml in candidates");
    app.accept_completion(idx);
    // Replaced with canonical @file: mention; trailing `please` is preserved.
    assert_eq!(app.composer.input, "look at @file:Cargo.toml please");
}

/// Esc back-out must respect modal hierarchy: a drill-in sub-page backs out to
/// its parent view *before* any close/quit logic runs. Regression for a bug
/// where pressing Esc in the `Sessions › Info` sub-view at startup
/// (`startup_overlay` armed) quit the program instead of returning to the
/// sessions list — because the startup-quit check was ordered before the
/// sub-page back-out check. This mirrors the event loop's `CloseModal` arm
/// ordering exactly (deepest level first).
#[test]
fn esc_in_session_info_subpage_backs_out_before_quit_or_close() {
    use std::sync::atomic::Ordering;

    let (mut app, _tmp) = app_in_tempdir(&[], &[]);

    // The user is in the Sessions › Info sub-view at startup: both the startup
    // gate AND the info drill-in are active. Esc must back out to the list,
    // NOT quit.
    app.surfaces.startup_overlay = crate::shell::StartupOverlay::SessionsPicker;
    app.open_dialog(crate::shell::surfaces::DialogKind::Sessions);
    app.surfaces
        .surfaces
        .dlg_mut::<crate::shell::surfaces::SessionsDialog>()
        .info_detail = true;
    app.session.session_detail = Some(nuo_protocol::ThreadDetail {
        id: "x".to_string(),
        ..Default::default()
    });
    assert!(!app.link.should_quit.load(Ordering::SeqCst));

    // Mirror the CloseModal arm's ordering (deepest level wins).
    let quit = if app.active_dialog() == Some(crate::shell::surfaces::DialogKind::Sessions)
        && app
            .surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::SessionsDialog>()
            .info_detail
    {
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::SessionsDialog>()
            .info_detail = false;
        app.session.session_detail = None;
        app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::SessionsDialog>()
            .info_scroll = 0;
        false
    } else if app.surfaces.startup_overlay == crate::shell::StartupOverlay::SessionsPicker
        && app.active_dialog() == Some(crate::shell::surfaces::DialogKind::Sessions)
    {
        app.link.should_quit.store(true, Ordering::SeqCst);
        true
    } else {
        false
    };
    assert!(!quit, "Esc from Info backs out to the list, never quits");
    assert!(
        !app.surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::SessionsDialog>()
            .info_detail,
        "sub-view cleared — back on the list"
    );
    assert!(
        !app.link.should_quit.load(Ordering::SeqCst),
        "program did not quit"
    );

    // Now the list is showing (still at startup). A second Esc DOES quit, since
    // there is no deeper sub-view left.
    let quit = if app.active_dialog() == Some(crate::shell::surfaces::DialogKind::Sessions)
        && app
            .surfaces
            .surfaces
            .dlg_mut::<crate::shell::surfaces::SessionsDialog>()
            .info_detail
    {
        false
    } else if app.surfaces.startup_overlay == crate::shell::StartupOverlay::SessionsPicker
        && app.active_dialog() == Some(crate::shell::surfaces::DialogKind::Sessions)
    {
        app.link.should_quit.store(true, Ordering::SeqCst);
        true
    } else {
        false
    };
    assert!(quit, "Esc from the startup list quits the program");
    assert!(app.link.should_quit.load(Ordering::SeqCst));
}

/// Ctrl+C at the `nuo attach` startup picker must quit the program — the
/// same as Esc and an outside click — NOT drop into an empty session. Regression
/// for a bug where Ctrl+C closed the picker (cleared the overlay stack) but never set
/// `should_quit`, so the user landed in a bare empty chat (which a stray
/// `/models` then persisted as an empty-session file). Mirrors the event loop's
/// `CtrlC` arm ordering.
#[test]
fn ctrl_c_at_startup_picker_quits_instead_of_dropping_to_empty_session() {
    use std::sync::atomic::Ordering;

    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.surfaces.startup_overlay = crate::shell::StartupOverlay::SessionsPicker;
    app.open_dialog(crate::shell::surfaces::DialogKind::Sessions);
    assert!(!app.link.should_quit.load(Ordering::SeqCst));

    // Mirror the CtrlC arm: startup_overlay + Sessions → quit (not modal-close).
    // (Selection copy is skipped — no selection in a modal.)
    let quit = if app.surfaces.startup_overlay == crate::shell::StartupOverlay::SessionsPicker
        && app.active_dialog() == Some(crate::shell::surfaces::DialogKind::Sessions)
    {
        app.link.should_quit.store(true, Ordering::SeqCst);
        true
    } else if app.surfaces.surfaces.active_overlay().is_some() && app.active_sheet().is_none() {
        app.reset_to_thread();
        false
    } else if app.active_sheet().is_some() {
        app.dismiss_sheet();
        false
    } else {
        false
    };
    assert!(quit, "Ctrl+C at the startup picker quits");
    assert!(
        app.link.should_quit.load(Ordering::SeqCst),
        "program quits, does not drop into an empty session"
    );
    // The modal was NOT merely closed (which is what created the empty-session
    // trap): should_quit is set, so the loop exits.
    assert!(app.active_dialog().is_some(), "quit path wins over close");
}

/// `nuo dashboard` opens the session dashboard (`Modal::Host`) over a
/// carrier session at startup. The user asked for a dashboard, not a
/// thread, so leaving the screen must quit the whole TUI — the
/// dashboard is the app while it is open. These tests lock the exits:
///
/// 1. The scene-exit verb (`C-x w` / `q` → `CloseTab`) quits
///    immediately when it would otherwise demote the dashboard to a carrier
///    thread the user never asked for. **Esc is not an exit** — it only
///    unwinds scene-local sub-layers.
/// 2. Ctrl+C follows the app-wide double-press contract: first press arms
///    the 2s quit window WITHOUT closing the dashboard, second press quits.
///    Regression: Ctrl+C used to hit the generic modal-close arm and drop
///    the user into the carrier thread.
/// 3. Ctrl+C never lands in the thread even after the arm expires —
///    pressing again re-arms rather than closing.
#[test]
fn esc_at_startup_dashboard_steps_back_and_the_scene_exit_quits() {
    use std::sync::atomic::Ordering;

    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.surfaces.startup_overlay = crate::shell::StartupOverlay::Dashboard;
    app.switch_scene(crate::shell::surfaces::SceneKind::Dashboard);
    assert!(!app.link.should_quit.load(Ordering::SeqCst));

    // Esc from the dashboard itself (no preview/prompt sub-layer open) is a
    // spent gesture: scene-local, so nothing happens and nothing quits.
    // Routed through the real pipeline — the Dashboard scene's Esc arm.
    let action = crate::shell::input::route_event_motion(
        graticule::event::Event::Key(graticule::event::KeyEvent::new(
            graticule::event::KeyCode::Esc,
            graticule::event::KeyModifiers::NONE,
        )),
        &mut String::new(),
        &mut 0,
        &mut crate::shell::composer_grid::CaretMotion::default(),
        crate::shell::input::Dispatch {
            scene: crate::shell::surfaces::SceneKind::Dashboard,
            ..Default::default()
        },
        &crate::shell::modal_keys::ModalKeys::default(),
        &crate::shell::sheet::SheetKeys::default(),
        &crate::shell::session::SceneKeys::default(),
        &mut nuo_view::model::selection::SelectionDrag::default(),
    );
    assert_eq!(
        action,
        crate::shell::input::InputAction::SceneBack,
        "Esc on a scene is a scene-local step back"
    );
    app.scene_back();
    assert!(
        !app.link.should_quit.load(Ordering::SeqCst),
        "Esc never exits a scene, standalone or not"
    );
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Dashboard,
        "Esc left the dashboard untouched"
    );

    // The scene-exit verb (what `C-x w` / `q` dispatch to) quits the TUI
    // rather than demoting the dashboard to the carrier thread. The
    // handler is `if !quit_standalone_scene_at_startup(app) { app.close_scene() }`,
    // so a `true` here means the scene was never left.
    assert!(crate::shell::event_loop::host_test_shims::quit_standalone_scene_at_startup(&mut app));
    assert!(
        app.link.should_quit.load(Ordering::SeqCst),
        "the scene-exit verb quits the TUI"
    );
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Dashboard,
        "quit path never demotes the dashboard to a thread"
    );
}

#[test]
fn ctrl_c_at_startup_dashboard_arms_then_quits_never_opens_chat() {
    use std::sync::atomic::Ordering;

    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.surfaces.startup_overlay = crate::shell::StartupOverlay::Dashboard;
    app.switch_scene(crate::shell::surfaces::SceneKind::Dashboard);
    let (copy_tx, _copy_rx) = mpsc::unbounded_channel();
    let copy_pending = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    // First Ctrl+C: arms the quit window, dashboard stays open.
    super::event_loop::handle_ctrl_c(&mut app, "test-session", &copy_tx, &copy_pending);
    assert!(app.ctrl_c_armed(), "first Ctrl+C arms the quit window");
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Dashboard,
        "dashboard stays open"
    );
    assert!(!app.link.should_quit.load(Ordering::SeqCst));

    // Second Ctrl+C inside the window: quit, not a drop into the chat.
    super::event_loop::handle_ctrl_c(&mut app, "test-session", &copy_tx, &copy_pending);
    assert!(
        app.link.should_quit.load(Ordering::SeqCst),
        "double Ctrl+C exits the whole TUI"
    );
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Dashboard,
        "the exit never demotes the dashboard to the thread"
    );
}

#[test]
fn ctrl_c_at_startup_dashboard_after_window_expires_rearms_not_opens_chat() {
    use std::sync::atomic::Ordering;

    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.surfaces.startup_overlay = crate::shell::StartupOverlay::Dashboard;
    app.switch_scene(crate::shell::surfaces::SceneKind::Dashboard);
    let (copy_tx, _copy_rx) = mpsc::unbounded_channel();
    let copy_pending = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    // First press arms; simulate the window lapsing (wall-clock deadline).
    super::event_loop::handle_ctrl_c(&mut app, "test-session", &copy_tx, &copy_pending);
    app.arm_ctrl_c(Some(std::time::Instant::now()));

    // A press after the deadline re-arms instead of closing the dashboard.
    super::event_loop::handle_ctrl_c(&mut app, "test-session", &copy_tx, &copy_pending);
    assert!(app.ctrl_c_armed(), "the lapsed window re-arms");
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Dashboard
    );
    assert!(!app.link.should_quit.load(Ordering::SeqCst));
}

/// The in-session dashboard (`/dashboard` typed in a thread) keeps the
/// same double-Ctrl+C UX, and its second press is a non-destructive client
/// detach (ADR-0038 [INV-ACTION-02]) — loop exits without sending EndSession.
#[test]
fn ctrl_c_at_in_session_dashboard_double_press_detaches() {
    use std::sync::atomic::Ordering;

    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let (tx, mut rx) = mpsc::unbounded_channel();
    app.link.tx = tx;
    app.surfaces.startup_overlay = crate::shell::StartupOverlay::None;
    app.switch_scene(crate::shell::surfaces::SceneKind::Dashboard);
    let (copy_tx, _copy_rx) = mpsc::unbounded_channel();
    let copy_pending = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    super::event_loop::handle_ctrl_c(&mut app, "test-session", &copy_tx, &copy_pending);
    super::event_loop::handle_ctrl_c(&mut app, "test-session", &copy_tx, &copy_pending);
    assert!(
        rx.try_recv().is_err(),
        "double Ctrl+C detaches the client without sending EndSession (ADR-0038)"
    );
    assert!(!app.link.should_quit.load(Ordering::SeqCst));
}

/// The dashboard's inline prompt (`p` / `n`) borrows the composer buffer.
/// Ctrl+C with text staged there clears it first without arming quit;
/// exiting requires two additional presses on an empty prompt.
#[test]
fn ctrl_c_at_dashboard_inline_prompt_clears_text_before_arming() {
    use std::sync::atomic::Ordering;

    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.surfaces.startup_overlay = crate::shell::StartupOverlay::Dashboard;
    app.switch_scene(crate::shell::surfaces::SceneKind::Dashboard);
    app.surfaces.host_prompting = true;
    app.surfaces.host_prompt_new = true;
    app.composer.input = "refactor the parser".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let (copy_tx, _copy_rx) = mpsc::unbounded_channel();
    let copy_pending = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    // First press: clears staged text, does NOT arm quit
    super::event_loop::handle_ctrl_c(&mut app, "test-session", &copy_tx, &copy_pending);
    assert!(
        app.composer.input.is_empty(),
        "the staged task text is cleared"
    );
    assert!(
        !app.ctrl_c_armed(),
        "clearing text does not arm the quit window"
    );
    assert_eq!(app.surfaces.copy_toast_message, "input cleared");
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Dashboard,
        "the dashboard stays open"
    );
    assert!(
        app.surfaces.host_prompting,
        "the prompt itself stays mounted"
    );

    // Second press (input now empty): arms quit window
    super::event_loop::handle_ctrl_c(&mut app, "test-session", &copy_tx, &copy_pending);
    assert!(
        app.ctrl_c_armed(),
        "first press with empty input arms the quit window"
    );
    assert!(!app.link.should_quit.load(Ordering::SeqCst));

    // Third press: inside armed window quits
    super::event_loop::handle_ctrl_c(&mut app, "test-session", &copy_tx, &copy_pending);
    assert!(app.link.should_quit.load(Ordering::SeqCst));
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Dashboard
    );
}

#[test]
fn ctrl_c_at_composer_clears_text_without_arming_then_double_press_quits() {
    use crate::shell::event_loop::actions::ActionFlow;

    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let (tx, mut rx) = mpsc::unbounded_channel();
    app.link.tx = tx;
    app.composer.input = "draft query text".to_string();
    app.composer.cursor_position = app.composer.input.chars().count();
    let (copy_tx, _copy_rx) = mpsc::unbounded_channel();
    let copy_pending = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    // First Ctrl+C: clears input only; does NOT arm quit.
    let flow = super::event_loop::handle_ctrl_c(&mut app, "test-session", &copy_tx, &copy_pending);
    assert_eq!(flow, ActionFlow::Handled);
    assert!(app.composer.input.is_empty(), "input was cleared");
    assert!(!app.ctrl_c_armed(), "clearing text must not arm quit");
    assert_eq!(app.surfaces.copy_toast_message, "input cleared");

    // Second Ctrl+C: now input is empty, so this arms quit confirmation.
    let flow = super::event_loop::handle_ctrl_c(&mut app, "test-session", &copy_tx, &copy_pending);
    assert_eq!(flow, ActionFlow::Handled);
    assert!(app.ctrl_c_armed(), "press on empty input arms quit window");
    assert!(
        app.surfaces.copy_toast_until.is_none(),
        "copy toast cleared when armed"
    );

    // Third Ctrl+C: inside armed window -> ends session / exits.
    let flow = super::event_loop::handle_ctrl_c(&mut app, "test-session", &copy_tx, &copy_pending);
    assert_eq!(flow, ActionFlow::Exit);
    assert!(
        rx.try_recv().is_err(),
        "double Ctrl+C detaches the client without sending EndSession (ADR-0038)"
    );
}

#[tokio::test]
async fn ctrl_c_armed_cancelled_by_other_action() {
    use crate::shell::event_loop::UiRuntime;

    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let (tx, _rx) = mpsc::unbounded_channel();
    app.link.tx = tx;
    let runtime = UiRuntime::minimal_for_test();

    // Arm Ctrl+C
    app.arm_ctrl_c(Some(std::time::Instant::now() + App::CTRL_C_ARM_WINDOW));
    assert!(app.ctrl_c_armed());

    // Dispatch a non-CtrlC action, e.g. ScrollUp
    crate::shell::event_loop::actions::dispatch_action_for_test(
        &mut app,
        &runtime,
        crate::shell::input::InputAction::ScrollUp,
        "test-session",
    )
    .await;

    // Must be disarmed
    assert!(
        !app.ctrl_c_armed(),
        "typing or moving cursor must disarm quit"
    );
}

/// The double-Esc interrupt confirmation is a real wall-clock window, not a
/// frame counter. Regression: `esc_armed_ticks` decremented once per loop
/// iteration, but the loop wakes on every keystroke, mouse move, and stream
/// delta — far more often than its 100ms animation heartbeat — so the
/// intended ~2s window burned through in a few hundred milliseconds and the
/// "Esc again interrupts" toast vanished before a second press could land.
#[test]
fn esc_interrupt_window_is_wall_clock_not_frame_counted() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);

    // First press arms; the window must still be open well past the 20
    // iterations the old tick counter allowed at any wake rate.
    assert!(!app.esc_press(), "the first Esc only arms");
    assert!(app.esc_armed());
    // The viewed session's round is running, so the per-frame keep-alive
    // holds the window open regardless of how often the loop wakes.
    app.session
        .running_sessions
        .insert(app.session.current_session_id.clone());
    for _ in 0..100 {
        app.tick_esc_arm();
    }
    assert!(
        app.esc_armed(),
        "100 loop iterations (any wake rate) must not lapse a 2s window"
    );

    // The window is genuinely 2s, not "until the round ends".
    app.arm_esc(Some(std::time::Instant::now()));
    app.tick_esc_arm();
    assert!(!app.esc_armed(), "a lapsed deadline disarms");

    // A press after the lapse re-arms instead of firing a stale interrupt.
    assert!(!app.esc_press(), "the post-lapse press re-arms");
    assert!(app.esc_armed());
}

/// The armed Esc window's keep-alive must follow the *viewed* session's
/// running round — the same `running_sessions` predicate the keymap uses to
/// map Esc to an interrupt — never the runtime's global `is_responding`
/// flag. That flag is primary-only: a background view armed from its own
/// running round was disarmed on the very next frame because the primary
/// sat idle, which read as "the first press did nothing / the toast
/// flashed and disappeared".
/// The second Esc inside the window fires the interrupt and disarms; the
/// request targets the viewed session (`Interrupt`), and a third press re-arms rather than re-firing.
#[test]
fn esc_interrupt_fires_on_second_press_and_rearms_after() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let (tx, mut rx) = mpsc::unbounded_channel();
    app.link.tx = tx;
    app.session
        .running_sessions
        .insert(app.session.current_session_id.clone());

    // Main view: arm, then fire. Driven through the real dispatch arm so
    // the wire request (not just the state flip) is asserted.
    super::event_loop::handle_esc_interrupt(&mut app, super::event_loop::InterruptTarget::Primary);
    assert!(app.esc_armed(), "the first Esc arms the window");
    super::event_loop::handle_esc_interrupt(&mut app, super::event_loop::InterruptTarget::Primary);
    assert!(matches!(
        rx.try_recv().ok().and_then(|o| o.into_request()),
        Some(AgentRequest::Interrupt)
    ));
    assert!(!app.esc_armed(), "firing consumes the arm");

    // The next press starts a fresh confirmation instead of firing again.
    assert!(!app.esc_press());
    assert!(app.esc_armed());
    assert!(
        rx.try_recv().is_err(),
        "a third press must not send another interrupt"
    );
}

/// The Esc interrupt is **scene-scoped**: `Esc Esc` inside the
/// Subagent scene must interrupt only the viewed child — never the enclosing
/// primary round. Regression guard for the bug where the Subagent scene's Esc
/// borrowed the Conversation's `Interrupt` and stopped the outer round.
#[test]
fn subagent_scene_esc_interrupts_only_the_viewed_child() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let (tx, mut rx) = mpsc::unbounded_channel();
    app.link.tx = tx;

    // A running subagent task in the transcript, zoomed in. The primary
    // session is ALSO running — exactly the state where the old code leaked the
    // primary interrupt through the scene boundary.
    let task = TranscriptMessage::tool_step(
        "call_zoom",
        "spawn_agent",
        r#"{"description":"explore","prompt":"..."}"#,
    );
    app.threads.messages.push(task);
    app.session
        .running_sessions
        .insert(app.session.current_session_id.clone());
    app.enter_subagent("call_zoom".to_string());
    assert_eq!(
        app.current_scene(),
        crate::shell::surfaces::SceneKind::Subagent
    );
    assert!(app.focused_subagent_running(), "the zoomed child runs");

    // Arm + fire via the real dispatch arm.
    super::event_loop::handle_esc_interrupt(&mut app, super::event_loop::InterruptTarget::Subagent);
    assert!(app.esc_armed(), "the first Esc arms the window");
    super::event_loop::handle_esc_interrupt(&mut app, super::event_loop::InterruptTarget::Subagent);

    // The wire request is the child-scoped verb, carrying the zoomed call id —
    // NOT the primary `Interrupt`.
    match rx.try_recv().ok().and_then(|o| o.into_request()) {
        Some(AgentRequest::InterruptSubagent { call_id }) => assert_eq!(call_id, "call_zoom"),
        other => panic!("expected a subagent-scoped interrupt, got {other:?}"),
    }

    // The primary round is untouched: its queue is not blocked and the runtime
    // keeps its responding flag (the scene-scoped path deliberately skips the
    // session-level flip the chat paths perform).
    assert!(
        app.session
            .running_sessions
            .contains(&app.session.current_session_id),
        "the enclosing primary round must keep running"
    );
}

/// A finished viewed child under a still-running primary advertises no
/// interrupt: the Subagent scene's Esc is inert, and the armed window lapses
/// the moment that child settles. Completes the scene-scope guard above.
#[test]
fn finished_viewed_child_advertises_no_subagent_interrupt() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    let mut task = TranscriptMessage::tool_step(
        "call_done",
        "spawn_agent",
        r#"{"description":"explore","prompt":"..."}"#,
    );
    // Drive the step to a terminal state (the child finished).
    task.cancel_tool_step("call_done");
    app.threads.messages.push(task);
    // The primary round still runs.
    app.session
        .running_sessions
        .insert(app.session.current_session_id.clone());
    app.enter_subagent("call_done".to_string());

    assert!(
        !app.focused_subagent_running(),
        "a finished child is not running even while the primary is"
    );

    // The Esc interrupt arm is inert: no `InterruptSubagent`, so no wire verb.
    let action = crate::shell::session::resolve_scene_key(
        crate::shell::surfaces::SceneKind::Subagent,
        crate::shell::keymap::Key::ESC,
        &crate::shell::session::SceneKeys {
            is_responding: true, // primary running
            focused_subagent_running: app.focused_subagent_running(),
            ..Default::default()
        },
        &mut String::new(),
        &mut 0,
    );
    assert_eq!(
        action, None,
        "a finished viewed child owns no Esc arm; the primary interrupt must \
         not leak through the Subagent scene"
    );

    // An arm taken before the child settled lapses on the next frame's tick.
    app.arm_esc(Some(
        std::time::Instant::now() + std::time::Duration::from_secs(5),
    ));
    app.tick_esc_arm();
    assert!(
        !app.esc_armed(),
        "the armed window lapses once the viewed child settles, even while the \
         primary keeps running"
    );
}

#[test]
fn delete_input_selection_clears_buffer_and_selection() {
    let mut app = app_with_input_selection("hello world");
    assert!(app.delete_input_selection());
    assert_eq!(app.composer.input, "");
    assert_eq!(app.composer.cursor_position, 0);
    assert_eq!(app.threads.selection, SelectionState::None);
    // Second call is a no-op.
    assert!(!app.delete_input_selection());

    // Partial range deletion deletes only the selected slice.
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.composer.input = "hello world".to_string();
    app.threads.selection = SelectionState::Range {
        anchor: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            6,
        ),
        head: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            10,
        ),
    };
    assert!(app.delete_input_selection());
    assert_eq!(app.composer.input, "hello ");
    assert_eq!(app.composer.cursor_position, 6);
    assert_eq!(app.threads.selection, SelectionState::None);
}

#[test]
fn range_selection_left_arrow_breaks_selection_at_release_position() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.composer.input = "hello world".to_string();
    // Drag forward from 'w' (6) to 'd' (10/11): mouse released at 11.
    app.threads.selection = SelectionState::Range {
        anchor: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            6,
        ),
        head: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            11,
        ),
    };
    app.composer.cursor_position = 11;

    let action = relay_probe(&mut app, graticule::event::KeyCode::Left);
    assert!(matches!(
        action,
        Some(crate::shell::input::InputAction::None)
    ));
    assert_eq!(
        app.threads.selection,
        SelectionState::None,
        "selection must be cancelled"
    );
    assert_eq!(
        app.composer.cursor_position, 10,
        "caret steps left from release point 11"
    );

    // Backward drag: drag from 'd' (11) to 'w' (6): mouse released at 6.
    app.threads.selection = SelectionState::Range {
        anchor: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            11,
        ),
        head: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            6,
        ),
    };
    app.composer.cursor_position = 6;

    let action = relay_probe(&mut app, graticule::event::KeyCode::Left);
    assert!(matches!(
        action,
        Some(crate::shell::input::InputAction::None)
    ));
    assert_eq!(
        app.threads.selection,
        SelectionState::None,
        "selection must be cancelled"
    );
    assert_eq!(
        app.composer.cursor_position, 5,
        "caret steps left from release point 6"
    );
}

#[test]
fn range_selection_right_arrow_breaks_selection_at_release_position() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.composer.input = "hello world".to_string();
    // Backward drag: drag from 'd' (11) to 'w' (6): mouse released at 6.
    app.threads.selection = SelectionState::Range {
        anchor: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            11,
        ),
        head: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            6,
        ),
    };
    app.composer.cursor_position = 6;

    let action = relay_probe(&mut app, graticule::event::KeyCode::Right);
    assert!(matches!(
        action,
        Some(crate::shell::input::InputAction::None)
    ));
    assert_eq!(
        app.threads.selection,
        SelectionState::None,
        "selection must be cancelled"
    );
    assert_eq!(
        app.composer.cursor_position, 7,
        "caret steps right from release point 6"
    );
}

#[test]
fn range_selection_up_and_down_restore_caret_at_release_position() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.composer.input = "hello world".to_string();
    app.threads.selection = SelectionState::Range {
        anchor: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            11,
        ),
        head: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            6,
        ),
    };
    app.composer.cursor_position = 1; // stale

    let action = relay_probe(&mut app, graticule::event::KeyCode::Up);
    assert!(matches!(
        action,
        Some(crate::shell::input::InputAction::None)
    ));
    assert_eq!(app.threads.selection, SelectionState::None);
    assert_eq!(
        app.composer.cursor_position, 6,
        "↑ restores caret at release point"
    );
}

#[test]
fn range_selection_home_and_end_jump_to_selection_edges() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.composer.input = "hello world".to_string();
    app.threads.selection = SelectionState::Range {
        anchor: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            6,
        ),
        head: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            10,
        ),
    };

    let action = relay_probe(&mut app, graticule::event::KeyCode::Home);
    assert!(matches!(
        action,
        Some(crate::shell::input::InputAction::None)
    ));
    assert_eq!(app.threads.selection, SelectionState::None);
    assert_eq!(
        app.composer.cursor_position, 6,
        "Home jumps to start of range"
    );

    app.threads.selection = SelectionState::Range {
        anchor: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            6,
        ),
        head: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            10,
        ),
    };

    let action = relay_probe(&mut app, graticule::event::KeyCode::End);
    assert!(matches!(
        action,
        Some(crate::shell::input::InputAction::None)
    ));
    assert_eq!(app.threads.selection, SelectionState::None);
    assert_eq!(
        app.composer.cursor_position, 11,
        "End jumps to end of range"
    );
}

#[test]
fn range_selection_cjk_left_arrow_snaps_grapheme() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.composer.input = "你好世界".to_string();
    // Drag backwards from '界' (byte 9..12, char 3..4) to '好' (byte 3..6, char 1..2).
    // Mouse released at byte 3 (char 1).
    app.threads.selection = SelectionState::Range {
        anchor: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            12,
        ),
        head: nuo_view::model::layout::SemanticCursor::new(
            crate::shell::render::INPUT_MSG_IDX,
            0,
            3,
        ),
    };
    app.composer.cursor_position = 3;

    let action = relay_probe(&mut app, graticule::event::KeyCode::Left);
    assert!(matches!(
        action,
        Some(crate::shell::input::InputAction::None)
    ));
    assert_eq!(app.threads.selection, SelectionState::None);
    assert_eq!(
        app.composer.cursor_position, 0,
        "← steps left from char 1 to char 0"
    );
}

// Zero-Latency Two-Tier Completion & SWR Tests

#[test]
fn adr0162_slash_completions_are_synchronous_and_zero_latency() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.composer.input = "/m".to_string();
    app.composer.cursor_position = 2;

    // Zero-latency Tier 1: completions available immediately on frame 1
    let completions = app.completions();
    assert!(
        !completions.is_empty(),
        "Slash completions must be computed synchronously"
    );
    assert!(
        completions
            .iter()
            .any(|c| c.label.starts_with("/model") || c.label.starts_with("/m"))
    );

    // Keypress does not wipe backend state
    app.refresh_backend_completion_request();
    let completions_after_refresh = app.completions();
    assert_eq!(completions.len(), completions_after_refresh.len());
}

#[test]
fn adr0162_swr_retains_backend_completions_during_path_mention_typing() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.composer.input = "look at @src/".to_string();
    app.composer.cursor_position = app.composer.input.len();

    // Simulate backend response arriving for @src/
    let item = nuo_tool::InputCompletion {
        label: "src/main.rs".to_string(),
        description: "main entrypoint".to_string(),
        insert_text: "src/main.rs".to_string(),
        replace_start: 8,
        replace_end: 13,
        kind: nuo_tool::InputCompletionKind::PathFile,
        alias_of: None,
        command: None,
    };
    app.apply_backend_completions(
        0,
        app.composer.input.clone(),
        app.composer.cursor_position,
        vec![item],
    );

    assert_eq!(app.completions().len(), 1);

    // User types 'm' -> input becomes @src/m
    app.composer.input = "look at @src/m".to_string();
    app.composer.cursor_position = app.composer.input.len();
    app.refresh_backend_completion_request();

    // SWR: completions are retained during in-flight request, not dropped to 0
    let retained = app.completions();
    assert_eq!(
        retained.len(),
        1,
        "SWR must retain active completions during in-flight typing"
    );
}

#[test]
fn mid_paragraph_mention_completes_behind_multibyte_text() {
    // Regression: the composer caret is a *byte* offset, the completion wire
    // contract is a *scalar index*. Sending bytes where the backend reads chars
    // makes every mention typed after non-ASCII text (any CJK paragraph) look
    // like it sits past the end of the input, so the engine returned nothing and
    // the popup never opened — the mention "only worked at the start of a line".
    let (mut app, _tmp) = app_in_tempdir(&["src/main.rs", "src/lib.rs"], &[]);
    app.composer.input = "看一下这个 @file:src/".to_string();
    app.composer.cursor_position = app.composer.input.len();

    assert_eq!(
        app.completion_kind(),
        CompletionKind::Path,
        "the mention itself is detected (byte-indexed scan)"
    );
    assert_eq!(
        app.wire_cursor(),
        app.composer.input.chars().count(),
        "the wire carries scalar indices, not bytes"
    );
    let completions = app.completions();
    assert!(
        completions
            .iter()
            .any(|c| c.insert_text.starts_with("@file:src/main.rs")),
        "a mention inside a CJK paragraph must complete: {completions:?}"
    );
}

#[test]
fn mid_paragraph_mention_replaces_only_the_token() {
    // The accepted edit splices the mention token in place: the prose before it
    // (multibyte included) and the text after it survive untouched. The backend
    // adds the trailing space only when the suffix does not already supply one,
    // so the user's own spacing is never doubled.
    let (mut app, _tmp) = app_in_tempdir(&["src/main.rs"], &[]);
    app.composer.input = "看一下这个 @file:src/ 然后再继续".to_string();
    app.composer.cursor_position = app.composer.input.find(" 然后再继续").expect("suffix");

    let index = app
        .completions()
        .iter()
        .position(|c| c.insert_text.starts_with("@file:src/main.rs"))
        .expect("file candidate for a mid-paragraph mention");
    app.accept_completion(index);

    assert_eq!(
        app.composer.input,
        "看一下这个 @file:src/main.rs 然后再继续"
    );
}

#[test]
fn mid_paragraph_mention_completes_on_a_later_line() {
    // "Paragraph" in the composer is a multi-line draft: the mention sits after
    // prose on a line that is neither the first row nor the first column.
    let (mut app, _tmp) = app_in_tempdir(&["src/main.rs"], &[]);
    app.composer.input = "first line\nplease read @file:src/".to_string();
    app.composer.cursor_position = app.composer.input.len();

    assert_eq!(app.completion_kind(), CompletionKind::Path);
    let completions = app.completions();
    assert!(
        completions
            .iter()
            .any(|c| c.insert_text.starts_with("@file:src/main.rs")),
        "a mention after prose on a later line must complete: {completions:?}"
    );
}

#[test]
fn wire_cursor_converts_bytes_to_scalar_indices() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    // Pure ASCII: identical.
    app.composer.input = "hello @file".to_string();
    app.composer.cursor_position = app.composer.input.len();
    assert_eq!(app.wire_cursor(), app.composer.input.len());
    // Multibyte prefix: fewer scalars than bytes.
    app.composer.input = "看一下 @file".to_string();
    app.composer.cursor_position = app.composer.input.len();
    assert_eq!(app.wire_cursor(), 9);
    assert_eq!(app.byte_cursor(), app.composer.input.len());
    // A caret parked mid-buffer converts the prefix only.
    app.composer.input = "看一下 @file:src".to_string();
    app.composer.cursor_position = "看一下 @file".len();
    assert_eq!(app.wire_cursor(), 9);
}

/// The *specific* regression the drift caused, pinned as a user-visible fact.
///
/// `/stats` is a real built-in (`BuiltinCmd::Stats`) and reads *this thread*; while
/// the TUI owned a second vocabulary, typing `/stat` produced no completion row at
/// all — the popup silently could not offer a command that runs.
#[test]
fn builtin_thread_readings_are_completable_from_the_composer() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    app.composer.input = "/stats".to_string();
    app.composer.cursor_position = app.composer.input.len();
    let labels: Vec<String> = app.completions().into_iter().map(|c| c.label).collect();
    assert!(
        labels.iter().any(|l| l == "/stats"),
        "/stats is a built-in and must complete, got {labels:?}"
    );
}

/// `[INV-CMD-14]`/ADR-0287: the composer offers the thread's vocabulary, not the
/// client's chrome.
///
/// The retired spellings are absent from completion *and* refused at the route, so the
/// popup can never teach a name the composer declines to run.
#[test]
fn client_chrome_spellings_are_neither_completed_nor_routed() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    for retired in [
        "/dashboard",
        "/settings",
        "/close",
        "/notices",
        "/port",
        "/help",
        "/usage",
        "/quotas",
        "/connections",
        "/skills",
        "/mcp",
        "/init",
    ] {
        app.composer.input = retired.to_string();
        app.composer.cursor_position = app.composer.input.len();
        let labels: Vec<String> = app.completions().into_iter().map(|c| c.label).collect();
        assert!(
            !labels.iter().any(|l| l == retired),
            "{retired} is retired but completion offers it: {labels:?}"
        );
        assert!(
            matches!(
                crate::shell::action_routes::resolve(retired),
                crate::shell::input::InputAction::RetiredSlash { .. }
            ),
            "{retired} must be refused by the route"
        );
    }
}

/// Aliases the server resolves must complete too, under their own spelling, with
/// the canonical command as the committed edit (`alias_of`).
#[test]
fn advertised_aliases_complete_and_commit_their_canonical_target() {
    let (mut app, _tmp) = app_in_tempdir(&[], &[]);
    for (typed, alias_label, canonical) in [
        ("/yol", "/yolo", "/auto-approve"),
        ("/unat", "/unattended", "/auto-approve"),
        ("/aut", "/auto", "/auto-approve"),
        ("/jai", "/jail", "/confinement"),
    ] {
        app.composer.input = typed.to_string();
        app.composer.cursor_position = app.composer.input.len();
        let completions = app.completions();
        let row = completions
            .iter()
            .find(|c| c.label == alias_label)
            .unwrap_or_else(|| {
                panic!(
                    "{typed} must offer {alias_label}, got {:?}",
                    completions.iter().map(|c| &c.label).collect::<Vec<_>>()
                )
            });
        assert_eq!(
            row.insert_text, canonical,
            "{alias_label} commits {canonical}"
        );
    }
}

/// The edit-offset half of the index contract.
///
/// `replace_start`/`replace_end` arrive as Unicode **scalar** indices and are
/// translated to bytes by `char_to_byte`. Confusing the two corrupts text rather
/// than merely showing nothing, so it needs its own assertion: with CJK prose in
/// front (3 bytes per scalar) a byte/scalar mix-up lands the splice inside a
/// character. The accepted edit must leave the prose and the suffix byte-intact.
#[test]
fn mid_paragraph_mention_edit_offsets_are_scalar_indices() {
    let (mut app, _tmp) = app_in_tempdir(&["src/main.rs"], &[]);
    app.composer.input = "看一下这个 @file:src/ 然后再继续".to_string();
    // Caret at the end of the mention token; prose before, prose after.
    let caret = app
        .composer
        .input
        .find(" 然后再继续")
        .expect("suffix present");
    app.composer.cursor_position = caret;

    let wire_items = nuo_server::runtime::input_completion::complete_for_frontend_test(
        app.composer.command_catalog.clone(),
        app.session.cwd.clone(),
        &app.composer.input,
        app.wire_cursor(),
    );
    let file = wire_items
        .iter()
        .find(|i| i.insert_text.starts_with("@file:src/main.rs"))
        .expect("file candidate");
    // Scalar offsets: `看一下这个 ` is 6 scalars, the token 10.
    assert_eq!((file.replace_start, file.replace_end), (6, 16));
    // Byte offsets for the very same range are 4 bytes wider — proof the two
    // index spaces genuinely differ here, so a mix-up could not pass silently.
    assert_eq!("看一下这个 ".len(), 16);

    let index = app
        .completions()
        .iter()
        .position(|c| c.insert_text.starts_with("@file:src/main.rs"))
        .expect("file candidate through the TUI adapter");
    app.accept_completion(index);
    assert_eq!(
        app.composer.input,
        "看一下这个 @file:src/main.rs 然后再继续"
    );
    assert!(
        app.composer.input.starts_with("看一下这个 "),
        "the CJK prefix must survive the splice byte-for-byte"
    );
}
