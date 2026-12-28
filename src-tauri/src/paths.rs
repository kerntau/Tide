//! Central registry of every filesystem path the app may read.
//!
//! Every non-test `fs::read_dir` / `fs::read_to_string` / `File::open` outside
//! the app's own data directory should resolve its path through one of the
//! functions here, so that the full set of touched locations stays visible and
//! auditable in one file. This helps reason about macOS TCC prompts, document
//! privacy behavior, and surface a "what does this app read?" view in the UI.
//!
//! Paths are not created or watched here — this is purely a lookup layer.

use std::env;
use std::path::PathBuf;

/// Describes one path (or set of paths) the app may read at runtime, along
/// with the reason and whether the user can override the location.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct AccessedPath {
    pub purpose: &'static str,
    pub path: PathBuf,
    pub env_override: Option<&'static str>,
}

fn home() -> Option<PathBuf> {
    dirs::home_dir()
}

fn config() -> Option<PathBuf> {
    dirs::config_dir()
}

/// Claude Code 默认项目目录，显式目录由监控入口统一处理。
pub fn claude_project_roots_default() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(cfg) = config() {
        roots.push(cfg.join("claude").join("projects"));
    }
    if let Some(h) = home() {
        roots.push(h.join(".claude").join("projects"));
    }
    roots
}

/// Default Codex session-logs root. May be overridden by `$CODEX_HOME`.
pub fn codex_sessions_default() -> Option<PathBuf> {
    home().map(|h| h.join(".codex").join("sessions"))
}

/// Default Kimi Code CLI session-log roots. The current CLI stores `wire.jsonl`
/// files under `~/.kimi-code/sessions`; the legacy `kimi-cli` used
/// `~/.kimi/sessions`. Both are returned so either install is picked up. May be
/// overridden by `$KIMI_DATA_DIR`.
pub fn kimi_sessions_defaults() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(h) = home() {
        roots.push(h.join(".kimi").join("sessions"));
        roots.push(h.join(".kimi-code").join("sessions"));
    }
    roots
}

/// Gemini CLI data home: `~/.gemini`, or `$GEMINI_CLI_HOME/.gemini` like the
/// CLI itself. Antigravity keeps its data under the same directory.
pub fn gemini_home() -> Option<PathBuf> {
    env::var_os("GEMINI_CLI_HOME")
        .filter(|raw| !raw.is_empty())
        .map(PathBuf::from)
        .or_else(home)
        .map(|h| h.join(".gemini"))
}

/// Gemini CLI chat logs: `tmp/<project>/chats/session-*.json[l]`.
pub fn gemini_sessions_default() -> Option<PathBuf> {
    gemini_home().map(|h| h.join("tmp"))
}

/// Antigravity conversation databases (`<uuid>.db`), for the standalone app,
/// the IDE flavor and the CLI (`agy`).
pub fn antigravity_conversation_defaults() -> Vec<PathBuf> {
    gemini_home()
        .map(|h| {
            vec![
                h.join("antigravity").join("conversations"),
                h.join("antigravity-ide").join("conversations"),
                h.join("antigravity-cli").join("conversations"),
            ]
        })
        .unwrap_or_default()
}

/// Default Cursor workspace storage root for local chat/session metadata.
pub fn cursor_workspace_storage_default() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        home().map(|h| {
            h.join("Library")
                .join("Application Support")
                .join("Cursor")
                .join("User")
                .join("workspaceStorage")
        })
    }

    #[cfg(target_os = "windows")]
    {
        env::var("APPDATA").ok().map(|appdata| {
            PathBuf::from(appdata)
                .join("Cursor")
                .join("User")
                .join("workspaceStorage")
        })
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        home().map(|h| {
            h.join(".config")
                .join("Cursor")
                .join("User")
                .join("workspaceStorage")
        })
    }
}

/// Must match `identifier` in `tauri.conf.json` (checked by a test).
pub const APP_IDENTIFIER: &str = "com.tokenmonitor.local";

