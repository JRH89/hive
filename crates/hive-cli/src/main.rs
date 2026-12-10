//! `hive` — the command-line entry point and TUI launcher.

mod context;
mod mcp;
mod setup;
mod tasks;

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use hive_core::brand;
use hive_core::client::{Client, ClientError};
use hive_core::config::Config;
use hive_core::launch;
use hive_core::paths::Paths;
use hive_protocol::{
    AgentStatus, ClientMessage, NewWorktree, ServerMessage, SessionId, SessionInfo, SessionState,
    TermSize, WorkspaceInfo, WorktreeInfo,
};
use hive_tui::{Outcome, Start};

#[derive(Parser)]
#[command(
    name = "hive",
    version,
    about = format!("{} {} — {}", brand::MARK, brand::NAME, brand::TAGLINE),
    long_about = format!("{} {} — {}\n\n\
        A terminal multiplexer for AI coding agents.\n\n\
        Agents run inside `hived`, a background daemon, so they keep running \
        after you detach or close the terminal. Run `hive` with no arguments \
        to open the interface.", brand::MARK, brand::NAME, brand::TAGLINE),
    after_help = "Examples:\n  \
        hive                      open the interface (reattaches to the newest session)\n  \
        hive new claude           launch Claude Code here and attach\n  \
        hive new codex -w         launch Codex in its own git worktree\n  \
        hive new shell -d -l ops  start a shell in the background\n  \
        hive list                 see sessions, workspaces and branches\n\n\
        In the interface, press Ctrl+Space then ? for keys, or Ctrl+Space then : for commands.\n\
        Config: ~/.config/hive/config.toml (see examples/config.toml)."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Launch an agent in a new session and attach to it
    #[command(after_help = "Examples:\n  \
        hive new                       the default agent ([general] default_agent)\n  \
        hive new claude -l api -C ~/src/api\n  \
        hive new codex -w              own worktree on branch hive/codex-<id>\n  \
        hive new codex -b fix/login    own worktree on branch fix/login\n  \
        hive new claude -- --model opus   pass arguments to the agent")]
    New {
        /// Agent name (see `hive agents`), `shell`, or one from config
        agent: Option<String>,
        /// Session label (defaults to the agent name)
        #[arg(short, long)]
        label: Option<String>,
        /// Working directory (defaults to the current directory)
        #[arg(short = 'C', long)]
        cwd: Option<PathBuf>,
        /// Workspace name or id (defaults to the one containing the directory)
        #[arg(short = 'W', long)]
        workspace: Option<String>,
        /// Run in a new git worktree of the workspace's repository
        #[arg(short, long)]
        worktree: bool,
        /// Branch for the worktree (implies --worktree; created if missing)
        #[arg(short, long)]
        branch: Option<String>,
        /// Create the session without attaching
        #[arg(short, long)]
        detached: bool,
        /// Extra arguments passed to the agent
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// List sessions
    #[command(alias = "ls")]
    List,
    /// Attach to a session
    Attach { session: SessionId },
    /// Terminate a session and remove it
    Kill { session: SessionId },
    /// Show daemon and session summary
    Status,
    /// Manage workspaces (groups of sessions, usually one repository each)
    #[command(alias = "ws")]
    Workspace {
        #[command(subcommand)]
        action: WorkspaceAction,
    },
    /// Manage git worktrees created for agents
    #[command(alias = "wt")]
    Worktree {
        #[command(subcommand)]
        action: WorktreeAction,
    },
    /// List the agents Hive can launch and recognise, and which are installed
    Agents {
        /// Also list known agents that are not installed
        #[arg(short, long)]
        all: bool,
    },
    /// Report an agent's status for a session (for agents to call)
    #[command(
        after_help = "Agents running in Hive see HIVE_SESSION_ID and HIVE_BIN_PATH.\n\
        Example:\n  \
        \"$HIVE_BIN_PATH\" report-agent --agent truss --state blocked --message 'approve edit?'"
    )]
    ReportAgent {
        /// Session id (defaults to $HIVE_SESSION_ID)
        session: Option<SessionId>,
        #[arg(long)]
        agent: String,
        /// idle, working, blocked or unknown
        #[arg(long, value_parser = parse_status)]
        state: AgentStatus,
        #[arg(long)]
        message: Option<String>,
        /// Reports not numbered above the last one are ignored (defaults to
        /// the current time in milliseconds)
        #[arg(long)]
        seq: Option<u64>,
        /// Accepted for herdr compatibility; ignored
        #[arg(long, hide = true)]
        source: Option<String>,
        /// Accepted for herdr compatibility; ignored
        #[arg(long, hide = true)]
        agent_session_id: Option<String>,
        /// Accepted for herdr compatibility (resume command); ignored
        #[arg(last = true, hide = true)]
        resume: Vec<String>,
    },
    /// Clear an agent's status report; screen detection takes over again
    ReleaseAgent {
        /// Session id (defaults to $HIVE_SESSION_ID)
        session: Option<SessionId>,
        #[arg(long)]
        agent: String,
        #[arg(long, hide = true)]
        source: Option<String>,
        #[arg(long, hide = true)]
        seq: Option<u64>,
    },
    /// Browse and edit the notes vault: a tree, rendered notes, links, search
    #[command(
        after_help = "Opens the vault for the current directory (a folder with \
        .obsidian/ in this repository), or DIR. In the interface, Ctrl+Space N opens it beside \
        the focused pane when [integrations.obsidian] is on. Press ? inside for keys."
    )]
    Notes {
        /// Folder of markdown notes (defaults to the vault found from here)
        dir: Option<PathBuf>,
    },
    /// Search, read and add to the space's notes (for agents and scripts)
    #[command(
        after_help = "The vault is a folder with .obsidian/ in the current repository \
        (or $HIVE_VAULT, or --vault). Agents can run these to find project knowledge:\n  \
        hive context search how are worktrees cleaned up\n  \
        hive context get \"ADR-0012\"\n  \
        hive context add Hive/Decisions \"Chose X because Y\""
    )]
    Context {
        /// The vault to use instead of finding one from here
        #[arg(long, global = true)]
        vault: Option<PathBuf>,
        #[command(subcommand)]
        action: context::ContextAction,
    },
    /// Check the installation: paths, config, daemon, terminal and agents
    Doctor,
    /// Install the latest release over this one (Linux and macOS binaries)
    #[command(
        after_help = "Downloads the official installer from GitHub, which verifies \
        the SHA-256 checksum, and installs next to the running hive. A running \
        daemon keeps the old version until `hive daemon stop`."
    )]
    Update {
        /// Release tag to install instead of the latest, e.g. v0.2.0
        #[arg(long = "tag")]
        tag: Option<String>,
    },
    /// Manage the background daemon
    Daemon {
        #[command(subcommand)]
        action: DaemonAction,
    },
    /// Manage the workspace task board for multi-agent orchestration
    Task {
        /// Task directory (defaults to `<workspace>/.hive/tasks`)
        #[arg(long)]
        dir: Option<PathBuf>,
        #[command(subcommand)]
        action: tasks::TaskAction,
    },
    /// Spawn a specialist subagent using a configured `[roles.<name>]`
    Spawn {
        /// Role name from `[roles.*]` in config.toml
        #[arg(short, long)]
        role: String,
        /// Optional task id to link and move to in_progress
        #[arg(short, long)]
        task: Option<u32>,
        /// Run in a new git worktree (overrides role default if set)
        #[arg(short, long)]
        worktree: bool,
        /// Branch name for the worktree
        #[arg(short, long)]
        branch: Option<String>,
        /// Working directory
        #[arg(short = 'C', long)]
        cwd: Option<PathBuf>,
        /// Initial prompt delivered to the spawned agent
        #[arg(short, long)]
        prompt: Option<String>,
        /// Task directory (defaults to `<workspace>/.hive/tasks`)
        #[arg(long)]
        tasks_dir: Option<PathBuf>,
        /// Spawn even if the task already has a running session
        #[arg(long)]
        force: bool,
    },
    /// Send a message directly to a running session
    Msg { session: SessionId, message: String },
    /// Wait until a session finishes or reports blocked
    Wait {
        session: SessionId,
        /// Optional timeout in seconds
        #[arg(short, long)]
        timeout: Option<u64>,
    },
    /// Open the interactive Kanban task board TUI
    Board {
        /// Task directory (defaults to `<workspace>/.hive/tasks`)
        dir: Option<PathBuf>,
    },
    /// Run a local stdio MCP server exposing Hive's task board and delegation tools
    Mcp {
        /// Task directory (defaults to `<workspace>/.hive/tasks`)
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// List configured orchestration roles/models and their routing strengths
    Roles {
        /// Emit JSON
        #[arg(long)]
        json: bool,
    },
    /// Interactive wizard to detect installed agents and configure `[roles.*]`
    Setup,
}

