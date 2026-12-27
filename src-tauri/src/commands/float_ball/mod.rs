mod layout;

pub(crate) use layout::FloatBallState;
#[allow(unused_imports)]
pub use layout::{FloatBallAnchor, FloatBallExpandDirection, FloatBallLayout, FloatBallPosition};

use layout::{
    ball_offset_x, ball_rect_from_window, choose_expand_direction, choose_horizontal_snap_anchor,
    collapsed_rect_from_ball, compute_scaled_sizes, float_ball_edge_distances,
    float_ball_state_for_layout, inset_bounds, keep_inside_shared_edges, layout_float_ball_rect,
    pick_monitor, shared_edges, window_rect_from_ball, FloatBallBounds, FloatBallRect,
    FloatBallSizes, MonitorArea, SharedEdges, BALL_SIZE, EXPANDED_H, EXPANDED_W,
};

use super::AppState;
use tauri::{Manager, WebviewWindow};

// Windows 和 Linux 固定画布尺寸，收放只改变裁剪和命中区域。
const FIXED_WINDOW: bool = cfg!(any(target_os = "windows", target_os = "linux"));

// ── Window helpers (platform-specific) ─────────────────────────────────

/// Every display, in physical pixels. The ball lays out in the work area
/// (taskbar excluded) on Windows/Linux and the full frame on macOS.
fn monitor_areas(window: &WebviewWindow) -> Result<Vec<MonitorArea>, String> {
    let bounds = |x: i32, y: i32, w: u32, h: u32| FloatBallBounds {
        left: x,
        top: y,
        right: x + w as i32,
        bottom: y + h as i32,
    };
    let areas: Vec<MonitorArea> = window
        .available_monitors()
        .map_err(|e| e.to_string())?
        .iter()
        .map(|m| {
            let full = bounds(
                m.position().x,
                m.position().y,
                m.size().width,
                m.size().height,
            );
            #[cfg(target_os = "macos")]
            let work = full;
            #[cfg(not(target_os = "macos"))]
            let work = {
                let w = m.work_area();
                bounds(w.position.x, w.position.y, w.size.width, w.size.height)
            };
            MonitorArea { full, work }
        })
        .collect();
    if areas.is_empty() {
        return Err(String::from("No monitor found for float ball"));
    }
    Ok(areas)
}

/// Bounds and shared edges of the monitor under the ball's centre (or the
/// nearest one when the centre is off every display).
fn monitor_for_ball(
    areas: &[MonitorArea],
    ball_rect: FloatBallRect,
) -> (FloatBallBounds, SharedEdges) {
    let cx = ball_rect.x + ball_rect.width / 2;
    let cy = ball_rect.y + ball_rect.height / 2;
    let index = pick_monitor(areas, cx, cy).unwrap_or(0); // areas is never empty
    (areas[index].work, shared_edges(areas, index, ball_rect))
}

/// Where the window really is. Windows/macOS ask the OS, so a window the OS
/// moved (a monitor unplugged, a DPI change) is seen as it is; Linux WMs
/// report stale positions, so Linux keeps the last rect we set.
fn actual_window_rect(
    window: &WebviewWindow,
    state: &FloatBallState,
) -> Result<FloatBallRect, String> {
    #[cfg(target_os = "linux")]
    if let Some(rect) = state.last_rect {
        return Ok(rect);
    }
    match current_float_ball_rect(window) {
        Ok(rect) => Ok(rect),
        Err(error) => state.last_rect.ok_or(error),
    }
}

fn current_float_ball_rect(window: &WebviewWindow) -> Result<FloatBallRect, String> {
    let position = window.outer_position().map_err(|e| e.to_string())?;
    let size = window.outer_size().map_err(|e| e.to_string())?;
    Ok(FloatBallRect {
        x: position.x,
        y: position.y,
        width: size.width as i32,
        height: size.height as i32,
    })
}

// ── Hit region management (per-platform click-through) ───────────────

/// Update the clickable region of the float ball window.
/// Collapsed: only the ball area accepts input.
/// Expanded: the full window accepts input.
#[allow(unused_variables)]
fn update_hit_region(
    window: &WebviewWindow,
    expand_direction: FloatBallExpandDirection,
    is_expanded: bool,
    sizes: &FloatBallSizes,
) {
    #[cfg(target_os = "linux")]
    update_linux_input_shape(window, expand_direction, is_expanded, sizes);

    #[cfg(target_os = "windows")]
    update_windows_hit_region(window, expand_direction, is_expanded);

    // macOS: transparent pixels are naturally click-through (NSView hitTest).
}

