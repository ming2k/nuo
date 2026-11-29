# TUI Visual Language Reference

Factual reference for the text-join grammar the presentation crates (`nuo-ui-primitives`, `nuo-view`) use to compose labels. The rule is stated in `crates/nuo-ui-primitives/src/design.rs`: keep labels free of punctuation soup.

This page is cited directly by `crates/nuo-ui-primitives/src/design.rs` (the `JOIN_*` token block).

---

## 1. The Rule

The design.rs comment block records the governing principle:

> Keep labels free of punctuation soup. Atomic values use ordinary spaces, peer metadata uses a two-column gap, secondary measures use parentheses, cause/reason uses an em dash, and hierarchy uses a breadcrumb.

Each semantic relationship has exactly one join form. There is no free mixing of separators.

---

## 2. Join Tokens

| Relationship | Form | Token / symbol | Example |
| :--- | :--- | :--- | :--- |
| Atomic values | ordinary spaces | — | `os_type=linux arch=amd64` |
| Peer enumeration (same rank) | two-column gap, no glyph | `JOIN_ENUMERATE_COLS = 2` | `› turn 3  glm-5.3 xhigh  14:22` (turn band) |
| Secondary → measure | parentheses | — | `4.2k (7%)` |
| Cause / reason | em dash | — | `locked — provider refuses this account` |
| Hierarchy (container › member) | breadcrumb | `JOIN_BREADCRUMB = " › "` | `round 3 › turn 2` |

`JOIN_BREADCRUMB` mirrors `primitives::BREADCRUMB_SEP`, which drives the head band's drill-in stack (`‹ thread › subagent #1 › diff`). The affordance gap in `components/keycap.rs` (`"  "`, width 2) is deliberately the same width as `JOIN_ENUMERATE_COLS`.

---

## 3. Rules by Context

### The middle dot is banned

The middle dot (U+00B7, `'\u{00B7}'` in Rust source) is **prohibited
everywhere**: code, tests, snapshot fixtures, examples, reference docs, READMEs,
and commit text. It is the canonical punctuation-soup glyph — it asserts a
relationship without naming it, so two fields joined by one force the reader to
guess whether they are peers, a cause, a hierarchy, or a secondary measure.
Every one of those relationships already has an exact join form (§2), so the
glyph is always a declaration the author did not make.

Reading `A (middle dot) B` in the table below, replace the parenthetical with
the glyph and you have the banned form:

| Banned shape | Correct form | Relationship |
| :--- | :--- | :--- |
| `Chat Models (middle dot) Weekly Limit` | `Chat Models  Weekly Limit` | same-rank peers → `JOIN_ENUMERATE_COLS` |
| `768 tokens (middle dot) 4 blocks` | `768 tokens  4 blocks` | atomic value + count → ordinary spaces |
| `Sources (middle dot) emission order` | `Sources  emission order` | title + gloss → ordinary spaces |
| `Commands (middle dot) Diff viewer` | `Commands  Diff viewer` | modal title + context → `HeaderPart` whitespace |
| `suffix moved (middle dot) project.rules` | `suffix moved  project.rules` | two peers → `JOIN_ENUMERATE_COLS` |
| `terminated (middle dot) timed out` | `terminated — timed out` | a cause → `JOIN_CAUSE` |
| `4.2k (middle dot) 7%` | `4.2k (7%)` | secondary measure → parentheses |

The raw character may not appear in the tree at all. Code that must name it uses
the escape `'\u{00B7}'`; prose writes `U+00B7`. A guard that rejects the glyph is
spelled with the escape too, which keeps every literal out of the ban's own blind
spot. The only prose that may discuss the glyph is this section, the
punctuation-soup rule in §5, and ADRs recording a rejected design.

Enforced by `governance::middle_dot_ban` — a repository scan over
`crates/**/*.rs`, `docs/reference/**/*.md`, and the READMEs — plus
`help::tests::zero_indentation_and_zero_middle_dot_across_all_views` and the
rendered-snapshot assertions that already reject the glyph.