/// 与实际采样共用来源目录，避免把未启用的集成列为访问路径。
pub fn accessed_paths() -> Vec<AccessedPath> {
    use crate::monitor::AgentKind;
    let roots = monitor_roots();
    let mut paths = Vec::new();
    for (kind, path) in roots.entries.into_iter().chain(roots.sqlite) {
        let env_override = match kind {
            AgentKind::ClaudeCode => Some("CLAUDE_CONFIG_DIR"),
            AgentKind::Codex => Some("CODEX_HOME"),
            AgentKind::Kimi => Some("KIMI_DATA_DIR"),
            AgentKind::Gemini | AgentKind::Antigravity => Some("GEMINI_CLI_HOME"),
            AgentKind::Cursor => Some("CURSOR_USER_DIR"),
            AgentKind::QoderCn => Some("QODERCN_CONFIG_DIR"),
            AgentKind::ClaudeDesktop => Some("LOCALAPPDATA"),
            _ => None,
        };
        if kind == AgentKind::ClaudeDesktop {
            paths.push(AccessedPath {
                purpose: "Claude Desktop 会话索引",
                path: path.with_file_name("claude-code-sessions"),
                env_override,
            });
        }
        paths.push(AccessedPath {
            purpose: kind.name(),
            path,
            env_override,
        });
    }
    paths
}

/// 只解析固定应用的本地图标，不接受前端路径、远程共享或安装程序命令。
#[cfg(windows)]
pub(crate) fn agent_icon_files() -> Vec<(&'static str, PathBuf)> {
    use crate::monitor::AgentKind;
    use windows_registry::CURRENT_USER;

    let mut paths = Vec::new();
    if let Some(programs) = dirs::data_local_dir().map(|dir| dir.join("Programs")) {
        paths.push((
            AgentKind::Antigravity.id(),
            programs.join(r"Antigravity\resources\app.asar.unpacked\icon.ico"),
        ));
        paths.push((
            AgentKind::Dsh.id(),
            programs.join(r"DeepSeek Harness\resources\icon.png"),
        ));
        paths.push((
            AgentKind::PiDesktop.id(),
            programs.join(r"PI-Desktop\resources\app-icon.ico"),
        ));
        paths.push((
            AgentKind::MiniMax.id(),
            programs.join(r"MiniMax Code\resources\resources\icon.ico"),
        ));
    }
    if let Some(programs) = env::var_os("ProgramFiles") {
        paths.push((
            AgentKind::PiDesktop.id(),
            PathBuf::from(programs).join(r"PI-Desktop\resources\app-icon.ico"),
        ));
    }

    // MiniMax 允许安装到自选磁盘，只借注册项确定目录，不使用卸载器图标。
    if let Some(parent) = CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\f2219de5-6104-50ab-8a91-95ff0ef719de")
        .and_then(|key| key.get_string("DisplayIcon"))
        .ok()
        .map(|value| PathBuf::from(value.trim_end_matches(",0").trim_matches('"')))
        .and_then(|path| path.parent().map(PathBuf::from))
    {
        paths.push((AgentKind::MiniMax.id(), parent.join(r"resources\resources\icon.ico")));
    }
    // MSIX 每次更新都会更改完整包名，按发布者和应用名匹配当前用户的安装包。
    if let Ok(packages) = CURRENT_USER.open(r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages") {
        if let Ok(names) = packages.keys() {
            for name in names.filter(|s| s.starts_with("Claude_") && s.ends_with("__pzs8sxrjxfjjc")) {
                if let Ok(root) = packages.open(name).and_then(|key| key.get_string("PackageRootFolder")) {
                    let assets = PathBuf::from(root).join("Assets");
                    for file in ["Square44x44Logo.targetsize-96_altform-lightunplated.png", "Square44x44Logo.targetsize-64.png", "Square44x44Logo.scale-200.png"] {
                        paths.push((AgentKind::ClaudeDesktop.id(), assets.join(file)));
                    }
                }
            }
        }
    }
    paths.retain(|(_, path)| local_drive(path));
    paths
}

