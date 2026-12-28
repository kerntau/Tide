import type { AgentAlert } from "../monitor/types.js";
import { desktopEnglish } from "./desktop.en.js";
import { isEnglish } from "./language.js";

type Key = keyof typeof desktopEnglish;
type Value = string | number;
type Args<K extends Key> = K extends `${string}{2}${string}` ? [Value, Value, Value]
  : K extends `${string}{1}${string}` ? [Value, Value]
  : K extends `${string}{0}${string}` ? [Value] : [];

/** 编译时检查文案和参数。只替换编号位置，不解析模型、项目和会话等动态内容。 */
export function msg<K extends Key>(key: K, ...values: Args<K>): string {
  const template = isEnglish() ? desktopEnglish[key] : key;
  const text = typeof template === "string" ? template : template[Number(values[0]) === 1 ? 0 : 1];
  if (!values.length) return text;
  return text.replace(/\{(\d+)\}/g, (_, index: string) => String(values[Number(index)]));
}

/** 仅本地化采集器的保留名称。分组、筛选和跳转始终使用原始键。 */
export function localModelLabel(label: string): string {
  if (!isEnglish()) return label;
  if (label === "其他" || label === "未知模型" || label === "未知供应商") return desktopEnglish[label];
  if (!label.includes(" · ")) return label;
  return label.split(" · ").map(localModelLabel).join(" · ");
}

/** 根据结构化的采样结果生成当前语言的运行提示。 */
export function alertText(alert: AgentAlert): string {
  if (alert.kind === "no_activity") return msg("进程在运行，近 10 分钟未观察到会话活动");
  const notes: string[] = [];
  if (alert.errors) notes.push(msg("{0} 次{1}", alert.errors, msg("异常")));
  if (alert.limited) notes.push(msg("{0} 次{1}", alert.limited, msg("限流")));
  if (alert.retries) notes.push(msg("{0} 次{1}", alert.retries, isEnglish() ? msg("重试次数") : msg("重试")));
  if (alert.timeouts) notes.push(msg("{0} 次{1}", alert.timeouts, msg("超时")));
  if (alert.cost_spike) notes.push(msg("近 1 分钟估算费用达到 1 美元且至少为此前 9 分钟均值的 5 倍"));
  return [alert.model ? localModelLabel(alert.model) : msg("未知模型"), alert.provider && localModelLabel(alert.provider),
    msg("近 10 分钟"), notes.join(isEnglish() ? ", " : "，")].filter(Boolean).join(" · ");
}

/** 保留错误中的路径、原始错误码与数据库信息，仅翻译 Tide 自己的诊断。 */
export function localNotice(text: string): string {
  if (!isEnglish()) return text;
  if (text === "未找到会话日志目录") return msg(text);
  return text
    .replace(/(\d+) 行无法解析$/, (_, count: string) => msg("{0} 行无法解析", count))
    .replace("读取 Codex 客户端计时失败：", "Could not read Codex client timings. ")
    .replace(/读取 (MiniMax|Pi Desktop|Antigravity) (?:会话表|用量表|最新步骤|步骤表|步骤)失败：/, "Could not read $1 session data. ")
    .replace(/^打开 (.+) 失败：/, "Could not open $1. ")
    .replace("无法访问本地采样器", "Local sampler unavailable")
    .replace("读取本地会话失败：", "Could not read local sessions. ")
    .replace("时钟异常：无法取得当前时间", "Could not read the system clock");
}
