//! Production-Path Scene Gallery (ADR-0259 `[INV-TUI-PREVIEW-02]`, ADR-0285).
//!
//! Renders every canonical Nuo surface — the transcript stream, the trust
//! review, the patch review, the fleet dashboard, all five settings categories,
//! the permission sheet, the question modal, stdin injection, `ask_user`, the
//! thread picker, the follow-up queue, the context-plan inspector, Thread Stats
//! and Session Trace — by calling the production shell/view renderers directly
//! over domain fixtures. There is no parallel component abstraction, no second
//! status type, and no footprint in the shipped `nuo` binary.
//!
//! `gallery/mod.rs` holds the registry and the rendering/artifact code; it is
//! compiled by this example *and* by
//! `crates/nuo/tests/scene_gallery_snapshot.rs`, so the workbench and the
//! visual-regression gate cannot drift apart.
//!
//! ## Usage
//!
//! Interactive live TTY workbench (60 ms animation loop):
//! ```text
//! cargo run -p nuo --example scene_gallery
//! ```
//!
//! Headless 24-bit ANSI dump (great for side-by-side color review):
//! ```text
//! cargo run -p nuo --example scene_gallery -- --dump --theme zen --scene 1
//! cargo run -p nuo --example scene_gallery -- --dump --theme all --scene all --width 110 --height 34
//! cargo run -p nuo --example scene_gallery -- --dump --plain --scene transcript-running
//! ```
//!
//! The exact artifact the snapshot test asserts (text grid + style legend +
//! per-row style map):
//! ```text
//! cargo run -p nuo --example scene_gallery -- --dump --ink --scene settings-appearance
//! ```
//!
//! ## Interactive keys
//! - `1`..`9` / `←` `→` : jump to scene N, or step through every scene
//! - `t` / `T`          : next / previous built-in theme
//! - `v`                : cycle simulated viewport (`Full`, `120×34`, `80×24`, `60×20`)
//! - `Space`            : pause / resume the breathing animation
//! - `q` / `Esc` / `^C` : quit

use std::io::{self, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use graticule::{
    Backend, Block, Event, Frame, InputReader, KeyCode, KeyEventKind, KeyModifiers, Line, Modifier,
    MouseMode, Paragraph, Rect, Span, Style, TerminalSession, TestTerminal, live_terminal,
    session_config_for_profile,
};
use nuo_ui_primitives::theme::{COLOR_SCHEMES, Theme};

mod gallery;

use gallery::{FIXED_ELAPSED, FIXED_SPINNER_PHASE, SceneCtx, SceneDef};

/// Simulated viewport sizes the workbench can constrain the frame to.
const VIEWPORTS: [ViewportPreset; 4] = [
    ViewportPreset::Full,
    ViewportPreset::Fixed(120, 34),
    ViewportPreset::Fixed(80, 24),
    ViewportPreset::Fixed(60, 20),
];

#[derive(Clone, Copy)]
enum ViewportPreset {
    Full,
    Fixed(u16, u16),
}

impl ViewportPreset {
    fn label(self) -> String {
        match self {
            Self::Full => "Full".to_string(),
            Self::Fixed(width, height) => format!("{width}×{height}"),
        }
    }

    fn resolve(self, outer: Rect) -> Rect {
        match self {
            Self::Full => outer,
            Self::Fixed(width, height) => Rect::new(
                outer.x,
                outer.y,
                width.min(outer.width).max(1),
                height.min(outer.height).max(1),
            ),
        }
    }
}

/// What `--dump` writes for each frame.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DumpFormat {
    /// 24-bit ANSI truecolor.
    Ansi,
    /// Text grid only.
    Plain,
    /// The snapshot artifact: text grid plus the style legend and map.
    Ink,
}

struct CliOptions {
    dump: bool,
    format: DumpFormat,
    theme: Option<String>,
    scene: Option<String>,
    width: u16,
    height: u16,
}

impl Default for CliOptions {
    fn default() -> Self {
        Self {
            dump: false,
            format: DumpFormat::Ansi,
            theme: None,
            scene: None,
            width: gallery::SNAPSHOT_WIDTH,
            height: gallery::SNAPSHOT_HEIGHT,
        }
    }
}

fn parse_cli() -> Result<CliOptions, String> {
    let mut opts = CliOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dump" => opts.dump = true,
            "--plain" => opts.format = DumpFormat::Plain,
            "--ink" => opts.format = DumpFormat::Ink,
            "--theme" => {
                opts.theme = Some(args.next().ok_or("--theme requires a value")?);
            }
            "--scene" => {
                opts.scene = Some(
                    args.next()
                        .ok_or("--scene requires a value (id, 1..N, or all)")?,
                );
            }
            "--width" => {
                let value = args.next().ok_or("--width requires a value")?;
                opts.width = value
                    .parse::<u16>()
                    .map_err(|_| format!("invalid --width: {value}"))?;
            }
            "--height" => {
                let value = args.next().ok_or("--height requires a value")?;
                opts.height = value
                    .parse::<u16>()
                    .map_err(|_| format!("invalid --height: {value}"))?;
            }
            "--list" => {
                list_catalog();
                std::process::exit(0);
            }
            "-h" | "--help" => {
                print_help();
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other} (try --help)")),
        }
    }
    if opts.width == 0 || opts.height == 0 {
        return Err("--width and --height must be at least 1".to_string());
    }
    Ok(opts)
}

