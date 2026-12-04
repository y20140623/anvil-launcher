//! 反馈与诊断：把「我这儿出问题了」变成一份开发者能直接看懂的文件。
//! 玩家只要点一下「打包诊断文件」，把生成的 zip 附到 GitHub Issue 即可。

use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::state::App;

pub const REPO: &str = "https://github.com/y20140623/anvil-launcher";

/// 启动器版本（含 Beta 标记，界面与诊断都用它）
pub fn version_label() -> String {
    format!("{}-beta", env!("CARGO_PKG_VERSION"))
}

fn read_tail(path: &Path, limit: usize) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len() as usize;
    if len > limit {
        use std::io::Seek;
        let _ = f.seek(std::io::SeekFrom::Start((len - limit) as u64));
    }
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).to_string())
}

/// 收集脱敏后的配置：路径保留（排障要看），令牌/账号类字段一律抹掉
fn sanitized_config(cfg: &crate::config::Config) -> Value {
    let mut v = serde_json::to_value(cfg).unwrap_or(json!({}));
    if let Some(obj) = v.as_object_mut() {
        for key in ["ms_token", "access_token", "refresh_token", "token", "uuid", "ms_name"] {
            if obj.contains_key(key) {
                obj.insert(key.to_string(), json!("***"));
            }
        }
    }
    v
}

/// 纯文本诊断报告（复制到 Issue 里也能直接读）
pub fn report(app: &Arc<App>) -> String {
    let cfg = app.config.lock().unwrap().clone();
    let (mem_total, mem_avail) = crate::win::mem_info();
    let java = app.java_ver.lock().unwrap().clone().unwrap_or_else(|| "未检测到".into());
    let ids = crate::mc::scan_installed(&cfg);
    let logs = app.logs.lock().unwrap();
    let tail: Vec<String> = logs.iter().rev().take(40).rev().cloned().collect();

    let mut s = String::new();
    s.push_str("Anvil Launcher 诊断报告 / Diagnostics\n");
    s.push_str("========================================\n");
    s.push_str(&format!("版本 Version: {}\n", version_label()));
    s.push_str(&format!("系统 OS: {} ({})\n", crate::mc::os_name(), crate::mc::os_arch()));
    s.push_str(&format!("内存 Memory: 可用 {} MB / 共 {} MB\n", mem_avail, mem_total));
    s.push_str(&format!("Java: {}\n", java));
    s.push_str(&format!("Java 路径: {}\n", cfg.java_path));
    s.push_str(&format!("游戏目录: {}\n", cfg.game_dir));
    s.push_str(&format!("当前版本: {}\n", cfg.version));
    s.push_str(&format!("实例隔离: {}\n", cfg.isolate));
    s.push_str(&format!("下载镜像: {}\n", cfg.mirror));
    s.push_str(&format!("已安装版本 ({}): {}\n", ids.len(), ids.join(", ")));
    s.push_str("\n—— 配置（已脱敏）——\n");
    s.push_str(&serde_json::to_string_pretty(&sanitized_config(&cfg)).unwrap_or_default());
    s.push_str("\n\n—— 最近 40 条日志 ——\n");
    for l in tail {
        s.push_str(&l);
        s.push('\n');
    }
    s
}

fn newest_files(dir: &Path, ext: &str, n: usize) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|x| x.to_str()) == Some(ext))
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok());
    v.reverse();
    v.truncate(n);
    v
}

fn add_file(z: &mut zip::ZipWriter<File>, name: &str, text: &str) {
    let opt = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    if z.start_file(name, opt).is_ok() {
        let _ = z.write_all(text.as_bytes());
    }
}

/// 生成诊断 zip，返回文件路径
pub fn pack(app: &Arc<App>) -> Result<PathBuf, String> {
    let cfg = app.config.lock().unwrap().clone();
    let dir = crate::config::exe_dir().join("diagnostics");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let out = dir.join(format!("anvil-diagnostics-{}.zip", stamp));
    let file = File::create(&out).map_err(|e| e.to_string())?;
    let mut z = zip::ZipWriter::new(file);

    add_file(&mut z, "report.txt", &report(app));
    if let Some(log) = read_tail(&crate::config::log_path(), 400_000) {
        add_file(&mut z, "launcher.log", &log);
    }

    // 游戏崩溃报告与最新日志：崩溃类问题最关键的两份材料
    let run_dir = if cfg.isolate && !cfg.version.is_empty() {
        PathBuf::from(&cfg.game_dir).join("instances").join(&cfg.version)
    } else {
        PathBuf::from(&cfg.game_dir)
    };
    for (i, p) in newest_files(&run_dir.join("crash-reports"), "txt", 2).iter().enumerate() {
        if let Some(t) = read_tail(p, 200_000) {
            add_file(&mut z, &format!("crash-report-{}.txt", i + 1), &t);
        }
    }
    if let Some(t) = read_tail(&run_dir.join("logs").join("latest.log"), 200_000) {
        add_file(&mut z, "game-latest.log", &t);
    }

    let _ = z.finish();
    Ok(out)
}

/// WebView2 缓存自愈：进程若连续两次没能正常退出（闪退/被强杀，主窗口可能根本没画出来），
/// 第三次启动就把缓存目录改名重建。启动器不在 WebView 里存登录态，重建代价只是重新加载界面。
#[cfg(feature = "windows-webview")]
pub fn boot_guard() {
    let flag = crate::config::exe_dir().join("webview-dirty");
    let count = std::fs::read_to_string(&flag)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(0);
    if count >= 2 {
        let dir = crate::config::exe_dir().join("webview-data");
        if dir.exists() {
            let bak = crate::config::exe_dir().join(format!("webview-data.recovered-{}", count));
            let _ = std::fs::remove_dir_all(&bak);
            if std::fs::rename(&dir, &bak).is_ok() {
                crate::win::message_box(
                    "Anvil Launcher",
                    "检测到界面缓存异常，已自动重置。\n若仍无法打开，请在 设置 → 关于与反馈 里导出诊断文件并提交 Issue。",
                );
            }
        }
    }
    let _ = std::fs::write(&flag, (count + 1).to_string());
}

/// 正常退出：清掉异常计数，下次启动不做自愈
#[cfg(feature = "windows-webview")]
pub fn clean_exit() {
    let _ = std::fs::remove_file(crate::config::exe_dir().join("webview-dirty"));
}
