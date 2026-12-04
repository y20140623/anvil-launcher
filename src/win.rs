//! Windows 子进程辅助：隐藏控制台黑窗、弹出系统另存为对话框。
use std::path::PathBuf;

/// 给子进程加上 `CREATE_NO_WINDOW`，避免启动 Java / cmd 时弹出命令行黑窗。
#[cfg(windows)]
pub fn hide_window(cmd: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub fn hide_window(_cmd: &mut std::process::Command) {}

/// 兜底：把某个进程（含其子进程）的控制台窗口强制隐藏。
/// 用于个别环境下 `CREATE_NO_WINDOW` 没生效、游戏进程仍挂着黑窗的情况。
#[cfg(windows)]
pub fn hide_console_window_of(pid: u32) {
    use std::sync::atomic::{AtomicU32, Ordering};

    static TARGET: AtomicU32 = AtomicU32::new(0);
    const SW_HIDE: i32 = 0;

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(cb: Option<extern "system" fn(isize, isize) -> i32>, lparam: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: isize) -> i32;
        fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        fn GetClassNameW(hwnd: isize, buf: *mut u16, n: i32) -> i32;
    }

    extern "system" fn cb(hwnd: isize, _lparam: isize) -> i32 {
        let target = TARGET.load(Ordering::Relaxed);
        let mut owner: u32 = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut owner) };
        if owner == target && unsafe { IsWindowVisible(hwnd) } != 0 {
            let mut name = [0u16; 64];
            let n = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) };
            let class = String::from_utf16_lossy(&name[..n.max(0) as usize]);
            if class == "ConsoleWindowClass" || class == "CASCADIA_HOSTING_WINDOW_CLASS" {
                unsafe { ShowWindow(hwnd, SW_HIDE) };
            }
        }
        1
    }

    TARGET.store(pid, Ordering::Relaxed);
    unsafe { EnumWindows(Some(cb), 0) };
}

#[cfg(not(windows))]
pub fn hide_console_window_of(_pid: u32) {}

#[cfg(windows)]
mod imp {
    use std::path::PathBuf;

    /// 必须与 Win32 的 OPENFILENAMEW 逐字段一致，否则 GetOpenFileNameW 会读到
    /// 错位的指针而直接崩掉（曾经就因为这个字段顺序错乱导致选壁纸时闪退）。
    /// x64 下 sizeof = 152：lStructSize 后要留 4 字节对齐；lpstrFileTitle 后面
    /// 还有一个容易漏掉的 nMaxFileTitle（漏了会让后面全部字段错位 8 字节）；
    /// Flags 之后是 nFileOffset / nFileExtension 两个 WORD，再排 lpstrDefExt 等指针。
    #[repr(C)]
    struct OpenFileNameW {
        l_struct_size: u32,
        hwnd_owner: *mut core::ffi::c_void,
        h_instance: *mut core::ffi::c_void,
        lpstr_filter: *const u16,
        lpstr_custom_filter: *mut u16,
        n_max_cust_filter: u32,
        n_filter_index: u32,
        lpstr_file: *mut u16,
        n_max_file: u32,
        lpstr_file_title: *mut u16,
        n_max_file_title: u32,
        lpstr_initial_dir: *const u16,
        lpstr_title: *const u16,
        flags: u32,
        n_file_offset: u16,
        n_file_extension: u16,
        lpstr_def_ext: *const u16,
        l_cust_data: isize,
        lpfn_hook: *mut core::ffi::c_void,
        lp_template_name: *const u16,
        pv_reserved: *mut core::ffi::c_void,
        dw_reserved: u32,
        flags_ex: u32,
    }

    #[link(name = "comdlg32")]
    extern "system" {
        fn GetSaveFileNameW(lpofn: *mut OpenFileNameW) -> i32;
        fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
    }

    // 编译期把布局钉死：下面的数字取自 Windows SDK 的 OPENFILENAMEW（x64）。
    // 一旦有人再改动字段顺序/增删字段，这里会直接编译失败，而不是等运行到对话框才崩。
    const _: () = {
        assert!(core::mem::size_of::<OpenFileNameW>() == 152);
        assert!(core::mem::offset_of!(OpenFileNameW, lpstr_filter) == 24);
        assert!(core::mem::offset_of!(OpenFileNameW, lpstr_file) == 48);
        assert!(core::mem::offset_of!(OpenFileNameW, lpstr_initial_dir) == 80);
        assert!(core::mem::offset_of!(OpenFileNameW, lpstr_title) == 88);
        assert!(core::mem::offset_of!(OpenFileNameW, flags) == 96);
        assert!(core::mem::offset_of!(OpenFileNameW, lpstr_def_ext) == 104);
        assert!(core::mem::offset_of!(OpenFileNameW, l_cust_data) == 112);
        assert!(core::mem::offset_of!(OpenFileNameW, flags_ex) == 148);
    };