#[cfg(target_os = "linux")]
fn update_linux_input_shape(
    window: &WebviewWindow,
    expand_direction: FloatBallExpandDirection,
    is_expanded: bool,
    sizes: &FloatBallSizes,
) {
    if std::env::var("WAYLAND_DISPLAY").is_ok()
        && std::env::var("GDK_BACKEND").ok().as_deref() != Some("x11")
    {
        tracing::warn!("float_ball input shape may not work on native Wayland");
    }

    let scale = window.scale_factor().unwrap_or(1.0);
    let offset = ball_offset_x(expand_direction, sizes);

    let (shape_x, shape_y, shape_w, shape_h) = if is_expanded {
        (
            0,
            0,
            (sizes.expanded_width as f64 / scale).round() as i32,
            (sizes.expanded_height as f64 / scale).round() as i32,
        )
    } else {
        let logical_offset = (offset as f64 / scale).round() as i32;
        let logical_ball = (sizes.ball as f64 / scale).round() as i32;
        (logical_offset, 0, logical_ball, logical_ball)
    };

    let _ = window.with_webview(move |webview| {
        use gtk::prelude::*;

        let inner = webview.inner();
        let widget: &gtk::Widget = inner.as_ref();

        if let Some(toplevel) = widget.toplevel() {
            if let Ok(gtk_win) = toplevel.downcast::<gtk::Window>() {
                if let Some(gdk_window) = gtk_win.window() {
                    let rect = cairo::RectangleInt::new(shape_x, shape_y, shape_w, shape_h);
                    let region = cairo::Region::create_rectangle(&rect);
                    gdk_window.input_shape_combine_region(&region, 0, 0);
                    tracing::debug!(
                        shape_x,
                        shape_y,
                        shape_w,
                        shape_h,
                        is_expanded,
                        "float_ball input shape updated"
                    );
                }
            }
        }
    });
}

#[cfg(target_os = "windows")]
fn capsule_region(
    width: i32,
    height: i32,
    direction: FloatBallExpandDirection,
    expanded: bool,
) -> windows::Win32::Graphics::Gdi::HRGN {
    use windows::Win32::Graphics::Gdi::{CreateEllipticRgn, CreateRoundRectRgn};

    // GDI 的右、下边界不计入区域，保留最外层的一像素描边。
    unsafe {
        if !expanded {
            let x = match direction {
                FloatBallExpandDirection::Left => (width - height).max(0),
                FloatBallExpandDirection::Right => 0,
            };
            CreateEllipticRgn(x, 0, x + height + 1, height + 1)
        } else {
            CreateRoundRectRgn(0, 0, width + 1, height + 1, height, height)
        }
    }
}

// Tao 的无装饰顶层窗口仍带 WS_CAPTION。重画透明区域时，系统会把标题和图标绘制在玻璃下面。
#[cfg(target_os = "windows")]
fn clear_float_ball_frame(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_CAPTION, WS_EX_CLIENTEDGE,
        WS_EX_WINDOWEDGE, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    };
    // 仅在系统恢复了边框时通知它重算非客户区，正常收放不调整坐标或尺寸。
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let extended = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let frameless = (style & !(WS_CAPTION | WS_SYSMENU | WS_THICKFRAME)) | WS_POPUP;
        let flat = extended & !(WS_EX_CLIENTEDGE | WS_EX_WINDOWEDGE);
        if style == frameless && extended == flat {
            return;
        }
        SetWindowLongW(hwnd, GWL_STYLE, frameless as i32);
        SetWindowLongW(hwnd, GWL_EXSTYLE, flat as i32);
        if SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        ) == 0
        {
            tracing::warn!(
                "清除悬浮球系统边框失败：{}",
                std::io::Error::last_os_error()
            );
        }
    }
}

#[cfg(target_os = "windows")]
fn update_windows_hit_region(
    window: &WebviewWindow,
    direction: FloatBallExpandDirection,
    expanded: bool,
) {
    use windows::Win32::Graphics::Gdi::{DeleteObject, SetWindowRgn};

    // 以窗口实际物理尺寸为准，避免换屏或缩放后仍沿用上一次的逻辑尺寸。
    let (Ok(hwnd), Ok(size)) = (window.hwnd(), window.outer_size()) else {
        tracing::warn!("无法读取悬浮球窗口尺寸");
        return;
    };
    if size.width == 0 || size.height == 0 {
        return;
    }
    clear_float_ball_frame(hwnd.0);
    let region = capsule_region(size.width as i32, size.height as i32, direction, expanded);
    let hwnd = windows::Win32::Foundation::HWND(hwnd.0);
    unsafe {
        if region.is_invalid() {
            tracing::warn!("悬浮球圆角区域创建失败");
        } else if SetWindowRgn(hwnd, Some(region), true) == 0 {
            // 仅设置成功时系统才接管区域句柄。
            let _ = DeleteObject(region.into());
            tracing::warn!("悬浮球圆角区域设置失败");
        }
    }
}

