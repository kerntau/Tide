//! Per-project and per-session breakdown for Claude and Codex.
//!
//! A project is the git repository a session ran in (a worktree folds into its
//! main checkout), else the session's working directory. A session is one
//! conversation: subagent rows fold into the conversation that spawned them.

use crate::models::{ChartBucket, ChartSegment};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// 子会话归入父会话，项目和标题优先采用主会话的记录。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgentScope {
    #[default]
    Main,
    Subagent,
}

/// 每个会话只在首次出现时解析一次标识，子会话的用量并入所属主会话。
pub(crate) fn conversation_key(key: &str) -> &str {
    let parent = key
        .split_once(":subagent:")
        .map_or(key, |(parent, _)| parent);
    parent.strip_suffix(":main").unwrap_or(parent)
}

/// 项目明细和图表只使用请求已经核算的金额与用量。
pub(crate) struct ProjectRow {
    pub timestamp: DateTime<Local>,
    pub session_key: Arc<str>,
    pub agent_scope: AgentScope,
    pub session_meta: Option<Arc<SessionMeta>>,
    pub cost: f64,
    pub tokens: u64,
}

/// 来自同一工作目录的记录共享一份元数据。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SessionMeta {
    pub cwd: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionUsage {
    pub key: String,
    pub title: Option<String>,
    pub cost: f64,
    pub tokens: u64,
    pub subagent_cost: f64,
    pub last_active: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectUsage {
    /// Repository root or working directory; None for rows with no directory.
    pub path: Option<String>,
    pub name: String,
    pub cost: f64,
    pub tokens: u64,
    pub session_count: u32,
    pub sessions: Vec<SessionUsage>,
}

#[derive(Default)]
struct SessionAcc {
    cwd: Option<String>,
    title: Option<String>,
    cost: f64,
    tokens: u64,
    subagent_cost: f64,
    last_active: Option<DateTime<Local>>,
}

/// 按父会话归并开销，将同一仓库的工作树汇入同一个项目。
pub(crate) fn aggregate_project_stats(entries: &[ProjectRow]) -> Option<Vec<ProjectUsage>> {
    let mut sessions: rustc_hash::FxHashMap<&str, SessionAcc> = Default::default();
    for entry in entries {
        let acc = sessions.entry(&entry.session_key).or_default();
        acc.cost += entry.cost;
        acc.tokens += entry.tokens;
        if entry.agent_scope == AgentScope::Subagent {
            acc.subagent_cost += entry.cost;
        }
        acc.last_active = acc.last_active.max(Some(entry.timestamp));
        if let Some(meta) = &entry.session_meta {
            // The main conversation's directory and title win over a subagent's.
            let main = entry.agent_scope == AgentScope::Main;
            if meta.cwd.is_some() && (main || acc.cwd.is_none()) {
                acc.cwd.clone_from(&meta.cwd);
            }
            if meta.title.is_some() && (main || acc.title.is_none()) {
                acc.title.clone_from(&meta.title);
            }
        }
    }
    if sessions.is_empty() {
        return None;
    }

    let mut projects: HashMap<Option<PathBuf>, ProjectUsage> = HashMap::new();
    for (key, acc) in sessions {
        let root = acc.cwd.as_deref().map(project_root);
        let project = projects
            .entry(root.clone())
            .or_insert_with(|| ProjectUsage {
                path: root.as_ref().map(|r| r.to_string_lossy().into_owned()),
                name: root.as_deref().map(display_name).unwrap_or_default(),
                cost: 0.0,
                tokens: 0,
                session_count: 0,
                sessions: Vec::new(),
            });
        project.cost += acc.cost;
        project.tokens += acc.tokens;
        project.session_count += 1;
        project.sessions.push(SessionUsage {
            key: key.to_string(),
            title: acc.title,
            cost: acc.cost,
            tokens: acc.tokens,
            subagent_cost: acc.subagent_cost,
            last_active: acc.last_active.map(|t| t.to_rfc3339()).unwrap_or_default(),
        });
    }

    // 所有记录都没有项目时，继续展示模型看板。
    if projects.keys().all(Option::is_none) {
        return None;
    }
    let mut projects: Vec<ProjectUsage> = projects.into_values().collect();
    for project in &mut projects {
        // 保留完整候选，按费用截断会漏掉高用量但未计价的会话。分页交给展开的项目。
        project.sessions.sort_by(|a, b| {
            b.cost
                .total_cmp(&a.cost)
                .then_with(|| b.tokens.cmp(&a.tokens))
                .then_with(|| a.key.cmp(&b.key))
        });
    }
    projects.sort_by(|a, b| {
        b.cost
            .total_cmp(&a.cost)
            .then_with(|| b.tokens.cmp(&a.tokens))
            .then_with(|| a.path.cmp(&b.path))
    });
    Some(projects)
}

/// Projects drawn by name in the chart; the rest share one "Other" segment.
const MAX_CHART_PROJECTS: usize = 7;

/// 同一目录、当地时间段先合并一次，避免每条请求都访问文件系统。
pub(crate) fn project_chart_buckets(rows: &[ProjectRow], period: &str) -> Vec<ChartBucket> {
    use crate::usage::device_aggregation::{
        bucket_key_for_local, bucket_label_for_key, local_time_key,
    };
    // 用目录内容作为键，避免内存分配地址改变金额的累加顺序。
    let mut by_time: rustc_hash::FxHashMap<_, _> = Default::default();
    for row in rows {
        let cwd = row
            .session_meta
            .as_ref()
            .and_then(|meta| meta.cwd.as_deref());
        let cell = by_time
            .entry((local_time_key(&row.timestamp, period), cwd))
            .or_insert((row.timestamp, 0.0, 0u64));
        cell.1 += row.cost;
        cell.2 += row.tokens;
    }
    let mut cells: std::collections::BTreeMap<_, (f64, u64)> = Default::default();
    let mut totals: HashMap<PathBuf, f64> = HashMap::new();
    for ((_, cwd), (timestamp, cost, tokens)) in by_time {
        let root = cwd.map(project_root);
        let cell = cells
            .entry((bucket_key_for_local(&timestamp, period), root.clone()))
            .or_default();
        cell.0 += cost;
        cell.1 += tokens;
        if let Some(root) = root {
            *totals.entry(root).or_default() += cost;
        }
    }
    let mut ranked: Vec<_> = totals.into_iter().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let named: HashMap<PathBuf, usize> = ranked
        .into_iter()
        .take(MAX_CHART_PROJECTS)
        .enumerate()
        .map(|(rank, (root, _))| (root, rank))
        .collect();

    // segment key → (name, rank, cost, tokens), per bucket
    type Segments = HashMap<String, (String, usize, f64, u64)>;
    let mut buckets: HashMap<String, Segments> = HashMap::new();
    for ((bucket, root), (cost, tokens)) in cells {
        let (key, name, rank) = match root {
            Some(r) => match named.get(&r) {
                Some(&rank) => (format!("project:{}", r.display()), display_name(&r), rank),
                None => (
                    "project:other".into(),
                    "Other projects".into(),
                    MAX_CHART_PROJECTS,
                ),
            },
            None => (
                "project:none".into(),
                "No project".into(),
                MAX_CHART_PROJECTS + 1,
            ),
        };
        let seg = buckets
            .entry(bucket)
            .or_default()
            .entry(key)
            .or_insert((name, rank, 0.0, 0));
        seg.2 += cost;
        seg.3 += tokens;
    }

    let mut out: Vec<ChartBucket> = buckets
        .into_iter()
        .map(|(sort_key, segs)| {
            let mut segs: Vec<_> = segs.into_iter().collect();
            segs.sort_by_key(|(_, (_, rank, _, _))| *rank);
            ChartBucket {
                label: bucket_label_for_key(&sort_key, period),
                total: segs.iter().map(|(_, s)| s.2).sum(),
                segments: segs
                    .into_iter()
                    .map(|(model_key, (model, _, cost, tokens))| ChartSegment {
                        model,
                        model_key,
                        cost,
                        tokens,
                        pricing_available: true,
                    })
                    .collect(),
                sort_key,
            }
        })
        .collect();
    out.sort_by(|a, b| a.sort_key.cmp(&b.sort_key));
    out
}

fn display_name(root: &Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.to_string_lossy().into_owned())
}

