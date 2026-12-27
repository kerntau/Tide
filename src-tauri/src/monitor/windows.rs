//! Windows 只读采样：按 PID 统计已建立的 TCP 连接，查询会话日志的打开者。

use std::collections::HashMap;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};
use windows_sys::Wdk::Storage::FileSystem::{
    FileProcessIdsUsingFileInformation, NtQueryInformationFile,
};
use windows_sys::Win32::Foundation::{
    ERROR_INSUFFICIENT_BUFFER, INVALID_HANDLE_VALUE, NO_ERROR, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, MIB_TCP_STATE_ESTAB,
    TCP_TABLE_OWNER_PID_CONNECTIONS,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    FILE_NOTIFY_CHANGE_SIZE,
};
use windows_sys::Win32::System::Threading::WaitForSingleObject;
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

// 变更通知句柄没有线程亲和性。仅在采集器持锁期间查询，由专用接口释放。
struct Notification(isize);

impl Drop for Notification {
    fn drop(&mut self) {
        unsafe { FindCloseChangeNotification(self.0 as _) };
    }
}

#[derive(Default)]
pub(super) struct DirectoryChanges(HashMap<PathBuf, Notification>);

impl DirectoryChanges {
    /// 非阻塞地检查整个会话目录。通知不可用时回退到原有目录扫描。
    pub(super) fn changed(&mut self, root: &Path) -> bool {
        if let Some(watch) = self.0.get(root) {
            let handle = watch.0 as _;
            match unsafe { WaitForSingleObject(handle, 0) } {
                WAIT_TIMEOUT => return false,
                WAIT_OBJECT_0 if unsafe { FindNextChangeNotification(handle) } != 0 => return true,
                _ => {
                    self.0.remove(root);
                }
            }
        }
        if !root.is_dir() {
            return false;
        }
        let name: Vec<_> = root.as_os_str().encode_wide().chain(Some(0)).collect();
        let flags = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_SIZE
            | FILE_NOTIFY_CHANGE_LAST_WRITE;
        let handle = unsafe { FindFirstChangeNotificationW(name.as_ptr(), 1, flags) };
        if handle != INVALID_HANDLE_VALUE {
            self.0
                .insert(root.to_owned(), Notification(handle as isize));
        }
        true
    }
}

pub(crate) fn connection_counts() -> Option<HashMap<u32, usize>> {
    let mut counts = HashMap::new();
    for family in [AF_INET, AF_INET6] {
        let mut buffer = vec![0u32; 4096];
        let mut size = size_of_val(&buffer[..]) as u32;
        // 表头为 DWORD，IPv4 和 IPv6 行均按 DWORD 对齐。连接增减时重试一次。
        for attempt in 0..2 {
            let status = unsafe {
                GetExtendedTcpTable(
                    buffer.as_mut_ptr().cast(),
                    &mut size,
                    0,
                    family as u32,
                    TCP_TABLE_OWNER_PID_CONNECTIONS,
                    0,
                )
            };
            if status == ERROR_INSUFFICIENT_BUFFER && attempt == 0 {
                buffer.resize((size as usize).div_ceil(4) + 1024, 0);
                size = size_of_val(&buffer[..]) as u32;
                continue;
            }
            if status != NO_ERROR {
                return None;
            }
            break;
        }
        let row_size = if family == AF_INET {
            size_of::<MIB_TCPROW_OWNER_PID>()
        } else {
            size_of::<MIB_TCP6ROW_OWNER_PID>()
        };
        for row in buffer[1..]
            .chunks_exact(row_size / 4)
            .take(buffer[0] as usize)
        {
            // 行长度已检查，两个结构体只含整数字段，不保留本地或远端地址。
            let (state, pid) = unsafe {
                if family == AF_INET {
                    let item = &*row.as_ptr().cast::<MIB_TCPROW_OWNER_PID>();
                    (item.dwState, item.dwOwningPid)
                } else {
                    let item = &*row.as_ptr().cast::<MIB_TCP6ROW_OWNER_PID>();
                    (item.dwState, item.dwOwningPid)
                }
            };
            if state == MIB_TCP_STATE_ESTAB as u32 {
                *counts.entry(pid).or_default() += 1;
            }
        }
    }
    Some(counts)
}

type Owners = HashMap<PathBuf, Vec<u32>>;

/// Windows 查询句柄要跨进程遍历，放到单个短任务中，避免阻塞日志增量读取。
#[derive(Default)]
pub(super) struct LogOwners {
    cache: Owners,
    pending: Option<Receiver<Owners>>,
    last: Option<Instant>,
}

impl LogOwners {
    pub(super) fn refresh<'a>(&mut self, paths: impl Iterator<Item = &'a PathBuf>) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(owners) => self.cache = owners,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.cache.clear(),
            }
            self.pending = None;
        }
        if self
            .last
            .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
        {
            return;
        }
        let files: Vec<_> = paths.cloned().collect();
        if files.is_empty() {
            self.cache.clear();
            return;
        }
        let (tx, rx) = mpsc::channel();
        if self
            .last
            .is_some_and(|t| t.elapsed() > Duration::from_secs(6))
        {
            self.cache.clear();
        }
        self.last = Some(Instant::now());
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let owners = files
                .into_iter()
                .map(|path| {
                    let ids = log_owners(&path);
                    (path, ids)
                })
                .collect();
            // 退出或更换采集器后接收端可能已经释放。
            let _ = tx.send(owners);
        });
    }

    pub(super) fn get(&self, path: &Path) -> Option<&[u32]> {
        self.cache.get(path).map(Vec::as_slice)
    }
}

/// 返回当前持有文件句柄的进程。文件系统不支持查询或列表溢出时放弃关联。
pub(crate) fn log_owners(path: &Path) -> Vec<u32> {
    let Ok(file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let mut io = IO_STATUS_BLOCK::default();
    // FILE_PROCESS_IDS_USING_FILE_INFORMATION 是 ULONG 计数和按指针宽度对齐的 PID 数组。
    let mut data = [0usize; 65];
    let status = unsafe {
        NtQueryInformationFile(
            file.as_raw_handle(),
            &mut io,
            data.as_mut_ptr().cast(),
            size_of_val(&data) as u32,
            FileProcessIdsUsingFileInformation,
        )
    };
    if status != 0 || data[0] >= data.len() {
        return Vec::new();
    }
    data[1..]
        .iter()
        .take(data[0])
        .map(|pid| *pid as u32)
        .collect()
}
