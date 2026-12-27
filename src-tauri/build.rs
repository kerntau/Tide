fn main() {
    // tauri-build 2.8 已为测试和应用同时嵌入 Windows 清单，重复写入会触发 CVT1100。
    tauri_build::build();
}