#[cfg(windows)]
fn local_drive(path: &std::path::Path) -> bool {
    use std::path::{Component, Prefix};
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // 数组包含终止符，指针只在调用期间有效。仅允许本地固定盘。
    path.is_absolute() && unsafe { GetDriveTypeW(root.as_ptr()) == 3 }
}

/// 默认目录：按本机已安装的 Agent 扫描会话日志；环境变量可覆盖部分路径（方便测试）。
pub(crate) fn monitor_roots() -> crate::monitor::Roots {
    use crate::monitor::{AgentKind, Roots};
    let mut entries = Vec::new();
    let mut sqlite = Vec::new();
    let Some(home) = home() else {
        return Roots { entries, sqlite };
    };
    for (kind, roots) in [
        (
            AgentKind::ClaudeCode,
            log_roots(
                "CLAUDE_CONFIG_DIR",
                "projects",
                claude_project_roots_default,
            ),
        ),
        (
            AgentKind::Kimi,
            log_roots("KIMI_DATA_DIR", "sessions", kimi_sessions_defaults),
        ),
        (
            AgentKind::Cursor,
            log_roots("CURSOR_USER_DIR", "workspaceStorage", || {
                cursor_workspace_storage_default().into_iter().collect()
            }),
        ),
    ] {
        entries.extend(roots.into_iter().map(|root| (kind, root)));
    }
    if let Some(root) = gemini_sessions_default() {
        entries.push((AgentKind::Gemini, root));
    }
    let codex = env::var("CODEX_HOME")
        .ok()
        .map(|raw| raw.trim().to_owned())
        .filter(|raw| !raw.is_empty())
        .map(|path| log_dir(path.into(), "sessions"))
        .or_else(codex_sessions_default);
    if let Some(sessions) = codex.filter(|path| path.is_absolute()) {
        entries.push((AgentKind::Codex, sessions.clone()));
        entries.push((
            AgentKind::Codex,
            sessions.with_file_name("archived_sessions"),
        ));
        sqlite.push((AgentKind::Codex, sessions.with_file_name("logs_2.sqlite")));
    }
    let qoder = env_dir("QODERCN_CONFIG_DIR").unwrap_or_else(|| home.join(".qoder-cn"));
    entries.push((AgentKind::QoderCn, qoder.join("projects")));
    // Pi CLI
    entries.push((
        AgentKind::Pi,
        home.join(".pi").join("agent").join("sessions"),
    ));
    // Pi Desktop：JSONL（精确时间）+ SQLite（补全 JSONL 未落盘的操作）
    entries.push((
        AgentKind::PiDesktop,
        home.join(".pi-desktop").join("sessions"),
    ));
    sqlite.push((
        AgentKind::PiDesktop,
        home.join(".pi-desktop").join("pi.sqlite"),
    ));
    // DeepSeek Harness
    entries.push((AgentKind::Dsh, home.join(".dsh").join("sessions")));
    if let Some(root) = gemini_home() {
        entries.push((
            AgentKind::Antigravity,
            root.join("antigravity").join("brain"),
        ));
    }
    sqlite.extend(
        antigravity_conversation_defaults()
            .into_iter()
            .map(|dir| (AgentKind::Antigravity, dir)),
    );
    // Claude Desktop（Cowork）：usage-ledger/*.ndjson
    if let Some(local) = local_app_data() {
        entries.push((
            AgentKind::ClaudeDesktop,
            local.join("Claude-3p").join("local-agent-mode-sessions"),
        ));
    }
    // GitHub Copilot CLI / SDK：session-state/<uuid>/events.jsonl
    entries.push((
        AgentKind::Copilot,
        home.join(".copilot").join("session-state"),
    ));
    // MiniMax Code（.mavis 是指向 .minimax 的符号链接，只扫 .minimax）
    sqlite.push((
        AgentKind::MiniMax,
        home.join(".minimax")
            .join("v2")
            .join("sqlite")
            .join("runtime-state.sqlite"),
    ));
    Roots { entries, sqlite }
}