/// 系统允许透明效果时启用亚克力材质，切换材质后恢复圆角裁剪。
#[tauri::command]
pub async fn set_float_ball_glass(window: WebviewWindow, enabled: bool) -> Result<bool, String> {
    if window.label() != "float-ball" {
        return Err("仅支持悬浮球窗口".to_owned());
    }
    #[cfg(target_os = "windows")]
    {
        use tauri::window::{Effect, EffectsBuilder};

        let effects = enabled.then(|| EffectsBuilder::new().effect(Effect::Acrylic).build());
        let state = window.state::<AppState>();
        let ball = state.float_ball_state.read().await;
        let result = window.set_effects(effects);
        update_windows_hit_region(&window, ball.expand_direction, ball.expanded);
        result.map(|_| enabled).map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = enabled;
        Ok(false)
    }
}

// ── Fixed-window GTK setup (Linux only) ──────────────────────────────

/// One-time GTK setup for the fixed-size float ball window on Linux.
#[cfg(target_os = "linux")]
fn setup_linux_fixed_window(window: &WebviewWindow, sizes: &FloatBallSizes) {
    let scale = window.scale_factor().unwrap_or(1.0);
    let logical_w = (sizes.expanded_width as f64 / scale).round() as i32;
    let logical_h = (sizes.expanded_height as f64 / scale).round() as i32;

    let _ = window.with_webview(move |webview| {
        use gtk::prelude::*;

        let inner = webview.inner();
        let widget: &gtk::Widget = inner.as_ref();
        widget.set_size_request(logical_w, logical_h);
        widget.set_hexpand(false);
        widget.set_vexpand(false);

        let mut current = widget.parent();
        while let Some(ancestor) = current {
            ancestor.set_size_request(logical_w, logical_h);

            if let Ok(sw) = ancestor.clone().downcast::<gtk::ScrolledWindow>() {
                sw.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Never);
                sw.set_min_content_width(logical_w);
                sw.set_min_content_height(logical_h);
                sw.set_max_content_width(logical_w);
                sw.set_max_content_height(logical_h);
                sw.set_overlay_scrolling(false);
            }

            current = ancestor.parent();
        }

        if let Some(toplevel) = widget.toplevel() {
            if let Ok(gtk_win) = toplevel.downcast::<gtk::Window>() {
                let gravity = gtk::gdk::Gravity::NorthWest;
                let geometry = gtk::gdk::Geometry::new(
                    logical_w, logical_h, logical_w, logical_h, logical_w, logical_h, 1, 1, 0.0,
                    0.0, gravity,
                );
                let hints = gtk::gdk::WindowHints::MIN_SIZE
                    | gtk::gdk::WindowHints::MAX_SIZE
                    | gtk::gdk::WindowHints::BASE_SIZE;
                gtk_win.set_gravity(gravity);
                gtk_win.set_geometry_hints(None::<&gtk::Widget>, Some(&geometry), hints);
            }
        }

        tracing::debug!(
            logical_w,
            logical_h,
            "float_ball GTK fixed-size setup complete"
        );
    });
}

// ── Window rect helpers (platform-aware) ────────────────────────────

/// 固定画布将圆球放在展开方向的另一端，以相同屏幕坐标作为收放锚点。
fn window_rect_for_state(
    ball_x: i32,
    ball_y: i32,
    expand_direction: FloatBallExpandDirection,
    sizes: &FloatBallSizes,
    expanded: bool,
) -> FloatBallRect {
    if FIXED_WINDOW || expanded {
        window_rect_from_ball(ball_x, ball_y, expand_direction, sizes)
    } else {
        FloatBallRect {
            x: ball_x,
            y: ball_y,
            width: sizes.ball,
            height: sizes.ball,
        }
    }
}

/// 当前圆球左缘相对窗口左缘的物理像素偏移。
fn effective_offset(
    expand_direction: FloatBallExpandDirection,
    sizes: &FloatBallSizes,
    expanded: bool,
) -> i32 {
    if FIXED_WINDOW || expanded {
        ball_offset_x(expand_direction, sizes)
    } else {
        0
    }
}

// ── Window positioning ───────────────────────────────────────────────

