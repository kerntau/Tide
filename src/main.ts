import { initLanguage } from "./lib/i18n/language.js";
import "./tide.css";
import App from "./App.svelte";
import { mount } from "svelte";
import "./app.css";
import { detectPlatform } from "./lib/utils/platform.js";

initLanguage();

// Platform-specific chrome (macOS window rim, arrow cursor, focus ring) keys off this.
document.documentElement.dataset.platform = detectPlatform();

// Disable right-click context menu and browser reload shortcuts
document.addEventListener("contextmenu", (e) => e.preventDefault());
document.addEventListener("keydown", (e) => {
  if (
    (e.key === "r" && (e.metaKey || e.ctrlKey)) ||
    e.key === "F5"
  ) {
    e.preventDefault();
  }
});

const app = mount(App, { target: document.getElementById("app")! });

export default app;
