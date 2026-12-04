use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Config {
    /// .minecraft 目录
    pub game_dir: String,
    /// 当前选中的版本 id
    pub version: String,
    /// 离线玩家名
    pub player: String,
    pub memory_mb: u32,
    /// 内存分配模式：auto（自动）/ custom（按预留量自定义）
    #[serde(default = "default_mem_mode")]
    pub mem_mode: String,
    /// 自定义模式下，留给其他程序 / 系统的内存（MB）
    #[serde(default = "default_reserved")]
    pub mem_reserved_mb: u32,
    /// 游戏进程优先级：normal / above_normal / high / below_normal / idle
    #[serde(default = "default_priority")]
    pub process_priority: String,
    /// 启动游戏前是否做一次内存优化（把闲置程序挂起到虚拟内存）
    #[serde(default = "default_mem_opt")]
    pub mem_opt: bool,
    pub java_path: String,
    pub jvm_args: String,
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    /// 使用 BMCLAPI 国内镜像
    pub mirror: bool,
    /// 安装时是否下载音效/材质资源
    pub download_assets: bool,
    /// 启动后是否关闭游戏进程外的窗口（保留控制台日志）
    pub keep_log: bool,
    pub port: u16,
    /// 可选：微软 Entra 客户端 ID（留空则正版登录不可用，仅离线）
    pub ms_client_id: String,
    /// 当前壁纸：内置 id（w1/w2/w3…）或 "custom"
    #[serde(default = "default_wall")]
    pub wall: String,
    /// 自定义壁纸文件名（位于 wall_dir() 内），wall == "custom" 时生效
    #[serde(default)]
    pub wall_custom: String,
    /// 界面语言：zh / en。首次运行留空，由界面弹窗选择后写入
    #[serde(default)]
    pub lang: String,
    /// 实例隔离：每个版本用独立的存档 / 模组 / 配置目录
    #[serde(default)]
    pub isolate: bool,
    /// 官方源实测延迟（ms，0 表示不通/未测）
    #[serde(default)]
    pub mirror_ms_official: u64,
    /// 国内镜像实测延迟（ms）
    #[serde(default)]
    pub mirror_ms_local: u64,
    /// 上次测速时间（UNIX 秒）
    #[serde(default)]
    pub mirror_probe_at: u64,
    /// 自动更新用的 GitHub 仓库（形如 owner/repo）。留空则不检查更新。
    #[serde(default)]
    pub update_repo: String,
    /// 上次检查更新的时间（UNIX 秒）
    #[serde(default)]
    pub update_check_at: u64,
    /// 下载源选择：auto 自动测速 / official 只用官方源 / mirror 只用国内镜像
    #[serde(default = "default_mirror_mode")]
    pub mirror_mode: String,
    /// 启动后自动检查更新（默认开，新手不用自己找按钮）
    #[serde(default = "default_update_auto")]
    pub update_auto: bool,
}

fn default_mirror_mode() -> String {
    "auto".to_string()
}

fn default_update_auto() -> bool {
    true
}

fn default_wall() -> String {
    "w1".to_string()
}

fn default_mem_mode() -> String {
    "auto".to_string()
}

fn default_reserved() -> u32 {
    2048
}

fn default_priority() -> String {
    "normal".to_string()
}

fn default_mem_opt() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Config {
            game_dir: default_game_dir(),
            version: String::new(),
            player: "Steve".to_string(),
            memory_mb: 2048,
            java_path: detect_java().unwrap_or_default(),
            jvm_args: "-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions -XX:G1NewSizePercent=20 -XX:G1MaxNewSizePercent=40".to_string(),
            width: 854,
            height: 480,
            fullscreen: false,
            mirror: true,
            download_assets: true,
            keep_log: true,
            port: 7410,
            ms_client_id: String::new(),
            wall: default_wall(),
            wall_custom: String::new(),
            lang: String::new(),
            mem_mode: default_mem_mode(),
            mem_reserved_mb: default_reserved(),
            process_priority: default_priority(),
            mem_opt: default_mem_opt(),
            isolate: false,
            mirror_ms_official: 0,
            mirror_ms_local: 0,
            mirror_probe_at: 0,
            update_repo: String::new(),
            update_check_at: 0,
            mirror_mode: default_mirror_mode(),
            update_auto: default_update_auto(),
        }
    }
}

impl Config {
    /// 下载源：mirror 只用镜像 / official 只用官方 / 其余按 mirror 布尔（auto 的测速结果）
    pub fn mirror_mode(&self) -> &str {
        match self.mirror_mode.as_str() {
            "mirror" => "mirror",
            "official" => "official",
            _ => {
                if self.mirror { "mirror" } else { "official" }
            }
        }
    }
}

