//! 进程扫描：哪些 Agent 进程正在运行、各有多少个实例。

use std::collections::HashMap;

use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::monitor::parsers::AgentKind;

/// 单个系统进程。CPU 按整机归一化，首次采集没有差值。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    #[serde(default)]
    pub child_count: usize,
    pub started_at: u64,
    pub memory_bytes: u64,
    pub cpu_percent: Option<f32>,
    pub tcp_connections: Option<usize>,
}

/// 保留原有的实例计数接口，桌面应用合并同名子进程。
pub fn scan(system: &mut System) -> HashMap<AgentKind, usize> {
    sample(system, &HashMap::new())
        .into_iter()
        .map(|(kind, rows)| (kind, if kind.electron() { 1 } else { rows.len() }))
        .collect()
}

pub(crate) type Processes = HashMap<AgentKind, Vec<ProcessInfo>>;

pub(crate) fn sample(system: &mut System, previous: &Processes) -> Processes {
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cpu()
            .with_memory(),
    );
    // 由 abtop 的 get_children_map 改编，只保留直接子进程数量。
    let mut children = HashMap::new();
    for parent in system.processes().values().filter_map(|p| p.parent()) {
        *children.entry(parent.as_u32()).or_insert(0usize) += 1;
    }
    let mut groups = Processes::new();
    let cores = system.cpus().len().max(1) as f32;
    #[cfg(windows)]
    let tcp = crate::monitor::windows::connection_counts();
    #[cfg(not(windows))]
    let tcp: Option<HashMap<u32, usize>> = None;
    for process in system.processes().values() {
        let name = normalize(&process.name().to_string_lossy());
        let path = process.exe().map(|path| path.to_string_lossy());
        let exe = process
            .exe()
            .and_then(|path| path.file_stem())
            .map(|stem| normalize(&stem.to_string_lossy()));
        let Some(mut kind) = AgentKind::ALL
            .into_iter()
            .find(|kind| kind.matches_process(&name, exe.as_deref(), path.as_deref()))
        else {
            continue;
        };
        // 桌面版会派生同名的 Code 工作进程，独立从终端启动的 CLI 仍单独展示。
        if kind == AgentKind::ClaudeCode
            && process
                .parent()
                .and_then(|id| system.process(id))
                .is_some_and(|parent| {
                    let parent_path = parent.exe().map(|path| path.to_string_lossy());
                    AgentKind::ClaudeDesktop.matches_process(
                        &normalize(&parent.name().to_string_lossy()),
                        None,
                        parent_path.as_deref(),
                    )
                })
        {
            kind = AgentKind::ClaudeDesktop;
        }
        let pid = process.pid().as_u32();
        let started_at = process.start_time();
        let sampled = previous.get(&kind).is_some_and(|rows| {
            rows.iter()
                .any(|row| row.pid == pid && row.started_at == started_at)
        });
        groups.entry(kind).or_default().push(ProcessInfo {
            pid,
            parent_pid: process.parent().map(|p| p.as_u32()),
            child_count: children.get(&pid).copied().unwrap_or(0),
            started_at,
            memory_bytes: process.memory(),
            cpu_percent: sampled.then(|| (process.cpu_usage() / cores).clamp(0.0, 100.0)),
            tcp_connections: tcp
                .as_ref()
                .map(|counts| counts.get(&pid).copied().unwrap_or(0)),
        });
    }
    for rows in groups.values_mut() {
        rows.sort_by_key(|row| row.pid);
    }
    groups
}

/// 小写并去掉 `.exe`，兼容 Windows 的进程名。
fn normalize(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_windows_process_names() {
        assert_eq!(normalize("Claude.EXE"), "claude");
        assert_eq!(normalize(" codex "), "codex");
        assert_eq!(normalize("pi"), "pi");
    }

    #[test]
    fn matches_known_agents() {
        assert!(AgentKind::ClaudeCode.matches_process(
            "claude",
            Some("claude"),
            Some("C:\\Users\\x\\claude.exe")
        ));
        assert!(AgentKind::Codex.matches_process("codex", Some("codex"), None));
        assert!(AgentKind::Pi.matches_process("pi", Some("pi"), None));
        assert!(!AgentKind::Pi.matches_process("pipelist", Some("pipelist"), None));
        assert!(!AgentKind::ClaudeCode.matches_process("codex", None, None));
        assert!(AgentKind::Dsh.matches_process("deepseek harness", Some("deepseek harness"), None));
        assert!(AgentKind::MiniMax.matches_process("minimax code", Some("minimax code"), None));
        assert!(AgentKind::PiDesktop.matches_process("pi-desktop", Some("pi-desktop"), None));
        // Claude Desktop 与 Claude Code 同名，靠路径区分。
        for desktop in [
            r"C:\Program Files\WindowsApps\Claude_1\app\Claude.exe",
            r"C:\Users\x\AppData\Local\AnthropicClaude\app-1\Claude.exe",
            "/Applications/Claude.app/Contents/MacOS/Claude",
        ] {
            assert!(AgentKind::ClaudeDesktop.matches_process(
                "claude",
                Some("claude"),
                Some(desktop)
            ));
            assert!(!AgentKind::ClaudeCode.matches_process(
                "claude",
                Some("claude"),
                Some(desktop)
            ));
        }
        assert!(AgentKind::ClaudeCode.matches_process(
            "claude",
            Some("claude"),
            Some("C:\\Users\\x\\Claude-3p\\claude-code\\claude.exe")
        ));
    }

    #[test]
    fn scan_does_not_panic() {
        let mut system = System::new();
        let counts = scan(&mut system);
        // 不断言具体数量（取决于本机当前运行情况），只确认能完成扫描。
        let _ = counts.values().sum::<usize>();
    }
}
