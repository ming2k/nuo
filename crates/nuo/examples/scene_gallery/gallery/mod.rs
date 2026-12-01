//! The production-path scene registry (ADR-0259 `[INV-TUI-PREVIEW-02]`,
//! ADR-0285).
//!
//! This module is the gallery's single source of truth and is compiled from two
//! crate roots:
//!
//! - `main.rs`, the `scene_gallery` example: the interactive TTY workbench and
//!   the headless `--dump`;
//! - `crates/nuo/tests/scene_gallery_snapshot.rs`: the visual-regression gate
//!   that snapshots every scene in a dark and a light theme.
//!
//! Sharing the file rather than the fixtures is what keeps the two from
//! disagreeing: a scene the interactive workbench paints is the exact scene the
//! snapshot asserts, because it is the same function pointer.
//!
//! ## What a scene may be
//!
//! A scene is a **production renderer** called over domain fixtures. The
//! inventory is deliberately closed: [`scenes`](self) lists every scene, and
//! each `draw` calls an entry point the shipped TUI calls
//! (`draw_transcript`, `draw_dashboard`, `draw_settings_view`,
//! `draw_permission_sheet`, `AskUser::render_with_tree`, …). Writing a painter
//! here that production does not have is the failure mode ADR-0185 retired the
//! old storybook for, and is rejected by review.
//!
//! ## Why it lives outside the crate
//!
//! The registry, its fixtures and its snapshot test are a Cargo example plus a
//! test target: zero bytes in the shipped `nuo` binary, zero CLI subcommands,
//! zero new dependencies (`[INV-TUI-SINGLE-RENDER-02]`).

use std::time::{Duration, Instant};

use graticule::{CellGrid, CellWidth, Color, Frame, Modifier, Style, TestTerminal};
use nuo_ui_primitives::theme::{COLOR_SCHEMES, Theme};

mod fixtures;
mod scenes;

/// The width every snapshot is taken at. Wide enough for the settings two-pane
/// layout and the three-column transcript head band; narrow enough that a
/// terminal 100 columns wide (`[INV-TEXT-OVERFLOW-01]`'s reference width) still
/// fits the frame exactly.
pub const SNAPSHOT_WIDTH: u16 = 100;
/// The height every snapshot is taken at: the stage body plus the footer stack
/// on a 30-row terminal, the project's reference viewport.
pub const SNAPSHOT_HEIGHT: u16 = 30;

/// The round elapsed time every scene reports.
///
/// Fixed rather than measured so an elapsed label is part of the snapshot and
/// still byte-identical between runs: [`nuo_view::chrome::common::format_elapsed`]
/// rounds to whole seconds, so a start instant exactly this far back always
/// paints `14s`.
pub const FIXED_ELAPSED: Duration = Duration::from_secs(14);

/// The animation phase every scene reports, so the breathing dot, the spinner
/// glyph and the shimmer all sit at a fixed step.
pub const FIXED_SPINNER_PHASE: usize = 4;

/// Which surface family a scene belongs to. Used only to group `--list`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Domain {
    /// The transcript stream and the real-time chrome around it.
    Transcript,
    /// The full-screen patch review.
    Diff,
    /// The full-screen fleet dashboard.
    Dashboard,
    /// The full-screen settings view, one scene per category.
    Settings,
    /// A modal, sheet or panel layered over a thread.
    Overlay,
    /// Token and round telemetry over a thread.
    Telemetry,
}

impl Domain {
    /// Every domain, in `--list` order.
    pub const ALL: &'static [Domain] = &[
        Domain::Transcript,
        Domain::Diff,
        Domain::Dashboard,
        Domain::Settings,
        Domain::Overlay,
        Domain::Telemetry,
    ];

    /// The heading `--list` prints for this domain.
    pub fn label(self) -> &'static str {
        match self {
            Domain::Transcript => "Transcript",
            Domain::Diff => "Diff",
            Domain::Dashboard => "Dashboard",
            Domain::Settings => "Settings",
            Domain::Overlay => "Overlays",
            Domain::Telemetry => "Telemetry",
        }
    }
}

