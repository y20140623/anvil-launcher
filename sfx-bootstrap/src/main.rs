//! 单文件自解压引导器：本身不依赖 WebView2Loader.dll。
//! 运行时把内嵌的启动器主程序和 loader 释放到 %LOCALAPPDATA%\AnvilLauncher，
//! 再拉起主程序；对外只需要分发这一个 exe。

#![windows_subsystem = "windows"]

use std::path::PathBuf;
use std::process::Command;

const LAUNCHER: &[u8] = include_bytes!("../res/launcher.exe");
const LOADER: &[u8] = include_bytes!("../res/WebView2Loader.dll");

fn main() {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let dir = base.join("AnvilLauncher");
    let _ = std::fs::create_dir_all(&dir);

    let exe = dir.join("AnvilLauncher.exe");
    let dll = dir.join("WebView2Loader.dll");

    write_if_changed(&exe, LAUNCHER);
    write_if_changed(&dll, LOADER);

    // 拉起主程序后引导器退出；主程序独立运行。
    let mut cmd = Command::new(exe);
    // 把“用户双击的这个外壳路径”告诉主程序，更新时要覆盖的是它
    if let Ok(p) = std::env::current_exe() {
        cmd.env("ANVIL_SFX_EXE", p);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let _ = cmd.spawn();
}

/// 内容完全一致才跳过写入，否则一律覆盖。
/// 早期版本只比对文件大小：WebView2Loader.dll 每次大小都一样，
/// 导致换了新 DLL 也永远不更新，用户升级后仍配着旧文件跑。
fn write_if_changed(path: &PathBuf, bytes: &[u8]) {
    if let Ok(old) = std::fs::read(path) {
        if old == bytes {
            return;
        }
    }
    let _ = std::fs::write(path, bytes);
}