    /// 弹出系统“打开文件”对话框；用户取消返回 None。
    pub fn pick_file(filter: &str, title: &str) -> Option<PathBuf> {
        const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
        const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
        const OFN_NOCHANGEDIR: u32 = 0x0000_0008;

        let mut file: [u16; 260] = [0; 260];
        let filter_utf16: Vec<u16> = filter.encode_utf16().chain([0]).collect();
        let title_utf16: Vec<u16> = title.encode_utf16().chain([0]).collect();

        let mut ofn = OpenFileNameW {
            l_struct_size: core::mem::size_of::<OpenFileNameW>() as u32,
            hwnd_owner: core::ptr::null_mut(),
            h_instance: core::ptr::null_mut(),
            lpstr_filter: filter_utf16.as_ptr(),
            lpstr_custom_filter: core::ptr::null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 0,
            lpstr_file: file.as_mut_ptr(),
            n_max_file: file.len() as u32,
            lpstr_file_title: core::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: core::ptr::null(),
            lpstr_title: title_utf16.as_ptr(),
            flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: core::ptr::null(),
            l_cust_data: 0,
            lpfn_hook: core::ptr::null_mut(),
            lp_template_name: core::ptr::null(),
            pv_reserved: core::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };

        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        if ok == 0 {
            return None;
        }
        let mut len = 0;
        while len < file.len() && file[len] != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(&file[..len]);
        if s.is_empty() {
            None
        } else {
            Some(PathBuf::from(s))
        }
    }

    /// 弹出系统“另存为”对话框；用户取消返回 None。
    pub fn save_as(default_name: &str) -> Option<PathBuf> {
        const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
        const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
        const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;

        let mut file: [u16; 2048] = [0; 2048];
        let name: Vec<u16> = default_name.encode_utf16().chain([0]).collect();
        let n = name.len().min(file.len());
        file[..n].copy_from_slice(&name[..n]);

        let title: Vec<u16> = "保存为".encode_utf16().chain([0]).collect();

        let mut ofn = OpenFileNameW {
            l_struct_size: core::mem::size_of::<OpenFileNameW>() as u32,
            hwnd_owner: core::ptr::null_mut(),
            h_instance: core::ptr::null_mut(),
            lpstr_filter: core::ptr::null(),
            lpstr_custom_filter: core::ptr::null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 0,
            lpstr_file: file.as_mut_ptr(),
            n_max_file: file.len() as u32,
            lpstr_file_title: core::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: core::ptr::null(),
            lpstr_title: title.as_ptr(),
            flags: OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: core::ptr::null(),
            l_cust_data: 0,
            lpfn_hook: core::ptr::null_mut(),
            lp_template_name: core::ptr::null(),
            pv_reserved: core::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };

        let ok = unsafe { GetSaveFileNameW(&mut ofn) };
        if ok == 0 {
            return None;
        }
        let mut len = 0;
        while len < file.len() && file[len] != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(&file[..len]);
        if s.is_empty() {
            None
        } else {
            Some(PathBuf::from(s))
        }
    }
}

#[cfg(windows)]
mod msgbox {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(
            hwnd: *mut core::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            utype: u32,
        ) -> i32;
    }

    /// 关闭窗口前的确认框：用户点“是”返回 true
    pub fn confirm_close(title: &str, text: &str) -> bool {
        const MB_YESNO: u32 = 0x0000_0004;
        const MB_ICONWARNING: u32 = 0x0000_0030;
        const IDYES: i32 = 6;
        let t: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let c: Vec<u16> = title.encode_utf16().chain([0]).collect();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                t.as_ptr(),
                c.as_ptr(),
                MB_YESNO | MB_ICONWARNING,
            ) == IDYES
        }
    }

    /// 只有“确定”按钮的提示框
    pub fn message_box(title: &str, text: &str) {
        const MB_OK: u32 = 0;
        const MB_ICONERROR: u32 = 0x0000_0010;
        let t: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let c: Vec<u16> = title.encode_utf16().chain([0]).collect();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                t.as_ptr(),
                c.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

/// 系统提示框；非 Windows 打印到 stderr。
pub fn message_box(title: &str, text: &str) {
    #[cfg(windows)]
    {
        msgbox::message_box(title, text)
    }
    #[cfg(not(windows))]
    {
        eprintln!("[{}] {}", title, text);
    }
}

/// 关闭窗口前的确认；非 Windows 直接放行。
pub fn confirm_close(title: &str, text: &str) -> bool {
    #[cfg(windows)]
    {
        msgbox::confirm_close(title, text)
    }
    #[cfg(not(windows))]
    {
        let _ = (title, text);
        true
    }
}

/// 弹出系统“打开文件”对话框；非 Windows 或用户取消返回 None。
pub fn pick_file_dialog(filter: &str, title: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        imp::pick_file(filter, title)
    }
    #[cfg(not(windows))]
    {
        let _ = (filter, title);
        None
    }
}

