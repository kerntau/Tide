mod agent_icons;
mod commands;
pub mod models;
pub mod monitor;
pub mod paths;
pub mod stats;
#[cfg(windows)]
mod taskbar;
pub mod usage;

use commands::{float_ball, AppState};
use std::time::Duration;
use tauri::{
    menu::{MenuBuilder, MenuItem, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, WindowEvent,
};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "view", rename_all = "lowercase")]
enum InspectTarget {
    Live,
    Agents,
    Session { agent: String, session: String },
}

struct TrayItems([MenuItem<tauri::Wry>; 5]);

const TRAY_ZH: [&str; 5] = [
    "打开 Tide",
    "Agent 速览",
    "切换悬浮球",
    "检查更新",
    "退出 Tide",
];
const TRAY_EN: [&str; 5] = [
    "Open Tide",
    "Agent overview",
    "Toggle floating widget",
    "Check for updates",
    "Quit Tide",
];
const TRAY_TITLE: &str = "Tide · 本地用量监控";

/// 原位更新托盘文字，保留菜单项标识、快捷操作与悬浮球的显示状态。
#[tauri::command]
fn set_tray_language(
    window: tauri::WebviewWindow,
    items: tauri::State<'_, TrayItems>,
    english: bool,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("仅主窗口可更改托盘语言".into());
    }
    let labels = if english { TRAY_EN } else { TRAY_ZH };
    for (item, label) in items.0.iter().zip(labels) {
        item.set_text(label).map_err(|e| e.to_string())?;
    }
    if let Some(tray) = window.app_handle().tray_by_id("main") {
        tray.set_tooltip(Some(if english {
            "Tide · Local usage monitor"
        } else {
            TRAY_TITLE
        }))
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 从悬浮球、托盘和第二次启动恢复同一个桌面窗口。
#[tauri::command]
fn show_main_window(app: tauri::AppHandle, target: Option<InspectTarget>) -> Result<(), String> {
    let window = app.get_webview_window("main").ok_or("主窗口已关闭")?;
    window
        .show()
        .and_then(|_| window.unminimize())
        .and_then(|_| window.set_focus())
        .map_err(|e| format!("无法显示主窗口：{e}"))?;
    publish_visibility(&window, true);
    if let Some(target) = target {
        window
            .emit_to("main", "tide-inspect", target)
            .map_err(|e| format!("无法定位监控详情：{e}"))?;
    }
    Ok(())
}

/// 隐藏主窗口时停止 WebView2 绘制，保留托盘事件。悬浮球独立切换内存目标，始终可见。
#[cfg(windows)]
fn set_idle_memory(window: &tauri::WebviewWindow, idle: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows_core::Interface;

    let desktop = window.label() == "main";
    if let Err(error) = window.with_webview(move |view| {
        // COM 对象只在 WebView 所在的主线程使用，旧运行时没有此接口则沿用系统默认策略。
        // 只隐藏宿主窗口不能保证 WebView2 释放合成资源。这里不挂起脚本，托盘仍可切换悬浮球。
        if desktop {
            if let Err(error) = unsafe { view.controller().SetIsVisible(!idle) } {
                tracing::warn!(%error, "无法同步主窗口绘制状态");
            }
        }
        let level = if idle {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        };
        let result = unsafe {
            view.controller()
                .CoreWebView2()
                .and_then(|webview| webview.cast::<ICoreWebView2_19>())
                .and_then(|webview| webview.SetMemoryUsageTargetLevel(level))
        };
        if let Err(error) = result {
            tracing::debug!(%error, "当前 WebView2 无法切换内存策略");
        }
    }) {
        tracing::warn!(%error, "无法设置窗口内存策略");
    }
}

fn publish_visibility(window: &(impl Emitter<tauri::Wry> + Manager<tauri::Wry>), visible: bool) {
    #[cfg(windows)]
    if let Some(main) = window.get_webview_window("main") {
        main.state::<AppState>()
            .main_hidden
            .store(!visible, std::sync::atomic::Ordering::Relaxed);
        set_idle_memory(&main, !visible);
    }
    let event = if visible { "shown" } else { "hidden" };
    if let Err(error) = window.emit_to("main", "tide-tray", event) {
        tracing::warn!("通知窗口显示状态失败：{error}");
    }
}

fn restore(app: &tauri::AppHandle) {
    if let Err(error) = show_main_window(app.clone(), None) {
        tracing::warn!("{error}");
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum CloseAction {
    Tray,
    Quit,
}

/// 只有主窗口确认后才能隐藏窗口或结束监控。
#[tauri::command]
fn close_main_window(window: tauri::WebviewWindow, action: CloseAction) -> Result<(), String> {
    if window.label() != "main" {
        return Err("请在主窗口确认关闭操作".to_owned());
    }
    match action {
        CloseAction::Tray => {
            window
                .hide()
                .map_err(|e| format!("无法最小化到托盘：{e}"))?;
            publish_visibility(&window, false);
            Ok(())
        }
        CloseAction::Quit => {
            quit_app(window.app_handle());
            Ok(())
        }
    }
}

pub(crate) fn quit_app(app: &tauri::AppHandle) {
    notify_dev_server_quit(app);
    app.exit(0);
}

/// In `tauri dev`, tell the Vite dev server to exit too (`quitWithApp` in
/// vite.config.ts): `tauri dev` kills only its npm wrapper, and on Windows
/// Vite then kept holding its port. A restart after a Rust change kills the
/// app without coming here, so Vite stays up across those.
fn notify_dev_server_quit(app: &tauri::AppHandle) {
    use std::io::{Read, Write};
    use std::net::{TcpStream, ToSocketAddrs};

    if !cfg!(debug_assertions) {
        return;
    }
    let Some(url) = app.config().build.dev_url.as_ref() else {
        return;
    };
    let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default()) else {
        return;
    };
    let timeout = Duration::from_millis(500);
    // `localhost` may resolve to ::1 or 127.0.0.1; Vite listens on one.
    let Some(mut stream) = (host, port)
        .to_socket_addrs()
        .into_iter()
        .flatten()
        .find_map(|addr| TcpStream::connect_timeout(&addr, timeout).ok())
    else {
        return;
    };
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = write!(
        stream,
        "POST /__tm_quit HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    // Wait for the ack so the request is read before this process exits.
    let _ = stream.read(&mut [0u8; 64]);
}

/// 启动本地监控。只注册桌面和悬浮球实际使用的命令。
pub fn run() {
    #[cfg(target_os = "linux")]
    if std::env::var_os("GDK_BACKEND").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_some() {
        std::env::set_var("GDK_BACKEND", "x11");
    }
    let context = tauri::generate_context!();
    #[cfg(windows)]
    if let Err(error) = taskbar::set_process_id(&context.config().identifier) {
        tracing::warn!("设置 Tide 进程标识失败：{error}");
    }
    let mut builder = tauri::Builder::default();
    if std::env::var_os("TM_DISABLE_SINGLE_INSTANCE").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| restore(app)));
    }
    builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState::default())
        .setup(|app| {
            let window = app.get_webview_window("main").ok_or("找不到主窗口")?;
            #[cfg(windows)]
            if let Err(error) = taskbar::set_window_id(window.hwnd()?.0, &app.config().identifier) {
                tracing::warn!("设置 Tide 任务栏分组失败：{error}");
            }
            let show = MenuItemBuilder::with_id("show", TRAY_ZH[0]).build(app)?;
            let agents = MenuItemBuilder::with_id("agents", TRAY_ZH[1]).build(app)?;
            let ball = MenuItemBuilder::with_id("ball", TRAY_ZH[2]).build(app)?;
            let update = MenuItemBuilder::with_id("update", TRAY_ZH[3]).build(app)?;
            let quit = MenuItemBuilder::with_id("quit", TRAY_ZH[4]).build(app)?;
            let menu = MenuBuilder::new(app)
                .item(&show)
                .item(&agents)
                .item(&ball)
                .separator()
                .item(&update)
                .item(&quit)
                .build()?;
            app.manage(TrayItems([show, agents, ball, update, quit]));
            let icon = app.default_window_icon().ok_or("缺少托盘图标")?.clone();
            TrayIconBuilder::with_id("main")
                .icon(icon)
                .tooltip(TRAY_TITLE)
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => restore(app),
                    action @ ("agents" | "ball" | "update" | "quit") => {
                        let hidden = action == "quit"
                            && app
                                .get_webview_window("main")
                                .is_some_and(|window| !window.is_visible().unwrap_or(true));
                        if action != "ball" {
                            restore(app);
                        }
                        let request = if hidden { "quit-hidden" } else { action };
                        if let Err(error) = app.emit_to("main", "tide-tray", request) {
                            tracing::warn!("托盘操作失败：{error}");
                        }
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        restore(tray.app_handle());
                    }
                })
                .build(app)?;
            if let Some(display) = window.current_monitor()? {
                let work = display
                    .work_area()
                    .size
                    .to_logical::<f64>(display.scale_factor());
                window.set_size(tauri::LogicalSize::new(
                    (work.width - 56.0).min(1440.0),
                    (work.height - 92.0).min(900.0),
                ))?;
                window.center()?;
            }
            Ok(())
        })
        // 启动页与主界面共用一个窗口，页面加载后再显示，避免先露出系统底色。
        .on_page_load(|view, event| {
            if view.label() == "main"
                && event.event() == tauri::webview::PageLoadEvent::Finished
                && event.url().scheme() != "about"
            {
                if let Err(error) = view.window().show() {
                    tracing::warn!("显示启动页失败：{error}");
                }
            }
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    // 首屏仍在加载或已弹出确认框时，重复关闭也不会直接结束进程。
                    api.prevent_close();
                    restore(window.app_handle());
                    if let Err(error) = window.emit_to("main", "tide-tray", "close") {
                        tracing::warn!("请求关闭确认失败：{error}");
                    }
                }
                WindowEvent::Resized(_) if window.is_minimized().unwrap_or(false) => {
                    publish_visibility(window, false);
                }
                // 任务栏恢复或系统重新排列窗口时，尺寸事件可能先于焦点事件，甚至没有焦点事件。
                #[cfg(windows)]
                WindowEvent::Resized(_)
                    if window
                        .state::<AppState>()
                        .main_hidden
                        .load(std::sync::atomic::Ordering::Relaxed)
                        && window.is_visible().unwrap_or(false) =>
                {
                    publish_visibility(window, true);
                }
                WindowEvent::Focused(true) => publish_visibility(window, true),
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            set_tray_language,
            agent_icons::agent_icons,
            commands::snapshot,
            commands::history,
            commands::desktop_usage,
            commands::history_models,
            commands::ball_summary,
            show_main_window,
            close_main_window,
            float_ball::create_float_ball,
            float_ball::destroy_float_ball,
            float_ball::set_float_ball_expanded,
            float_ball::set_float_ball_glass,
            float_ball::set_float_ball_dragging,
            float_ball::move_float_ball_to,
            float_ball::snap_float_ball,
            float_ball::get_float_ball_position,
        ])
        .run(context)
        .expect("无法启动 Tide");
}