/// Move the float ball window, optionally resizing it first.
fn apply_float_ball_window_rect(
    window: &WebviewWindow,
    rect: FloatBallRect,
    resize: bool,
    _expand_direction: FloatBallExpandDirection,
) -> Result<(), String> {
    #[cfg(not(target_os = "linux"))]
    if resize {
        window
            .set_size(tauri::PhysicalSize::new(
                rect.width as u32,
                rect.height as u32,
            ))
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    let _ = resize;
    window
        .set_position(tauri::PhysicalPosition::new(rect.x, rect.y))
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn apply_and_store_rect(
    window: &WebviewWindow,
    rect: FloatBallRect,
    state: &mut FloatBallState,
    resize: bool,
    expand_direction: FloatBallExpandDirection,
) -> Result<(), String> {
    apply_float_ball_window_rect(window, rect, resize, expand_direction)?;
    state.last_rect = Some(rect);
    Ok(())
}

// ── Float Ball commands ─────────────────────────────────────────────

/// Create and show the floating ball window. Noop if it already exists.
#[tauri::command]
pub async fn create_float_ball(app: tauri::AppHandle) -> Result<(), String> {
    if app.get_webview_window("float-ball").is_some() {
        tracing::debug!("float_ball create skipped: window already exists");
        return Ok(());
    }

    let window = tauri::WebviewWindowBuilder::new(
        &app,
        "float-ball",
        tauri::WebviewUrl::App("float-ball.html".into()),
    )
    .title("Tide 悬浮球")
    .inner_size(
        if FIXED_WINDOW { EXPANDED_W } else { BALL_SIZE },
        if FIXED_WINDOW { EXPANDED_H } else { BALL_SIZE },
    )
    .transparent(true)
    .shadow(false)
    .decorations(false)
    .always_on_top(true)
    .focused(false)
    .visible(false)
    .skip_taskbar(true)
    .resizable(cfg!(target_os = "linux"))
    .maximizable(false)
    .minimizable(false)
    .closable(false)
    .build()
    .map_err(|e| e.to_string())?;

    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let sizes = compute_scaled_sizes(scale);
    let areas = monitor_areas(&window)?;
    let (bounds, _) = monitor_for_ball(&areas, current_float_ball_rect(&window)?);

    let ball_x = bounds.right - sizes.ball;
    let ball_y = bounds.top + (bounds.bottom - bounds.top - sizes.ball) / 2;
    let initial_direction = FloatBallExpandDirection::Left;
    let ball = FloatBallRect {
        x: ball_x,
        y: ball_y,
        width: sizes.ball,
        height: sizes.ball,
    };
    let (_, shared) = monitor_for_ball(&areas, ball);
    let ball = keep_inside_shared_edges(ball, bounds, shared);

    let rect = window_rect_for_state(ball.x, ball.y, initial_direction, &sizes, false);

    let initial_state = FloatBallState {
        anchor: Some(layout::FloatBallAnchor::Right),
        expand_direction: initial_direction,
        expanded: false,
        last_rect: Some(rect),
        last_move_sequence: 0,
        dragging: false,
        drag_grab: None,
    };
    tracing::info!(scale, ?bounds, ?sizes, ?rect, "float_ball create");
    apply_float_ball_window_rect(&window, rect, true, initial_direction)?;
    {
        let state = app.state::<AppState>();
        let mut float_state = state.float_ball_state.write().await;
        *float_state = initial_state;
    }
    #[cfg(target_os = "windows")]
    update_windows_hit_region(&window, initial_direction, false);
    window.show().map_err(|e| e.to_string())?;
    #[cfg(target_os = "windows")]
    if let Ok(hwnd) = window.hwnd() {
        clear_float_ball_frame(hwnd.0);
    }
    #[cfg(target_os = "linux")]
    setup_linux_fixed_window(&window, &sizes);
    #[cfg(not(target_os = "windows"))]
    update_hit_region(&window, initial_direction, false, &sizes);
    spawn_display_watch(app.clone());

    // Linux WMs may ignore the first set_position; retry with backoff.
    #[cfg(target_os = "linux")]
    {
        let w = window.clone();
        let target = rect;
        let dir = initial_direction;
        let s = sizes;
        std::thread::spawn(move || {
            for (attempt, delay_ms) in [100_u64, 200, 350, 500, 800].into_iter().enumerate() {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));

                match current_float_ball_rect(&w) {
                    Ok(actual)
                        if (actual.x - target.x).abs() <= 1 && (actual.y - target.y).abs() <= 1 =>
                    {
                        tracing::debug!(
                            attempt = attempt + 1,
                            delay_ms,
                            ?target,
                            "float_ball create position confirmed"
                        );
                        update_linux_input_shape(&w, dir, false, &s);
                        return;
                    }
                    Ok(actual) => {
                        tracing::debug!(
                            attempt = attempt + 1,
                            delay_ms,
                            ?target,
                            ?actual,
                            "float_ball create retry repositioning"
                        );
                    }
                    Err(error) => {
                        tracing::debug!(
                            attempt = attempt + 1,
                            delay_ms,
                            error = %error,
                            "float_ball create retry read failed"
                        );
                    }
                }

                let _ = w.set_position(tauri::PhysicalPosition::new(target.x, target.y));
                update_linux_input_shape(&w, dir, false, &s);
            }
        });
    }

    Ok(())
}

/// Destroy the floating ball window.
#[tauri::command]
pub async fn destroy_float_ball(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("float-ball") {
        window.destroy().map_err(|e| e.to_string())?;
    }

    let state = app.state::<AppState>();
    let mut float_state = state.float_ball_state.write().await;
    *float_state = FloatBallState::default();

    Ok(())
}