/// Everything a scene needs to paint one frame.
///
/// Holds only what the production renderers take: the palette, its id (the
/// settings specimen paints the *candidate* name), and the two animation inputs
/// the stage threads through. Nothing here is scene-specific state.
pub struct SceneCtx<'a> {
    /// The base palette for this frame.
    pub theme: &'a Theme,
    /// The palette's canonical id (`zen`, `paper`, …).
    pub theme_id: &'a str,
    /// Breathing/spinner step.
    pub spinner_phase: usize,
    /// When the round started, so the activity strip has a stable elapsed label.
    pub round_started_at: Option<Instant>,
}

impl<'a> SceneCtx<'a> {
    /// A context whose painted output is a pure function of `theme`.
    ///
    /// The start instant is `now - FIXED_ELAPSED` at construction; because the
    /// elapsed label rounds to whole seconds and the frame is painted
    /// microseconds later, the rendered number is always `14`.
    pub fn new(theme: &'a Theme, theme_id: &'a str) -> Self {
        Self {
            theme,
            theme_id,
            spinner_phase: FIXED_SPINNER_PHASE,
            round_started_at: Some(Instant::now() - FIXED_ELAPSED),
        }
    }
}

/// One gallery entry.
pub struct SceneDef {
    /// Stable CLI/`--scene` id, also the snapshot suffix.
    pub id: &'static str,
    /// Human title painted in the workbench chrome.
    pub title: &'static str,
    /// Which family the scene belongs to.
    pub domain: Domain,
    /// The production renderer call for this scene.
    pub draw: fn(&mut Frame<'_>, &SceneCtx<'_>),
}

/// Every scene, in workbench order.
///
/// The order is editorial: transcript first (the surface users spend their day
/// in), then the full-screen peers, then settings, then the overlays, then
/// telemetry. `--scene N` numbers from 1 in this order.
const SCENE_TABLE: &[SceneDef] = &[
    SceneDef {
        id: "transcript-running",
        title: "Transcript  Running",
        domain: Domain::Transcript,
        draw: scenes::transcript::running,
    },
    SceneDef {
        id: "transcript-browse",
        title: "Transcript  Focus & Browse",
        domain: Domain::Transcript,
        draw: scenes::transcript::browse,
    },
    SceneDef {
        id: "transcript-trust-review",
        title: "Transcript  Trust Review",
        domain: Domain::Transcript,
        draw: scenes::transcript::trust_review,
    },
    SceneDef {
        id: "diff",
        title: "Diff Scene",
        domain: Domain::Diff,
        draw: scenes::fleet::diff,
    },
    SceneDef {
        id: "dashboard",
        title: "Dashboard  Fleet",
        domain: Domain::Dashboard,
        draw: scenes::fleet::dashboard,
    },
    SceneDef {
        id: "settings-appearance",
        title: "Settings  Appearance",
        domain: Domain::Settings,
        draw: scenes::settings::appearance,
    },
    SceneDef {
        id: "settings-components",
        title: "Settings  Components",
        domain: Domain::Settings,
        draw: scenes::settings::components,
    },
    SceneDef {
        id: "settings-web-search",
        title: "Settings  Web Search",
        domain: Domain::Settings,
        draw: scenes::settings::web_search,
    },
    SceneDef {
        id: "settings-web-reader",
        title: "Settings  Web Reader",
        domain: Domain::Settings,
        draw: scenes::settings::web_reader,
    },
    SceneDef {
        id: "settings-system",
        title: "Settings  System",
        domain: Domain::Settings,
        draw: scenes::settings::system,
    },
    SceneDef {
        id: "permission-sheet",
        title: "Overlay  Permission Sheet + Toast",
        domain: Domain::Overlay,
        draw: scenes::overlays::permission_sheet,
    },
    SceneDef {
        id: "permission-question",
        title: "Overlay  Question Modal",
        domain: Domain::Overlay,
        draw: scenes::overlays::question_modal,
    },
    SceneDef {
        id: "input-injection",
        title: "Overlay  Input Injection",
        domain: Domain::Overlay,
        draw: scenes::overlays::input_injection,
    },
    SceneDef {
        id: "ask-user",
        title: "Overlay  AskUser",
        domain: Domain::Overlay,
        draw: scenes::overlays::ask_user,
    },
    SceneDef {
        id: "threads-picker",
        title: "Overlay  Threads Picker [RUNNING]",
        domain: Domain::Overlay,
        draw: scenes::overlays::threads_picker,
    },
    SceneDef {
        id: "queue",
        title: "Overlay  Follow-up Queue",
        domain: Domain::Overlay,
        draw: scenes::overlays::queue,
    },
    SceneDef {
        id: "context-plan",
        title: "Overlay  Context Plan",
        domain: Domain::Overlay,
        draw: scenes::overlays::context_plan,
    },
    SceneDef {
        id: "tools",
        title: "Overlay  Tools",
        domain: Domain::Overlay,
        draw: scenes::overlays::tools_modal,
    },
    SceneDef {
        id: "mcp",
        title: "Overlay  MCP Servers",
        domain: Domain::Overlay,
        draw: scenes::overlays::mcp_modal,
    },
    SceneDef {
        id: "skills",
        title: "Overlay  Skills",
        domain: Domain::Overlay,
        draw: scenes::overlays::skills_modal,
    },
    SceneDef {
        id: "permissions",
        title: "Overlay  Permissions",
        domain: Domain::Overlay,
        draw: scenes::overlays::permissions_manager,
    },
    SceneDef {
        id: "workspace-trust",
        title: "Overlay  Workspace Trust",
        domain: Domain::Overlay,
        draw: scenes::overlays::workspace_trust_modal,
    },
    SceneDef {
        id: "port",
        title: "Overlay  Port Share",
        domain: Domain::Overlay,
        draw: scenes::overlays::port_modal,
    },
    SceneDef {
        id: "toast-armed",
        title: "Overlay  Toast (armed)",
        domain: Domain::Overlay,
        draw: scenes::overlays::toast_armed,
    },
    SceneDef {
        id: "toast-copy",
        title: "Overlay  Toast (copy failed)",
        domain: Domain::Overlay,
        draw: scenes::overlays::toast_copy,
    },
    SceneDef {
        id: "thread-stats",
        title: "Telemetry  Thread Stats",
        domain: Domain::Telemetry,
        draw: scenes::telemetry::thread_stats,
    },
    SceneDef {
        id: "session-trace",
        title: "Telemetry  Session Trace (Rounds)",
        domain: Domain::Telemetry,
        draw: scenes::telemetry::session_trace,
    },
];