#[derive(Subcommand)]
enum WorkspaceAction {
    /// List workspaces
    #[command(alias = "ls")]
    List,
    /// Add a workspace for a directory (its repository root inside git)
    Add {
        path: PathBuf,
        #[arg(short, long)]
        name: Option<String>,
    },
    /// Rename a workspace
    Rename { workspace: String, name: String },
    /// Forget a workspace that has no sessions (nothing on disk changes)
    #[command(alias = "remove")]
    Rm { workspace: String },
}

#[derive(Subcommand)]
enum WorktreeAction {
    /// List a repository's worktrees with their state
    #[command(alias = "ls")]
    List {
        /// Workspace name or id (defaults to the one containing the current directory)
        #[arg(short = 'W', long)]
        workspace: Option<String>,
    },
    /// Remove a worktree. Refused while a session runs in it. The branch is kept
    #[command(alias = "remove")]
    Rm {
        path: PathBuf,
        /// Also discard uncommitted changes
        #[arg(long)]
        force: bool,
        /// Don't ask for confirmation with --force
        #[arg(short, long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum DaemonAction {
    /// Start the daemon if it is not running
    Start,
    /// Stop the daemon. Ends all sessions; they are offered for relaunch
    /// next time
    Stop {
        /// Don't ask, even with sessions running
        #[arg(short, long)]
        yes: bool,
    },
    /// Show whether the daemon is running
    Status,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let paths = Paths::resolve();
    init_logging(&paths);
    let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
    match runtime.block_on(run(cli, paths)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hive: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Logs go to a file: stdout belongs to the TUI.
fn init_logging(paths: &Paths) {
    let Ok(()) = paths.ensure_state_dir() else {
        return;
    };
    let Ok(file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(paths.state_dir.join("hive.log"))
    else {
        return;
    };
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("HIVE_LOG")
                .unwrap_or_else(|_| "warn".into()),
        )
        .with_ansi(false)
        .with_writer(std::sync::Mutex::new(file))
        .init();
}

#[cfg(not(windows))]
const INSTALLER: &str = "https://github.com/jrh89/hive/releases/latest/download/install.sh";

#[cfg(windows)]
const INSTALLER_PS1: &str = "https://github.com/jrh89/hive/releases/latest/download/install.ps1";

/// Windows: the PowerShell installer, which moves the running binaries
/// aside (Windows can't overwrite them) and installs next to them.
#[cfg(windows)]
fn update(tag: Option<&str>) -> anyhow::Result<()> {
    use std::process::Command as Cmd;
    let exe = std::env::current_exe().context("cannot locate the running hive")?;
    let dir = exe
        .parent()
        .context("cannot locate the running hive's directory")?;
    let mut install = Cmd::new("powershell.exe");
    install
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command"])
        .arg(format!("irm '{INSTALLER_PS1}' | iex"))
        .env("HIVE_INSTALL_DIR", dir);
    if let Some(tag) = tag {
        install.env("HIVE_VERSION", tag);
    }
    if !install
        .status()
        .context("could not run powershell")?
        .success()
    {
        bail!("the installer failed (see above)");
    }
    Ok(())
}

/// Runs the release installer into the directory holding this binary.
#[cfg(not(windows))]
fn update(tag: Option<&str>) -> anyhow::Result<()> {
    use std::process::Command as Cmd;
    let exe = std::env::current_exe().context("cannot locate the running hive")?;
    let dir = exe
        .parent()
        .context("cannot locate the running hive's directory")?
        .to_path_buf();
    let tmp = tempfile_path();
    let fetched = if Cmd::new("curl").arg("--version").output().is_ok() {
        Cmd::new("curl")
            .args(["-fsSL", INSTALLER, "-o"])
            .arg(&tmp)
            .status()
    } else {
        Cmd::new("wget")
            .args(["-q", INSTALLER, "-O"])
            .arg(&tmp)
            .status()
    };
    match fetched {
        Ok(st) if st.success() => {}
        Ok(_) => bail!("could not download {INSTALLER}"),
        Err(e) => bail!("need curl or wget to update: {e}"),
    }
    let mut install = Cmd::new("sh");
    install.arg(&tmp).env("HIVE_INSTALL_DIR", &dir);
    if let Some(tag) = tag {
        install.env("HIVE_VERSION", tag);
    }
    let status = install.status();
    let _ = std::fs::remove_file(&tmp);
    if !status.context("could not run sh")?.success() {
        bail!("the installer failed (see above)");
    }
    Ok(())
}

#[cfg(not(windows))]
fn tempfile_path() -> PathBuf {
    std::env::temp_dir().join(format!("hive-install-{}.sh", std::process::id()))
}

const LATEST: &str = "https://github.com/jrh89/hive/releases/latest";
/// How long a "latest is vX" answer is trusted.
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);

/// Bare `hive`, like Codex and Claude Code: install a newer release, then
/// run it in place of this process. Never stops hive opening: any failure
/// is a warning and the current version carries on.
fn auto_update(paths: &Paths) {
    use std::io::IsTerminal;
    if cfg!(debug_assertions)
        || std::env::var_os("HIVE_NO_AUTO_UPDATE").is_some_and(|v| !v.is_empty() && v != "0")
        || !std::io::stdout().is_terminal()
    {
        return;
    }
    let Some(tag) = latest_tag(paths) else {
        return;
    };
    if !is_newer(&tag, env!("CARGO_PKG_VERSION")) {
        return;
    }
    // Before the installer replaces it: on Linux the path of a replaced
    // running binary reads as "... (deleted)".
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    eprintln!(
        "hive: updating {} to {tag} (turn off with [general] auto_update = false)",
        env!("CARGO_PKG_VERSION")
    );
    if let Err(e) = update(Some(&tag)) {
        eprintln!("hive: update failed, opening this version: {e:#}");
        std::thread::sleep(Duration::from_secs(2));
        return;
    }
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // The new binary must not loop if it somehow reports the old version.
    let mut next = std::process::Command::new(exe);
    next.args(args).env("HIVE_NO_AUTO_UPDATE", "1");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let e = next.exec();
        eprintln!("hive: updated, but could not restart: {e}");
    }
    #[cfg(not(unix))]
    match next.status() {
        Ok(st) => std::process::exit(st.code().unwrap_or(1)),
        Err(e) => eprintln!("hive: updated, but could not restart: {e}"),
    }
}

/// The latest release's tag, from GitHub's `releases/latest` redirect,
/// remembered for an hour in `latest-release` in the state dir.
fn latest_tag(paths: &Paths) -> Option<String> {
    let cache = paths.state_dir.join("latest-release");
    let fresh = std::fs::metadata(&cache)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < CHECK_EVERY);
    if fresh {
        return std::fs::read_to_string(&cache)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
    }
    let out = std::process::Command::new("curl")
        .args(["-fsSI", "--max-time", "3", LATEST])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let tag = tag_from_headers(&String::from_utf8_lossy(&out.stdout));
    // Remember a failed check too, so an offline start isn't slowed each time.
    let _ = std::fs::write(&cache, tag.as_deref().unwrap_or(""));
    tag
}

