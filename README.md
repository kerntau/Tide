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

- 用量看板按时间、模型和项目筛选。可切换同名模型是否按供应商拆分。
- 点模型行查看各计费档位，点请求明细里的金额或模型名查看输入、缓存和输出的费用。悬停在悬浮球上可查看最近活跃会话的型号和估价。
- Agent 速览和运行总览展示近期活动。选择会话可跳转请求明细，历史分析可按日期查看用量。
- 悬浮球单击展开或收起，拖动可移位。展开后点击指标区可回到看板。
- 关闭窗口时选择「最小化到托盘」可继续监控。点击托盘图标恢复窗口，选择「退出 Tide」可停止运行。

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

Windows 使用 PowerShell 运行后端测试前，先执行 `$env:TM_EMBED_TEST_MANIFEST="1"`。打包时使用独立终端，避免把测试清单带入正式程序。

## 许可

基于 [Michael-OvO/TokenMonitor](https://github.com/Michael-OvO/TokenMonitor) v0.26.0 二次开发，沿用 [GPL-3.0](LICENSE)。适配的开源代码与图标来源见[第三方声明](THIRD_PARTY_NOTICES.md)。