/// Resize the float ball window for expand/collapse.
#[tauri::command]
pub async fn set_float_ball_expanded(
    app: tauri::AppHandle,
    expanded: bool,
    interaction_id: Option<String>,
    source: Option<String>,
) -> Result<FloatBallLayout, String> {
    let Some(window) = app.get_webview_window("float-ball") else {
        tracing::debug!(
            expanded,
            interaction_id = interaction_id.as_deref().unwrap_or("n/a"),
            source = source.as_deref().unwrap_or("unknown"),
            "float_ball set_expanded skipped: window missing"
        );
        return Ok(FloatBallLayout {
            expand_direction: FloatBallExpandDirection::Right,
        });
    };

    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let sizes = compute_scaled_sizes(scale);
    let areas = monitor_areas(&window)?;
    let state = app.state::<AppState>();
    let mut float_state = state.float_ball_state.write().await;
    let window_rect = actual_window_rect(&window, &float_state)?;
    let ball_rect = ball_rect_from_window(window_rect, *float_state, sizes.ball);
    let (bounds, shared) = monitor_for_ball(&areas, ball_rect);
    let edge_distances = float_ball_edge_distances(bounds, ball_rect);
    let direction = if expanded {
        choose_expand_direction(
            float_state.anchor,
            bounds,
            ball_rect,
            sizes.expanded_width,
            sizes.expand_margin,
            float_state.expand_direction,
        )
    } else {
        float_state.expand_direction
    };
    let mut target_rect = layout_float_ball_rect(
        bounds,
        ball_rect,
        float_state.anchor,
        expanded,
        direction,
        sizes,
    );
    if !expanded {
        target_rect = keep_inside_shared_edges(target_rect, bounds, shared);
    }
    let target_ball_rect = ball_rect_from_window(
        target_rect,
        float_ball_state_for_layout(
            float_state.anchor,
            direction,
            expanded,
            float_state.last_move_sequence,
        ),
        sizes.ball,
    );
    tracing::info!(
        expanded,
        interaction_id = interaction_id.as_deref().unwrap_or("n/a"),
        source = source.as_deref().unwrap_or("unknown"),
        scale,
        ?bounds,
        ?sizes,
        anchor = ?float_state.anchor,
        previous_direction = ?float_state.expand_direction,
        ?window_rect,
        ?ball_rect,
        ?edge_distances,
        next_direction = ?direction,
        ?target_rect,
        ?target_ball_rect,
        ball_shift_x = target_ball_rect.x - ball_rect.x,
        ball_shift_y = target_ball_rect.y - ball_rect.y,
        "float_ball set_expanded"
    );

    let win_rect = window_rect_for_state(
        target_ball_rect.x,
        target_ball_rect.y,
        direction,
        &sizes,
        expanded,
    );
    // 尺寸和位置没变时不要再次提交窗口几何，避免合成器在收起的最后一帧重建表面。
    if win_rect != window_rect {
        apply_and_store_rect(
            &window,
            win_rect,
            &mut float_state,
            !FIXED_WINDOW,
            direction,
        )?;
    }
    update_hit_region(&window, direction, expanded, &sizes);

    float_state.expand_direction = direction;
    float_state.expanded = expanded;
    float_state.drag_grab = None;

    Ok(FloatBallLayout {
        expand_direction: direction,
    })
}

/// Temporarily expand or restore the hit region during drag.
#[tauri::command]
pub async fn set_float_ball_dragging(
    app: tauri::AppHandle,
    dragging: bool,
    interaction_id: Option<String>,
) -> Result<(), String> {
    let Some(window) = app.get_webview_window("float-ball") else {
        return Ok(());
    };
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let sizes = compute_scaled_sizes(scale);
    let state = app.state::<AppState>();
    let mut float_state = state.float_ball_state.write().await;
    float_state.dragging = dragging;
    // The grab outlives `dragging(false)`: the frontend sends that before the
    // final drop move, which must still follow the cursor. Snap and
    // expand/collapse clear it.
    #[cfg(target_os = "windows")]
    if dragging {
        float_state.drag_grab = None;
        if let (Ok(cursor), Ok(rect)) = (
            window.cursor_position(),
            actual_window_rect(&window, &float_state),
        ) {
            float_state.drag_grab = Some((
                cursor.x.round() as i32 - rect.x,
                cursor.y.round() as i32 - rect.y,
            ));
        }
    }

    if dragging && cfg!(target_os = "linux") {
        update_hit_region(&window, float_state.expand_direction, true, &sizes);
    } else {
        update_hit_region(
            &window,
            float_state.expand_direction,
            float_state.expanded,
            &sizes,
        );
    }
    tracing::debug!(
        dragging,
        interaction_id = interaction_id.as_deref().unwrap_or("n/a"),
        expanded = float_state.expanded,
        "float_ball dragging hit region"
    );
    Ok(())
}