/// `location: https://github.com/jrh89/hive/releases/tag/v0.6.0` → `v0.6.0`.
fn tag_from_headers(headers: &str) -> Option<String> {
    headers
        .lines()
        .filter_map(|l| l.split_once(':'))
        .filter(|(k, _)| k.trim().eq_ignore_ascii_case("location"))
        .filter_map(|(_, v)| v.trim().rsplit_once("/tag/").map(|(_, t)| t.to_string()))
        .find(|t| t.starts_with('v') && !t.is_empty())
}

/// Whether release tag `tag` (`v1.2.3`) is a later version than `current`.
fn is_newer(tag: &str, current: &str) -> bool {
    let parse = |v: &str| -> Option<(u64, u64, u64)> {
        let mut it = v.trim_start_matches('v').split('.').map(|p| p.parse().ok());
        Some((it.next()??, it.next()??, it.next()??))
    };
    matches!((parse(tag), parse(current)), (Some(t), Some(c)) if t > c)
}

async fn run(cli: Cli, paths: Paths) -> anyhow::Result<()> {
    if matches!(cli.command, Some(Command::Doctor)) {
        // Runs before loading the config so it can report a broken one.
        return doctor(&paths).await;
    }
    if let Some(Command::Update { tag }) = &cli.command {
        return update(tag.as_deref());
    }
    if let Some(Command::Context { vault, action }) = cli.command {
        // Reads files only: no daemon, no config.
        return context::run(action, vault);
    }
    if let Some(Command::Task { dir, action }) = cli.command {
        return tasks::run_task(action, dir);
    }
    let connect = |auto_start: bool| {
        let paths = paths.clone();
        async move { Client::connect_or_start(&paths, "hive", auto_start).await }
    };
    if let Some(Command::Daemon { action }) = cli.command {
        // Needs no config, so a broken one can't keep the daemon running.
        return daemon(action, &paths, connect).await;
    }
    let config = Config::load(&paths.config_file)?;
    let auto = config.daemon.auto_start;
    if cli.command.is_none() && config.general.auto_update {
        auto_update(&paths);
    }

    match cli.command {
        None => tui(&paths, connect(auto).await?, config, Start::Auto).await,
        Some(Command::New {
            agent,
            label,
            cwd,
            workspace,
            worktree,
            branch,
            detached,
            args,
        }) => {
            let agent = agent.unwrap_or_else(|| config.general.default_agent.clone());
            let size = terminal_size();
            let mut client = connect(auto).await?;
            let workspace = match workspace {
                Some(w) => Some(find_workspace(&workspaces(&mut client).await?, &w)?),
                None => None,
            };
            // An explicit workspace launches in its root unless -C says otherwise.
            let cwd = cwd.or_else(|| workspace.as_ref().map(|w| PathBuf::from(&w.root)));
            let mut req = launch::create_request(&config, &agent, label, cwd, &args, size)?;
            req.workspace = workspace.map(|w| w.id);
            if worktree || branch.is_some() {
                req.worktree = Some(NewWorktree { branch });
            }
            if detached {
                let shared = sharing(&list(&mut client).await?, &req.cwd);
                client.send(&ClientMessage::CreateSession(req)).await?;
                let info = client
                    .recv_until(|m| match m {
                        ServerMessage::SessionCreated(i) => Some(i),
                        _ => None,
                    })
                    .await?;
                println!(
                    "created session {} ({}) in {}",
                    info.id, info.agent, info.cwd
                );
                if info.worktree.is_none() {
                    warn_shared(&shared, &info.cwd);
                }
                Ok(())
            } else {
                tui(&paths, client, config, Start::Create(req)).await
            }
        }
        Some(Command::Notes { dir }) => hive_tui::notes::run(dir, &config),
        Some(Command::Board { dir }) => hive_tui::board::run(dir, &config).await,
        Some(Command::Mcp { dir }) => mcp::run(&paths, &config, dir).await,
        Some(Command::Setup) => setup::run(&paths.config_file, &config),
        Some(Command::Roles { json }) => {
            let roles = config.all_roles();
            if json {
                println!("{}", serde_json::to_string_pretty(&roles)?);
            } else {
                for (name, r) in &roles {
                    let wt = if r.worktree { "worktree" } else { "shared" };
                    let strengths = if r.strengths.is_empty() {
                        "-".to_string()
                    } else {
                        r.strengths.join(", ")
                    };
                    println!(
                        "{:<12} agent:{:<10} {:<8} strengths: {}",
                        name, r.agent, wt, strengths
                    );
                }
            }
            Ok(())
        }
        Some(Command::Spawn {
            role,
            task,
            worktree,
            branch,
            cwd,
            prompt,
            tasks_dir,
            force,
        }) => {
            let mut client = connect(auto).await?;
            let info = tasks::run_spawn(
                &mut client,
                &config,
                tasks::SpawnArgs {
                    role,
                    task,
                    worktree,
                    branch,
                    cwd,
                    prompt,
                    size: terminal_size(),
                    force,
                },
                tasks_dir,
            )
            .await?;
            println!(
                "spawned session {} ({}) role={} in {}",
                info.id,
                info.agent,
                info.role.as_deref().unwrap_or("-"),
                info.cwd
            );
            Ok(())
        }
        Some(Command::Msg { session, message }) => {
            let mut client = connect(false).await.or_else(not_running)?;
            tasks::run_msg(&mut client, session, message).await?;
            println!("sent message to session {session}");
            Ok(())
        }
        Some(Command::Wait { session, timeout }) => {
            let mut client = connect(false).await.or_else(not_running)?;
            let info = tasks::run_wait(&mut client, session, timeout).await?;
            println!(
                "session {} ({}) state={:?}",
                info.id, info.agent, info.state
            );
            Ok(())
        }
        Some(Command::List) => {
            let mut client = connect(false).await.or_else(not_running)?;
            let sessions = list(&mut client).await?;
            print_sessions(&sessions, &workspaces(&mut client).await?);
            Ok(())
        }
        Some(Command::Workspace { action }) => {
            workspace(action, connect(false).await.or_else(not_running)?).await
        }
        Some(Command::Worktree { action }) => {
            worktree(action, connect(false).await.or_else(not_running)?).await
        }
        Some(Command::Attach { session }) => {
            let mut client = connect(false).await.or_else(not_running)?;
            if !list(&mut client).await?.iter().any(|s| s.id == session) {
                bail!("no session with id {session} (see `hive list`)");
            }
            tui(&paths, client, config, Start::Attach(session)).await
        }
        Some(Command::Kill { session }) => {
            let mut client = connect(false).await.or_else(not_running)?;
            client.send(&ClientMessage::KillSession(session)).await?;
            client
                .recv_until(|m| {
                    matches!(m, ServerMessage::SessionRemoved(id) if id == session).then_some(())
                })
                .await?;
            println!("session {session} terminated");
            Ok(())
        }
        Some(Command::Status) => {
            match connect(false).await {
                Ok(mut client) => {
                    let sessions = list(&mut client).await?;
                    let active = sessions.iter().filter(|s| s.state.is_alive()).count();
                    println!(
                        "{} {}  daemon running (pid {}) · {} active · {} exited",
                        brand::MARK,
                        brand::NAME,
                        client.daemon.pid,
                        active,
                        sessions.len() - active
                    );
                }
                Err(ClientError::NotRunning(_)) => {
                    println!("{} {}  daemon not running", brand::MARK, brand::NAME)
                }
                Err(e) => return Err(e.into()),
            }
            Ok(())
        }
        Some(Command::Agents { all }) => {
            print_agents(&config, all);
            Ok(())
        }
        Some(Command::ReportAgent {
            session,
            agent,
            state,
            message,
            seq,
            ..
        }) => {
            let session = session_or_env(session)?;
            let seq = seq.unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(1, |d| d.as_millis() as u64)
            });
            let mut client = connect(false).await.or_else(not_running)?;
            let msg = ClientMessage::ReportAgent {
                session,
                agent,
                status: state,
                message,
                seq,
            };
            request(&mut client, msg).await
        }
        Some(Command::ReleaseAgent { session, agent, .. }) => {
            let session = session_or_env(session)?;
            let mut client = connect(false).await.or_else(not_running)?;
            request(&mut client, ClientMessage::ReleaseAgent { session, agent }).await
        }
        Some(
            Command::Doctor
            | Command::Update { .. }
            | Command::Daemon { .. }
            | Command::Context { .. }
            | Command::Task { .. },
        ) => {
            unreachable!("handled before loading the config")
        }
    }
}