/// The full scene inventory.
pub fn scenes() -> &'static [SceneDef] {
    SCENE_TABLE
}

/// Look a scene up by id or 1-based index.
pub fn scene(query: &str) -> Option<&'static SceneDef> {
    let query = query.trim();
    SCENE_TABLE
        .iter()
        .find(|scene| scene.id == query)
        .or_else(|| {
            query
                .parse::<usize>()
                .ok()
                .and_then(|index| index.checked_sub(1))
                .and_then(|index| SCENE_TABLE.get(index))
        })
}

/// Resolve a palette id to its label and theme.
///
/// Unknown ids fall back to the canonical default rather than failing: a
/// mistyped `--theme` in a workbench should show the default palette, not a
/// stack trace.
pub fn theme_for(id: &str) -> (String, Theme) {
    let custom = nuo_ui_primitives::color_scheme::ColorSchemeConfig::default();
    let normalized = Theme::normalize_color_scheme(id);
    let label = Theme::color_scheme_label(&normalized);
    (label, Theme::from_color_scheme(&normalized, &custom))
}

/// Every palette id, in `--list` order.
pub fn theme_ids() -> Vec<String> {
    COLOR_SCHEMES
        .iter()
        .map(|preset| preset.id.to_string())
        .collect()
}

/// Render one scene into a fresh terminal and return the painted artifact.
///
/// The artifact is what the snapshot test asserts and what `--dump --ink`
/// prints. It has two halves, because neither sees what the other does:
///
/// - the trimmed **text grid**, which is the layout and copy contract;
/// - a **style fingerprint** (every distinct `fg`/`bg`/modifier combination with
///   its cell count, sorted) plus a per-row **background map** (run-length, one
///   symbol per distinct background), which is the palette contract.
///
/// A fingerprint rather than a full positional style map on purpose: the
/// Appearance specimen legitimately paints ninety distinct foreground/background
/// pairs, and a positional map would need ninety symbols — unreadable, and every
/// insert would renumber the rest. Backgrounds are few enough to stay positional,
/// so banding still reads as position; foregrounds and weights are asserted by
/// count, which is exactly what a token change moves.
pub fn render_ink(def: &SceneDef, ctx: &SceneCtx<'_>, width: u16, height: u16) -> String {
    let mut terminal = TestTerminal::new(width, height);
    terminal.draw(|frame| (def.draw)(frame, ctx));
    let buffer = terminal.buffer();
    let text = text_rows(buffer, width, height);
    let fingerprint = style_fingerprint(buffer);
    if fingerprint.is_empty() {
        return text;
    }
    let (legend, map) = background_map(buffer);
    let mut out = String::with_capacity(text.len() + fingerprint.len() + map.len() + 64);
    out.push_str(&text);
    out.push_str("\n\nstyles (cells):\n");
    out.push_str(&fingerprint);
    if !map.is_empty() {
        out.push_str("\n\nbackgrounds:\n");
        out.push_str(&legend);
        out.push('\n');
        out.push_str(&map);
    }
    out
}