/// 弹出系统“另存为”对话框；非 Windows 或用户取消返回 None。
pub fn save_as_dialog(default_name: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        imp::save_as(default_name)
    }
    #[cfg(not(windows))]
    {
        let _ = default_name;
        None
    }
}

/// 物理总内存（MB）；非 Windows 返回 0。
pub fn total_ram_mb() -> u64 {
    mem_info().0
}

/// 返回 (总可用物理内存 MB, 当前可用物理内存 MB)。
#[cfg(windows)]
pub fn mem_info() -> (u64, u64) {
    #[repr(C)]
    #[allow(non_snake_case)]
    struct MemoryStatusEx {
        dwLength: u32,
        dwMemoryLoad: u32,
        ullTotalPhys: u64,
        ullAvailPhys: u64,
        ullTotalPageFile: u64,
        ullAvailPageFile: u64,
        ullTotalVirtual: u64,
        ullAvailVirtual: u64,
        ullAvailExtendedVirtual: u64,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(buf: *mut MemoryStatusEx) -> i32;
    }
    let mut st = MemoryStatusEx {
        dwLength: std::mem::size_of::<MemoryStatusEx>() as u32,
        dwMemoryLoad: 0,
        ullTotalPhys: 0,
        ullAvailPhys: 0,
        ullTotalPageFile: 0,
        ullAvailPageFile: 0,
        ullTotalVirtual: 0,
        ullAvailVirtual: 0,
        ullAvailExtendedVirtual: 0,
    };
    if unsafe { GlobalMemoryStatusEx(&mut st) } != 0 {
        (st.ullTotalPhys / 1048576, st.ullAvailPhys / 1048576)
    } else {
        (0, 0)
    }
}

#[cfg(not(windows))]
pub fn mem_info() -> (u64, u64) {
    // Linux：/proc/meminfo 的 MemTotal / MemAvailable（kB）
    #[cfg(target_os = "linux")]
    {
        if let Ok(s) = std::fs::read_to_string("/proc/meminfo") {
            let mut total = 0u64;
            let mut avail = 0u64;
            for line in s.lines() {
                let kb = |l: &str| -> u64 {
                    l.split_whitespace()
                        .nth(1)
                        .and_then(|v| v.parse::<u64>().ok())
                        .unwrap_or(0)
                };
                if line.starts_with("MemTotal:") {
                    total = kb(line) / 1024;
                } else if line.starts_with("MemAvailable:") {
                    avail = kb(line) / 1024;
                }
            }
            if total > 0 {
                return (total, avail);
            }
        }
    }
    // macOS：sysctl hw.memsize 拿总量，可用量没有便宜的接口，按总量报
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
        {
            if let Ok(bytes) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
                let total = bytes / 1048576;
                return (total, total);
            }
        }
    }
    (0, 0)
}