async fn daemon<F, Fut>(action: DaemonAction, paths: &Paths, connect: F) -> anyhow::Result<()>
where
    F: Fn(bool) -> Fut,
    Fut: std::future::Future<Output = Result<Client, ClientError>>,
{
    match action {
        DaemonAction::Start => {
            let client = connect(true).await?;
            println!("hived running (pid {})", client.daemon.pid);
        }
        DaemonAction::Status => match connect(false).await {
            Ok(client) => println!(
                "hived {} running (pid {})\nsocket: {}",
                client.daemon.version,
                client.daemon.pid,
                paths.endpoint()
            ),
            Err(ClientError::NotRunning(_)) => println!("hived is not running"),
            Err(ClientError::VersionMismatch {
                daemon,
                client,
                daemon_pid,
            }) => println!(
                "hived running (pid {daemon_pid}) but speaks protocol v{daemon}, \
                 not v{client}: run `hive daemon stop` (ends its sessions; Ctrl+Space R in hive restarts them)\nsocket: {}",
                paths.endpoint()
            ),
            Err(e) => return Err(e.into()),
        },
        DaemonAction::Stop { yes } => match connect(false).await {
            Ok(mut client) => {
                let sessions = list(&mut client).await?;
                let alive: Vec<&SessionInfo> =
                    sessions.iter().filter(|s| s.state.is_alive()).collect();
                if !alive.is_empty() {
                    println!("Stopping hived ends {} session(s):", alive.len());
                    for s in &alive {
                        let agent = s.presence.as_ref().map_or(s.agent.as_str(), |p| &p.agent);
                        println!("  #{:<4} {:<10} {}", s.id, agent, s.cwd);
                    }
                    println!(
                        "They come back in hive to relaunch (Ctrl+Space R restores them all; agents resume their conversation)."
                    );
                    use std::io::IsTerminal as _;
                    if !yes && std::io::stdin().is_terminal() && !confirm("Stop hived?")? {
                        println!("Left running.");
                        return Ok(());
                    }
                }
                // Kept by daemons from 0.4.16 themselves; this covers older
                // ones, which forget their sessions on shutdown.
                if let Err(e) = paths
                    .ensure_state_dir()
                    .and_then(|_| hive_daemon::save_for_restore(&paths.state_dir, &sessions))
                {
                    eprintln!("warning: couldn't save sessions to restore: {e}");
                }
                client.send(&ClientMessage::Shutdown).await?;
                // Wait for the connection to close, i.e. the daemon to exit.
                let _ = tokio::time::timeout(Duration::from_secs(15), async {
                    while let Ok(Some(_)) = client.recv().await {}
                })
                .await;
                println!("hived stopped");
            }
            Err(ClientError::NotRunning(_)) => println!("hived is not running"),
            // An older (or newer) daemon after an upgrade: it can't decode our
            // Shutdown, but it told us its pid in the Welcome.
            Err(ClientError::VersionMismatch {
                daemon, daemon_pid, ..
            }) => {
                println!("stopping hived (pid {daemon_pid}, protocol v{daemon})");
                if hive_core::client::terminate_daemon(daemon_pid, Duration::from_secs(15))? {
                    println!("hived stopped");
                } else {
                    bail!("hived (pid {daemon_pid}) did not exit within 15 s");
                }
            }
            Err(e) => return Err(e.into()),
        },
    }
    Ok(())
}