### Peer enumeration

Same-rank peers are separated by pure whitespace (a two-column gap), never by a glyph like a middle dot or `|`. Consumers include the activity strip, turn band, and skills overlay.

### Hierarchy and drill-in

Nested navigation uses the breadcrumb separator ` › ` (U+203A). Front-truncation preserves the trailing context with a leading `... › `. This is the head band's SceneBar right side and the modal header's breadcrumb.

### Secondary measures

Numbers that qualify a primary value are parenthesized rather than dash-joined — e.g. the activity strip's `({clause})`.

### Cause and reason

A reason that explains a state follows an em dash, keeping the state word readable first (e.g. a locked model row leads with the provider's own verdict).

### State tokens

A persistent state is written as a **closed-vocabulary, lowercase, unbracketed token**, never as a sentence or a capitonym:

| Property | Rule | Counter-example |
| :--- | :--- | :--- |
| Form | One word, lowercase, no brackets (`auto`, `open`) | `UNATTENDED`, `[AUTO]` |
| Polarity | Say what *is* the case, not what is not (`open`, not `unconfined`) | `UNCONFINED` (double negative) |
| Presence | Drawn **only** on deviation from the safe default; a healthy default costs no columns | Always-on flags that spend space precisely when nothing is wrong |
| Priority | Safety state outranks identity: a long identity yields (elides) rather than crowding a state token into a misleading prefix | `open` clipped to `op`, still painted in the warning tone |
| Meaning | Each token names the state it asserts, so it stands alone — no tooltip layer required | A token needing an out-of-band gloss ("something is permissive") |

Uppercase brand tokens (`DEVELOPER` on chromatic surfaces, `[DEVELOPER]` on framed fallback — ADR-0268 `[INV-HEAD-11]`) own the role slot, and `[N queued]` / `[!N]` brackets mean a *count* or fault badge. A state token that borrows either form is misread as one of them. A well-chosen token needs no gloss at all — if it would require a tooltip to be understood, the token is wrong, not under-explained; the authoritative long-form wording belongs to the slash-command catalog, never to chrome that is always on screen (`[INV-TUI-12]`, ADR-0063). Worked example: the Thread `SceneBar`'s `auto` / `open` posture pair (ADR-0062 `[INV-HEAD-07]`, revised by ADR-0261 `[INV-HEAD-09]` and ADR-0268 `[INV-HEAD-11]`).

### Key tokens

A key token (`keyvocab`, ADR-0054 §Amendment) says what the keycap says. Modifiers are **words** — `Ctrl-`, `Alt-`, `Shift-`, hyphen-joined to the key: `Ctrl-r`, `Alt-w`, `Shift-y`, `Shift-Tab`, `Ctrl-Shift-c`.

| Rule | Why |
| :--- | :--- |
| One spelling per modifier | A row cannot say `Shift-y` next to a keycap reading `⇧Tab`. `⇧` was the only modifier given a symbol while `Ctrl` and `Alt` were given words, so the same modifier had two names. |
| ASCII for the modifier | `⇧` is Apple's *menu* symbol, not a legend printed on a PC keyboard, and it renders as `□` when the terminal font lacks U+21E7 — `□Tab` loses the one word the token existed to carry. It is also East-Asian *Ambiguous*: one column under `unicode-width`, two under a CJK-locale terminal, so the row's tail shifts with the user's locale. |
| Direction glyphs stay glyphs | `↑↓` / `←→` / `↑` / `↓` **are** the key rather than a modifier around one, need no translation, and `Up` / `Down` would spend columns on every navigation hint. |

A key token is a display string, never a binding: the chord lives in `chord.rs` (`Key::BACKTAB`), `Key::display()` reads the same constant the footers do, and `cargo nextest run -p nuo-ui-primitives --profile unit -E 'test(keyvocab)'` fails if a modifier token regains a glyph.

### In-Flight Running State Demarcation (ADR-0110 `[INV-TUI-RUNNING-01..04]`, amended by ADR-0258 `[INV-TUI-COLOR-03..04]`)

Running and in-flight operations must strictly demarcate active vitality from inert cancellation:
- **Palette-Native In-Flight Hue**: Running states are styled in `theme.running()` with bold modifier, never `theme.dim()`, never `theme.info()`, and never an outcome tone. `info` is the *structural* hue (turn headers, round headers, links, the info severity band); painting a running row in it made liveness and structure the same signal — a running tool step and the `› turn N` above it were literally the same color. Each chromatic theme assigns a palette-native, chroma-bounded, WCAG-AA legible `running()` tone (ADR-0258) that stays within the scheme's saturation discipline while remaining perceptually distinct from structure and outcomes.
- **Dimmed Tone Restriction**: `theme.dim()` is reserved exclusively for cancelled, aborted, or inert locked items (`[INV-TUI-RUNNING-01]`). An active task must never appear dead or faded.
- **Progress Grammar**: Running headers adhere to the canonical grammar `{Lead} {Target} ({status_token})` with the elapsed time as a same-rank peer (`{Lead} {Target} (running)  4.8s`), freezing into immutable duration badges upon completion (`{Target} (2.8s)`). The rule covers both halves of the `[INV-TUI-RUNNING-03]` clause and bans the separator glyph from either.
- **Single Breathing Anchor**: Only the global `ActivityBar` carries animated breathing sweeps; individual leaf components limit liveness indication to at most a single-character discrete spinner frame (`⠋`) and elapsed duration counts (`[INV-TUI-RUNNING-04]`).

---

## 4. Glyph Vocabulary

Standalone glyphs (from `design.rs` and `primitives.rs`):

| Glyph | Token | Use |
| :--- | :--- | :--- |
| `›` | `INPUT_PROMPT_GLYPH` / `USER_MESSAGE_GUTTER_GLYPH` / `AI_OUTPUT_LEAD_GLYPH` | The canonical lead — composer, command-palette query, input injection, question "Other" field, dashboard console, provider search rows, completion-menu suggestions, and the user-message / assistant-turn transcript headers |
| `!` | `NOTICE_LEAD_GLYPH` | Transcript notice entry header lead (`! trust`, `! provider`, `! notification`), followed by one space so the topic aligns with the 2-column body indent; uniform across severities (color carries severity alone per ADR-0139) |
| `▎` | `QUOTE_GUTTER_GLYPH` / `Theme::entry_marker_glyph()` | Quoted content gutter / transcript focused entry gutter marker (`|` on ASCII glyph sets) |
| `↳` | `QUESTION_ANSWER_GLYPH` | Answer marker under a question |
| `│` / `┃` | — | Band borders (thin / thick identity bar) |
| `▎` | `BASH_FOLD_GUTTER_GLYPH` | The folded command block's gutter mark (`bash_fold_gutter_glyph` degrades it to `\|` on the ASCII glyph set). Bounded to the block's two text rows, never a track down the body: the block is *annotative* (a count and two verbs no process printed), so it is inset and marked, while every verbatim row stays clean for the terminal's own shift-drag selection (ADR-0150) |
| `$` | — | The command block's invocation prompt, in `theme.command_prompt()` (brand; content tone on a monochrome profile) |
| `▾` / `▸` | — | Expanded / collapsed disclosure markers |

The ASCII `<` / `>` transcript leads (and their "Unix stdin/stdout redirection" rationale) are retired: one canonical single guillemet now fronts every lead, per the ADR-0092 single-guillemet typography standard.

---

## 5. Non-Goals

- **No emoji in chrome.** Per `[INV-TUI-12]` (ADR-0063), execution footers and diagnostic statuses must not contain decorative emoji; status is conveyed by glyphs, tone, and words (`exit 0`, `timed out after 60s`).
- **No mixed separators.** A label uses the join form matching its relationship and nothing else.
- **No punctuation soup.** If a label reads as an arbitrary run of middle dots, `|`, `/`, and `—`, it is a defect.