/// Render one scene as 24-bit ANSI (or plain text) for terminal inspection.
pub fn render_ansi(
    def: &SceneDef,
    ctx: &SceneCtx<'_>,
    width: u16,
    height: u16,
    plain: bool,
) -> String {
    let mut terminal = TestTerminal::new(width, height);
    terminal.draw(|frame| (def.draw)(frame, ctx));
    let buffer = terminal.buffer();
    if plain {
        return format!("{}\n", text_rows(buffer, width, height));
    }
    ansi_grid(buffer)
}

/// Blit a rendered scratch grid into a live frame.
///
/// The live workbench paints a scene into a scratch terminal sized to the
/// simulated viewport, then copies the cells into the real frame; this is the
/// copy. It carries the whole cell (symbol, style, width) so a wide glyph keeps
/// its continuation cell and the style layer is not re-derived.
pub fn blit_grid(frame: &mut Frame<'_>, dest: graticule::Rect, source: &CellGrid) {
    let (source_width, source_height) = source.size();
    frame.paint(dest, |paint| {
        for y in 0..source_height.min(dest.height) {
            for x in 0..source_width.min(dest.width) {
                if let Some(cell) = source.get(x, y) {
                    paint.set(dest.x + x, dest.y + y, cell.clone());
                }
            }
        }
    });
}

/// The trimmed text grid: one line per row, trailing blanks removed, trailing
/// empty rows dropped.
fn text_rows(buffer: &CellGrid, width: u16, height: u16) -> String {
    let stride = buffer.area().width as usize;
    let mut rows: Vec<String> = Vec::with_capacity(height as usize);
    for y in 0..height as usize {
        let mut row = String::new();
        for x in 0..width as usize {
            let cell = &buffer.cells()[y * stride + x];
            if cell.width == CellWidth::Continuation {
                continue;
            }
            row.push_str(cell.symbol.as_str());
        }
        rows.push(row.trim_end().to_string());
    }
    while rows.last().is_some_and(|row| row.is_empty()) {
        rows.pop();
    }
    rows.join("\n")
}

/// The default cell style. A cell painted with it is not part of any legend:
/// `.` in the map means "nothing was painted here".
fn default_style() -> Style {
    Style::default()
}

