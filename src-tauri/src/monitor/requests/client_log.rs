//! Codex 自身的本地客户端日志。只从 SQL 返回状态、协议、模型与事件时间。
use super::{estimate, History, Request};
use rusqlite::params;
use std::path::Path;

// 先用线程和秒级索引缩小范围，再严格匹配轮次和毫秒区间。
// 只接受 Responses 请求，排除压缩、探测和其他后台流量。
const QUERY: &str = r#"
WITH events AS (
  SELECT ts * 1000 + ts_nanos / 1000000 AS at_ms, target, id,
         substr(feedback_log_body, 1, instr(feedback_log_body || ' headers=', ' headers=') - 1) AS body
    FROM logs
   WHERE thread_id = ?1 AND ts BETWEEN ?2 / 1000 AND ?3 / 1000
     AND target IN ('codex_http_client::client', 'codex_core::stream_events_utils')
     AND instr(feedback_log_body, 'turn_id=' || ?4) > 0
     AND substr(feedback_log_body, instr(feedback_log_body, 'turn_id=' || ?4) + 8 + length(?4), 1)
         NOT GLOB '[a-zA-Z0-9_-]'
), samples AS (
  SELECT at_ms, id, target,
         CASE WHEN instr(body, ' status=') > 0 THEN substr(body, instr(body, ' status=') + 8, 3) END AS status,
         CASE WHEN instr(body, ' model=') > 0 THEN substr(body, instr(body, ' model=') + 7) END AS model
    FROM events
   WHERE at_ms BETWEEN ?2 AND ?3 AND (
     (target = 'codex_http_client::client' AND instr(body, 'wire_api=responses') > 0
       AND instr(body, 'path="/responses"') > 0 AND instr(body, 'method=POST') > 0)
     OR (target = 'codex_core::stream_events_utils' AND instr(body, 'receive_wait_ms=') = 0
       AND (instr(body, 'item_type="reasoning"') > 0 OR instr(body, 'item_type="message"') > 0
         OR instr(body, 'item_type="custom_tool_call"') > 0 OR instr(body, 'item_type="function_call"') > 0))
   )
)
SELECT at_ms, target = 'codex_http_client::client', status,
       substr(model, 1, min(instr(model || ' ', ' ') - 1, 181))
  FROM samples ORDER BY at_ms, id
"#;

impl History {
    pub(crate) fn enrich_codex(&mut self, path: &Path, now: i64) -> Result<(), String> {
        if self.pending_codex.is_empty() {
            return Ok(());
        }
        let conn = crate::monitor::sqlite::open(path)?;
        let explain = |e| format!("读取 Codex 客户端计时失败：{e}");
        let mut query = conn.prepare(QUERY).map_err(explain)?;
        let mut cursor = 0;
        while cursor < self.pending_codex.len() {
            let (index, turn) = &self.pending_codex[cursor];
            let row = &mut self.rows[*index];
            let before = (
                row.status,
                row.first_ms,
                row.sent.is_some(),
                row.protocol.is_some(),
            );
            row.read_client_log(&mut query, turn).map_err(explain)?;
            if before
                != (
                    row.status,
                    row.first_ms,
                    row.sent.is_some(),
                    row.protocol.is_some(),
                )
            {
                self.cached = None;
                self.revision = self.revision.wrapping_add(1);
            }
            // SQLite 日志可能延后写入。失败的请求留在队列中，下次继续补查。
            if row.end.is_some_and(|end| end < (now - 30) * 1000) {
                self.pending_codex.swap_remove(cursor);
            } else {
                cursor += 1;
            }
        }
        Ok(())
    }
}

impl Request {
    fn read_client_log(
        &mut self,
        query: &mut rusqlite::Statement<'_>,
        turn: &str,
    ) -> rusqlite::Result<()> {
        let mut events = query.query(params![self.session, self.time_ms, self.end, turn])?;
        let mut http = None;
        let mut first = None;
        while let Some(event) = events.next()? {
            let at = event.get::<_, i64>(0)?;
            if event.get::<_, bool>(1)? {
                // 多次重试只采用最终响应。两个成功响应无法唯一归属时保留原记录。
                if matches!(http, Some((200..=299, _))) {
                    return Ok(());
                }
                let code = event
                    .get::<_, Option<String>>(2)?
                    .and_then(|s| s.parse::<u16>().ok());
                let model = event.get::<_, Option<String>>(3)?;
                http = code.map(|code| (code, model));
                first = None;
            } else if http.is_some() && first.is_none() {
                first = estimate(Some(self.time_ms), Some(at));
            }
        }
        let Some((status, model)) = http else {
            return Ok(());
        };
        // 失败事件只与失败的 HTTP 响应关联，避免把流中断当成成功。
        let expected = if self.usage.messages > 0 {
            200..=299
        } else {
            400..=599
        };
        if !expected.contains(&status) || self.status.is_some_and(|code| code != status) {
            return Ok(());
        }
        self.protocol = Some("Responses".into());
        self.status.get_or_insert(status);
        if self.sent.is_none() {
            self.sent = model.map(|s| s.trim_matches('"').to_string()).filter(|s| {
                !s.is_empty()
                    && s.len() <= 180
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_./:-".contains(&c))
            });
        }
        if let Some(first) =
            first.filter(|ms| self.duration_ms.is_some_and(|duration| *ms < duration))
        {
            if self.first_ms.is_none() {
                self.first_ms = Some(first);
                self.estimated = true;
            }
        }
        self.speed = self.output_speed();
        Ok(())
    }
}
