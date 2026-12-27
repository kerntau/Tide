<p align="center">
  <img src="src-tauri/icons/128x128.png" width="96" height="96" alt="Tide" />
</p>

<h1 align="center">Tide</h1>

<p align="center">本地 Agent 用量看板 · 桌面窗口 · 悬浮球</p>

Tide 从本机 Agent 保存的会话日志和数据库汇总 Token 用量、缓存命中率、吞吐量与估算费用。无需添加账号或配置网关。

## 安装与更新

在 [GitHub 发布页](https://github.com/kerntau/Tide/releases/latest) 下载 Windows x64 安装包。首次安装时 Windows 可能提示发布者未知，当前安装包未使用 Windows 代码签名证书。

从 0.26.1 起，可在窗口底部或托盘菜单点击「检查更新」。确认后下载，安装前核验[更新签名及版本](https://v2.tauri.app/plugin/updater/)。仅手动检查或下载时连接 GitHub，不上传本地会话。0.26.0 用户需先运行一次新版安装包。

## 桌面使用

| 要查看的内容 | 操作 |
| --- | --- |
| 哪个 Agent 用量最多 | 在「用量看板」选择周期，切到「来源」。点击来源行可查看该来源的请求。点击柱形或折线图可查看对应时段的明细，也可用方向键选时段并按回车。切到「模型」可按供应商区分同名模型，展开各计费档位。 |
| 并发时某个会话的表现 | 在「Agent 速览」固定会话，查看对应模型、上下文和缓存命中情况。点击曲线中的时段查看该段请求。 |
| 吞吐量为何突变 | 「运行总览」按来源分色。将指针移到某一分钟查看各来源的输出速度，点击可查看这分钟计入的请求。 |
| 哪一步变慢或失败 | 「请求明细」可筛选耗时至少 30 秒的慢请求和异常请求。点击时间查看详情，选择「追溯会话」可定位原记录。 |
| 历史峰值和模型分布 | 在「历史分析」切换 13 周、26 周或全年。点击日期、模型或模型旁的来源图标可打开对应明细。 |

按 `Ctrl+K` 搜索操作、来源或活跃会话，`Ctrl+F` 搜索全部请求，`Ctrl+1` 至 `Ctrl+5` 按侧栏顺序切页。用明细页顶部的返回入口或 Alt + ← 回到原页面。macOS 将 `Ctrl` 换成 `⌘`。

看板会在本机记住周期、图表、分组和费用或 Token 的选择，重新打开时自动定位到当前周期。

单击悬浮球展开或收起，拖动圆面可移位。点击模型区打开当前会话的最新请求，尚无请求时打开「Agent 速览」。点击速度区打开「运行总览」。关闭主窗口时选择「最小化到托盘」可继续监控，点击托盘图标恢复窗口。

## 指标口径

- Token 总量为新输入、缓存读取、缓存写入与输出之和。输出已包含推理，不重复相加。
- 缓存命中率为缓存读取量除以全部输入量，分母含缓存读写。汇总时先合计用量再计算比例，分母为零时显示「—」。
- 悬浮球的速度为所选来源近 5 秒的平均输出，桌面实时汇总为近 60 秒的平均输出。单次请求的生成速度取该次输出和有效耗时。Antigravity 等待结算时显示的「上次速度」只指已完成的请求。

## 数据范围

只统计本地记录中已有的用量，首次启动会分批读取历史。用量更新受各客户端写入日志的时间影响。支持的目录见 [本地数据源](src-tauri/src/paths.rs)。定价由本地费率表估算，未识别费率的记录保留用量并标为未计价，实际费用以供应商账单为准。

优先采用响应中的型号，每笔用量按对应模型和服务档位独立估算。模型计价规则见 [OpenAI](https://developers.openai.com/api/docs/pricing)、[Claude](https://platform.claude.com/docs/en/about-claude/pricing)、[Gemini](https://ai.google.dev/gemini-api/docs/pricing) 和 [DeepSeek](https://api-docs.deepseek.com/quick_start/pricing/)。按输入量分档时，输入包括缓存读取和写入。订阅、渠道折扣和非文本费用不在估算范围内。

Claude Desktop 有时只保存整轮汇总。若无法从整轮合计确定每笔的计价档位，保留用量并标记未计价。只有别名时，同一客户端多条一致的响应可作为型号线索，线索不参与计费。

## 构建与验证

需安装 Node.js、Rust 和对应平台的 Tauri 2 开发依赖。Windows 推荐使用 MSVC 和 WebView2 运行时。

| 命令 | 用途 |
| --- | --- |
| `npm ci` | 安装锁定的前端依赖 |
| `npm run tauri dev` | 启动开发版 |
| `npm test` | 运行前端测试 |
| `npx svelte-check` | 检查组件和类型 |
| `cargo test --manifest-path src-tauri/Cargo.toml --lib` | 运行后端测试 |
| `npm run build:installers -- --platform current` | 在当前平台构建安装包，输出到 `outputs/` |

## 许可

基于 [Michael-OvO/TokenMonitor](https://github.com/Michael-OvO/TokenMonitor) v0.26.0 二次开发，沿用 [GPL-3.0](LICENSE)。适配的开源代码与图标来源见[第三方声明](THIRD_PARTY_NOTICES.md)。