/// The repository root `cwd` belongs to, else `cwd` itself (also for paths
/// that only exist on a remote host). Reads `.git` and, for a worktree, its
/// `gitdir`/`commondir` pointers; never runs git.
// ponytail: cached for the process lifetime, so a repo created after the first
// lookup keeps its old grouping until restart.
fn project_root(cwd: &str) -> PathBuf {
    // 部分本地日志仅提供项目名，用相对路径查找仓库会误归入程序所在目录。
    if !Path::new(cwd).is_absolute() {
        return PathBuf::from(cwd);
    }
    static CACHE: OnceLock<Mutex<HashMap<String, PathBuf>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(root) = cache.lock().ok().and_then(|c| c.get(cwd).cloned()) {
        return root;
    }
    let root = resolve_repo_root(Path::new(cwd)).unwrap_or_else(|| PathBuf::from(cwd));
    // One spelling per directory, so a worktree and its main checkout compare
    // equal. macOS rewrites `/var` to `/private/var`; Windows expands 8.3 names
    // (`RUNNER~1` → `runneradmin`). A missing directory keeps the recorded text.
    let root = std::fs::canonicalize(&root)
        .map(|p| strip_verbatim(&p))
        .unwrap_or(root);
    if let Ok(mut cache) = cache.lock() {
        cache.insert(cwd.to_string(), root.clone());
    }
    root
}