fn list_catalog() {
    println!("Scenes:");
    let mut number = 0usize;
    for domain in gallery::Domain::ALL {
        println!("  {}", domain.label());
        for scene in gallery::scenes()
            .iter()
            .filter(|scene| scene.domain == *domain)
        {
            number += 1;
            println!("    {number:>2}: {:<22} {}", scene.id, scene.title);
        }
    }
    println!("\nThemes:");
    for preset in &COLOR_SCHEMES {
        println!(
            "  {:<12} {} — {}",
            preset.id, preset.label, preset.description
        );
    }
}

fn print_help() {
    let last = gallery::scenes().len();
    println!(
        "Nuo Production-Path Scene Gallery (ADR-0259 / ADR-0285)\n\n\
         Interactive:\n  cargo run -p nuo --example scene_gallery\n\n\
         Headless dump:\n  cargo run -p nuo --example scene_gallery -- --dump \
         [--theme <id|all>] [--scene <id|1..{last}|all>] [--width N] [--height N] \
         [--plain|--ink]\n\n\
         Catalog:\n  cargo run -p nuo --example scene_gallery -- --list\n\n\
         Themes: {}\n\
         Scenes: 1..{last}, or any id from --list",
        gallery::theme_ids().join(", ")
    );
}

fn main() {
    let opts = match parse_cli() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("error: {message}");
            std::process::exit(2);
        }
    };
    let result = if opts.dump {
        run_dump(&opts)
    } else {
        run_interactive(&opts)
    };
    if let Err(error) = result {
        eprintln!("scene_gallery error: {error}");
        std::process::exit(1);
    }
}

fn run_dump(opts: &CliOptions) -> io::Result<()> {
    let theme_ids: Vec<String> = match opts.theme.as_deref() {
        Some("all") => gallery::theme_ids(),
        Some(id) => vec![Theme::normalize_color_scheme(id)],
        None => vec!["zen".to_string()],
    };
    let scenes: Vec<&SceneDef> = match opts.scene.as_deref() {
        Some("all") => gallery::scenes().iter().collect(),
        Some(query) => match gallery::scene(query) {
            Some(scene) => vec![scene],
            None => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unknown scene `{query}` (try --list)"),
                ));
            }
        },
        None => vec![&gallery::scenes()[0]],
    };

    let mut stdout = io::stdout().lock();
    for theme_id in &theme_ids {
        let (label, theme) = gallery::theme_for(theme_id);
        let ctx = SceneCtx::new(&theme, theme_id);
        for scene in &scenes {
            writeln!(
                stdout,
                "=== {}/{}: {} [{}] | Theme: {} ({}) | {}×{} ===",
                position_of(scene),
                gallery::scenes().len(),
                scene.title,
                scene.id,
                label,
                theme_id,
                opts.width,
                opts.height
            )?;
            let rendered = match opts.format {
                DumpFormat::Ink => gallery::render_ink(scene, &ctx, opts.width, opts.height),
                DumpFormat::Plain => {
                    gallery::render_ansi(scene, &ctx, opts.width, opts.height, true)
                }
                DumpFormat::Ansi => {
                    gallery::render_ansi(scene, &ctx, opts.width, opts.height, false)
                }
            };
            write!(stdout, "{rendered}")?;
            if opts.format == DumpFormat::Ansi {
                writeln!(stdout)?;
            }
        }
    }
    stdout.flush()
}

fn position_of(scene: &SceneDef) -> usize {
    gallery::scenes()
        .iter()
        .position(|candidate| candidate.id == scene.id)
        .map_or(0, |index| index + 1)
}