async fn workspace(action: WorkspaceAction, mut client: Client) -> anyhow::Result<()> {
    match action {
        WorkspaceAction::List => {
            let ws = workspaces(&mut client).await?;
            let sessions = list(&mut client).await?;
            if ws.is_empty() {
                println!("no workspaces");
            } else {
                println!("  ID  NAME             SESSIONS  ROOT");
            }
            for w in ws {
                let n = sessions.iter().filter(|s| s.workspace == w.id).count();
                let git = if w.is_repo { "" } else { "  (not git)" };
                println!("{:>4}  {:<16} {:>8}  {}{git}", w.id, w.name, n, w.root);
            }
        }
        WorkspaceAction::Add { path, name } => {
            let path = std::path::absolute(&path).unwrap_or(path);
            client
                .send(&ClientMessage::CreateWorkspace {
                    path: path.display().to_string(),
                    name,
                })
                .await?;
            let w = client
                .recv_until(|m| match m {
                    ServerMessage::WorkspaceCreated(w) => Some(w),
                    _ => None,
                })
                .await?;
            println!("workspace {} ({}) at {}", w.id, w.name, w.root);
        }
        WorkspaceAction::Rename { workspace, name } => {
            let w = find_workspace(&workspaces(&mut client).await?, &workspace)?;
            client
                .send(&ClientMessage::RenameWorkspace {
                    workspace: w.id,
                    name,
                })
                .await?;
            let w = client
                .recv_until(|m| match m {
                    ServerMessage::WorkspaceUpdated(u) if u.id == w.id => Some(u),
                    _ => None,
                })
                .await?;
            println!("workspace {} is now {}", w.id, w.name);
        }
        WorkspaceAction::Rm { workspace } => {
            let w = find_workspace(&workspaces(&mut client).await?, &workspace)?;
            client.send(&ClientMessage::RemoveWorkspace(w.id)).await?;
            client
                .recv_until(|m| {
                    matches!(m, ServerMessage::WorkspaceRemoved(id) if id == w.id).then_some(())
                })
                .await?;
            println!("workspace {} ({}) removed", w.id, w.name);
        }
    }
    Ok(())
}

