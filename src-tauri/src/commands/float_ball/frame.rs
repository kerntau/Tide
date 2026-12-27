//! 悬浮球由 WebView2 绘制整块客户区，Windows 只负责窗口的位置和命中范围。

use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    Graphics::Dwm::{DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

/// 在创建窗口的线程安装一次，等非客户区处理就绪再显示悬浮球。
pub(super) async fn attach(window: &tauri::WebviewWindow) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let ball = window.clone();
    window
        .run_on_main_thread(move || {
            let result = ball.hwnd().map_err(|e| e.to_string()).and_then(|hwnd| {
                // 仅在该窗口的 UI 线程使用当前句柄。
                unsafe { install(hwnd.0) }
            });
            let _ = tx.send(result);
        })
        .map_err(|e| e.to_string())?;
    rx.await.map_err(|_| "悬浮球创建中断".to_owned())?
}

// Tao 在显示窗口、更新置顶状态时会重新提交包含标题栏的整组样式。
// 写入前只过滤框架位，保留可见性、焦点行为、任务栏和置顶状态。
fn without_frame(index: i32, style: u32) -> u32 {
    match index {
        GWL_STYLE => {
            (style & !(WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX))
                | WS_POPUP
        }
        GWL_EXSTYLE => {
            (style
                & !(WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_DLGMODALFRAME | WS_EX_STATICEDGE))
                | WS_EX_NOREDIRECTIONBITMAP
        }
        _ => style,
    }
}

unsafe fn install(hwnd: HWND) -> Result<(), String> {
    if SetWindowSubclass(hwnd, Some(frame_proc), 1, 0) == 0 {
        return Err("无法安装悬浮球窗口消息处理器".to_owned());
    }
    for index in [GWL_STYLE, GWL_EXSTYLE] {
        let original = GetWindowLongW(hwnd, index) as u32;
        let filtered = without_frame(index, original);
        if filtered != original {
            SetWindowLongW(hwnd, index, filtered as i32);
        }
    }

    // 不影响 WebView 和玻璃材质，只禁止桌面合成器补画标题栏与外框。
    let policy = DWMNCRP_DISABLED;
    let result = DwmSetWindowAttribute(
        hwnd,
        DWMWA_NCRENDERING_POLICY as u32,
        std::ptr::from_ref(&policy).cast(),
        std::mem::size_of_val(&policy) as u32,
    );
    if result < 0 {
        tracing::warn!(result, "系统未接受悬浮球无边框策略，继续使用窗口消息处理");
    }
    if SetWindowPos(
        hwnd,
        null_mut(),
        0,
        0,
        0,
        0,
        SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
    ) == 0
    {
        return Err(format!(
            "无法初始化悬浮球客户区：{}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

unsafe extern "system" fn frame_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    match msg {
        WM_STYLECHANGING if lparam != 0 => {
            // STYLESTRUCT 由系统提供，仅在本次消息返回前有效。
            let change = &mut *(lparam as *mut STYLESTRUCT);
            change.styleNew = without_frame(wparam as i32, change.styleNew);
            0
        }
        WM_NCCALCSIZE | WM_NCPAINT => 0,
        WM_ERASEBKGND => 1,
        // 仍将焦点变化交给 Tao，-1 要求系统跳过非客户区重绘。
        WM_NCACTIVATE => DefSubclassProc(hwnd, msg, wparam, -1),
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(frame_proc), id);
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        _ => DefSubclassProc(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
#[test]
fn focus_and_region_changes_cannot_restore_the_caption() {
    use super::{capsule_region, FloatBallExpandDirection};
    use windows::Win32::Graphics::Gdi::SetWindowRgn;
    use windows_sys::{core::w, Win32::Foundation::RECT};

    // 仅创建不可见测试窗口，模拟框架反复写入顶层窗口样式并切换焦点。
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP,
            w!("STATIC"),
            w!(""),
            WS_POPUP | WS_CAPTION,
            0,
            0,
            712,
            144,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!hwnd.is_null());
        install(hwnd).unwrap();
        for direction in [
            FloatBallExpandDirection::Left,
            FloatBallExpandDirection::Right,
        ] {
            for i in 0..16 {
                let expanded = i % 2 == 0;
                let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_CLIPCHILDREN;
                SetWindowLongW(hwnd, GWL_STYLE, style as i32);
                SetWindowLongW(
                    hwnd,
                    GWL_EXSTYLE,
                    (WS_EX_WINDOWEDGE | WS_EX_TOOLWINDOW) as i32,
                );
                let region = capsule_region(712, 144, direction, expanded);
                assert_ne!(
                    SetWindowRgn(windows::Win32::Foundation::HWND(hwnd), Some(region), false),
                    0
                );
                SendMessageW(hwnd, WM_NCACTIVATE, expanded as usize, 0);
                SendMessageW(hwnd, WM_NCPAINT, 1, 0);
                let mut rect = RECT::default();
                assert_ne!(GetClientRect(hwnd, &mut rect), 0);
                assert_eq!((rect.right, rect.bottom), (712, 144));
                let actual = GetWindowLongW(hwnd, GWL_STYLE) as u32;
                assert_eq!(actual & (WS_CAPTION | WS_SYSMENU | WS_THICKFRAME), 0);
                assert_ne!(actual & WS_CLIPCHILDREN, 0);
                let extra = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                assert_eq!(extra & WS_EX_WINDOWEDGE, 0);
                assert_ne!(extra & WS_EX_TOOLWINDOW, 0);
                assert_ne!(extra & WS_EX_NOREDIRECTIONBITMAP, 0);
            }
        }
        assert_ne!(DestroyWindow(hwnd), 0);
    }
}