fn run_interactive(opts: &CliOptions) -> io::Result<()> {
    let profile = nuo::shell::terminal::detect_terminal_profile();
    let config = session_config_for_profile(&profile, MouseMode::None);
    let _session = TerminalSession::enter(config)?;
    let backend = Backend::new(io::stdout()).with_profile(profile);
    let mut terminal = live_terminal(backend);

    let (sender, receiver) = mpsc::channel();
    let _reader = InputReader::spawn_with(move |event| {
        if let Event::Key(key) = &event
            && key.kind == KeyEventKind::Release
        {
            return true;
        }
        sender.send(event).is_ok()
    })?;

    let mut scene_index = opts
        .scene
        .as_deref()
        .and_then(gallery::scene)
        .map_or(0, position_of)
        .saturating_sub(1);
    let mut theme_index = opts
        .theme
        .as_deref()
        .map(Theme::color_scheme_index)
        .unwrap_or(0);
    let mut viewport_index = 0usize;
    let mut paused = false;
    let mut spinner_phase = FIXED_SPINNER_PHASE;

    loop {
        let theme_id_owned = COLOR_SCHEMES[theme_index].id.to_string();
        let theme_id = theme_id_owned.as_str();
        let (theme_label, theme) = gallery::theme_for(theme_id);
        let viewport = VIEWPORTS[viewport_index];
        let scene = &gallery::scenes()[scene_index];

        terminal.draw(|frame| {
            let full = frame.area();
            frame.render_widget(
                &mut Block::default().style(Style::default().bg(theme.surface())),
                full,
            );
            if full.height < 2 {
                return;
            }
            let content = Rect::new(full.x, full.y, full.width, full.height - 1);
            let bar = Rect::new(full.x, full.y + full.height - 1, full.width, 1);
            let scene_area = viewport.resolve(content);

            let ctx = SceneCtx {
                theme: &theme,
                theme_id,
                spinner_phase,
                round_started_at: Some(Instant::now() - FIXED_ELAPSED),
            };
            let mut scratch = TestTerminal::new(scene_area.width, scene_area.height);
            scratch.draw(|scratch_frame| (scene.draw)(scratch_frame, &ctx));
            gallery::blit_grid(frame, scene_area, scratch.buffer());
            draw_chrome(
                frame,
                bar,
                ChromeState {
                    scene,
                    scene_index,
                    theme_label: &theme_label,
                    viewport,
                    paused,
                    theme: &theme,
                },
            );
        })?;

        match receiver.recv_timeout(Duration::from_millis(60)) {
            Ok(Event::Key(key)) => {
                let ctrl_c =
                    key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL);
                if ctrl_c || key.code == KeyCode::Esc || key.code == KeyCode::Char('q') {
                    break;
                }
                match key.code {
                    KeyCode::Char(digit @ '1'..='9') => {
                        let wanted = (digit as usize) - ('1' as usize);
                        if wanted < gallery::scenes().len() {
                            scene_index = wanted;
                        }
                    }
                    KeyCode::Right | KeyCode::Char('l') => {
                        scene_index = (scene_index + 1) % gallery::scenes().len();
                    }
                    KeyCode::Left | KeyCode::Char('h') => {
                        scene_index =
                            (scene_index + gallery::scenes().len() - 1) % gallery::scenes().len();
                    }
                    KeyCode::Char('t') => {
                        theme_index = (theme_index + 1) % COLOR_SCHEMES.len();
                    }
                    KeyCode::Char('T') => {
                        theme_index = (theme_index + COLOR_SCHEMES.len() - 1) % COLOR_SCHEMES.len();
                    }
                    KeyCode::Char('v') => {
                        viewport_index = (viewport_index + 1) % VIEWPORTS.len();
                    }
                    KeyCode::Char(' ') => {
                        paused = !paused;
                    }
                    _ => {}
                }
            }
            Ok(Event::Resize(_, _)) => {}
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !paused {
                    spinner_phase = spinner_phase.wrapping_add(1);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    Ok(())
}

/// What the workbench's status row states about the frame being shown.
struct ChromeState<'a> {
    scene: &'a SceneDef,
    scene_index: usize,
    theme_label: &'a str,
    viewport: ViewportPreset,
    paused: bool,
    theme: &'a Theme,
}

fn draw_chrome(frame: &mut Frame<'_>, bar: Rect, state: ChromeState<'_>) {
    let ChromeState {
        scene,
        scene_index,
        theme_label,
        viewport,
        paused,
        theme,
    } = state;
    let background = theme.raised();
    let status = if paused { "paused" } else { "live" };
    let last = gallery::scenes().len();
    let line = Line::from(vec![
        Span::styled(
            " GALLERY ",
            Style::default()
                .fg(theme.surface())
                .bg(theme.brand())
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" [{}/{}] {} ", scene_index + 1, last, scene.title),
            Style::default()
                .fg(theme.fg())
                .bg(background)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" │ ", Style::default().fg(theme.dim()).bg(background)),
        Span::styled("Theme: ", Style::default().fg(theme.muted()).bg(background)),
        Span::styled(
            theme_label.to_string(),
            Style::default()
                .fg(theme.running())
                .bg(background)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" │ ", Style::default().fg(theme.dim()).bg(background)),
        Span::styled(
            format!("{} ({status})", viewport.label()),
            Style::default().fg(theme.muted()).bg(background),
        ),
        Span::styled(
            "  [1-9/←→ scene  t/T theme  v size  Space anim  q quit]",
            Style::default().fg(theme.dim()).bg(background),
        ),
        Span::styled(
            format!("  {}", scene.id),
            Style::default().fg(theme.dim()).bg(background),
        ),
    ]);
    frame.render_widget(
        &mut Paragraph::new(line).style(Style::default().bg(background)),
        bar,
    );
}
