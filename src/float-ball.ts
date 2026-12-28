import { initLanguage } from "./lib/i18n/language.js";
import "./tide.css";
import FloatBall from "./lib/components/float-ball/FloatBall.svelte";
import { mount } from "svelte";
import { invoke } from "@tauri-apps/api/core";

initLanguage();

const highContrast = window.matchMedia("(forced-colors: active)");
const reducedTransparency = window.matchMedia("(prefers-reduced-transparency: reduce)");

function applyTheme() {
  const theme = localStorage.getItem("desktop-theme") === "dark" ? "dark" : "light";
  document.documentElement.dataset.theme = theme;
}

// 透明窗口由原生层一次创建。给 Win32 窗口再次写入透明黑会被 GDI 当作不透明黑色。
let acrylicRequested = false;
async function applyGlass() {
  const enabled = localStorage.getItem("tide-ball-surface") !== "solid" && !highContrast.matches;
  const acrylic = enabled && !reducedTransparency.matches;
  const root = document.documentElement;
  if (!enabled) delete root.dataset.glass;
  else if (!acrylic || !acrylicRequested) root.dataset.glass = "mist";

  // 系统关闭透明效果时只用半透明表层，避免全窗模糊把圆角外也填满。
  if (acrylic === acrylicRequested) return;
  acrylicRequested = acrylic;
  try {
    const applied = await invoke<boolean>("set_float_ball_glass", { enabled: acrylic });
    if (applied && acrylicRequested) root.dataset.glass = "acrylic";
  } catch (error) {
    console.warn("悬浮球系统材质不可用", error);
  }
}

highContrast.addEventListener("change", applyGlass);
reducedTransparency.addEventListener("change", applyGlass);

applyTheme();
void applyGlass();
window.addEventListener("storage", (event) => {
  if (event.key === "desktop-theme" || event.key === null) applyTheme();
  if (event.key === "tide-ball-surface" || event.key === null) void applyGlass();
});

// Disable right-click context menu
document.addEventListener("contextmenu", (e) => e.preventDefault());

function lockViewportScrolling() {
  // Guard against zero/implausible dimensions during WebKitGTK's initial layout pass.
  if (window.innerWidth < 10 || window.innerHeight < 10) {
    return;
  }
  const width = `${window.innerWidth}px`;
  const height = `${window.innerHeight}px`;
  const root = document.documentElement;
  const body = document.body;

  root.style.setProperty("--float-ball-viewport-w", width);
  root.style.setProperty("--float-ball-viewport-h", height);
  root.style.overflow = "hidden";
  root.style.overflowX = "hidden";
  root.style.overflowY = "hidden";
  root.style.width = width;
  root.style.height = height;
  root.style.maxWidth = width;
  root.style.maxHeight = height;

  body.style.overflow = "hidden";
  body.style.overflowX = "hidden";
  body.style.overflowY = "hidden";
  body.style.position = "fixed";
  body.style.inset = "0";
  body.style.width = width;
  body.style.height = height;
  body.style.maxWidth = width;
  body.style.maxHeight = height;

  const scrollingElement = document.scrollingElement;
  if (scrollingElement) {
    scrollingElement.scrollLeft = 0;
    scrollingElement.scrollTop = 0;
  }
  window.scrollTo(0, 0);
}

// Defer first call by one RAF on Linux to let WebKitGTK finish initial layout.
requestAnimationFrame(() => lockViewportScrolling());
window.addEventListener("resize", lockViewportScrolling);
window.addEventListener("scroll", () => window.scrollTo(0, 0), { passive: true });

const app = mount(FloatBall, { target: document.getElementById("float-ball")! });

export default app;
