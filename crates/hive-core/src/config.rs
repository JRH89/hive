//! `~/.config/hive/config.toml`. Every field has a default, so a missing or
//! partial file is valid.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub general: General,
    pub branding: Branding,
    pub terminal: Terminal,
    pub daemon: Daemon,
    pub worktrees: Worktrees,
    pub notifications: Notifications,
    pub integrations: Integrations,
    pub theme: ThemeConfig,
    pub keys: Keys,
    /// User-defined or overridden agents, keyed by name.
    pub agents: BTreeMap<String, AgentDef>,
    /// Pane arrangements opened together in a new tab (`Ctrl+Space L`).
    pub layouts: BTreeMap<String, Layout>,
    /// Multi-agent orchestration roles (`[roles.<name>]`).
    pub roles: BTreeMap<String, RoleConfig>,
}

/// `[roles.<name>]`: a named agent role or model profile for multi-agent orchestration.
#[derive(Debug, Clone, Deserialize, serde::Serialize, Default, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct RoleConfig {
    /// Agent name from the catalog or `[agents.*]`.
    pub agent: String,
    /// Extra arguments passed to the agent when spawned under this role.
    pub args: Vec<String>,
    /// Whether `hive spawn --role <name>` isolates the session in a new git worktree by default.
    pub worktree: bool,
    /// Inline role instructions or path to a markdown instructions file.
    pub instructions: Option<String>,
    /// Routing hints describing what this role/model is good at (e.g. `["frontend", "ui"]`).
    pub strengths: Vec<String>,
}

/// `[layouts.<name>]`: panes opened together in a new tab of the current
/// space. The first pane fills the tab; each next one splits the one
/// before it.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Layout {
    /// Space names this layout is for: there it opens without asking.
    pub spaces: Vec<String>,
    pub panes: Vec<LayoutPane>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LayoutPane {
    /// Agent to start (default `shell`, a terminal).
    pub agent: String,
    /// argv to run instead of an agent, e.g. `["npm", "run", "dev"]`.
    pub run: Vec<String>,
    /// Where it goes relative to the previous pane.
    pub split: SplitDir,
    /// Session label; empty uses the agent's or the command's name.
    pub label: String,
}

