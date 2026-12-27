import type { AgentSnapshot, SessionSnapshot, Snapshot, UsageSample } from "./types";

/** 保留当前活跃或待处理的会话，运行中但无活动的进程作为空闲项。 */
export function liveAgents(agents: AgentSnapshot[], snapshot: Snapshot) {
  const sessions = [...snapshot.active_sessions, ...snapshot.inactive_sessions];
  return agents.map(agent => {
    const recent = sessions.filter(row => row.agent === agent.id);
    const current = recent.filter(row => row.last_activity >= snapshot.now - 60 ||
      ["working", "tool", "waiting"].includes(row.activity));
    const busy = current.some(row => ["working", "tool"].includes(row.activity));
    const waiting = current.filter(row => row.activity === "waiting").length;
    const last = recent.reduce<SessionSnapshot | undefined>((latest, row) =>
      row.last_request && row.last_request.time_ms > (latest?.last_request?.time_ms ?? -1) ? row : latest, undefined);
    return { agent, recent, current, busy, waiting, last };
  }).filter(item => item.agent.running || item.current.length)
    .sort((a, b) => Number(b.busy) - Number(a.busy) || Number(!!b.waiting) - Number(!!a.waiting) ||
      Number(!!b.current.length) - Number(!!a.current.length) || a.agent.name.localeCompare(b.agent.name));
}

export type LiveAgent = ReturnType<typeof liveAgents>[number];

/** 按响应写入时间分桶。无输入时缓存命中率为空，吞吐按完整桶宽折算。 */
export function liveSeries(samples: UsageSample[], now: number, minutes: number) {
  const seconds = minutes * 60;
  const step = minutes === 1 ? 5 : minutes === 5 ? 10 : minutes === 15 ? 30 : 60;
  const start = now - seconds;
  const buckets = Array.from({ length: seconds / step }, (_, i) => ({
    end: start + (i + 1) * step, output: 0, input: 0, read: 0,
  }));
  for (const sample of samples) {
    if (sample.ts <= start || sample.ts > now) continue;
    const point = buckets[Math.floor((sample.ts - start - 1) / step)];
    point.output += sample.output;
    point.input += sample.input_total;
    point.read += sample.cache_read;
  }
  return buckets.map(bucket => ({
    end: bucket.end, step, speed: bucket.output / step,
    hit: bucket.input ? bucket.read / bucket.input : null,
  }));
}
