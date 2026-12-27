import type { AgentSnapshot, SessionSnapshot, Snapshot, TrendBucket, UsageSample } from "./types";

/** 保留当前活跃或待处理的会话，运行中但无活动的进程作为空闲项。 */
export function liveAgents(agents: AgentSnapshot[], snapshot: Snapshot) {
  const sessions = [...snapshot.active_sessions, ...snapshot.inactive_sessions];
  return agents.map(agent => {
    const recent = sessions.filter(row => row.agent === agent.id);
    const current = recent.filter(row => row.last_activity > snapshot.now - 60 ||
      ["working", "tool", "waiting"].includes(row.activity));
    const busy = current.some(row => ["working", "tool"].includes(row.activity));
    const waiting = current.filter(row => row.activity === "waiting").length;
    // 以响应落盘时间而非开始时间比较，同秒优先使用原生日志的毫秒值。
    const candidates = current.length ? current : recent;
    let last: SessionSnapshot | undefined;
    let newest = -1;
    for (const row of candidates) {
      if (!row.last_request) continue;
      const end = row.response_ms ?? (row.last_request.recorded_at ?? row.last_activity) * 1000;
      if (end > newest) {
        newest = end;
        last = row;
      }
    }
    last ??= candidates[0];
    return { agent, recent, current, busy, waiting, last };
  }).filter(item => item.agent.running || item.current.length)
    .sort((a, b) => Number(b.busy) - Number(a.busy) || Number(!!b.waiting) - Number(!!a.waiting) ||
      Number(!!b.current.length) - Number(!!a.current.length) || a.agent.name.localeCompare(b.agent.name));
}

export type LiveAgent = ReturnType<typeof liveAgents>[number];

/** 按响应写入时间分桶。无输入时缓存命中率为空，吞吐按完整桶宽折算。 */
export function liveSeries(samples: UsageSample[], now: number, minutes: number, stream?: number) {
  const seconds = minutes * 60;
  const step = minutes === 1 ? 5 : minutes === 5 ? 10 : minutes === 15 ? 30 : 60;
  const start = now - seconds;
  const buckets = Array.from({ length: seconds / step }, (_, i) => ({
    end: start + (i + 1) * step, output: 0, input: 0, read: 0,
  }));
  for (const sample of samples) {
    if (sample.ts <= start || sample.ts > now || (stream != null && sample.stream !== stream)) continue;
    const point = buckets[Math.floor((sample.ts - start - 1) / step)];
    point.output += sample.output;
    point.input += sample.input_total;
    point.read += sample.cache_read;
  }
  return buckets.map(bucket => ({
    end: bucket.end, step, output: bucket.output, speed: bucket.output / step,
    hit: bucket.input ? bucket.read / bucket.input : null,
  }));
}

/** 按分钟对齐各 Agent 的输出。只在分项和总数相符时分色，避免把缺失的用量归给其他 Agent。 */
export function throughputStacks(buckets: TrendBucket[], agents: Pick<AgentSnapshot, "id" | "trend">[]) {
  type Segment = { id: string; speed: number; offset: number };
  const minutes = new Map<number, { output: number; parts: Segment[] }>();
  for (const { id, trend } of [...agents].sort((a, b) => a.id.localeCompare(b.id))) {
    for (const { minute, output_tokens: output } of trend ?? []) {
      if (!output) continue;
      const group = minutes.get(minute) ?? { output: 0, parts: [] };
      group.parts.push({ id, speed: output / 60, offset: group.output / 60 });
      group.output += output;
      minutes.set(minute, group);
    }
  }
  const sources = new Set<string>();
  const series = buckets.map((bucket) => {
    const group = minutes.get(bucket.minute);
    if (!group || group.output !== bucket.output_tokens) return [];
    for (const part of group.parts) sources.add(part.id);
    return group.parts;
  });
  return { series, sources: [...sources].sort() };
}