/// Every distinct cell style with its painted cell count, sorted.
///
/// Sorted rather than first-appearance ordered so a change in paint order cannot
/// churn the artifact, and counted so "this token stopped being used" and "this
/// token moved" are both visible.
fn style_fingerprint(buffer: &CellGrid) -> String {
    let stride = buffer.area().width as usize;
    let width = buffer.area().width as usize;
    let height = buffer.area().height as usize;
    let default = default_style();
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for y in 0..height {
        for x in 0..width {
            let style = buffer.cells()[y * stride + x].style;
            if style == default {
                continue;
            }
            *counts.entry(describe_style(style)).or_default() += 1;
        }
    }
    counts
        .iter()
        .map(|(style, count)| format!("{count:>6}  {style}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Background legend plus per-row run-length map.
///
/// Symbols are assigned in sorted color order, so inserting a background does not
/// renumber its neighbours. `.` is the terminal default.
fn background_map(buffer: &CellGrid) -> (String, String) {
    let stride = buffer.area().width as usize;
    let width = buffer.area().width as usize;
    let height = buffer.area().height as usize;

    let mut distinct: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for y in 0..height {
        for x in 0..width {
            let background = buffer.cells()[y * stride + x].style.bg;
            if background != Color::Reset {
                distinct.insert(describe_color(background));
            }
        }
    }
    let ordered: Vec<String> = distinct.into_iter().collect();
    let symbol = |background: Color| -> char {
        if background == Color::Reset {
            return '.';
        }
        ordered
            .iter()
            .position(|entry| *entry == describe_color(background))
            .map(symbol_for)
            .unwrap_or('?')
    };

    let legend = ordered
        .iter()
        .enumerate()
        .map(|(index, entry)| format!("{}=bg{entry}", symbol_for(index)))
        .collect::<Vec<_>>()
        .join("  ");

    let mut lines: Vec<String> = Vec::new();
    for y in 0..height {
        let mut runs: Vec<(char, usize)> = Vec::new();
        for x in 0..width {
            let current = symbol(buffer.cells()[y * stride + x].style.bg);
            match runs.last_mut() {
                Some((last, count)) if *last == current => *count += 1,
                _ => runs.push((current, 1)),
            }
        }
        while matches!(runs.last(), Some(('.', _))) {
            runs.pop();
        }
        if runs.is_empty() {
            continue;
        }
        let line = runs
            .iter()
            .map(|(glyph, count)| format!("{glyph}{count}"))
            .collect::<Vec<_>>()
            .join(" ");
        lines.push(format!("{y}: {line}"));
    }
    (legend, lines.join("\n"))
}

/// Map a symbol index to a printable character, degrading to `?` rather than
/// panicking past the alphabet (a frame using 63+ distinct backgrounds is a
/// finding worth seeing, not a crash).
fn symbol_for(index: usize) -> char {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    ALPHABET.get(index).map(|byte| *byte as char).unwrap_or('?')
}

/// One legend entry: `fg:#RRGGBB bg:#RRGGBB bold,dim`.
fn describe_style(style: Style) -> String {
    let mut parts = vec![
        format!("fg{}", describe_color(style.fg)),
        format!("bg{}", describe_color(style.bg)),
    ];
    let modifiers = describe_modifiers(style.add);
    if !modifiers.is_empty() {
        parts.push(modifiers);
    }
    parts.join(" ")
}

/// A color as `:#RRGGBB` for truecolor, `:reset` for the terminal default, and
/// `:Indexed(n)`/`:Red` otherwise.
fn describe_color(color: Color) -> String {
    match color {
        Color::Reset => ":reset".to_string(),
        Color::Rgb(red, green, blue) => format!(":#{red:02X}{green:02X}{blue:02X}"),
        other => format!(":{other:?}"),
    }
}

/// The modifier bits a cell carries, in a fixed order.
fn describe_modifiers(modifiers: Modifier) -> String {
    const BITS: &[(Modifier, &str)] = &[
        (Modifier::BOLD, "bold"),
        (Modifier::DIM, "dim"),
        (Modifier::ITALIC, "italic"),
        (Modifier::UNDERLINE, "underline"),
        (Modifier::REVERSE, "reverse"),
        (Modifier::STRIKETHROUGH, "strike"),
    ];
    let names = BITS
        .iter()
        .filter(|(bit, _)| modifiers.contains(*bit))
        .map(|(_, name)| *name)
        .collect::<Vec<_>>();
    names.join(",")
}

/// One row of 24-bit ANSI output per painted row.
fn ansi_grid(buffer: &CellGrid) -> String {
    let (width, height) = buffer.size();
    let mut out = String::with_capacity((width as usize) * (height as usize) * 4);
    for y in 0..height {
        let mut last: Option<Style> = None;
        for x in 0..width {
            let cell = buffer.get_or_empty(x, y);
            if cell.width == CellWidth::Continuation {
                continue;
            }
            if last != Some(cell.style) {
                out.push_str("\x1b[0m");
                push_sgr(cell.style, &mut out);
                last = Some(cell.style);
            }
            out.push_str(cell.symbol.as_str());
        }
        out.push_str("\x1b[0m");
        out.push('\n');
    }
    out
}

/// Emit the SGR sequence for one style.
fn push_sgr(style: Style, out: &mut String) {
    use std::fmt::Write as _;
    if style.add.contains(Modifier::BOLD) {
        out.push_str("\x1b[1m");
    }
    if style.add.contains(Modifier::DIM) {
        out.push_str("\x1b[2m");
    }
    if style.add.contains(Modifier::ITALIC) {
        out.push_str("\x1b[3m");
    }
    if style.add.contains(Modifier::UNDERLINE) {
        out.push_str("\x1b[4m");
    }
    if style.add.contains(Modifier::REVERSE) {
        out.push_str("\x1b[7m");
    }
    if style.add.contains(Modifier::STRIKETHROUGH) {
        out.push_str("\x1b[9m");
    }
    match style.fg {
        Color::Reset => out.push_str("\x1b[39m"),
        Color::Rgb(red, green, blue) => {
            let _ = write!(out, "\x1b[38;2;{red};{green};{blue}m");
        }
        Color::Indexed(index) => {
            let _ = write!(out, "\x1b[38;5;{index}m");
        }
        named => out.push_str(named_sgr(named, false)),
    }
    match style.bg {
        Color::Reset => out.push_str("\x1b[49m"),
        Color::Rgb(red, green, blue) => {
            let _ = write!(out, "\x1b[48;2;{red};{green};{blue}m");
        }
        Color::Indexed(index) => {
            let _ = write!(out, "\x1b[48;5;{index}m");
        }
        named => out.push_str(named_sgr(named, true)),
    }
}

/// SGR for the sixteen named colors, foreground or background.
fn named_sgr(color: Color, background: bool) -> &'static str {
    match (color, background) {
        (Color::Black, false) => "\x1b[30m",
        (Color::Red, false) => "\x1b[31m",
        (Color::Green, false) => "\x1b[32m",
        (Color::Yellow, false) => "\x1b[33m",
        (Color::Blue, false) => "\x1b[34m",
        (Color::Magenta, false) => "\x1b[35m",
        (Color::Cyan, false) => "\x1b[36m",
        (Color::Gray, false) => "\x1b[37m",
        (Color::DarkGray, false) => "\x1b[90m",
        (Color::LightRed, false) => "\x1b[91m",
        (Color::LightGreen, false) => "\x1b[92m",
        (Color::LightYellow, false) => "\x1b[93m",
        (Color::LightBlue, false) => "\x1b[94m",
        (Color::LightMagenta, false) => "\x1b[95m",
        (Color::LightCyan, false) => "\x1b[96m",
        (Color::White, false) => "\x1b[97m",
        (Color::Black, true) => "\x1b[40m",
        (Color::Red, true) => "\x1b[41m",
        (Color::Green, true) => "\x1b[42m",
        (Color::Yellow, true) => "\x1b[43m",
        (Color::Blue, true) => "\x1b[44m",
        (Color::Magenta, true) => "\x1b[45m",
        (Color::Cyan, true) => "\x1b[46m",
        (Color::Gray, true) => "\x1b[47m",
        (Color::DarkGray, true) => "\x1b[100m",
        (Color::LightRed, true) => "\x1b[101m",
        (Color::LightGreen, true) => "\x1b[102m",
        (Color::LightYellow, true) => "\x1b[103m",
        (Color::LightBlue, true) => "\x1b[104m",
        (Color::LightMagenta, true) => "\x1b[105m",
        (Color::LightCyan, true) => "\x1b[106m",
        (Color::White, true) => "\x1b[107m",
        _ => "",
    }
}
