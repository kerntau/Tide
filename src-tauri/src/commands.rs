pub mod float_ball;
pub mod period;

use crate::models::UsagePayload;
use crate::monitor::{AgentKind, BallSummary, Monitor, RequestPage, RequestQuery, Snapshot};
use crate::usage::parser::aggregate_period;
use std::sync::{Arc, Mutex};
use tokio::sync::RwLock;

#[derive(Default)]
pub(crate) struct AppState {
    monitor: Arc<Mutex<Monitor>>,
    float_ball_state: RwLock<float_ball::FloatBallState>,
    #[cfg(windows)]
    pub(crate) main_hidden: std::sync::atomic::AtomicBool,
}

impl AppState {
    async fn access<T: Send + 'static>(
        &self,
        task: impl FnOnce(&mut Monitor) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let monitor = self.monitor.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let mut sampler = monitor.lock().map_err(|_| "无法访问本地采样器")?;
            task(&mut sampler)
        })
        .await
        .map_err(|err| format!("读取本地会话失败：{err}"))?
    }
}

/// 返回桌面窗口使用的采样结果。
#[tauri::command]
pub(crate) async fn snapshot(
    state: tauri::State<'_, AppState>,
    agent_ids: Option<Vec<String>>,
    view: Option<String>,
    incremental: Option<bool>,
    split_providers: Option<bool>,
) -> Result<Option<Snapshot>, String> {
    state
        .access(move |sampler| {
            sampler.select_agents(agent_ids)?;
            sampler.desktop_snapshot(
                split_providers.unwrap_or_default(),
                view.as_deref().unwrap_or("dashboard"),
                incremental.unwrap_or(false),
            )
        })
        .await
}

/// 本机完成历史筛选、排序和聚合；按需返回一页及会话定位信息。
#[tauri::command]
pub(crate) async fn history(
    state: tauri::State<'_, AppState>,
    query: RequestQuery,
    page: usize,
    anchor: Option<usize>,
) -> Result<RequestPage, String> {
    state
        .access(move |sampler| Ok(sampler.request_page(query, page, anchor)))
        .await
}

/// 历史分析与看板共用原生时间边界和模型分组规则。
#[tauri::command]
pub(crate) async fn history_models(
    state: tauri::State<'_, AppState>,
    time_window: (i64, i64),
    agent: String,
    split_providers: bool,
    history_count: usize,
) -> Result<Vec<crate::monitor::ModelUsage>, String> {
    state
        .access(move |sampler| {
            let (_, bounds) = period::custom_bounds(time_window, chrono::Local::now())?;
            Ok(sampler.models_in_window(
                bounds.request_window(),
                &agent,
                split_providers,
                history_count,
            ))
        })
        .await
}

/// 复用同一份本地历史生成指定 Agent、周期和偏移量的图表。
#[tauri::command]
pub(crate) async fn desktop_usage(
    state: tauri::State<'_, AppState>,
    provider: String,
    period: String,
    offset: i32,
    split_providers: Option<bool>,
    include_projects: Option<bool>,
    time_window: Option<(i64, i64)>,
) -> Result<UsagePayload, String> {
    if provider != "all" && !AgentKind::ALL.iter().any(|kind| kind.id() == provider) {
        return Err("未知的 Agent".into());
    }
    if !matches!(period.as_str(), "5h" | "day" | "week" | "month" | "year")
        || !(-36500..=0).contains(&offset)
    {
        return Err("无效的统计时段".into());
    }
    state
        .access(move |sampler| {
            let (scale, bounds) = match time_window {
                Some(window) => period::custom_bounds(window, chrono::Local::now())?,
                None => (
                    period.as_str(),
                    period::resolve_period_bounds(&period, offset)?,
                ),
            };
            Ok(aggregate_period(
                sampler.records(),
                &provider,
                scale,
                bounds,
                split_providers.unwrap_or_default(),
                include_projects.unwrap_or_default(),
            ))
        })
        .await
}

/// 与主窗口共用采集器，只读取活跃日志和悬浮球所需指标。
#[tauri::command]
pub(crate) async fn ball_summary(
    state: tauri::State<'_, AppState>,
    incremental: Option<bool>,
    wait_ms: Option<u64>,
) -> Result<Option<BallSummary>, String> {
    let incremental = incremental.unwrap_or_default();
    let interval = wait_ms.filter(|ms| (100..=300).contains(ms));
    let start = std::time::Instant::now();
    loop {
        let next = state.access(move |m| m.ball_summary(incremental)).await?;
        // 连续空采样留在原生端。等待期间释放采集器，切页、展开和退出都无需等锁。
        let Some(ms) = interval.filter(|_| next.is_none() && start.elapsed().as_millis() < 800)
        else {
            return Ok(next);
        };
        tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
    }
}
