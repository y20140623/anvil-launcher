//! Windows 输入法辅助：游戏窗口起来后把 IME 关掉，避免中文输入法吞掉 WASD 等移动按键。
//! 进聊天框后需要中文时，玩家可在游戏里按 Shift / Ctrl+Space 切回中文。

#[cfg(windows)]
mod imp {
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            proc: Option<extern "system" fn(isize, isize) -> i32>,
            lparam: isize,
        ) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: isize) -> i32;
    }

    #[link(name = "imm32")]
    extern "system" {
        fn ImmGetContext(hwnd: isize) -> isize;
        fn ImmSetOpenStatus(himc: isize, fopen: i32) -> i32;
        fn ImmReleaseContext(hwnd: isize, himc: isize) -> i32;
    }

    struct EnumState {
        pid: u32,
        found: isize,
    }

    extern "system" fn enum_cb(hwnd: isize, lparam: isize) -> i32 {
        let st = unsafe { &mut *(lparam as *mut EnumState) };
        let mut wpid: u32 = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut wpid) };
        if wpid == st.pid && unsafe { IsWindowVisible(hwnd) } != 0 {
            st.found = hwnd;
            return 0; // 停止枚举
        }
        1
    }

    /// 找到指定进程的可见主窗口，并关闭其上的输入法（IME）。
    pub fn close_ime(pid: u32) {
        let mut st = EnumState { pid, found: 0 };
        unsafe { EnumWindows(Some(enum_cb), &mut st as *mut _ as isize) };
        if st.found == 0 {
            return;
        }
        let himc = unsafe { ImmGetContext(st.found) };
        if himc != 0 {
            unsafe {
                ImmSetOpenStatus(himc, 0);
                ImmReleaseContext(st.found, himc);
            }
        }
    }
}

/// 关闭指定进程游戏窗口上的输入法；非 Windows 平台为空操作。
pub fn close_ime(pid: u32) {
    #[cfg(windows)]
    imp::close_ime(pid);
    #[cfg(not(windows))]
    let _ = pid;
}
