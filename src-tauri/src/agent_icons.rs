//! 加载应用安装包自带的图标。主窗口与悬浮球共用启动后首次读取的结果。
use std::collections::BTreeMap;
use std::sync::OnceLock;

type Icons = BTreeMap<&'static str, String>;

#[tauri::command(async)]
pub(crate) fn agent_icons() -> &'static Icons {
    static ICONS: OnceLock<Icons> = OnceLock::new();
    ICONS.get_or_init(load)
}

#[cfg(not(windows))]
fn load() -> Icons {
    Icons::new()
}

#[cfg(windows)]
fn load() -> Icons {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut icons = Icons::new();
    for (agent, path) in crate::paths::agent_icon_files() {
        if icons.contains_key(agent) {
            continue;
        }
        if let Some(bytes) = icon_png(&path) {
            icons.insert(
                agent,
                format!("data:image/png;base64,{}", STANDARD.encode(bytes)),
            );
        }
    }
    icons
}

#[cfg(windows)]
fn icon_png(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::{Cursor, Read};
    const LIMIT: u64 = 512 * 1024;
    let file = std::fs::File::open(path).ok()?;
    let mut data = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut data).ok()?;
    if data.len() as u64 > LIMIT {
        return None;
    }
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        let size = u32::from_be_bytes(data.get(16..20)?.try_into().ok()?);
        if !(16..=1024).contains(&size) || data.get(16..20)? != data.get(20..24)? {
            return None;
        }
        return Some(data);
    }
    let dir = ico::IconDir::read(Cursor::new(data)).ok()?;
    let entry = dir
        .entries()
        .iter()
        .filter(|e| e.width() == e.height() && (16..=256).contains(&e.width()))
        .min_by_key(|e| e.width().abs_diff(64))?;
    let mut png = Vec::new();
    entry.decode().ok()?.write_png(&mut png).ok()?;
    Some(png)
}
