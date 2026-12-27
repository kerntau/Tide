//! 与安装器写入桌面和开始菜单快捷方式的应用标识保持一致。

use windows::{
    core::{Result, HSTRING},
    Win32::{
        Foundation::HWND,
        Storage::EnhancedStorage::PKEY_AppUserModel_ID,
        System::{
            Com::StructuredStorage::{PropVariantChangeType, PROPVARIANT, PVCHF_DEFAULT},
            Variant::VT_LPWSTR,
        },
        UI::Shell::{
            PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
            SetCurrentProcessExplicitAppUserModelID,
        },
    },
};

/// 在创建任何窗口前设置应用标识，避免继承启动器的任务栏分组。
pub(crate) fn set_process_id(identifier: &str) -> Result<()> {
    unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(identifier)) }
}

/// 主窗口单独声明同一标识，确保从带有包身份的程序启动时也归属于 Tide。
pub(crate) fn set_window_id(handle: *mut std::ffi::c_void, identifier: &str) -> Result<()> {
    // 仅在主线程上给刚创建的 Tide 主窗口写属性，系统约定此值必须为宽字符串。
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(HWND(handle))?;
        let mut value = PROPVARIANT::default();
        PropVariantChangeType(
            &mut value,
            &PROPVARIANT::from(identifier),
            PVCHF_DEFAULT,
            VT_LPWSTR,
        )?;
        store.SetValue(&PKEY_AppUserModel_ID, &value)
    }
}