/// 内存优化：把其他闲置进程的工作集（物理内存页）刷到虚拟内存/页面文件，
/// 从而腾出物理内存给游戏。返回 (处理的进程数, 腾出的物理内存 MB)。
#[cfg(windows)]
pub fn optimize_memory() -> (u32, u64) {
    #[link(name = "psapi")]
    extern "system" {
        fn EnumProcesses(ids: *mut u32, cb: u32, needed: *mut u32) -> i32;
        fn EmptyWorkingSet(h: *mut std::ffi::c_void) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut std::ffi::c_void;
        fn CloseHandle(h: *mut std::ffi::c_void) -> i32;
        fn GetCurrentProcessId() -> u32;
        fn SetProcessWorkingSetSize(h: *mut std::ffi::c_void, min: usize, max: usize) -> i32;
    }
    const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
    const PROCESS_SET_QUOTA: u32 = 0x0100;

    let before = mem_info().1;
    let me = unsafe { GetCurrentProcessId() };

    let mut count = 0u32;
    for _ in 0..2 {
        let mut ids = [0u32; 4096];
        let mut needed: u32 = 0;
        let ok = unsafe {
            EnumProcesses(
                ids.as_mut_ptr(),
                (ids.len() * std::mem::size_of::<u32>()) as u32,
                &mut needed,
            )
        };
        if ok == 0 {
            break;
        }
        let n = (needed as usize / std::mem::size_of::<u32>()).min(ids.len());
        for &pid in &ids[..n] {
            // 跳过 Idle(0)、System(4) 和自己；打不开的（权限不足）直接略过
            if pid == 0 || pid == 4 || pid == me {
                continue;
            }
            let h = unsafe {
                OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, 0, pid)
            };
            if h.is_null() {
                continue;
            }
            // 两个接口都试一遍：EmptyWorkingSet 直接清工作集，
            // SetProcessWorkingSetSize(-1,-1) 走系统裁剪逻辑，覆盖面更广
            let a = unsafe { EmptyWorkingSet(h) };
            let b = unsafe { SetProcessWorkingSetSize(h, usize::MAX, usize::MAX) };
            unsafe { CloseHandle(h) };
            if a != 0 || b != 0 {
                count += 1;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
        if mem_info().1 > before + 64 {
            break;
        }
    }

    let after = mem_info().1;
    (count, after.saturating_sub(before))
}

#[cfg(not(windows))]
pub fn optimize_memory() -> (u32, u64) {
    (0, 0)
}

/// 设置游戏进程优先级。
#[cfg(windows)]
pub fn apply_priority(handle: std::os::windows::io::RawHandle, prio: &str) {
    #[link(name = "kernel32")]
    extern "system" {
        fn SetPriorityClass(handle: std::os::windows::io::RawHandle, class: u32) -> i32;
    }
    const IDLE: u32 = 0x0000_0040;
    const BELOW: u32 = 0x0000_4000;
    const NORMAL: u32 = 0x0000_0020;
    const ABOVE: u32 = 0x0000_8000;
    const HIGH: u32 = 0x0000_0080;
    let class = match prio {
        "idle" => IDLE,
        "below_normal" => BELOW,
        "above_normal" => ABOVE,
        "high" => HIGH,
        _ => NORMAL,
    };
    unsafe { SetPriorityClass(handle, class) };
}

#[cfg(not(windows))]
pub fn apply_priority(_prio: &str) {}


/// WebView2 运行时是否可用。用于旧系统（Win7/8）自动降级到浏览器模式。
/// 先看安装目录，再查 EdgeUpdate 的注册表项（HKLM/HKCU 两处都要看）。
#[cfg(windows)]
pub fn webview2_available() -> bool {
    use std::path::PathBuf;
    // 1) 目录检测：EdgeWebView\Application 下有没有版本子目录
    for key in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
        if let Ok(base) = std::env::var(key) {
            let dir = PathBuf::from(base).join("Microsoft").join("EdgeWebView").join("Application");
            if dir.is_dir() {
                if let Ok(rd) = std::fs::read_dir(&dir) {
                    let has_ver = rd.flatten().any(|e| {
                        e.file_name()
                            .to_string_lossy()
                            .trim_start_matches('v')
                            .chars()
                            .next()
                            .map(|c| c.is_ascii_digit())
                            .unwrap_or(false)
                    });
                    if has_ver {
                        return true;
                    }
                }
            }
        }
    }
    // 2) 注册表检测：EdgeUpdate 客户端项里的 pv 值
    const GUID: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    let keys = [
        format!("HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{}", GUID),
        format!("HKCU\\Software\\Microsoft\\EdgeUpdate\\Clients\\{}", GUID),
    ];
    for k in keys {
        let mut c = std::process::Command::new("reg");
        c.args(["query", &k, "/v", "pv"]);
        hide_window(&mut c);
        if let Ok(out) = c.output() {
            let text = String::from_utf8_lossy(&out.stdout).to_string();
            if out.status.success() && text.contains("pv") {
                // pv 为 0.0.0.0 表示“已注册但没实际安装”
                if !text.contains("0.0.0.0") {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(not(windows))]
pub fn webview2_available() -> bool {
    false
}