pub fn default_game_dir() -> String {
    if cfg!(windows) {
        let appdata = std::env::var("APPDATA").unwrap_or_else(|_| "C:\\".into());
        format!("{}\\.minecraft", appdata)
    } else if cfg!(target_os = "macos") {
        let home = std::env::var("HOME").unwrap_or_default();
        format!("{}/Library/Application Support/minecraft", home)
    } else {
        let home = std::env::var("HOME").unwrap_or_default();
        format!("{}/.minecraft", home)
    }
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// exe 同目录是否可写（便携优先，写不进去才退到用户目录）
fn exe_dir_writable() -> bool {
    let probe = exe_dir().join(".write-test");
    match std::fs::write(&probe, b"1") {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// 启动器自己的数据目录（配置、上落的 Java 运行时、安装器缓存都放这里）
pub fn data_dir() -> PathBuf {
    config_path()
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(exe_dir)
}

fn config_path() -> PathBuf {
    let p = exe_dir().join("launcher.json");
    if p.exists() {
        return p;
    }
    // 便携目录可写就直接放这里
    if exe_dir_writable() {
        return p;
    }
    // 不可写时的后备位置
    if cfg!(windows) {
        let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
        let dir = PathBuf::from(appdata).join("mc-rust-launcher");
        let _ = std::fs::create_dir_all(&dir);
        dir.join("launcher.json")
    } else {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        let dir = PathBuf::from(home).join(".mc-rust-launcher");
        let _ = std::fs::create_dir_all(&dir);
        dir.join("launcher.json")
    }
}

pub fn load() -> Config {
    let p = config_path();
    let mut cfg = match std::fs::read_to_string(&p) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
        Err(_) => Config::default(),
    };
    // 没配置过 java 时，用真实游戏目录再找一次（官方启动器的 runtime 就在里面）
    if cfg.java_path.trim().is_empty() || !PathBuf::from(&cfg.java_path).exists() {
        if let Some(best) = best_java(&cfg.game_dir) {
            cfg.java_path = best;
        }
    }
    // 修正历史上写错的 JVM 开关（旧默认值是 UnlockExperimentalVMOptions，JVM 会当未知参数丢掉）
    let fixed = cfg.jvm_args.replace("UnlockExperimental", "UnlockExperimental");
    if fixed != cfg.jvm_args {
        cfg.jvm_args = fixed;
        save(&cfg);
    }
    cfg
}

/// 按“版本号最高优先”挑一个能用的 java
fn best_java(game_dir: &str) -> Option<String> {
    let list = java_candidates(game_dir);
    let mut best: Option<(u32, String)> = None;
    for p in &list {
        let m = java_major(p);
        if m == 0 {
            continue;
        }
        if best.as_ref().map(|(bm, _)| m > *bm).unwrap_or(true) {
            best = Some((m, p.clone()));
        }
    }
    best.map(|(_, p)| p).or_else(|| list.into_iter().next())
}

pub fn save(cfg: &Config) {
    if let Ok(s) = serde_json::to_string_pretty(cfg) {
        let _ = std::fs::write(config_path(), s);
    }
}

/// JAVA 可执行文件名
fn java_exe() -> &'static str {
    if cfg!(windows) { "java.exe" } else { "java" }
}

fn push_if_java(list: &mut Vec<String>, p: PathBuf) {
    if p.exists() {
        let s = p.to_string_lossy().to_string();
        if !list.contains(&s) {
            list.push(s);
        }
    }
}

/// 扫描某个目录下的一层子目录里的 bin/java
fn scan_children(list: &mut Vec<String>, root: &std::path::Path) {
    if let Ok(rd) = std::fs::read_dir(root) {
        for e in rd.flatten() {
            push_if_java(list, e.path().join("bin").join(java_exe()));
        }
    }
}

/// 把某个 runtime 根目录下所有 java 都收进来（官方启动器 / HMCL / PCL 都这么放）
fn scan_runtime_root(list: &mut Vec<String>, root: &std::path::Path) {
    if !root.is_dir() {
        return;
    }
    // runtime/<名字>/bin/java
    scan_children(list, root);
    // runtime/<家族>/<名字>/bin/java（多层布局也兜一下）
    if let Ok(rd) = std::fs::read_dir(root) {
        for e in rd.flatten() {
            if e.path().is_dir() {
                scan_children(list, &e.path());
            }
        }
    }
}

/// 收集所有能用的 java 路径（PATH、常见 JDK 目录、游戏目录里的 runtime）
pub fn java_candidates(game_dir: &str) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();

    if let Ok(path) = std::env::var("PATH") {
        let sep = if cfg!(windows) { ';' } else { ':' };
        for dir in path.split(sep) {
            if dir.trim().is_empty() {
                continue;
            }
            push_if_java(&mut list, PathBuf::from(dir).join(java_exe()));
        }
    }

    if cfg!(windows) {
        for root in [
            "C:\\Program Files\\Java",
            "C:\\Program Files\\Eclipse Adoptium",
            "C:\\Program Files\\BellSoft",
            "C:\\Program Files\\Zulu",
            "C:\\Program Files\\Microsoft",
            "C:\\Program Files (x86)\\Java",
        ] {
            scan_children(&mut list, std::path::Path::new(root));
        }
    } else {
        for root in ["/usr/lib/jvm", "/opt/java", "/usr/java"] {
            scan_children(&mut list, std::path::Path::new(root));
        }
    }

    // 官方启动器把 JRE 塞在游戏目录的 runtime 里——这是最容易漏、但用户机器上最常有的
    if !game_dir.is_empty() {
        scan_runtime_root(&mut list, &PathBuf::from(game_dir).join("runtime"));
    }
    if cfg!(windows) {
        let appdata = std::env::var("APPDATA").unwrap_or_default();
        if !appdata.is_empty() {
            scan_runtime_root(
                &mut list,
                &PathBuf::from(&appdata).join(".minecraft").join("runtime"),
            );
        }
        // 商店版官方启动器的包目录
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        if !local.is_empty() {
            let pkg = PathBuf::from(&local)
                .join("Packages")
                .join("Microsoft.4297127D64EC6_8wekyb3d8bbwe")
                .join("LocalCache")
                .join("Local")
                .join("runtime");
            scan_runtime_root(&mut list, &pkg);
        }
    }

    list
}

