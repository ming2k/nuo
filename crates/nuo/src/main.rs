// Unit tests assert by panicking: a failed `unwrap`/`expect`/`panic!` *is* the
// test result. `cfg_attr(test, ..)` scopes that exemption to the test build only,
// so the shipped graph stays under the workspace `deny` for these lints.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use nuo::transport;
mod cli;
mod commands;
mod identity;
mod status;
mod supervisor;

use status::{StatusOptions, run as run_status};
use supervisor::{
    ServerStart, detach_server, reload_server, restart_server, run_server_foreground, stop_server,
};

use cli::{CliArgs, Mode, ServerAction};
use std::path::PathBuf;

/// Worker-thread stack size for the server.
const WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;

/// `nuo init [dir]` — scaffold the project-local `.nuo/` tree.
///
/// The same helper the composer's retired `/init` spelled, called with no session: creating
/// config files is a workspace operation, and it must not need an agent to exist (ADR-0289).
fn run_init(dir: Option<String>) -> Result<(), Box<dyn std::error::Error>> {
    let base = dir.map_or_else(|| PathBuf::from("."), PathBuf::from);
    match nuo_server::product::project::init_nuo_config(&base) {
        Ok(created) if created.is_empty() => {
            println!(
                "nuo is already configured in '{}'. Nothing to do.",
                base.display()
            );
        }
        Ok(created) => {
            println!("Initialized nuo configuration in '{}'.", base.display());
            for path in created {
                println!("- {path}");
            }
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // [INV-DEV-03]: Unconditional first-line sandbox bootstrap before any
    // path, provider registry, tracing, or Tokio runtime initialization.
    nuo::dev_env::init();
    nuo_server::api::provider_registry::init();
    let is_server_mode = std::env::args().any(|arg| arg == "server");
    let _tracing_guard = if is_server_mode {
        transport::init_server_tracing()
    } else {
        transport::init_tracing()
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .thread_stack_size(WORKER_STACK_BYTES)
        .enable_all()
        .build()?;
    let result = runtime.block_on(run());
    // The usage flusher batches spend off the runtime; make the last window
    // durable before the process exits (ADR-0238).
    if let Err(error) = nuo_persistence::connection_usage::ConnectionUsage::flush_if_dirty() {
        eprintln!("nuo: could not flush connection usage: {error}");
    }
    runtime.shutdown_background();
    result
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let parsed = match cli::parse(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("nuo: {error}\n\nRun 'nuo --help' for more information.");
            std::process::exit(2);
        }
    };

    let CliArgs {
        mode,
        project: project_override,
    } = parsed;

    match mode {
        Mode::Interactive(args) => run_interactive(args).await,
        Mode::Version => {
            println!("nuo {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Mode::Help(topic) => {
            if let Some(text) = cli::help_text(topic.as_deref()) {
                print!("{text}");
            }
            Ok(())
        }
        Mode::Completions(shell) => {
            print!("{}", cli::completion_script(shell));
            Ok(())
        }
        Mode::Thread(action) => commands::thread::run(action, project_override).await,
        Mode::Update(action) => commands::update::run(action).await,
        Mode::Init { dir } => run_init(dir),
        Mode::Server(action) => run_server_action(action, project_override).await,
    }
}

#[cfg(feature = "interactive")]
async fn run_interactive(args: Vec<String>) -> Result<(), Box<dyn std::error::Error>> {
    let tui_args = nuo::shell::cli::parse(&args)?;
    nuo::shell::runner::run_with_options(tui_args).await
}

#[cfg(not(feature = "interactive"))]
async fn run_interactive(_args: Vec<String>) -> Result<(), Box<dyn std::error::Error>> {
    Err("interactive mode is unavailable: this build was compiled without the `interactive` feature"
        .into())
}

/// server verb dispatch (the server verbs own start/stop/restart/status/token).
async fn run_server_action(
    action: ServerAction,
    project_override: Option<PathBuf>,
) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        ServerAction::Start {
            foreground,
            port,
            public,
            no_local_auth,
            idle_exit_minutes,
            shutdown_grace_secs,
            zero_tcp,
        } => {
            let flags = ServerStart {
                port,
                public,
                no_local_auth,
                idle_exit_minutes,
                shutdown_grace_secs,
                zero_tcp,
            };
            if !foreground {
                return detach_server(&flags).await;
            }
            run_server_foreground(flags).await
        }
        ServerAction::Stop => stop_server().await,
        ServerAction::Reload => reload_server().await,
        ServerAction::Restart {
            force,
            port,
            public,
            no_local_auth,
            idle_exit_minutes,
            shutdown_grace_secs,
            zero_tcp,
        } => {
            let flags = ServerStart {
                port,
                public,
                no_local_auth,
                idle_exit_minutes,
                shutdown_grace_secs,
                zero_tcp,
            };
            restart_server(&flags, force).await
        }
        ServerAction::Token => {
            let project_root = project_override
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            let info = transport::discover(&project_root)
                .await
                .ok_or("no local nuo server is running")?;
            match info.token {
                Some(token) => println!("{token}"),
                None => eprintln!("nuo: server authentication is disabled."),
            }
            Ok(())
        }
        ServerAction::Status {
            watch,
            json,
            include_idle,
            diagnostic,
        } => {
            let project_root = project_override
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            run_status(
                &project_root,
                StatusOptions {
                    watch,
                    json,
                    include_idle,
                    diagnostic,
                },
            )
            .await
        }
    }
}