impl Default for LayoutPane {
    fn default() -> Self {
        LayoutPane {
            agent: "shell".into(),
            run: Vec::new(),
            split: SplitDir::Right,
            label: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SplitDir {
    #[default]
    Right,
    Down,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    pub theme: String,
    pub default_agent: String,
    /// Ask before terminating a session, or closing a pane, tab or space
    /// that would stop a running agent.
    pub confirm_terminate: bool,
    /// The sidebar as one tree: each space with its agents indented under
    /// it, collapsible. Off: SPACES, then AGENTS.
    pub sidebar_tree: bool,
    /// Bare `hive` installs a newer release before opening, like `hive
    /// update` (Linux, macOS and Windows release binaries; checked at most
    /// hourly). `HIVE_NO_AUTO_UPDATE=1` skips it for one run.
    pub auto_update: bool,
    /// Ignored: from early versions of the spec, accepted so configs that
    /// set it still load.
    #[serde(rename = "restore_workspace")]
    _restore_workspace: Option<bool>,
}

impl Default for General {
    fn default() -> Self {
        General {
            theme: "hive-dark".into(),
            default_agent: "claude".into(),
            confirm_terminate: true,
            sidebar_tree: false,
            auto_update: true,
            _restore_workspace: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Branding {
    pub show_header: bool,
    pub show_tagline: bool,
}

impl Default for Branding {
    fn default() -> Self {
        Branding {
            show_header: true,
            show_tagline: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Terminal {
    pub shell: String,
    pub scrollback_lines: usize,
    pub mouse_support: bool,
}

impl Default for Terminal {
    fn default() -> Self {
        Terminal {
            shell: String::new(),
            scrollback_lines: 10_000,
            mouse_support: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Daemon {
    pub auto_start: bool,
    /// Seconds between SIGTERM and SIGKILL when terminating a session.
    pub kill_timeout_secs: u64,
    /// Keeps the machine from sleeping while agents run (ADR-0030).
    pub keep_awake: KeepAwake,
}

impl Default for Daemon {
    fn default() -> Self {
        Daemon {
            auto_start: true,
            kill_timeout_secs: 3,
            keep_awake: KeepAwake::default(),
        }
    }
}

/// `[daemon] keep_awake`: when hived stops the machine from sleeping. On
/// Linux it blocks systemd-logind's lid-close handling, so agents keep
/// working with the lid shut; on macOS it blocks idle sleep.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeepAwake {
    /// While an agent is working, and for a short grace period after.
    #[default]
    Working,
    /// While any agent is running, working or not.
    Running,
    /// Never: the machine sleeps as it normally would.
    Off,
}

/// `[notifications]`: how Hive gets your attention when a session you are
/// not looking at needs input or finishes.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Notifications {
    /// Ring the terminal bell.
    pub bell: bool,
}

impl Default for Notifications {
    fn default() -> Self {
        Notifications { bell: true }
    }
}

/// `[integrations.*]`: optional extras. All off by default, and invisible
/// (no keys, palette entries or marks) until enabled.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Integrations {
    pub obsidian: Obsidian,
    pub review: ToolPane,
    pub github: ToolPane,
    pub tasks: Tasks,
    pub desktop_notify: DesktopNotify,
    pub git_status: GitStatus,
    /// `[integrations.usage]`: token usage and cost (default `ccusage`).
    pub usage: ToolPane,
}

impl Integrations {
    /// Section names under `[integrations]`.
    pub const NAMES: [&'static str; 7] = [
        "review",
        "github",
        "tasks",
        "obsidian",
        "usage",
        "desktop_notify",
        "git_status",
    ];

    /// The `enabled` switch of `[integrations.<name>]`.
    pub fn enabled_mut(&mut self, name: &str) -> Option<&mut bool> {
        Some(match name {
            "review" => &mut self.review.enabled,
            "github" => &mut self.github.enabled,
            "tasks" => &mut self.tasks.enabled,
            "obsidian" => &mut self.obsidian.enabled,
            "usage" => &mut self.usage.enabled,
            "desktop_notify" => &mut self.desktop_notify.enabled,
            "git_status" => &mut self.git_status.enabled,
            _ => return None,
        })
    }

    pub fn enabled(&self, name: &str) -> Option<bool> {
        self.clone().enabled_mut(name).map(|on| *on)
    }
}

/// Sets `enabled` in `[integrations.<name>]` of a config file's text; see
/// [`set_bool`].
pub fn set_integration_enabled(text: &str, name: &str, on: bool) -> Result<String, String> {
    set_bool(text, &format!("integrations.{name}"), "enabled", on)
}

/// Sets `key = on` in `[table]` of a config file's text, keeping everything
/// else (comments included) as it is. Adds the line or the section if
/// missing. Fails, changing nothing, if the result would not be a valid
/// config with that setting (e.g. the section is written inline).
pub fn set_bool(text: &str, table: &str, key: &str, on: bool) -> Result<String, String> {
    let header = format!("[{table}]");
    let assign = format!("{key}=");
    let is_table = |line: &str| line.trim_start().starts_with('[');
    let code = |line: &str| -> String {
        let line = line.split('#').next().unwrap_or("");
        line.chars().filter(|c| !c.is_whitespace()).collect()
    };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out = String::with_capacity(text.len() + 40);
    match lines.iter().position(|l| code(l) == header) {
        Some(at) => {
            let end = lines[at + 1..]
                .iter()
                .position(|l| is_table(l))
                .map_or(lines.len(), |n| at + 1 + n);
            let existing = (at + 1..end).find(|&i| code(lines[i]).starts_with(&assign));
            for (i, line) in lines.iter().enumerate() {
                if Some(i) == existing {
                    let (key, value) = line.split_once('=').unwrap_or((line, ""));
                    let rest = value.trim_start();
                    let rest = rest
                        .strip_prefix("true")
                        .or_else(|| rest.strip_prefix("false"))
                        .unwrap_or(rest);
                    out.push_str(&format!("{} = {on}{rest}", key.trim_end()));
                } else {
                    out.push_str(line);
                }
                if i == at && existing.is_none() {
                    if !line.ends_with('\n') {
                        out.push('\n');
                    }
                    out.push_str(&format!("{key} = {on}\n"));
                }
            }
        }
        None => {
            out.push_str(text);
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&format!("{header}\n{key} = {on}\n"));
        }
    }
    if let Err(e) = Config::parse(&out) {
        return Err(e.message().to_string());
    }
    let parsed: toml::Table = toml::from_str(&out).map_err(|e| e.message().to_string())?;
    let mut value = Some(&toml::Value::Table(parsed));
    for part in table.split('.').chain([key]) {
        value = value.and_then(|v| v.get(part));
    }
    match value {
        Some(toml::Value::Boolean(b)) if *b == on => Ok(out),
        _ => Err(format!("couldn't find where to set {header} {key}")),
    }
}

/// Saves the terminal shell while preserving the rest of the config.
pub fn set_shell(text: &str, shell: &str) -> Result<String, String> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Settings {
        terminal: TerminalSettings,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct TerminalSettings {
        shell: Option<toml::Spanned<String>>,
    }

    let settings: Settings = toml::from_str(text).map_err(|e| e.message().to_string())?;
    let value = toml::Value::String(shell.into()).to_string();
    let mut updated = text.to_string();
    if let Some(existing) = settings.terminal.shell {
        updated.replace_range(existing.span(), &value);
    } else if let Some((at, header)) = text
        .split_inclusive('\n')
        .scan(0, |offset, line| {
            *offset += line.len();
            Some((*offset, line))
        })
        .find(|(_, line)| line.split('#').next().unwrap_or("").trim() == "[terminal]")
    {
        let newline = if header.ends_with('\n') { "" } else { "\n" };
        updated.insert_str(at, &format!("{newline}shell = {value}\n"));
    } else {
        updated.push_str(&format!("\n[terminal]\nshell = {value}\n"));
    }
    let parsed = Config::parse(&updated).map_err(|e| e.message().to_string())?;
    if parsed.terminal.shell != shell {
        return Err("couldn't set [terminal] shell".into());
    }
    Ok(updated)
}

/// `[integrations.review]` / `[integrations.github]`: a tool opened in the
/// focused session's directory.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ToolPane {
    pub enabled: bool,
    /// argv to run; empty picks a default (see the TUI).
    pub command: Vec<String>,
    pub open_in: OpenIn,
}

impl Default for ToolPane {
    fn default() -> Self {
        ToolPane {
            enabled: false,
            command: Vec::new(),
            open_in: OpenIn::Split,
        }
    }
}

/// `[integrations.tasks]`: run project tasks (just, package.json, make,
/// cargo) beside the agent.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tasks {
    pub enabled: bool,
    pub open_in: OpenIn,
}

impl Default for Tasks {
    fn default() -> Self {
        Tasks {
            enabled: false,
            open_in: OpenIn::Split,
        }
    }
}

/// `[integrations.desktop_notify]`: a desktop notification when a session
/// you aren't viewing needs input or finishes.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DesktopNotify {
    pub enabled: bool,
    /// argv; the title and body are appended as two arguments.
    pub command: Vec<String>,
}

impl Default for DesktopNotify {
    fn default() -> Self {
        DesktopNotify {
            enabled: false,
            command: vec!["notify-send".into(), "--app-name=Hive".into()],
        }
    }
}

/// `[integrations.git_status]`: changed files and ahead/behind counts under
/// each repository space in the sidebar.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct GitStatus {
    pub enabled: bool,
}

/// `[integrations.obsidian]`: open a workspace's Obsidian vault in a pane.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Obsidian {
    pub enabled: bool,
    /// Agent to open the vault with; empty means Hive's own notes app
    /// (`hive notes`).
    pub agent: String,
    pub open_in: OpenIn,
    /// Append a line to today's note in the vault when an agent finishes.
    pub journal: bool,
    /// Folder of daily notes inside the vault; empty is the vault root.
    pub journal_dir: String,
}

/// Where an integration's pane opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum OpenIn {
    Tab,
    /// Split to the right of the focused pane.
    #[default]
    Split,
}

impl Obsidian {
    /// The program that opens the vault, as an agent definition.
    pub fn notes_agent(&self, config: &Config) -> Option<AgentDef> {
        if !self.agent.is_empty() {
            return config.agent(&self.agent);
        }
        // `hive notes` from this very binary, so it matches the version.
        let hive = std::env::current_exe().ok()?;
        Some(AgentDef {
            command: hive.display().to_string(),
            args: vec!["notes".into(), ".".into()],
            env: BTreeMap::new(),
        })
    }
}

/// `[theme]`: colour depth, glyph set and per-token colour overrides. The
/// base palette is chosen by `general.theme`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeConfig {
    /// `auto` (default), `truecolor`, `256`, `16` or `none`.
    pub colors: Option<String>,
    /// `auto` (default), `unicode` or `ascii`.
    pub glyphs: Option<String>,
    /// `#rrggbb` overrides for individual colours.
    pub surface: Option<String>,
    pub accent: Option<String>,
    pub accent_dim: Option<String>,
    pub text: Option<String>,
    pub muted: Option<String>,
    pub success: Option<String>,
    pub warning: Option<String>,
    pub error: Option<String>,
}

/// `[keys]`: the leader key and what each key does after it.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Keys {
    pub leader: String,
    /// Command name to key(s), e.g. `palette = "p"` or
    /// `next_session = ["j", "down"]`. Replaces that command's defaults; an
    /// empty list unbinds it.
    pub bind: BTreeMap<String, KeyList>,
    /// Command name to prefix-free key(s), active even while typing to an
    /// agent, e.g. `next_session = "alt+right"`. Must use Ctrl/Alt.
    pub global: BTreeMap<String, KeyList>,
    /// Modifier that makes 1-9 jump to sessions without the leader:
    /// `alt` (default), `ctrl+alt`, or `""` to turn it off.
    pub jump_modifier: String,
}