/// 解析 `java -version` 输出里的主版本号（1.8.0_x 算 8）
pub fn java_major(java: &str) -> u32 {
    if java.is_empty() {
        return 0;
    }
    let mut probe = std::process::Command::new(java);
    probe.arg("-version");
    crate::win::hide_window(&mut probe);
    let Ok(out) = probe.output() else {
        return 0;
    };
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    for tok in text.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
        let t = tok.trim_matches('.');
        if t.is_empty() {
            continue;
        }
        let first = t.split('.').next().unwrap_or("");
        if let Ok(v) = first.parse::<u32>() {
            if v == 1 {
                // 1.8.0_xxx 这种老写法
                if let Some(second) = t.split('.').nth(1) {
                    if let Ok(sv) = second.parse::<u32>() {
                        return sv;
                    }
                }
            }
            if v >= 8 {
                return v;
            }
        }
    }
    0
}

/// 在常见位置寻找 java：优先版本号最高的那个（新版游戏需要 Java 21/25）
pub fn detect_java() -> Option<String> {
    best_java(&default_game_dir())
}

/// 读取 java -version 的首行，用于界面显示
pub fn java_version(java: &str) -> Option<String> {
    if java.is_empty() {
        return None;
    }
    let mut probe = std::process::Command::new(java);
    probe.arg("-version");
    crate::win::hide_window(&mut probe);
    let out = probe.output().ok()?;
    let mut s = String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("").to_string();
    if s.is_empty() {
        s = String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or("").to_string();
    }
    if s.is_empty() {
        None
    } else {
        Some(s.trim().to_string())
    }
}

// ---------- 壁纸 ----------

/// 自定义壁纸存放目录：优先放在启动器所在目录下，不可写时退回用户目录。
pub fn wall_dir() -> PathBuf {
    let p = exe_dir().join("wallpapers");
    if exe_dir_writable() || p.exists() {
        let _ = std::fs::create_dir_all(&p);
        return p;
    }
    if cfg!(windows) {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
        let dir = PathBuf::from(local).join("McRustLauncher").join("wallpapers");
        let _ = std::fs::create_dir_all(&dir);
        dir
    } else {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        let dir = PathBuf::from(home).join(".mc-rust-launcher").join("wallpapers");
        let _ = std::fs::create_dir_all(&dir);
        dir
    }
}

// ---------- 账号存档 ----------

fn accounts_path() -> PathBuf {
    let p = exe_dir().join("accounts.json");
    if p.exists() || exe_dir_writable() {
        return p;
    }
    if cfg!(windows) {
        let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
        let dir = PathBuf::from(appdata).join("mc-rust-launcher");
        let _ = std::fs::create_dir_all(&dir);
        dir.join("accounts.json")
    } else {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        let dir = PathBuf::from(home).join(".mc-rust-launcher");
        let _ = std::fs::create_dir_all(&dir);
        dir.join("accounts.json")
    }
}

pub fn load_accounts() -> Vec<crate::msauth::SavedAccount> {
    let p = accounts_path();
    match std::fs::read_to_string(p) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

pub fn save_accounts(accounts: &[crate::msauth::SavedAccount]) {
    let p = accounts_path();
    if let Ok(s) = serde_json::to_string_pretty(accounts) {
        let _ = std::fs::write(&p, s);
        // 账号文件里有登录令牌，尽量收窄权限：Unix 交给 chmod，Windows 收掉继承权限只留当前用户
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new("icacls")
                .arg(&p)
                .args(["/inheritance:r", "/grant:r", &format!("{}:F", std::env::var("USERNAME").unwrap_or_default())])
                .creation_flags(0x08000000)
                .output();
        }
    }
}

/// 运行日志落盘位置（与账号存档同目录），便于登录失败后核对
pub fn log_path() -> PathBuf {
    let p = exe_dir().join("launcher.log");
    if p.exists() || exe_dir_writable() {
        return p;
    }
    if cfg!(windows) {
        let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
        let dir = PathBuf::from(appdata).join("mc-rust-launcher");
        let _ = std::fs::create_dir_all(&dir);
        dir.join("launcher.log")
    } else {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        let dir = PathBuf::from(home).join(".mc-rust-launcher");
        let _ = std::fs::create_dir_all(&dir);
        dir.join("launcher.log")
    }
}