// 允许传入 Agent 数据目录或已经定位到的会话子目录。
fn log_dir(path: PathBuf, leaf: &str) -> PathBuf {
    if path.ends_with(leaf) {
        path
    } else if leaf == "workspaceStorage" && path.ends_with("Cursor") {
        path.join("User").join(leaf)
    } else {
        path.join(leaf)
    }
}

// Windows 下忽略大小写和分隔符差异，避免同一个根目录扫描两遍。
fn log_root_key(path: &std::path::Path) -> String {
    let unified = path.to_string_lossy().replace('\\', "/");
    let trimmed = unified.trim_end_matches('/');
    let key = if trimmed.is_empty() { "/" } else { trimmed };
    if cfg!(windows) {
        key.to_lowercase()
    } else {
        key.to_string()
    }
}

fn log_roots(variable: &str, leaf: &str, defaults: impl FnOnce() -> Vec<PathBuf>) -> Vec<PathBuf> {
    let configured = env::var(variable).unwrap_or_default();
    let mut roots: Vec<_> = configured
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|path| log_dir(path.into(), leaf))
        .collect();
    if roots.is_empty() {
        roots = defaults();
    }
    let mut seen = std::collections::HashSet::new();
    roots.retain(|path| seen.insert(log_root_key(path)));
    roots
}

fn env_dir(name: &str) -> Option<PathBuf> {
    let value = std::env::var_os(name)?;
    let path = PathBuf::from(value);
    path.is_absolute().then_some(path)
}

fn local_app_data() -> Option<PathBuf> {
    if let Some(path) = env_dir("LOCALAPPDATA") {
        return Some(path);
    }
    Some(home()?.join("AppData").join("Local"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_reads_sessions_only() {
        let paths = accessed_paths();
        for name in ["Claude Code", "Codex", "Cursor", "Kimi Code", "Gemini CLI"] {
            assert!(paths.iter().any(|entry| entry.purpose == name));
        }
        assert!(paths
            .iter()
            .any(|entry| entry.path.ends_with("archived_sessions")));
        assert!(paths
            .iter()
            .all(|entry| !entry.path.ends_with("state.vscdb")));
    }

    #[test]
    fn app_identifier_matches_tauri_conf() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], APP_IDENTIFIER);
    }

    #[test]
    fn claude_project_roots_default_is_deterministic() {
        // Same inputs → same paths across two calls (no hidden state).
        assert_eq!(
            claude_project_roots_default(),
            claude_project_roots_default()
        );
    }

    #[test]
    fn root_keys_ignore_separators_and_trailing_ones() {
        let key = |p: &str| log_root_key(std::path::Path::new(p));
        assert_eq!(
            key("/home/u/.claude/projects/"),
            key("/home/u/.claude/projects")
        );
        if cfg!(windows) {
            assert_eq!(
                key(r"C:\Users\U\.claude\projects"),
                key("c:/users/u/.claude/projects/")
            );
        } else {
            assert_ne!(key("/home/U/.claude"), key("/home/u/.claude"));
        }
    }

    #[test]
    fn log_directory_accepts_data_root_and_session_root() {
        for (base, leaf, expected) in [
            ("test", "projects", "test/projects"),
            ("test/sessions", "sessions", "test/sessions"),
            ("Cursor", "workspaceStorage", "Cursor/User/workspaceStorage"),
            (
                "Cursor/User",
                "workspaceStorage",
                "Cursor/User/workspaceStorage",
            ),
        ] {
            assert_eq!(log_dir(base.into(), leaf), PathBuf::from(expected));
        }
    }

    #[test]
    fn antigravity_app_ide_and_cli_are_read_and_listed() {
        let home = gemini_home().unwrap();
        let roots = monitor_roots().sqlite;
        let listed: Vec<_> = accessed_paths().into_iter().map(|p| p.path).collect();
        for dir in ["antigravity", "antigravity-ide", "antigravity-cli"] {
            let path = home.join(dir).join("conversations");
            assert!(
                roots.iter().any(
                    |(kind, root)| *kind == crate::monitor::AgentKind::Antigravity && root == &path
                ),
                "not read: {dir}"
            );
            assert!(listed.contains(&path), "not listed: {dir}");
        }
    }
}