impl Default for Keys {
    fn default() -> Self {
        Keys {
            leader: "ctrl+space".into(),
            bind: BTreeMap::new(),
            global: BTreeMap::new(),
            jump_modifier: "alt".into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum KeyList {
    One(String),
    Many(Vec<String>),
}

impl KeyList {
    pub fn keys(&self) -> Vec<&str> {
        match self {
            KeyList::One(k) if k.is_empty() => Vec::new(),
            KeyList::One(k) => vec![k.as_str()],
            KeyList::Many(ks) => ks.iter().map(String::as_str).collect(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Worktrees {
    /// Where Hive creates linked worktrees. Defaults to
    /// `$XDG_DATA_HOME/hive/worktrees`.
    pub dir: Option<PathBuf>,
}

impl Worktrees {
    pub fn base_dir(&self) -> PathBuf {
        self.dir.clone().unwrap_or_else(|| {
            dirs::data_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("hive")
                .join("worktrees")
        })
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AgentDef {
    /// Executable name or path. Invoked directly, never via a shell.
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

impl AgentDef {
    fn simple(command: &str) -> AgentDef {
        AgentDef {
            command: command.into(),
            args: Vec::new(),
            env: BTreeMap::new(),
        }
    }

    pub fn argv(&self, extra_args: &[String]) -> Vec<String> {
        std::iter::once(self.command.clone())
            .chain(self.args.iter().cloned())
            .chain(extra_args.iter().cloned())
            .collect()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("failed to read {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("invalid config {path}: {source}")]
    Parse {
        path: String,
        source: toml::de::Error,
    },
}

impl Config {
    /// Loads `path`, falling back to defaults if it does not exist.
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Config::parse(&text).map_err(|source| ConfigError::Parse {
                path: path.display().to_string(),
                source,
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(source) => Err(ConfigError::Read {
                path: path.display().to_string(),
                source,
            }),
        }
    }

    pub fn parse(text: &str) -> Result<Config, toml::de::Error> {
        toml::from_str(text)
    }

    pub fn role(&self, name: &str) -> Option<RoleConfig> {
        if let Some(r) = self.roles.get(name) {
            return Some(r.clone());
        }
        let default_agent = self.general.default_agent.clone();
        match name {
            "lead" => Some(RoleConfig {
                agent: default_agent,
                args: Vec::new(),
                worktree: false,
                instructions: Some(
                    "Break goals into tasks on the Hive board and delegate to specialist roles."
                        .into(),
                ),
                strengths: vec![
                    "planning".into(),
                    "orchestration".into(),
                    "architecture".into(),
                ],
            }),
            "planner" => Some(RoleConfig {
                agent: default_agent,
                args: Vec::new(),
                worktree: false,
                instructions: Some(
                    "Design a clear implementation plan and record it on the task.".into(),
                ),
                strengths: vec!["planning".into(), "design".into(), "spec".into()],
            }),
            "coder" => Some(RoleConfig {
                agent: default_agent,
                args: Vec::new(),
                worktree: true,
                instructions: Some(
                    "Implement the assigned task, run tests, and report back.".into(),
                ),
                strengths: vec![
                    "code".into(),
                    "implement".into(),
                    "fix".into(),
                    "backend".into(),
                    "frontend".into(),
                ],
            }),
            "reviewer" => Some(RoleConfig {
                agent: default_agent,
                args: Vec::new(),
                worktree: false,
                instructions: Some(
                    "Review the task branch diff for bugs, edge cases, and style.".into(),
                ),
                strengths: vec!["review".into(), "audit".into(), "pr".into(), "diff".into()],
            }),
            _ => None,
        }
    }

    /// All available roles: user-defined `[roles.*]` if any, otherwise the 4 built-in defaults.
    pub fn all_roles(&self) -> BTreeMap<String, RoleConfig> {
        if !self.roles.is_empty() {
            return self.roles.clone();
        }
        let mut map = BTreeMap::new();
        for name in ["lead", "planner", "coder", "reviewer"] {
            if let Some(r) = self.role(name) {
                map.insert(name.to_string(), r);
            }
        }
        map
    }

    /// Auto-mode router: picks the best-matching role from `all_roles()` based
    /// on `strengths` and role name matches against `task_text`.
    pub fn pick_role(&self, task_text: &str) -> (String, RoleConfig) {
        let roles = self.all_roles();
        let hay = task_text.to_ascii_lowercase();
        let mut best: Option<(usize, String, RoleConfig)> = None;
        for (name, cfg) in &roles {
            let mut score = 0usize;
            if hay.contains(&name.to_ascii_lowercase()) {
                score += 2;
            }
            for s in &cfg.strengths {
                if !s.is_empty() && hay.contains(&s.to_ascii_lowercase()) {
                    score += 3;
                }
            }
            if best.as_ref().is_none_or(|(b, _, _)| score > *b) {
                best = Some((score, name.clone(), cfg.clone()));
            }
        }
        if let Some((score, name, cfg)) = best
            && score > 0
        {
            return (name, cfg);
        }
        // For broad/open-ended goals that don't match a specific specialist,
        // route to `lead` (the orchestrator) first so it can plan & delegate.
        if let Some(lead) = roles.get("lead") {
            return ("lead".to_string(), lead.clone());
        }
        if let Some(coder) = roles.get("coder") {
            return ("coder".to_string(), coder.clone());
        }
        roles
            .into_iter()
            .next()
            .expect("all_roles always has at least one role")
    }

    /// Built-in agents overlaid with the user's `[agents.*]` tables.
    /// Every launchable agent: the known catalog (see `hive-agents`), the
    /// user's shell, and `[agents.*]`, which override built-ins of the same
    /// name. Built-ins may not be installed; check before offering them.
    pub fn agents(&self) -> BTreeMap<String, AgentDef> {
        let mut agents: BTreeMap<String, AgentDef> = hive_agents::CATALOG
            .iter()
            .map(|k| (k.id.to_string(), AgentDef::simple(k.command)))
            .collect();
        agents.extend(self.agents.clone());
        agents.insert("shell".into(), self.shell());
        agents
    }

    pub fn shell(&self) -> AgentDef {
        if !self.terminal.shell.is_empty() {
            return AgentDef::simple(&self.terminal.shell);
        }
        self.agents
            .get("shell")
            .cloned()
            .unwrap_or_else(|| AgentDef::simple(&crate::launch::default_shell()))
    }

    /// Whether `name` is defined in the config file (not only built in).
    pub fn is_configured(&self, name: &str) -> bool {
        self.agents.contains_key(name)
    }

    pub fn agent(&self, name: &str) -> Option<AgentDef> {
        self.agents().remove(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_shell_preserves_unrelated_settings_and_comments() {
        let path = r"C:\Program Files\Git\bin\bash.exe";
        let text = "# settings\n[terminal] # Terminal\nmouse_support = false\n";
        let inserted = set_shell(text, path).unwrap();
        assert_eq!(Config::parse(&inserted).unwrap().terminal.shell, path);
        assert!(inserted.contains("mouse_support = false"));
        assert!(inserted.contains("# settings"));
        let existing = "[terminal]\nshell = 'pwsh.exe' # current shell\n";
        let updated = set_shell(existing, path).unwrap();
        assert!(updated.contains("# current shell"));
        assert_eq!(Config::parse(&updated).unwrap().terminal.shell, path);
        assert!(
            Config::parse(&set_shell(&updated, "").unwrap())
                .unwrap()
                .terminal
                .shell
                .is_empty()
        );
    }

    #[test]
    fn terminal_shell_overrides_the_legacy_shell_for_every_launch() {
        let config = Config::parse(
            "[terminal]\nshell = 'C:\\Program Files\\Git\\bin\\bash.exe'\n[agents.shell]\ncommand = 'powershell.exe'",
        )
        .unwrap();
        assert_eq!(
            config.agent("shell").unwrap().command,
            r"C:\Program Files\Git\bin\bash.exe"
        );
    }

    #[test]
    fn legacy_shell_override_still_supplies_its_arguments() {
        let config = Config::parse("[agents.shell]\ncommand = 'my-shell'\nargs = ['-i']").unwrap();
        assert_eq!(config.agent("shell").unwrap().argv(&[]), ["my-shell", "-i"]);
    }

    #[test]
    fn empty_config_uses_defaults() {
        let c = Config::parse("").unwrap();
        assert_eq!(c.general.default_agent, "claude");
        assert!(c.daemon.auto_start);
        assert_eq!(c.daemon.keep_awake, KeepAwake::Working);
        assert_eq!(c.agent("codex").unwrap().command, "codex");
    }

    #[test]
    fn keep_awake_parses_each_mode_and_rejects_others() {
        for (text, mode) in [
            ("working", KeepAwake::Working),
            ("running", KeepAwake::Running),
            ("off", KeepAwake::Off),
        ] {
            let c = Config::parse(&format!("[daemon]\nkeep_awake = \"{text}\"")).unwrap();
            assert_eq!(c.daemon.keep_awake, mode);
        }
        assert!(Config::parse("[daemon]\nkeep_awake = \"always\"").is_err());
    }

    #[test]
    fn user_agents_override_and_extend_builtins() {
        let c = Config::parse(
            r#"
            [agents.claude]
            command = "/opt/claude/bin/claude"
            args = ["--verbose"]

            [agents.aider]
            command = "aider"
            env = { AIDER_DARK_MODE = "1" }
            "#,
        )
        .unwrap();
        let claude = c.agent("claude").unwrap();
        assert_eq!(
            claude.argv(&["x".into()]),
            vec!["/opt/claude/bin/claude", "--verbose", "x"]
        );
        assert_eq!(c.agent("aider").unwrap().env["AIDER_DARK_MODE"], "1");
        assert!(c.is_configured("aider") && !c.is_configured("codex"));
    }

    #[test]
    fn obsidian_is_off_by_default_and_validated() {
        let off = Config::default().integrations.obsidian;
        assert!(!off.enabled);
        assert_eq!(off.open_in, OpenIn::Split);
        assert_eq!(
            off.notes_agent(&Config::default()).unwrap().args,
            ["notes", "."]
        );
        let on = Config::parse(
            "[integrations.obsidian]\nenabled = true\nagent = \"shell\"\nopen_in = \"tab\"\n",
        )
        .unwrap();
        let o = &on.integrations.obsidian;
        assert_eq!(o.open_in, OpenIn::Tab);
        assert_eq!(
            o.notes_agent(&on).unwrap().command,
            on.agent("shell").unwrap().command
        );
        assert!(Config::parse("[integrations.obsidian]\nopen_in = \"window\"\n").is_err());
        let i = Config::default().integrations;
        assert!(!i.review.enabled && !i.github.enabled && !i.tasks.enabled);
        assert!(!i.desktop_notify.enabled && !i.obsidian.journal);
        assert_eq!(i.review.open_in, OpenIn::Split);
    }

    #[test]
    fn integration_switches_are_edited_in_place() {
        let text = "# mine\n[integrations.review]\n# lazygit\nenabled = false # keep\ncommand = [\"tig\"]\n\n[integrations.usage]\nenabled = true\n";
        let on = set_integration_enabled(text, "review", true).unwrap();
        assert_eq!(
            on,
            text.replace("enabled = false # keep", "enabled = true # keep")
        );
        let off = set_integration_enabled(&on, "usage", false).unwrap();
        assert!(off.ends_with("[integrations.usage]\nenabled = false\n"));
        assert!(off.contains("enabled = true # keep"));

        // A section without the line gets it; a missing section is added.
        let added =
            set_integration_enabled("[integrations.tasks]\nopen_in = \"tab\"", "tasks", true)
                .unwrap();
        assert_eq!(
            added,
            "[integrations.tasks]\nenabled = true\nopen_in = \"tab\""
        );
        let new =
            set_integration_enabled("[general]\ntheme = \"hive\"", "git_status", true).unwrap();
        assert_eq!(
            new,
            "[general]\ntheme = \"hive\"\n\n[integrations.git_status]\nenabled = true\n"
        );
        assert_eq!(
            set_integration_enabled("", "obsidian", true).unwrap(),
            "[integrations.obsidian]\nenabled = true\n"
        );

        // Any table and key.
        let general = set_bool(
            "[general]\ntheme = \"hive-dark\"\n",
            "general",
            "confirm_terminate",
            false,
        )
        .unwrap();
        assert_eq!(
            general,
            "[general]\nconfirm_terminate = false\ntheme = \"hive-dark\"\n"
        );
        assert!(!Config::parse(&general).unwrap().general.confirm_terminate);
        assert!(Config::default().general.confirm_terminate);
        assert!(!Config::default().general.sidebar_tree);
        assert!(Config::default().general.auto_update);
        assert!(
            !Config::parse("[general]\nauto_update = false\n")
                .unwrap()
                .general
                .auto_update
        );
        assert!(
            Config::parse("[general]\nsidebar_tree = true\n")
                .unwrap()
                .general
                .sidebar_tree
        );

        // Forms it doesn't edit are refused rather than broken.
        let inline = "[integrations]\nreview = { enabled = false }\n";
        assert!(set_integration_enabled(inline, "review", true).is_err());
        for name in Integrations::NAMES {
            let c = Config::parse(&set_integration_enabled("", name, true).unwrap()).unwrap();
            assert_eq!(c.integrations.enabled(name), Some(true));
        }
    }

    #[test]
    fn website_config_docs_cover_the_example() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
        let (Ok(example), Ok(docs)) = (
            std::fs::read_to_string(format!("{root}examples/config.toml")),
            std::fs::read_to_string(format!("{root}website/lib/docs-config.ts")),
        ) else {
            return; // not a checkout
        };
        // Every key the example sets, as a dotted path; a user's own names
        // (agents, bindings) become `<name>` or stop at their table.
        fn walk(path: &str, value: &toml::Value, out: &mut Vec<String>) {
            let toml::Value::Table(t) = value else {
                out.push(path.to_string());
                return;
            };
            if matches!(path, "keys.bind" | "keys.global" | "agents.<name>.env") {
                out.push(path.to_string());
                return;
            }
            for (k, v) in t {
                let key = if path == "agents" {
                    "<name>"
                } else {
                    k.as_str()
                };
                let next = if path.is_empty() {
                    key.to_string()
                } else {
                    format!("{path}.{key}")
                };
                walk(&next, v, out);
            }
        }
        let mut keys = Vec::new();
        let table: toml::Table = toml::from_str(&example).unwrap();
        walk("", &toml::Value::Table(table), &mut keys);
        assert!(keys.len() > 30, "{keys:?}");
        for key in keys {
            assert!(
                docs.contains(&format!("key: \"{key}\"")),
                "website/lib/docs-config.ts lacks {key}"
            );
        }
    }

    #[test]
    fn known_agents_are_built_in() {
        let c = Config::default();
        assert_eq!(c.agent("truss").unwrap().command, "truss-tui");
        assert_eq!(c.agent("cursor").unwrap().command, "cursor-agent");
        assert!(c.agent("shell").is_some());
    }

    #[test]
    fn worktree_dir_defaults_to_data_dir_and_can_be_set() {
        let c = Config::parse("").unwrap();
        assert!(c.worktrees.base_dir().ends_with("hive/worktrees"));
        let c = Config::parse("[worktrees]\ndir = \"/x/wt\"").unwrap();
        assert_eq!(c.worktrees.base_dir(), PathBuf::from("/x/wt"));
    }

    #[test]
    fn unknown_keys_are_rejected() {
        assert!(Config::parse("[general]\nthme = \"x\"").is_err());
        assert!(Config::parse("[general]\nrestore_workspace = true").is_ok());
    }

    #[test]
    fn layouts_parse_with_terminal_defaults() {
        assert!(Config::parse("").unwrap().layouts.is_empty());
        let c = Config::parse(
            r#"
[layouts.web]
spaces = ["web"]
panes = [{}, { run = ["npm", "run", "dev"], split = "down" }, { agent = "claude" }]
"#,
        )
        .unwrap();
        let panes = &c.layouts["web"].panes;
        assert_eq!(panes[0].agent, "shell");
        assert_eq!(panes[1].split, SplitDir::Down);
        assert_eq!(panes[1].run, ["npm", "run", "dev"]);
        assert_eq!(panes[2].split, SplitDir::Right);
        assert!(Config::parse("[layouts.x]\npanes = [{ split = \"left\" }]").is_err());
    }

    #[test]
    fn roles_parse_from_toml() {
        assert!(Config::parse("").unwrap().roles.is_empty());
        let c = Config::parse(
            r#"
[roles.coder]
agent = "codex"
args = ["--full-auto"]
worktree = true
instructions = "Implement the assigned task and run tests."

[roles.reviewer]
agent = "gemini"
"#,
        )
        .unwrap();
        let coder = c.role("coder").expect("coder role");
        assert_eq!(coder.agent, "codex");
        assert_eq!(coder.args, ["--full-auto"]);
        assert!(coder.worktree);
        assert_eq!(
            coder.instructions.as_deref(),
            Some("Implement the assigned task and run tests.")
        );
        let reviewer = c.role("reviewer").expect("reviewer role");
        assert_eq!(reviewer.agent, "gemini");
        assert!(!reviewer.worktree);
        assert!(reviewer.instructions.is_none());
        assert!(c.role("nonexistent").is_none());
    }
}