fn resolve_repo_root(cwd: &Path) -> Option<PathBuf> {
    for dir in cwd.ancestors().take(64) {
        let dotgit = dir.join(".git");
        if dotgit.is_dir() {
            return Some(dir.to_path_buf());
        }
        if dotgit.is_file() {
            // A worktree: `.git` reads `gitdir: <main>/.git/worktrees/<name>`,
            // whose `commondir` points back at `<main>/.git`.
            let text = std::fs::read_to_string(&dotgit).ok()?;
            let gitdir = dir.join(text.trim().strip_prefix("gitdir:")?.trim());
            let common = std::fs::read_to_string(gitdir.join("commondir"))
                .map(|c| normalize_lexical(&gitdir.join(c.trim())))
                .unwrap_or(gitdir);
            // `..` is collapsed in memory. A failed canonicalize would leave
            // that `..` in place, and a path ending in `..` has no file name,
            // so the worktree would not fold into the main repo.
            return match common.file_name() {
                Some(name) if name == ".git" => common.parent().map(Path::to_path_buf),
                _ => Some(dir.to_path_buf()),
            };
        }
    }
    None
}

/// Collapse `.` and `..` without reading the filesystem.
fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                let _ = out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// `canonicalize` on Windows returns `\\?\C:\…`; show the plain form.
fn strip_verbatim(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversation_key_folds_subagents_and_main_suffix() {
        assert_eq!(conversation_key("claude:s1:main"), "claude:s1");
        assert_eq!(conversation_key("claude:s1:subagent:a1"), "claude:s1");
        assert_eq!(conversation_key("codex:p1:subagent:c1"), "codex:p1");
        assert_eq!(conversation_key("codex:p1"), "codex:p1");
    }

    fn entry(session_key: &str, scope: AgentScope, meta: &Arc<SessionMeta>) -> ProjectRow {
        ProjectRow {
            timestamp: Local::now(),
            cost: 0.1,
            tokens: 1100,
            session_key: conversation_key(session_key).into(),
            agent_scope: scope,
            session_meta: Some(meta.clone()),
        }
    }

    fn meta(cwd: &Path, title: Option<&str>) -> Arc<SessionMeta> {
        Arc::new(SessionMeta {
            cwd: Some(cwd.to_string_lossy().into_owned()),
            title: title.map(str::to_string),
        })
    }

    #[test]
    fn groups_worktrees_and_subagents_into_project_and_session() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("repo");
        let wt = dir.path().join("wt");
        std::fs::create_dir_all(main.join(".git/worktrees/wt")).unwrap();
        std::fs::create_dir_all(main.join("sub")).unwrap();
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::write(main.join(".git/worktrees/wt/commondir"), "../..\n").unwrap();
        let gitdir = main.join(".git/worktrees/wt");
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", gitdir.display())).unwrap();

        let a = meta(&main.join("sub"), Some("Fix bug"));
        let a_sub = meta(&main.join("sub"), None);
        let b = meta(&wt, Some("Codex task"));
        let entries = vec![
            entry("claude:a:main", AgentScope::Main, &a),
            entry("claude:a:subagent:x", AgentScope::Subagent, &a_sub),
            entry("codex:b", AgentScope::Main, &b),
        ];

        let projects = aggregate_project_stats(&entries).unwrap();
        assert_eq!(projects.len(), 1, "worktree folds into its main repo");
        let p = &projects[0];
        assert_eq!(p.name, "repo");
        assert_eq!(p.session_count, 2, "subagent folds into its conversation");
        let a = p.sessions.iter().find(|s| s.key == "claude:a").unwrap();
        assert_eq!(a.title.as_deref(), Some("Fix bug"));
        assert!(a.subagent_cost > 0.0 && a.subagent_cost < a.cost);
        let b = p.sessions.iter().find(|s| s.key == "codex:b").unwrap();
        assert_eq!(b.title.as_deref(), Some("Codex task"));
    }

    /// Another spelling of the main checkout (symlink, or a Windows junction)
    /// and a worktree whose `gitdir` is the canonical path are one project.
    #[test]
    fn worktree_folds_into_main_repo_seen_through_another_path() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("repo");
        let via = dir.path().join("via");
        let wt = dir.path().join("wt");
        std::fs::create_dir_all(main.join(".git/worktrees/wt")).unwrap();
        std::fs::create_dir_all(main.join("sub")).unwrap();
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::write(main.join(".git/worktrees/wt/commondir"), "../..\n").unwrap();
        let gitdir =
            strip_verbatim(&std::fs::canonicalize(main.join(".git/worktrees/wt")).unwrap());
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", gitdir.display())).unwrap();
        link_dir(&main, &via);

        let entries = vec![
            entry(
                "claude:direct:main",
                AgentScope::Main,
                &meta(&main.join("sub"), None),
            ),
            entry(
                "claude:via:main",
                AgentScope::Main,
                &meta(&via.join("sub"), None),
            ),
            entry("codex:wt", AgentScope::Main, &meta(&wt, None)),
        ];
        let projects = aggregate_project_stats(&entries).unwrap();
        assert_eq!(
            projects.len(),
            1,
            "symlink and worktree share the main repo"
        );
        assert_eq!(projects[0].name, "repo");
        assert_eq!(projects[0].session_count, 3);
    }

    fn link_dir(target: &Path, link: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
        #[cfg(windows)]
        {
            // A directory symlink needs admin; a junction does not, and
            // `canonicalize` still follows it to the real checkout.
            let output = std::process::Command::new("cmd")
                .arg("/C")
                .arg("mklink")
                .arg("/J")
                .arg(link)
                .arg(target)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "create junction: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn missing_directory_falls_back_to_cwd_and_no_meta_to_unassigned() {
        let remote = meta(Path::new("/nonexistent/host/proj"), None);
        let mut bare = entry("ssh:box", AgentScope::Main, &remote);
        bare.session_meta = None;
        let entries = vec![entry("claude:r:main", AgentScope::Main, &remote), bare];
        let projects = aggregate_project_stats(&entries).unwrap();
        assert!(projects.iter().any(|p| p.name == "proj"));
        assert!(projects.iter().any(|p| p.path.is_none()));
    }

    #[test]
    fn chart_buckets_split_each_day_by_project() {
        let a = meta(Path::new("/nonexistent/alpha"), None);
        let b = meta(Path::new("/nonexistent/beta"), None);
        let mut archived = entry("archive:local", AgentScope::Main, &a);
        archived.session_meta = None;
        let entries = [
            entry("claude:1:main", AgentScope::Main, &a),
            entry("claude:1:main", AgentScope::Main, &a),
            entry("codex:2", AgentScope::Main, &b),
            archived,
        ];
        let buckets = project_chart_buckets(&entries, "month");
        assert_eq!(buckets.len(), 1, "all rows are today");
        let segs: Vec<_> = buckets[0]
            .segments
            .iter()
            .map(|s| s.model.as_str())
            .collect();
        assert_eq!(
            segs,
            ["alpha", "beta", "No project"],
            "costliest first, no project last"
        );
        assert_eq!(buckets[0].segments[0].tokens, 2 * 1100);
        assert_eq!(
            buckets[0].segments[0].model_key,
            "project:/nonexistent/alpha"
        );
        let sum: f64 = buckets[0].segments.iter().map(|s| s.cost).sum();
        assert!((buckets[0].total - sum).abs() < 1e-9);
    }
}