/// Move the float ball window to the given physical screen coordinates.
#[tauri::command]
pub async fn move_float_ball_to(
    app: tauri::AppHandle,
    x: i32,
    y: i32,
    sequence: u64,
    interaction_id: Option<String>,
) -> Result<(), String> {
    let Some(window) = app.get_webview_window("float-ball") else {
        tracing::debug!(
            interaction_id = interaction_id.as_deref().unwrap_or("n/a"),
            sequence,
            x,
            y,
            "float_ball move skipped: window missing"
        );
        return Ok(());
    };

    let state = app.state::<AppState>();
    let mut float_state = state.float_ball_state.write().await;
    if sequence <= float_state.last_move_sequence {
        tracing::debug!(
            interaction_id = interaction_id.as_deref().unwrap_or("n/a"),
            sequence,
            last_move_sequence = float_state.last_move_sequence,
            x,
            y,
            "float_ball move ignored: stale sequence"
        );
        return Ok(());
    }
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let sizes = compute_scaled_sizes(scale);

    // Windows: follow the OS cursor (see `FloatBallState::drag_grab`).
    let (x, y) = match (float_state.drag_grab, window.cursor_position()) {
        (Some((gx, gy)), Ok(cursor)) => {
            (cursor.x.round() as i32 - gx, cursor.y.round() as i32 - gy)
        }
        _ => (x, y),
    };

    let offset = effective_offset(float_state.expand_direction, &sizes, float_state.expanded);
    let ball_x = x + offset;
    let ball_y = y;

    // Clamp to the monitor the ball is being dragged onto, not the one the
    // window is on now, so it can cross to another display.
    let areas = monitor_areas(&window)?;
    let (bounds, shared) = monitor_for_ball(
        &areas,
        FloatBallRect {
            x: ball_x,
            y: ball_y,
            width: sizes.ball,
            height: sizes.ball,
        },
    );

    let (clamp_rule, clamped_ball_x, clamped_ball_y) = if float_state.expanded {
        let inner_bounds = inset_bounds(bounds, sizes.expand_margin);
        // Clamp the window's left edge (x), not the ball: with a Left expand
        // direction the ball sits `offset` px inside the window.
        (
            "expanded-inner-margin",
            inner_bounds.clamp_x(x, sizes.expanded_width) + offset,
            inner_bounds.clamp_y(ball_y, sizes.expanded_height),
        )
    } else {
        // Half the ball may overhang an outer side edge (not on Linux), and
        // any edge shared with another monitor so the drag crosses smoothly.
        let half_ball = sizes.ball / 2;
        let outer_x = if cfg!(target_os = "linux") {
            0
        } else {
            half_ball
        };
        let over = |shared: bool, outer: i32| if shared { half_ball } else { outer };
        let min_x = bounds.left - over(shared.left, outer_x);
        let max_x = bounds.right - sizes.ball + over(shared.right, outer_x);
        let min_y = bounds.top - over(shared.top, 0);
        let max_y = bounds.bottom - sizes.ball + over(shared.bottom, 0);
        (
            "collapsed-ball-half-visible",
            ball_x.clamp(min_x, max_x.max(min_x)),
            ball_y.clamp(min_y, max_y.max(min_y)),
        )
    };

    let rect = window_rect_for_state(
        clamped_ball_x,
        clamped_ball_y,
        float_state.expand_direction,
        &sizes,
        float_state.expanded,
    );
    if rect.x != x || rect.y != y {
        tracing::debug!(
            interaction_id = interaction_id.as_deref().unwrap_or("n/a"),
            sequence,
            clamp_rule,
            requested_x = x,
            requested_y = y,
            actual_x = rect.x,
            actual_y = rect.y,
            expanded = float_state.expanded,
            ?bounds,
            "float_ball move clamped"
        );
    }
    tracing::debug!(
        interaction_id = interaction_id.as_deref().unwrap_or("n/a"),
        sequence,
        clamp_rule,
        requested_x = x,
        requested_y = y,
        actual_x = rect.x,
        actual_y = rect.y,
        scale,
        expanded = float_state.expanded,
        anchor = ?float_state.anchor,
        ?sizes,
        ?rect,
        "float_ball move applied"
    );

    float_state.anchor = None;
    let expand_direction = float_state.expand_direction;
    apply_and_store_rect(&window, rect, &mut float_state, false, expand_direction)?;
    float_state.last_move_sequence = sequence;
    Ok(())
}