async fn worktree(action: WorktreeAction, mut client: Client) -> anyhow::Result<()> {
    match action {
        WorktreeAction::List { workspace } => {
            let ws = workspaces(&mut client).await?;
            let w = match workspace {
                Some(w) => find_workspace(&ws, &w)?,
                None => current_workspace(&ws)?,
            };
            client.send(&ClientMessage::ListWorktrees(w.id)).await?;
            let trees = client
                .recv_until(|m| match m {
                    ServerMessage::WorktreeList { worktrees, .. } => Some(worktrees),
                    _ => None,
                })
                .await?;
            println!("{} ({})", w.name, w.root);
            for t in trees {
                print_worktree(&t);
            }
        }
        WorktreeAction::Rm { path, force, yes } => {
            let path = std::path::absolute(&path).unwrap_or(path);
            if force
                && !yes
                && !confirm(&format!(
                    "Remove {} and discard any uncommitted changes in it?",
                    path.display()
                ))?
            {
                println!("cancelled");
                return Ok(());
            }
            client
                .send(&ClientMessage::RemoveWorktree {
                    path: path.display().to_string(),
                    force,
                })
                .await?;
            let result = client
                .recv_until(|m| match m {
                    ServerMessage::WorktreeRemoved { path } => Some(path),
                    _ => None,
                })
                .await;
            match result {
                Ok(p) => println!("removed worktree {p} (its branch was kept)"),
                Err(ClientError::Daemon(msg)) if msg.contains("uncommitted changes") => {
                    bail!("{msg}; commit or stash them, or pass --force to discard them")
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
    Ok(())
}

fn print_worktree(t: &WorktreeInfo) {
    let branch = t.branch.as_deref().unwrap_or("(detached)");
    let state = match t.dirty {
        Some(true) => "modified",
        Some(false) => "clean",
        None => "?",
    };
    let users = if t.sessions.is_empty() {
        String::new()
    } else {
        let ids: Vec<_> = t.sessions.iter().map(|id| format!("#{id}")).collect();
        format!("  sessions {}", ids.join(" "))
    };
    let kind = if t.main { "main" } else { "worktree" };
    println!("  {kind:<9} {branch:<24} {state:<9} {}{users}", t.path);
}

fn confirm(question: &str) -> anyhow::Result<bool> {
    print!("{question} [y/N] ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    Ok(matches!(answer.trim(), "y" | "Y" | "yes"))
}

/// Matches an id or an exact (case-insensitive) name.
fn find_workspace(list: &[WorkspaceInfo], query: &str) -> anyhow::Result<WorkspaceInfo> {
    if let Ok(id) = query.parse::<u64>()
        && let Some(w) = list.iter().find(|w| w.id == id)
    {
        return Ok(w.clone());
    }
    let named: Vec<_> = list
        .iter()
        .filter(|w| w.name.eq_ignore_ascii_case(query))
        .collect();
    match named.as_slice() {
        [w] => Ok((*w).clone()),
        [] => bail!("no workspace named `{query}` (see `hive workspace list`)"),
        _ => bail!("several workspaces are named `{query}`; use its id"),
    }
}

/// The workspace containing the current directory.
fn current_workspace(list: &[WorkspaceInfo]) -> anyhow::Result<WorkspaceInfo> {
    let cwd = std::env::current_dir()?;
    let key = hive_workspace::workspace_key(&cwd);
    let roots = list.iter().map(|w| (w.id, Path::new(&w.root)));
    let id = hive_workspace::best_match(roots, &key)
        .context("the current directory is in no workspace; pass --workspace")?;
    Ok(list.iter().find(|w| w.id == id).cloned().expect("matched"))
}

/// Running sessions whose directory is exactly `cwd`.
fn sharing(sessions: &[SessionInfo], cwd: &str) -> Vec<SessionInfo> {
    sessions
        .iter()
        .filter(|s| s.state.is_alive() && s.cwd == cwd)
        .cloned()
        .collect()
}

fn warn_shared(shared: &[SessionInfo], cwd: &str) {
    if shared.is_empty() {
        return;
    }
    let ids: Vec<_> = shared
        .iter()
        .map(|s| format!("#{} ({})", s.id, s.label))
        .collect();
    eprintln!(
        "warning: {} also running in {cwd}. Agents sharing a directory can overwrite \
         each other's changes; use --worktree to isolate them.",
        ids.join(", ")
    );
}

async fn workspaces(client: &mut Client) -> anyhow::Result<Vec<WorkspaceInfo>> {
    client.send(&ClientMessage::ListWorkspaces).await?;
    client
        .recv_until(|m| match m {
            ServerMessage::WorkspaceList(l) => Some(l),
            _ => None,
        })
        .await
        .context("listing workspaces")
}

fn not_running(e: ClientError) -> anyhow::Result<Client> {
    match e {
        ClientError::NotRunning(_) => bail!("the daemon is not running; start one with `hive`"),
        e => Err(e.into()),
    }
}

async fn list(client: &mut Client) -> anyhow::Result<Vec<SessionInfo>> {
    client.send(&ClientMessage::ListSessions).await?;
    client
        .recv_until(|m| match m {
            ServerMessage::SessionList(l) => Some(l),
            _ => None,
        })
        .await
        .context("listing sessions")
}

fn print_sessions(sessions: &[SessionInfo], workspaces: &[WorkspaceInfo]) {
    if sessions.is_empty() {
        println!("no sessions");
        return;
    }
    println!(
        "  ID  AGENT      LABEL            STATE          WORKSPACE    BRANCH               DIRECTORY"
    );
    for s in sessions {
        let state = match &s.state {
            SessionState::Starting => "starting".into(),
            SessionState::Running => {
                let mut state = match s.presence.as_ref().map(|p| p.status) {
                    Some(AgentStatus::Idle) => "idle",
                    Some(AgentStatus::Working) => "working",
                    Some(AgentStatus::Blocked) => "blocked",
                    Some(AgentStatus::Unknown) | None => "running",
                }
                .to_string();
                if s.attached_clients > 0 {
                    state.push('*');
                }
                state
            }
            SessionState::Exited { code: Some(c), .. } => format!("exited ({c})"),
            SessionState::Exited { signal, .. } => {
                format!("killed ({})", signal.as_deref().unwrap_or("?"))
            }
            SessionState::Failed { .. } => "failed".into(),
            SessionState::Lost => "ended†".into(),
        };
        let workspace = workspaces
            .iter()
            .find(|w| w.id == s.workspace)
            .map_or("?", |w| w.name.as_str());
        let mut branch = s.branch.clone().unwrap_or_else(|| "-".into());
        if s.worktree.is_some() {
            branch.push_str(" (wt)");
        }
        // The agent actually running, e.g. claude started from a shell.
        let agent = s.presence.as_ref().map_or(&s.agent, |p| &p.agent);
        println!(
            "{:>4}  {:<10} {:<16} {:<14} {:<12} {:<20} {}",
            s.id, agent, s.label, state, workspace, branch, s.cwd
        );
    }
    if sessions.iter().any(|s| s.state == SessionState::Lost) {
        println!(
            "\n† was running when hived stopped; relaunch it from the UI (enter in the sidebar)"
        );
    }
}

fn parse_status(s: &str) -> Result<AgentStatus, String> {
    match s {
        "idle" | "done" => Ok(AgentStatus::Idle),
        "working" => Ok(AgentStatus::Working),
        "blocked" => Ok(AgentStatus::Blocked),
        "unknown" => Ok(AgentStatus::Unknown),
        _ => Err("expected idle, working, blocked or unknown".into()),
    }
}

fn session_or_env(session: Option<SessionId>) -> anyhow::Result<SessionId> {
    match session {
        Some(s) => Ok(s),
        None => std::env::var("HIVE_SESSION_ID")
            .context("no session given and HIVE_SESSION_ID is not set (not inside Hive?)")?
            .parse()
            .context("HIVE_SESSION_ID is not a session id"),
    }
}

/// Sends a request that has no reply on success, then fences on a list
/// (requests are handled in order) so an error is not missed.
async fn request(client: &mut Client, msg: ClientMessage) -> anyhow::Result<()> {
    client.send(&msg).await?;
    client.send(&ClientMessage::ListSessions).await?;
    let error = client
        .recv_until(|m| match m {
            ServerMessage::Error { message } => Some(Some(message)),
            ServerMessage::SessionList(_) => Some(None),
            _ => None,
        })
        .await?;
    match error {
        Some(e) => bail!("{e}"),
        None => Ok(()),
    }
}

fn print_agents(config: &Config, all: bool) {
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    let mut hidden = 0;
    println!("  NAME         AGENT            COMMAND");
    for (name, def) in config.agents() {
        let found = launch::find_executable(&def.command, &path_var);
        if found.is_none() && !all && !config.is_configured(&name) {
            hidden += 1;
            continue;
        }
        let label = hive_agents::catalog::by_id(&name).map_or("", |k| k.label);
        let location = match found {
            Some(p) => p.display().to_string(),
            None => format!("{} (not installed)", def.command),
        };
        println!("  {name:<12} {label:<16} {location}");
    }
    if hidden > 0 {
        println!("\n{hidden} more known agents are not installed (hive agents --all)");
    }
}

fn terminal_size() -> TermSize {
    crossterm_size().unwrap_or(TermSize::DEFAULT)
}

fn crossterm_size() -> Option<TermSize> {
    let (cols, rows) = ratatui::crossterm::terminal::size().ok()?;
    Some(TermSize { rows, cols })
}

async fn tui(paths: &Paths, client: Client, config: Config, start: Start) -> anyhow::Result<()> {
    hive_tui::check_config(&config).context("invalid config")?;
    match hive_tui::run(paths.clone(), client, config, start).await? {
        Outcome::Detached { session: Some(id) } => {
            println!("detached from session {id} — it keeps running. `hive attach {id}` to return.")
        }
        Outcome::Detached { session: None } => {}
        Outcome::DaemonGone(reason) => bail!("disconnected: {reason}"),
    }
    Ok(())
}

/// `hive doctor`: what's needed to diagnose a broken setup. Read-only; it
/// never starts the daemon.
async fn doctor(paths: &Paths) -> anyhow::Result<()> {
    let row = |key: &str, value: String| println!("  {key:<10} {value}");
    let mut problems = 0;
    println!("{} {} {}", brand::MARK, brand::NAME, brand::VERSION);

    let config_path = paths.config_file.display();
    let config = match Config::load(&paths.config_file) {
        Ok(config) if !paths.config_file.exists() => {
            row(
                "config",
                format!("{config_path} (not found; using defaults)"),
            );
            config
        }
        Ok(config) => {
            match hive_tui::check_config(&config) {
                Ok(()) => row("config", format!("{config_path} (ok)")),
                Err(e) => {
                    problems += 1;
                    row("config", format!("{config_path}: INVALID: {e:#}"));
                }
            }
            config
        }
        Err(e) => {
            problems += 1;
            row("config", format!("INVALID: {e}"));
            Config::default()
        }
    };

    row("socket", paths.endpoint());
    let socket_len = paths.socket.as_os_str().len();
    if cfg!(unix) && socket_len > 107 {
        problems += 1;
        row(
            "",
            format!(
                "socket path is {socket_len} bytes; Unix sockets allow ~107. Set a shorter HIVE_RUNTIME_DIR"
            ),
        );
    }
    let daemon = match Client::connect(paths, "doctor").await {
        Ok(client) => format!(
            "running (hived {}, pid {}, protocol v{})",
            client.daemon.version,
            client.daemon.pid,
            hive_protocol::PROTOCOL_VERSION
        ),
        Err(ClientError::NotRunning(_)) if config.daemon.auto_start => {
            "not running (starts automatically)".into()
        }
        Err(ClientError::NotRunning(_)) => "not running ([daemon] auto_start = false)".into(),
        Err(e) => {
            problems += 1;
            format!("PROBLEM: {e}")
        }
    };
    row("daemon", daemon);
    row(
        "logs",
        format!(
            "{} and hive.log (more detail with HIVE_LOG=debug)",
            paths.state_dir.join("hived.log").display()
        ),
    );

    match hive_tui::describe_terminal(&config) {
        Ok(t) => row("terminal", t),
        Err(e) => row("terminal", format!("unknown ({e:#})")),
    }

    let path_var = std::env::var_os("PATH").unwrap_or_default();
    use hive_core::config::KeepAwake;
    let helper = if cfg!(target_os = "linux") {
        Some(("systemd-inhibit", "closing the lid won't suspend"))
    } else if cfg!(target_os = "macos") {
        Some(("caffeinate", "no idle sleep; closing the lid still sleeps"))
    } else {
        None
    };
    let mode = match config.daemon.keep_awake {
        KeepAwake::Working => "while agents work",
        KeepAwake::Running => "while agents run",
        KeepAwake::Off => "off",
    };
    let awake = match (config.daemon.keep_awake, helper) {
        (KeepAwake::Off, _) => "off ([daemon] keep_awake)".to_string(),
        (_, None) => "not supported on this OS".to_string(),
        (_, Some((exe, effect))) if launch::find_executable(exe, &path_var).is_some() => {
            format!("{mode}: {effect}")
        }
        (_, Some((exe, _))) => format!("{mode}, but `{exe}` isn't on PATH, so it can't"),
    };
    row("awake", awake);

    println!("  agents");
    for (name, def) in config.agents() {
        let found = match launch::find_executable(&def.command, &path_var) {
            Some(p) => p.display().to_string(),
            // Known agents that aren't installed are not a problem.
            None if !config.is_configured(&name) && name != config.general.default_agent => {
                continue;
            }
            None => format!("`{}` not found on PATH", def.command),
        };
        println!("    {name:<12} {found}");
    }

    if problems > 0 {
        anyhow::bail!("{problems} problem(s) found");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_tag_comes_from_the_redirect() {
        let headers = "HTTP/2 302 \r\ndate: x\r\nLocation: https://github.com/JRH89/hive/releases/tag/v0.6.0\r\n\r\n";
        assert_eq!(tag_from_headers(headers).as_deref(), Some("v0.6.0"));
        assert_eq!(tag_from_headers("HTTP/2 404\r\n\r\n"), None);
    }

    #[test]
    fn only_a_later_release_counts_as_newer() {
        assert!(is_newer("v0.5.10", "0.5.9"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("v0.5.9", "0.5.9"));
        assert!(!is_newer("v0.5.8", "0.5.9"));
        assert!(!is_newer("nightly", "0.5.9"));
    }
}
