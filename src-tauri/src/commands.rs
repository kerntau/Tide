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

/// 复用同一份本地历史生成指定 Agent、周期和偏移量的图表。
#[tauri::command]
pub(crate) async fn desktop_usage(
    state: tauri::State<'_, AppState>,
    provider: String,
    period: String,
    offset: i32,
    split_providers: Option<bool>,
    include_projects: Option<bool>,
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
            let bounds = period::resolve_period_bounds(&period, offset)?;
            Ok(aggregate_period(
                sampler.records(),
                &provider,
                &period,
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
) -> Result<Option<BallSummary>, String> {
    state
        .access(move |m| m.ball_summary(incremental.unwrap_or_default()))
        .await
}