/// Snap the float ball to the nearest horizontal screen edge.
#[tauri::command]
pub async fn snap_float_ball(
    app: tauri::AppHandle,
    interaction_id: Option<String>,
) -> Result<(), String> {
    let Some(window) = app.get_webview_window("float-ball") else {
        tracing::debug!(
            interaction_id = interaction_id.as_deref().unwrap_or("n/a"),
            "float_ball snap skipped: window missing"
        );
        return Ok(());
    };

    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let sizes = compute_scaled_sizes(scale);
    let areas = monitor_areas(&window)?;
    let state = app.state::<AppState>();
    let mut float_state = state.float_ball_state.write().await;
    float_state.drag_grab = None; // snap ends a drag
    if float_state.expanded {
        tracing::debug!(
            interaction_id = interaction_id.as_deref().unwrap_or("n/a"),
            "float_ball snap skipped: window is expanded"
        );
        return Ok(());
    }
    let window_rect = actual_window_rect(&window, &float_state)?;
    let ball_rect = ball_rect_from_window(window_rect, *float_state, sizes.ball);
    let (bounds, shared) = monitor_for_ball(&areas, ball_rect);
    let edge_distances = float_ball_edge_distances(bounds, ball_rect);

    // Only snap when the ball center is within one ball diameter of any edge.
    let snap_threshold = sizes.ball;
    let min_edge_distance = edge_distances
        .left
        .min(edge_distances.right)
        .min(edge_distances.top)
        .min(edge_distances.bottom);

    tracing::info!(
        interaction_id = interaction_id.as_deref().unwrap_or("n/a"),
        scale,
        ?bounds,
        ?sizes,
        anchor = ?float_state.anchor,
        direction = ?float_state.expand_direction,
        ?window_rect,
        ?ball_rect,
        ?edge_distances,
        snap_threshold,
        min_edge_distance,
        "float_ball snap requested"
    );

    if min_edge_distance > snap_threshold {
        tracing::info!(
            interaction_id = interaction_id.as_deref().unwrap_or("n/a"),
            min_edge_distance,
            snap_threshold,
            "float_ball snap skipped: too far from edges"
        );
        float_state.anchor = None;
        return Ok(());
    }

    let anchor = choose_horizontal_snap_anchor(bounds, ball_rect);

    let direction = choose_expand_direction(
        Some(anchor),
        bounds,
        ball_rect,
        sizes.expanded_width,
        sizes.expand_margin,
        float_state.expand_direction,
    );

    let snapped_ball = keep_inside_shared_edges(
        collapsed_rect_from_ball(bounds, ball_rect, Some(anchor), sizes.ball),
        bounds,
        shared,
    );
    let target_rect =
        window_rect_for_state(snapped_ball.x, snapped_ball.y, direction, &sizes, false);

    tracing::info!(
        interaction_id = interaction_id.as_deref().unwrap_or("n/a"),
        anchor = ?anchor,
        direction = ?direction,
        ?target_rect,
        ?snapped_ball,
        ball_shift_x = snapped_ball.x - ball_rect.x,
        ball_shift_y = snapped_ball.y - ball_rect.y,
        "float_ball snap resolved"
    );

    apply_and_store_rect(&window, target_rect, &mut float_state, false, direction)?;
    update_hit_region(&window, direction, false, &sizes);
    float_state.anchor = Some(anchor);
    float_state.expand_direction = direction;

    Ok(())
}

/// Return the window position (see `actual_window_rect`).
#[tauri::command]
pub async fn get_float_ball_position(
    app: tauri::AppHandle,
    interaction_id: Option<String>,
) -> Result<FloatBallPosition, String> {
    let state = app.state::<AppState>();
    let float_state = state.float_ball_state.read().await;
    let rect = match app.get_webview_window("float-ball") {
        Some(window) => actual_window_rect(&window, &float_state)?,
        None => float_state.last_rect.ok_or("Float ball not initialized")?,
    };
    tracing::debug!(
        interaction_id = interaction_id.as_deref().unwrap_or("n/a"),
        ?rect,
        "float_ball get_position"
    );
    let ball_offset = {
        let scale = app
            .get_webview_window("float-ball")
            .and_then(|w| w.scale_factor().ok())
            .unwrap_or(1.0);
        let sizes = compute_scaled_sizes(scale);
        effective_offset(float_state.expand_direction, &sizes, float_state.expanded)
    };

    Ok(FloatBallPosition {
        x: rect.x,
        y: rect.y,
        anchor: float_state.anchor,
        expanded: float_state.expanded,
        ball_offset_x: ball_offset,
    })
}

// ── Display watcher ─────────────────────────────────────────────────

