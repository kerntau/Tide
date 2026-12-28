import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const repoRoot = process.cwd();

function readRepoFile(path) {
  return readFileSync(join(repoRoot, path), "utf8");
}

describe("桌面版权限范围", () => {
  it("只向主窗口和悬浮球授权必要的窗口操作", () => {
    const { windows, permissions } = JSON.parse(readRepoFile("src-tauri/capabilities/default.json"));
    expect(windows).toEqual(["main", "float-ball"]);
    expect(permissions).toEqual([
      "core:default",
      "core:window:allow-outer-position",
      "core:window:allow-scale-factor",
      "core:window:allow-current-monitor",
      "core:window:allow-set-background-color",
      "core:window:allow-set-theme",
    ]);
  });

  it("原生入口仅暴露本地用量、托盘语言与窗口操作", () => {
    const backend = readRepoFile("src-tauri/src/lib.rs");
    const handlers = backend.match(/tauri::generate_handler!\[([\s\S]+?)\]/)?.[1] ?? "";
    const commands = handlers.split(",").map((name) => name.trim()).filter(Boolean);
    expect(commands).toContain("commands::snapshot");
    expect(commands).toContain("commands::desktop_usage");
    expect(commands).toContain("commands::history_models");
    expect(commands).toContain("set_tray_language");
    for (const command of commands) {
      expect(command).toMatch(/^(?:commands::(?:snapshot|history|history_models|desktop_usage|ball_summary)|(?:show|close)_main_window|set_tray_language|agent_icons::agent_icons|float_ball::\w+)$/);
    }
    expect(backend).not.toMatch(/mod (?:rate_limits|secrets|refresh|updater);/);
  });

  it("更新仅由主窗口手动触发，使用本仓库的签名版本", () => {
    const access = JSON.parse(readRepoFile("src-tauri/capabilities/updates.json"));
    const { updater } = JSON.parse(readRepoFile("src-tauri/tauri.conf.json")).plugins;
    expect(access.windows).toEqual(["main"]);
    expect(access.permissions).toEqual(["updater:allow-check", "updater:allow-download", "updater:allow-install"]);
    expect(updater.requireSignedVersion).toBe(true);
    expect(updater.endpoints).toEqual(["https://github.com/kerntau/Tide/releases/latest/download/latest.json"]);
    expect(Buffer.from(updater.pubkey, "base64").toString()).toContain("public key");
  });

  it("两个窗口启动时都不触发账号或凭据初始化", () => {
    for (const path of ["src/App.svelte", "src/float-ball.ts", "src/lib/components/float-ball/FloatBall.svelte"]) {
      const source = readRepoFile(path);
      expect(source).not.toMatch(/loadSettings|bootstrapApp|enableRateLimits|PermissionsOnboarding|cursor_auth|keyring|sign_in|auth_login/i);
    }
  });
});