static DISPLAY_WATCH_GENERATION: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// Re-lay the ball out when displays change (plugged, unplugged, rearranged,
/// rescaled, taskbar moved) or the OS moved/resized the window itself.
/// Tauri has no display-change event, so this polls once a second while the
/// ball exists: `available_monitors` plus one position read.
// ponytail: 1 s poll; hook WM_DISPLAYCHANGE / NSApplicationDidChangeScreenParameters if latency matters.
fn spawn_display_watch(app: tauri::AppHandle) {
    use std::sync::atomic::Ordering;
    let generation = DISPLAY_WATCH_GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
    tauri::async_runtime::spawn(async move {
        let mut last_displays = None;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            if DISPLAY_WATCH_GENERATION.load(Ordering::Relaxed) != generation {
                return;
            }
            let Some(window) = app.get_webview_window("float-ball") else {
                return;
            };
            if let Err(error) = reconcile_float_ball(&app, &window, &mut last_displays).await {
                tracing::debug!(error = %error, "float_ball display reconcile failed");
            }
        }
    });
}

type DisplaySignature = (Vec<MonitorArea>, u64);

async fn reconcile_float_ball(
    app: &tauri::AppHandle,
    window: &WebviewWindow,
    last_displays: &mut Option<DisplaySignature>,
) -> Result<(), String> {
    let areas = monitor_areas(window)?;
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let displays = (areas.clone(), scale.to_bits());

    let state = app.state::<AppState>();
    let mut float_state = state.float_ball_state.write().await;
    if float_state.dragging {
        return Ok(());
    }
    let displays_changed = last_displays.as_ref().is_some_and(|d| *d != displays);
    *last_displays = Some(displays);

    let actual = actual_window_rect(window, &float_state)?;
    let off = |a: i32, b: i32| (a - b).abs() > 2;
    let moved_by_os = cfg!(not(target_os = "linux"))
        && float_state.last_rect.is_some_and(|r| {
            off(r.x, actual.x)
                || off(r.y, actual.y)
                || off(r.width, actual.width)
                || off(r.height, actual.height)
        });
    if !displays_changed && !moved_by_os {
        return Ok(());
    }

    let sizes = compute_scaled_sizes(scale);
    let expanded = float_state.expanded;
    let direction = float_state.expand_direction;
    let ball_rect = ball_rect_from_window(actual, *float_state, sizes.ball);
    let (bounds, shared) = monitor_for_ball(&areas, ball_rect);
    let mut target = layout_float_ball_rect(
        bounds,
        ball_rect,
        float_state.anchor,
        expanded,
        direction,
        sizes,
    );
    if !expanded {
        target = keep_inside_shared_edges(target, bounds, shared);
    }
    let target_ball = ball_rect_from_window(
        target,
        float_ball_state_for_layout(float_state.anchor, direction, expanded, 0),
        sizes.ball,
    );
    let rect = window_rect_for_state(target_ball.x, target_ball.y, direction, &sizes, expanded);
    tracing::info!(
        displays_changed,
        moved_by_os,
        scale,
        ?bounds,
        ?shared,
        ?actual,
        ?rect,
        anchor = ?float_state.anchor,
        "float_ball display reconcile"
    );
    apply_and_store_rect(window, rect, &mut float_state, true, direction)?;
    update_hit_region(window, direction, expanded, &sizes);
    Ok(())
}

#[cfg(all(test, target_os = "windows"))]
#[test]
fn float_ball_keeps_center_and_only_hits_visible_area() {
    use windows::Win32::Graphics::Gdi::{DeleteObject, PtInRegion};
    use FloatBallExpandDirection::{Left, Right};

    for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5] {
        let sizes = compute_scaled_sizes(scale);
        let h = sizes.ball;
        let w = sizes.expanded_width;
        for direction in [Left, Right] {
            let bounds = FloatBallBounds {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            };
            let (x, anchor) = if direction == Left {
                (1920 - h, FloatBallAnchor::Right)
            } else {
                (0, FloatBallAnchor::Left)
            };
            let closed = window_rect_for_state(x, 200, direction, &sizes, false);
            let ball = FloatBallRect {
                x,
                y: 200,
                width: h,
                height: h,
            };
            let open = layout_float_ball_rect(bounds, ball, Some(anchor), true, direction, sizes);
            assert_eq!(open, closed);
            for expanded in [true, false] {
                let offset = effective_offset(direction, &sizes, expanded);
                assert_eq!(closed.x + offset, x);
                let region = capsule_region(w, h, direction, expanded);
                assert!(!region.is_invalid());
                unsafe {
                    let edges = if expanded {
                        [0, w - 1]
                    } else {
                        [offset, offset + h - 1]
                    };
                    for edge in edges {
                        for y in [0, h - 1] {
                            assert!(!PtInRegion(region, edge, y).as_bool());
                        }
                    }
                    assert!(PtInRegion(region, offset + h / 2, h / 2).as_bool());
                    assert_eq!(PtInRegion(region, w / 2, h / 2).as_bool(), expanded);
                    assert!(DeleteObject(region.into()).as_bool());
                }
            }
        }
    }
}
