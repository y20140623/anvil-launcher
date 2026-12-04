//! Minecraft 核心逻辑：版本清单、依赖下载、资源补全、参数拼装、启动。

use serde::Deserialize;
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::config::Config;
use crate::state::App;

pub const OFFICIAL_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const MIRROR_BASE: &str = "https://bmclapi2.bangbang93.com";
pub const ASSET_BASE: &str = "https://resources.download.minecraft.net";

fn agent() -> ureq::Agent {
    // 全进程共享一个 Agent，复用连接池，避免每个文件都做 TLS 握手
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT
        .get_or_init(|| {
            ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(12))
                .timeout_read(Duration::from_secs(60))
                .user_agent("AnvilLauncher/0.1")
                .max_idle_connections_per_host(24)
                .build()
        })
        .clone()
}

pub fn sha1_of_file(path: &Path) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let mut hasher = Sha1::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(format!("{:x}", hasher.finalize()))
}

pub fn fetch_json(urls: &[String]) -> Result<Value, String> {
    let a = agent();
    let mut last = String::new();
    for u in urls {
        match a.get(u).call() {
            Ok(resp) => match resp.into_json::<Value>() {
                Ok(v) => return Ok(v),
                Err(e) => last = crate::i18n::tf(format!("{} 解析失败: {}", u, e), format!("{} failed to parse: {}", u, e)),
            },
            Err(e) => last = crate::i18n::tf(format!("{} 请求失败: {}", u, e), format!("{} request failed: {}", u, e)),
        }
    }
    Err(last)
}

pub fn fetch_text(urls: &[String]) -> Result<Vec<u8>, String> {
    let a = agent();
    let mut last = String::new();
    for u in urls {
        match a.get(u).call() {
            Ok(resp) => {
                let mut buf = Vec::new();
                if resp.into_reader().read_to_end(&mut buf).is_ok() {
                    return Ok(buf);
                }
                last = crate::i18n::tf(format!("{} 读取失败", u), format!("{} read failed", u));
            }
            Err(e) => last = crate::i18n::tf(format!("{} 请求失败: {}", u, e), format!("{} request failed: {}", u, e)),
        }
    }
    Err(last)
}

struct Job {
    urls: Vec<String>,
    dest: PathBuf,
    sha1: Option<String>,
    size: Option<u64>,
}

/// 下载单个文件，已存在且校验通过则跳过
fn download_job(app: &Arc<App>, job: &Job) -> Result<u64, String> {
    if job.dest.exists() {
        let ok = match &job.sha1 {
            Some(h) => sha1_of_file(&job.dest).as_deref() == Some(h.as_str()),
            None => fs::metadata(&job.dest).map(|m| m.len() > 0).unwrap_or(false),
        };
        if ok {
            app.inc(1);
            return Ok(0);
        }
        let _ = fs::remove_file(&job.dest);
    }
    if let Some(parent) = job.dest.parent() {
        fs::create_dir_all(parent).map_err(|e| crate::i18n::tf(format!("创建目录失败: {}", e), format!("Failed to create directory: {}", e)))?;
    }
    let a = agent();
    let mut last = String::new();
    for url in &job.urls {
        let resp = match a.get(url).call() {
            Ok(r) => r,
            Err(e) => {
                last = format!("{} : {}", url, e);
                continue;
            }
        };
        let tmp = job.dest.with_extension("part");
        let mut reader = resp.into_reader();
        let mut file = match File::create(&tmp) {
            Ok(f) => f,
            Err(e) => {
                last = crate::i18n::tf(format!("写入失败: {}", e), format!("Write failed: {}", e));
                continue;
            }
        };
        let mut buf = [0u8; 128 * 1024];
        let mut written: u64 = 0;
        let mut io_err = None;
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(e) = file.write_all(&buf[..n]) {
                        io_err = Some(e.to_string());
                        break;
                    }
                    written += n as u64;
                    app.add_bytes(n as u64);
                }
                Err(e) => {
                    io_err = Some(e.to_string());
                    break;
                }
            }
        }
        drop(file);
        if let Some(e) = io_err {
            last = crate::i18n::tf(format!("{} 传输中断: {}", url, e), format!("{} transfer interrupted: {}", url, e));
            let _ = fs::remove_file(&tmp);
            continue;
        }
        if let Some(expected) = job.size {
            if written != expected {
                last = crate::i18n::tf(format!("{} 大小不符 ({} != {})", url, written, expected), format!("{} size mismatch ({} != {})", url, written, expected));
                let _ = fs::remove_file(&tmp);
                continue;
            }
        }
        if let Some(h) = &job.sha1 {
            if sha1_of_file(&tmp).as_deref() != Some(h.as_str()) {
                last = crate::i18n::tf(format!("{} SHA1 校验失败", url), format!("{} SHA1 check failed", url));
                let _ = fs::remove_file(&tmp);
                continue;
            }
        }
        fs::rename(&tmp, &job.dest).map_err(|e| crate::i18n::tf(format!("重命名失败: {}", e), format!("Rename failed: {}", e)))?;
        app.inc(1);
        return Ok(written);
    }
    app.inc(1);
    Err(last)
}

fn run_jobs(app: &Arc<App>, jobs: Vec<Job>, threads: usize, label: &str) -> Result<(), String> {
    if jobs.is_empty() {
        return Ok(());
    }
    app.add_total(jobs.len() as u64);
    let jobs = Arc::new(jobs);
    let index = Arc::new(AtomicUsize::new(0));
    let errors: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let mut handles = Vec::new();
    for _ in 0..threads.min(jobs.len()) {
        let jobs = jobs.clone();
        let index = index.clone();
        let app = app.clone();
        let errors = errors.clone();
        handles.push(thread::spawn(move || loop {
            let i = index.fetch_add(1, Ordering::SeqCst);
            if i >= jobs.len() {
                break;
            }
            if let Err(e) = download_job(&app, &jobs[i]) {
                let mut errs = errors.lock().unwrap();
                if errs.len() < 6 {
                    errs.push(format!("{} ({})", e, jobs[i].dest.display()));
                }
            }
        }));
    }
    for h in handles {
        let _ = h.join();
    }
    let errs = errors.lock().unwrap().clone();
    if errs.is_empty() {
        Ok(())
    } else {
        Err(crate::i18n::tf(format!("{} 有 {} 个文件下载失败：{}", label, errs.len(), errs.join(" | ")), format!("{}: {} file(s) failed to download: {}", label, errs.len(), errs.join(" | "))))
    }
}

// ---------- 版本 JSON 数据结构 ----------

#[derive(Deserialize, Debug, Clone, Default)]
pub struct Rule {
    pub action: String,
    pub os: Option<OsRule>,
    pub features: Option<HashMap<String, bool>>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct OsRule {
    pub name: Option<String>,
    pub arch: Option<String>,
    pub version: Option<String>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct Artifact {
    pub path: Option<String>,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub url: String,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct LibDownloads {
    pub artifact: Option<Artifact>,
    pub classifiers: Option<HashMap<String, Artifact>>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct Library {
    pub name: String,
    pub downloads: Option<LibDownloads>,
    pub natives: Option<HashMap<String, String>>,
    pub rules: Option<Vec<Rule>>,
    pub url: Option<String>,
    pub extract: Option<Value>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct AssetIndex {
    pub id: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub url: String,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct Downloads {
    pub client: Option<Artifact>,
    pub server: Option<Artifact>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct ArgValue {
    pub rules: Option<Vec<Rule>>,
    pub value: Option<Value>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct Arguments {
    #[serde(default)]
    pub game: Vec<Value>,
    #[serde(default)]
    pub jvm: Vec<Value>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct JavaVersion {
    #[serde(rename = "majorVersion")]
    pub major_version: Option<u32>,
    #[serde(rename = "component")]
    pub component: Option<String>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct VersionJson {
    pub id: String,
    #[serde(rename = "type")]
    pub vtype: Option<String>,
    #[serde(rename = "mainClass")]
    pub main_class: Option<String>,
    #[serde(rename = "assets")]
    pub assets: Option<String>,
    #[serde(rename = "assetIndex")]
    pub asset_index: Option<AssetIndex>,
    pub downloads: Option<Downloads>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    pub arguments: Option<Arguments>,
    #[serde(rename = "minecraftArguments")]
    pub minecraft_arguments: Option<String>,
    #[serde(rename = "javaVersion")]
    pub java_version: Option<JavaVersion>,
    pub logging: Option<Value>,
}

// ---------- 环境判定 ----------

/// 计算给 MC 的堆上限（MB）。
/// - custom：总内存减去留给他人的部分；
/// - auto：按「启动前还剩下多少空闲内存」动态算，取可用内存的 7 成再留 1G 给 JVM 自身/系统，
///   同时不超过总内存的 60%，这样既不会把机器挤到卡死，也不会给游戏分太少。
pub fn calc_heap(cfg: &crate::config::Config, total_mb: u64, avail_mb: u64) -> u32 {
    let total = total_mb.max(1) as i64;
    let avail = avail_mb.max(1) as i64;
    let h: i64 = match cfg.mem_mode.as_str() {
        "custom" => total - cfg.mem_reserved_mb as i64,
        _ => {
            let by_avail = (avail * 7 / 10) - 1024;
            let cap_total = total * 6 / 10;
            by_avail.min(cap_total)
        }
    };
    // 至少 1G，最多 16G
    h.clamp(1024, 16384) as u32
}

pub fn os_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

pub fn os_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "arm64",
        "x86" => "x86",
        "arm" => "arm32",
        _ => "x86_64",
    }
}

fn arch_bits() -> &'static str {
    if std::env::consts::ARCH.contains("64") {
        "64"
    } else {
        "32"
    }
}

fn features() -> HashMap<String, bool> {
    let mut m = HashMap::new();
    m.insert("has_custom_resolution".to_string(), true);
    m.insert("is_demo_user".to_string(), false);
    m.insert("has_quick_plays_support".to_string(), false);
    m.insert("is_quick_play_singleplayer".to_string(), false);
    m.insert("is_quick_play_multiplayer".to_string(), false);
    m.insert("is_quick_play_realms".to_string(), false);
    m
}

fn rule_matches(r: &Rule) -> bool {
    if let Some(os) = &r.os {
        if let Some(n) = &os.name {
            if n != os_name() {
                return false;
            }
        }
        if let Some(a) = &os.arch {
            let a = a.replace("${arch}", arch_bits());
            if a != os_arch() && a != arch_bits() {
                return false;
            }
        }
        if let Some(v) = &os.version {
            // 形如 ^10\. 的正则，简化处理：Windows 直接视为匹配
            if !cfg!(windows) && v.contains("10") {
                return false;
            }
        }
    }
    if let Some(f) = &r.features {
        for (k, want) in f {
            let actual = features().get(k).copied().unwrap_or(false);
            if *want != actual {
                return false;
            }
        }
    }
    true
}

pub fn allowed(rules: &Option<Vec<Rule>>) -> bool {
    let Some(rules) = rules else { return true };
    if rules.is_empty() {
        return true;
    }
    let mut allow = false;
    for r in rules {
        if rule_matches(r) {
            allow = r.action == "allow";
        }
    }
    allow
}

fn maven_path(name: &str) -> String {
    let name = name.trim();
    let (coords, ext) = match name.split_once('@') {
        Some((c, e)) => (c, e),
        None => (name, "jar"),
    };
    let parts: Vec<&str> = coords.split(':').collect();
    let group = parts.first().copied().unwrap_or("");
    let artifact = parts.get(1).copied().unwrap_or("");
    let version = parts.get(2).copied().unwrap_or("");
    let classifier = parts.get(3).copied();
    let mut file = format!("{}-{}", artifact, version);
    if let Some(c) = classifier {
        file.push('-');
        file.push_str(c);
    }
    file.push('.');
    file.push_str(ext);
    format!("{}/{}/{}/{}", group.replace('.', "/"), artifact, version, file)
}

fn mirror_url(cfg: &Config, url: &str) -> String {
    if !cfg.mirror {
        return url.to_string();
    }
    if let Some(rest) = url.strip_prefix("https://libraries.minecraft.net/") {
        return format!("{}/maven/{}", MIRROR_BASE, rest);
    }
    if let Some(rest) = url.strip_prefix("https://resources.download.minecraft.net/") {
        return format!("{}/assets/{}", MIRROR_BASE, rest);
    }
    url.to_string()
}

pub fn urls_for(cfg: &Config, url: &str) -> Vec<String> {
    match cfg.mirror_mode() {
        // 手动选了镜像：镜像放第一位（国内秒下），但镜像里缺个别文件时仍回退官方兜底，
        // 否则会出现「资源 4 个文件下载失败」这种装到一半报错。
        "mirror" => {
            let m = mirror_url(cfg, url);
            if m != url { vec![m, url.to_string()] } else { vec![url.to_string()] }
        }
        _ => vec![url.to_string()],
    }
}

// ---------- 安装 ----------

pub fn game_dir(cfg: &Config) -> PathBuf {
    PathBuf::from(&cfg.game_dir)
}

/// 游戏实际运行目录：开启实例隔离时每个版本一个独立目录，否则就是共享的 .minecraft
pub fn instance_dir(cfg: &Config, id: &str) -> PathBuf {
    if cfg.isolate && !id.is_empty() {
        game_dir(cfg).join("instances").join(id)
    } else {
        game_dir(cfg)
    }
}

/// 确保实例目录里的标准子目录都在（存档、模组、配置、日志）
pub fn ensure_instance_dirs(dir: &Path) -> Result<(), String> {
    for sub in ["saves", "mods", "config", "logs", "resourcepacks", "shaderpacks", "crash-reports"] {
        fs::create_dir_all(dir.join(sub)).map_err(|e| {
            crate::i18n::tf(format!("无法创建目录 {}: {}", dir.join(sub).display(), e), format!("Cannot create directory {}: {}", dir.join(sub).display(), e))
        })?;
    }
    Ok(())
}

pub fn scan_installed(cfg: &Config) -> Vec<String> {
    let mut out = Vec::new();
    let dir = game_dir(cfg).join("versions");
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let id = e.file_name().to_string_lossy().to_string();
            if p.join(format!("{}.json", id)).exists() {
                out.push(id);
            }
        }
    }
    out.sort();
    out
}

pub fn load_version_json(cfg: &Config, id: &str) -> Option<VersionJson> {
    let p = game_dir(cfg).join("versions").join(id).join(format!("{}.json", id));
    let s = fs::read_to_string(p).ok()?;
    serde_json::from_str(&s).ok()
}

pub fn manifest_versions(app: &Arc<App>) -> Result<Vec<Value>, String> {
    {
        let m = app.manifest.lock().unwrap();
        if let Some(v) = &*m {
            if let Some(arr) = v.get("versions").and_then(|x| x.as_array()) {
                return Ok(arr.clone());
            }
        }
    }
    let v = fetch_json(&[OFFICIAL_MANIFEST.to_string()])?;
    let arr = v.get("versions").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    *app.manifest.lock().unwrap() = Some(v);
    Ok(arr)
}

pub fn install(app: &Arc<App>, id: &str) -> Result<(), String> {
    let cfg = app.config.lock().unwrap().clone();
    let gd = game_dir(&cfg);
    fs::create_dir_all(&gd).map_err(|e| crate::i18n::tf(format!("无法创建目录 {}: {}", gd.display(), e), format!("Cannot create directory {}: {}", gd.display(), e)))?;
    let vdir = gd.join("versions").join(id);
    fs::create_dir_all(&vdir).map_err(|e| e.to_string())?;

    // 1. 版本 JSON
    app.stage_t(format!("获取 {} 的版本信息", id), format!("Fetching version info for {}", id));
    app.log(format!("开始安装版本 {}", id));
    let vjson_path = vdir.join(format!("{}.json", id));
    let raw = if vjson_path.exists() {
        fs::read_to_string(&vjson_path).ok().map(|s| serde_json::from_str::<Value>(&s).ok()).flatten()
    } else {
        None
    };
    let raw = match raw {
        Some(v) => v,
        None => {
            let mut urls = Vec::new();
            let mirror_first = cfg.mirror_mode() == "mirror";
            if mirror_first {
                urls.push(format!("{}/version/{}/json", MIRROR_BASE, id));
            }
            // 官方清单里查对应 url
            let entry_url = manifest_versions(app).ok().and_then(|list| {
                list.iter()
                    .find(|v| v.get("id").and_then(|x| x.as_str()) == Some(id))
                    .and_then(|v| v.get("url").and_then(|x| x.as_str()).map(|s| s.to_string()))
            });
            match entry_url {
                Some(u) => urls.push(u),
                None => return Err(crate::i18n::tf(format!("版本 {} 不存在于官方清单中", id), format!("Version {} is not in the official manifest", id))),
            }
            let v = fetch_json(&urls)?;
            fs::write(&vjson_path, v.to_string()).map_err(|e| e.to_string())?;
            app.log("版本 JSON 已保存");
            v
        }
    };
    let vj: VersionJson = serde_json::from_value(raw.clone()).map_err(|e| crate::i18n::tf(format!("版本 JSON 解析失败: {}", e), format!("Failed to parse version JSON: {}", e)))?;
    if !vjson_path.exists() {
        fs::write(&vjson_path, raw.to_string()).ok();
    }
    // 壳版本（Fabric/Forge）先保证父版本装好，否则库和 jar 都会缺
    let parent = raw.get("inheritsFrom").and_then(|x| x.as_str()).map(|s| s.to_string());
    if let Some(pid) = parent {
        if !scan_installed(&cfg).iter().any(|i| i == &pid) {
            app.log_t(format!("先安装父版本 {}", pid), format!("Installing the parent version {} first", pid));
            install(app, &pid)?;
        }
    }

    let mut total_est: u64 = 0;

    // 2. 依赖库
    app.stage_t("解析依赖库", "Resolving libraries");
    let mut jobs: Vec<Job> = Vec::new();
    let mut natives_jars: Vec<PathBuf> = Vec::new();
    for lib in &vj.libraries {
        if !allowed(&lib.rules) {
            continue;
        }
        if let Some(dl) = &lib.downloads {
            if let Some(art) = &dl.artifact {
                let path = art.path.clone().unwrap_or_else(|| maven_path(&lib.name));
                let dest = gd.join("libraries").join(&path);
                jobs.push(Job {
                    urls: urls_for(&cfg, &art.url),
                    dest,
                    sha1: art.sha1.clone(),
                    size: art.size,
                });
            }
        } else {
            // 老版本：无 downloads 字段，按 maven 规则拼接
            let base = lib.url.clone().unwrap_or_else(|| "https://libraries.minecraft.net/".into());
            let path = maven_path(&lib.name);
            let url = format!("{}{}", if base.ends_with('/') { base } else { format!("{}/", base) }, path);
            jobs.push(Job { urls: urls_for(&cfg, &url), dest: gd.join("libraries").join(&path), sha1: None, size: None });
        }
        // 原生库（natives）
        if let (Some(nat), Some(dl)) = (&lib.natives, &lib.downloads) {
            if let Some(classifier_tpl) = nat.get(os_name()) {
                let classifier = classifier_tpl.replace("${arch}", arch_bits());
                if let Some(cls) = &dl.classifiers {
                    if let Some(art) = cls.get(&classifier) {
                        let path = art.path.clone().unwrap_or_else(|| maven_path(&lib.name));
                        let dest = gd.join("libraries").join(&path);
                        natives_jars.push(dest.clone());
                        jobs.push(Job {
                            urls: urls_for(&cfg, &art.url),
                            dest,
                            sha1: art.sha1.clone(),
                            size: art.size,
                        });
                    }
                }
            }
        }
    }
    total_est += jobs.len() as u64;

    // 3. 客户端 jar
    let client_jar = vdir.join(format!("{}.jar", id));
    if let Some(dl) = &vj.downloads {
        if let Some(c) = &dl.client {
            let mut urls = Vec::new();
            if cfg.mirror_mode() == "mirror" {
                urls.push(format!("{}/version/{}/client", MIRROR_BASE, id));
            }
            urls.extend(urls_for(&cfg, &c.url));
            jobs.push(Job { urls, dest: client_jar.clone(), sha1: c.sha1.clone(), size: c.size });
            total_est += 1;
        }
    }

    app.stage_t(format!("下载依赖（{} 个文件）", total_est), format!("Downloading libraries ({} files)", total_est));
    let threads = 12;
    run_jobs(app, jobs, threads, &crate::i18n::t("依赖库", "libraries"))?;

    // 4. 解压 natives
    if !natives_jars.is_empty() {
        app.stage_t("解压原生库", "Extracting natives");
        let ndir = vdir.join("natives");
        let _ = fs::remove_dir_all(&ndir);
        fs::create_dir_all(&ndir).map_err(|e| e.to_string())?;
        for jar in &natives_jars {
            if jar.exists() {
                extract_natives(jar, &ndir)?;
            }
        }
        app.log(format!("原生库已解压到 {}", ndir.display()));
    }

    // 5. 资源索引与音效材质
    if let Some(idx) = &vj.asset_index {
        app.stage_t("下载资源索引", "Downloading asset index");
        let index_path = gd.join("assets").join("indexes").join(format!("{}.json", idx.id));
        let mut urls = vec![idx.url.clone()];
        if !idx.url.contains("bmclapi") {
            urls.push(mirror_url(&cfg, &idx.url));
        }
        let bytes = match fs::read(&index_path) {
            Ok(b) if !bytes_empty(&b) => b,
            _ => {
                let b = fetch_text(&urls)?;
                if let Some(p) = index_path.parent() {
                    let _ = fs::create_dir_all(p);
                }
                fs::write(&index_path, &b).map_err(|e| e.to_string())?;
                b
            }
        };
        app.log("资源索引就绪");
        if cfg.download_assets {
            let index: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            let mut jobs = Vec::new();
            if let Some(objects) = index.get("objects").and_then(|o| o.as_object()) {
                for (_name, obj) in objects {
                    let hash = obj.get("hash").and_then(|h| h.as_str()).unwrap_or("");
                    if hash.len() < 3 {
                        continue;
                    }
                    let size = obj.get("size").and_then(|s| s.as_u64());
                    let sub = &hash[0..2];
                    let dest = gd.join("assets").join("objects").join(sub).join(hash);
                    let url = format!("{}/{}/{}", ASSET_BASE, sub, hash);
                    jobs.push(Job { urls: urls_for(&cfg, &url), dest, sha1: Some(hash.to_string()), size });
                }
            }
            app.stage_t(format!("下载游戏资源（{} 个对象）", jobs.len()), format!("Downloading game assets ({} objects)", jobs.len()));
            run_jobs(app, jobs, 16, &crate::i18n::t("游戏资源", "game assets"))?;
        } else {
            app.log("已跳过资源下载（启动时可再补全）");
        }
    }

    app.log(format!("版本 {} 安装完成", id));
    Ok(())
}

fn bytes_empty(b: &[u8]) -> bool {
    b.is_empty()
}

pub fn extract_natives(jar: &Path, dest: &Path) -> Result<(), String> {
    let f = File::open(jar).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| crate::i18n::tf(format!("读取 {} 失败: {}", jar.display(), e), format!("Failed to read {}: {}", jar.display(), e)))?;
    for i in 0..zip.len() {
        let mut entry = match zip.by_index(i) {
            Ok(e) => e,
            Err(_) => continue,
        };
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        if name.starts_with("META-INF") || name.contains("..") {
            continue;
        }
        let out = dest.join(&name);
        if let Some(p) = out.parent() {
            let _ = fs::create_dir_all(p);
        }
        let mut f = File::create(&out).map_err(|e| e.to_string())?;
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        f.write_all(&buf).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ---------- 离线 UUID ----------

pub fn offline_uuid(name: &str) -> String {
    let digest = md5::compute(format!("OfflinePlayer:{}", name).as_bytes());
    let b = digest.0;
    // 设置为 version 3
    let mut bytes = b;
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = bytes
        .iter()
        .map(|x| format!("{:02x}", x))
        .collect::<Vec<_>>()
        .join("");
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

// ---------- 启动 ----------

fn raw_json(cfg: &Config, id: &str) -> Option<Value> {
    let p = game_dir(cfg).join("versions").join(id).join(format!("{}.json", id));
    serde_json::from_str(&fs::read_to_string(p).ok()?).ok()
}

pub fn load_parent_id(cfg: &Config, id: &str) -> Option<String> {
    raw_json(cfg, id)?
        .get("inheritsFrom")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
}

/// 读取版本 json，并合并 inheritsFrom 指向的父版本（Fabric/Forge 这类“壳”版本必需）。
pub fn load_merged_json(cfg: &Config, id: &str) -> Option<VersionJson> {
    let mut merged = load_version_json(cfg, id)?;
    let pid = match load_parent_id(cfg, id) {
        Some(p) => p,
        None => return Some(merged),
    };
    let parent = match load_version_json(cfg, &pid) {
        Some(p) => p,
        None => return Some(merged),
    };
    if merged.main_class.is_none() {
        merged.main_class = parent.main_class.clone();
    }
    if merged.asset_index.is_none() {
        merged.asset_index = parent.asset_index.clone();
    }
    if merged.assets.is_none() {
        merged.assets = parent.assets.clone();
    }
    if merged.java_version.is_none() {
        merged.java_version = parent.java_version.clone();
    }
    if merged.downloads.is_none() {
        merged.downloads = parent.downloads.clone();
    }
    if merged.logging.is_none() {
        merged.logging = parent.logging.clone();
    }
    if merged.minecraft_arguments.is_none() {
        merged.minecraft_arguments = parent.minecraft_arguments.clone();
    }
    let mut libs = parent.libraries.clone();
    libs.extend(merged.libraries);
    merged.libraries = libs;
    match (&mut merged.arguments, parent.arguments) {
        (Some(child), Some(par)) => {
            let mut jvm = par.jvm;
            jvm.extend(child.jvm.clone());
            child.jvm = jvm;
            let mut game = par.game;
            game.extend(child.game.clone());
            child.game = game;
        }
        (None, Some(par)) => merged.arguments = Some(par),
        _ => {}
    }
    Some(merged)
}

pub fn launch(app: &Arc<App>, id: &str, cfg: &Config) -> Result<(), String> {
    let gd = game_dir(cfg);
    *app.last_exit.lock().unwrap() = None;
    // 实例隔离：游戏读写的是 instances/<id>，libraries/assets/versions 仍然共享
    let run_dir = instance_dir(cfg, id);
    if cfg.isolate {
        ensure_instance_dirs(&run_dir)?;
        app.log_t(format!("实例隔离已启用，运行目录 {}", run_dir.display()), format!("Instance isolation on, run directory {}", run_dir.display()));
    }
    let vdir = gd.join("versions").join(id);
    let vj = load_merged_json(cfg, id).ok_or_else(|| crate::i18n::tf(format!("找不到版本 {} 的 json，请先安装", id), format!("Version {} is not installed (json missing)", id)))?;
    // 壳版本（Fabric/Forge）自身没有客户端 jar，用它继承的父版本 jar
    let parent_id = load_parent_id(cfg, id);
    let client_jar = match parent_id {
        Some(pid) => {
            let candidate = gd.join("versions").join(&pid).join(format!("{}.jar", pid));
            if candidate.exists() {
                candidate
            } else {
                vdir.join(format!("{}.jar", id))
            }
        }
        None => vdir.join(format!("{}.jar", id)),
    };
    if !client_jar.exists() {
        return Err(crate::i18n::t("客户端 jar 不存在，请先安装该版本", "The client jar is missing, please install this version first"));
    }
    let natives_dir = vdir.join("natives");
    let _ = fs::create_dir_all(&natives_dir);
    app.log(format!("准备启动 {}", id));

    // 依赖完整性快速检查
    let mut missing: Vec<String> = Vec::new();
    let mut cp_entries: Vec<String> = Vec::new();
    for lib in &vj.libraries {
        if !allowed(&lib.rules) {
            continue;
        }
        if let Some(dl) = &lib.downloads {
            if let Some(art) = &dl.artifact {
                let path = art.path.clone().unwrap_or_else(|| maven_path(&lib.name));
                let p = gd.join("libraries").join(&path);
                if p.exists() {
                    cp_entries.push(p.to_string_lossy().to_string());
                } else {
                    missing.push(path);
                }
            }
        } else {
            let path = maven_path(&lib.name);
            let p = gd.join("libraries").join(&path);
            if p.exists() {
                cp_entries.push(p.to_string_lossy().to_string());
            } else {
                missing.push(path);
            }
        }
    }
    if !missing.is_empty() {
        app.log_t(format!("警告：缺少 {} 个依赖库，可能启动失败（可在版本页点安装补全）", missing.len()), format!("Warning: {} libraries missing, launch may fail (use Install on the Versions page to fix)", missing.len()));
    }
    cp_entries.push(client_jar.to_string_lossy().to_string());
    // 同一个 group:artifact 在 classpath 上出现两份（不同版本）会让 Fabric/Forge
    // 直接报 "duplicate classes"，所以按 artifact 去重，保留版本号更大的那个。
    cp_entries = dedupe_classpath(cp_entries);

    let sep = if cfg!(windows) { ";" } else { ":" };
    let classpath = cp_entries.join(sep);

    // Java 路径
    let java = if !cfg.java_path.is_empty() && Path::new(&cfg.java_path).exists() {
        cfg.java_path.clone()
    } else {
        crate::config::detect_java().ok_or_else(|| crate::i18n::t("未找到 Java，请在设置里指定 java.exe 路径", "Java not found, please set the java.exe path in Settings"))?
    };
    if let Some(v) = crate::config::java_version(&java) {
        app.log(format!("使用 Java: {} ({})", java, v));
        *app.java_ver.lock().unwrap() = Some(v);
    }
    // 真正用来启动游戏的程序：Windows 下优先用同目录的 javaw.exe。
    // java.exe 是控制台程序，尽管加了 CREATE_NO_WINDOW，个别系统组合下仍会闪出命令行黑窗；
    // javaw.exe 是 GUI 子系统，天生没有控制台窗口，stdout/stderr 重定向到管道照样能拿日志。
    let java_bin = launch_binary(&java);
    // Java 版本与版本要求不匹配：先自动换成启动器自己装过的匹配运行时，
    // 换不到就明确报错，别用错的 Java 硬启动（那只会得到一串看不懂的 JVM 报错）。
    let mut java = java;
    let mut java_bin = java_bin;
    if let Some(jv) = &vj.java_version {
        if let Some(major) = jv.major_version {
            let detected = app.java_ver.lock().unwrap().clone().unwrap_or_default();
            let dmajor = parse_java_major(&detected);
            if dmajor > 0 && dmajor < major {
                if let Some(alt) = find_runtime_java(major) {
                    app.log_t(
                        format!("该版本需要 Java {}，已自动切换到 {}", major, alt),
                        format!("This version needs Java {}; switched to {}", major, alt),
                    );
                    java = alt.clone();
                    java_bin = launch_binary(&java);
                    if let Some(v) = crate::config::java_version(&java) {
                        *app.java_ver.lock().unwrap() = Some(v);
                    }
                } else {
                    return Err(crate::i18n::tf(
                        format!(
                            "这个版本需要 Java {}，当前选的是 Java {}。点设置页的「Java {}」下载一下，装好会自动切换。",
                            major, dmajor, major
                        ),
                        format!(
                            "This version needs Java {} but Java {} is selected. Install Java {} in Settings; the launcher switches automatically.",
                            major, dmajor, major
                        ),
                    ));
                }
            }
        }
    }

    let mut vars: HashMap<String, String> = HashMap::new();
    let active = app.active_account();
    let (game_name, game_uuid, game_token, game_xuid, user_type) = match &active {
        Some(acc) if acc.kind == "microsoft" => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let acc = if acc.mc_expires_at < now + 120 {
                match crate::msauth::refresh_ms_token(&cfg.ms_client_id, &acc.refresh_token) {
                    Ok(ms) => match crate::msauth::login_with_ms_token(&ms, &acc.xuid) {
                        Ok(new) => {
                            app.upsert_account(new.clone());
                            new
                        }
                        Err(e) => {
                            app.log(format!("刷新正版会话失败：{}", e));
                            acc.clone()
                        }
                    },
                    Err(e) => {
                        app.log(format!("刷新令牌失败：{}", e));
                        acc.clone()
                    }
                }
            } else {
                acc.clone()
            };
            (acc.username, acc.uuid, acc.mc_token, acc.xuid, "msa")
        }
        _ => (
            cfg.player.clone(),
            offline_uuid(&cfg.player),
            "0".to_string(),
            "0".to_string(),
            "legacy",
        ),
    };

    vars.insert("auth_player_name".into(), game_name);
    vars.insert("version_name".into(), id.to_string());
    vars.insert("game_directory".into(), run_dir.to_string_lossy().to_string());
    vars.insert("assets_root".into(), gd.join("assets").to_string_lossy().to_string());
    vars.insert("game_assets".into(), gd.join("assets").join("virtual").join("legacy").to_string_lossy().to_string());
    vars.insert("assets_index_name".into(), vj.assets.clone().unwrap_or_else(|| "legacy".into()));
    vars.insert("auth_uuid".into(), game_uuid.clone());
    vars.insert("auth_access_token".into(), game_token.clone());
    vars.insert("auth_session".into(), format!("token:{}:{}", game_token, game_uuid));
    vars.insert("user_type".into(), user_type.into());
    vars.insert("user_properties".into(), "{}".into());
    vars.insert("clientid".into(), String::new());
    vars.insert("auth_xuid".into(), game_xuid);
    vars.insert("version_type".into(), vj.vtype.clone().unwrap_or_else(|| "release".into()));
    vars.insert("natives_directory".into(), natives_dir.to_string_lossy().to_string());
    vars.insert("launcher_name".into(), "AnvilLauncher".into());
    vars.insert("launcher_version".into(), env!("CARGO_PKG_VERSION").to_string());
    vars.insert("classpath".into(), classpath.clone());
    vars.insert("resolution_width".into(), cfg.width.to_string());
    vars.insert("resolution_height".into(), cfg.height.to_string());

    // JVM 参数
    let mut jvm: Vec<String> = Vec::new();
    match &vj.arguments {
        Some(args) if !args.jvm.is_empty() => {
            for a in &args.jvm {
                push_arg(&mut jvm, a, &vars);
            }
        }
        _ => {
            jvm.push(format!("-Djava.library.path={}", natives_dir.to_string_lossy()));
            jvm.push("-cp".to_string());
            jvm.push(classpath.clone());
            jvm.push("-Dminecraft.launcher.brand=RustEdition".into());
        }
    }
    for a in cfg.jvm_args.split_whitespace() {
        if !a.is_empty() {
            jvm.push(a.to_string());
        }
    }
    // 内存优化：把闲置进程挂起到虚拟内存，腾出物理内存后再算堆大小
    if cfg.mem_opt {
        app.log("内存优化：正在把闲置程序的工作集并入虚拟内存…");
        let (n, freed) = crate::win::optimize_memory();
        app.log(format!("内存优化完成：处理 {} 个进程，释放 {} MB 物理内存", n, freed));
    }
    let (total_ram, avail_ram) = crate::win::mem_info();
    let heap = calc_heap(cfg, total_ram, avail_ram);
    jvm.push(format!("-Xmx{}M", heap));
    jvm.push(format!("-Xms{}M", (heap / 2).max(512)));
    app.log(format!(
        "内存分配：{} MB（总内存 {} MB，启动前可用 {} MB，模式 {}）",
        heap, total_ram, avail_ram, cfg.mem_mode
    ));
    if cfg!(windows) {
        jvm.push("-Dos.name=Windows 10".into());
        jvm.push("-Dos.version=10.0".into());
    }

    // log4j 配置
    if let Some(logging) = &vj.logging {
        if let Some(client) = logging.get("client") {
            if let (Some(file), Some(arg)) = (
                client.get("file").and_then(|f| f.get("id")).and_then(|x| x.as_str()),
                client.get("argument").and_then(|x| x.as_str()),
            ) {
                let fname = if file.ends_with(".xml") { file.to_string() } else { format!("{}.xml", file) };
                let cfg_path = gd.join("assets").join("log_configs").join(fname);
                if !cfg_path.exists() {
                    if let (Some(url), Some(sha1)) = (
                        client.get("file").and_then(|f| f.get("url")).and_then(|x| x.as_str()),
                        client.get("file").and_then(|f| f.get("sha1")).and_then(|x| x.as_str()),
                    ) {
                        let _ = fs::create_dir_all(cfg_path.parent().unwrap());
                        if let Ok(b) = fetch_text(&urls_for(cfg, url)) {
                            let _ = fs::write(&cfg_path, b);
                            app.log(format!("已下载 log4j 配置 (sha1 {})", &sha1[..8.min(sha1.len())]));
                        }
                    }
                }
                jvm.push(arg.replace("${path}", &cfg_path.to_string_lossy()));
            }
        }
    }

    // 游戏参数
    let mut game: Vec<String> = Vec::new();
    match &vj.arguments {
        Some(args) if !args.game.is_empty() => {
            for a in &args.game {
                push_arg(&mut game, a, &vars);
            }
        }
        _ => {
            let legacy = vj.minecraft_arguments.clone().unwrap_or_default();
            for s in legacy.split_whitespace() {
                game.push(replace_vars(s, &vars));
            }
        }
    }
    if cfg.fullscreen {
        game.push("--fullscreen".into());
    }

    let main_class = vj.main_class.clone().unwrap_or_else(|| "net.minecraft.client.main.Main".into());
    let mut cmd_args: Vec<String> = jvm.clone();
    cmd_args.push(main_class);
    cmd_args.extend(game.clone());

    app.log("命令行：" );
    app.log(format!("{} {}", java, cmd_args.join(" ")));

    let exe_dir = crate::config::exe_dir();
    let working_dir = run_dir.clone();
    let mut cmd = std::process::Command::new(&java_bin);
    cmd.args(&cmd_args)
        .current_dir(&working_dir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .stdin(std::process::Stdio::null());
    crate::win::hide_window(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| crate::i18n::tf(format!("启动 Java 失败: {}", e), format!("Failed to start Java: {}", e)))?;
    app.log(format!("游戏进程已启动 (pid {})", child.id()));
    #[cfg(windows)]
    {
        use std::os::windows::io::{AsHandle, AsRawHandle};
        crate::win::apply_priority(child.as_handle().as_raw_handle(), &cfg.process_priority);
    }
    #[cfg(not(windows))]
    crate::win::apply_priority(&cfg.process_priority);

    // 兜底：万一系统还是给游戏进程挂了控制台窗口，进程起来后直接把它隐藏掉。
    let pid_for_hide = child.id();
    thread::spawn(move || {
        for _ in 0..8 {
            crate::win::hide_console_window_of(pid_for_hide);
            thread::sleep(Duration::from_millis(250));
        }
    });

    // 游戏窗口起来后关闭 IME，避免中文输入法吞掉移动按键；进聊天框再手动切中文。
    let game_pid = child.id();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(2500));
        crate::ime::close_ime(game_pid);
    });

    if let Some(stdout) = child.stdout.take() {
        let app2 = app.clone();
        thread::spawn(move || {
            let r = BufReader::new(stdout);
            for line in r.lines().flatten() {
                app2.log(line);
            }
        });
    }
    if let Some(stderr) = child.stderr.take() {
        let app2 = app.clone();
        thread::spawn(move || {
            let r = BufReader::new(stderr);
            for line in r.lines().flatten() {
                app2.log(line);
            }
        });
    }

    {
        let mut slot = app.child.lock().unwrap();
        *slot = None; // 占位，真正放在下面
    }
    *app.child.lock().unwrap() = Some(child);
    // 回收线程（但不能抢走 child 所有权，故通过 try_wait 轮询）
    let app3 = app.clone();
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(700));
        let mut slot = app3.child.lock().unwrap();
        match slot.as_mut() {
            Some(c) => match c.try_wait() {
                Ok(Some(status)) => {
                    app3.log(format!("游戏进程退出，退出码 {:?}", status.code()));
                    *app3.last_exit.lock().unwrap() = status.code().map(|c| c as i64);
                    *slot = None;
                    break;
                }
                Ok(None) => {}
                Err(_) => {
                    *slot = None;
                    break;
                }
            },
            None => break,
        }
    });
    let _ = exe_dir;
    Ok(())
}

/// 挑选实际用于启动游戏的 java 程序：Windows 下若同目录有 javaw.exe 就用它（不会弹控制台黑窗）。
fn launch_binary(java: &str) -> String {
    #[cfg(windows)]
    {
        let p = Path::new(java);
        let is_java_exe = p
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("java.exe"))
            .unwrap_or(false);
        if is_java_exe {
            if let Some(dir) = p.parent() {
                let w = dir.join("javaw.exe");
                if w.exists() {
                    return w.to_string_lossy().to_string();
                }
            }
        }
    }
    java.to_string()
}

fn parse_java_major(ver: &str) -> u32 {
    // 形如 "openjdk version \"17.0.9\" 2023-10-17" 或 "java version \"1.8.0_381\""
    if let Some(start) = ver.find('"') {
        let rest = &ver[start + 1..];
        if let Some(end) = rest.find('"') {
            let v = &rest[..end];
            let mut it = v.split('.');
            let first: u32 = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            if first == 1 {
                return it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            }
            return first;
        }
    }
    0
}

fn replace_vars(s: &str, vars: &HashMap<String, String>) -> String {
    let mut out = s.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("${{{}}}", k), v);
    }
    out
}

fn push_arg(dst: &mut Vec<String>, v: &Value, vars: &HashMap<String, String>) {
    match v {
        Value::String(s) => dst.push(replace_vars(s, vars)),
        Value::Object(obj) => {
            let rules: Option<Vec<Rule>> = obj
                .get("rules")
                .and_then(|r| serde_json::from_value(r.clone()).ok());
            if !allowed(&rules) {
                return;
            }
            if let Some(val) = obj.get("value") {
                match val {
                    Value::String(s) => dst.push(replace_vars(s, vars)),
                    Value::Array(arr) => {
                        for a in arr {
                            if let Some(s) = a.as_str() {
                                dst.push(replace_vars(s, vars));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// 在启动器自己的 runtime 目录里找指定主版本的 java 可执行文件
pub(crate) fn find_runtime_java(major: u32) -> Option<String> {
    let root = crate::java::runtime_dir();
    let want = format!("jdk{}", major);
    let rd = std::fs::read_dir(&root).ok()?;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_lowercase();
        if !name.starts_with(&want) {
            continue;
        }
        let base = e.path();
        // 解压出来的目录可能是 jdk21/jdk-21.x.y，真正 java 在下一层
        let candidates = [
            base.join("bin").join(java_exe_name()),
            std::fs::read_dir(&base)
                .ok()
                .and_then(|rd| {
                    rd.flatten()
                        .map(|c| c.path().join("bin").join(java_exe_name()))
                        .find(|p| p.exists())
                })
                .unwrap_or_default(),
        ];
        for c in candidates {
            if c.exists() {
                return Some(c.to_string_lossy().to_string());
            }
        }
    }
    None
}

fn java_exe_name() -> &'static str {
    if cfg!(windows) {
        "javaw.exe"
    } else {
        "java"
    }
}

/// classpath 条目归一化键：group/artifact + 分类器后缀（natives-windows 等）。
/// 同一个 artifact 的主 jar 和 natives jar 必须当成两条，否则 natives 会被去重逻辑丢掉，
/// 导致 LWJGL 3.4 的 NativeLibrariesBootstrap 在 classpath 上找不到 lwjgl.dll。
fn cp_key(e: &str) -> String {
    let parts: Vec<&str> = e.split('/').collect();
    if parts.len() < 3 {
        return e.to_string();
    }
    let artifact = parts[parts.len() - 3];
    let group = parts[..parts.len() - 3].join("/");
    let ver = parts[parts.len() - 2];
    let fname = parts[parts.len() - 1]
        .trim_end_matches(".jar")
        .trim_end_matches(".JAR");
    let stem = format!("{}-{}", artifact, ver);
    let classifier = fname.strip_prefix(stem.as_str()).unwrap_or("");
    format!("{}/{}{}", group, artifact, classifier)
}

fn cp_version(e: &str) -> String {
    let parts: Vec<&str> = e.split('/').collect();
    if parts.len() >= 3 {
        parts[parts.len() - 2].to_string()
    } else {
        String::new()
    }
}

/// classpath 去重：按 group+artifact+分类器 归并，冲突时留版本号更大的。
fn dedupe_classpath(mut entries: Vec<String>) -> Vec<String> {
    use std::collections::HashMap;
    let mut best: HashMap<String, (String, String)> = HashMap::new(); // key -> (version, path)
    for e in &entries {
        let key = cp_key(e);
        let ver = cp_version(e);
        match best.get(&key) {
            Some((v, _)) if !v.is_empty() && cmp_version(v, &ver) >= 0 => {}
            _ => {
                best.insert(key, (ver, e.clone()));
            }
        }
    }
    // 保序：按原 entries 顺序输出，同一 key 只留最终选中的那条
    let mut out = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for e in entries.drain(..) {
        let key = cp_key(&e);
        if let Some((_, p)) = best.get(&key) {
            if p == &e && seen.insert(key.clone()) {
                out.push(e);
            }
        } else if seen.insert(key.clone()) {
            out.push(e);
        }
    }
    out
}

/// 粗略的版本比较：按数字段比大小，非数字段按字符串
fn cmp_version(a: &str, b: &str) -> i32 {
    let split = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|x| !x.is_empty())
            .map(|x| x.to_string())
            .collect()
    };
    let (x, y) = (split(a), split(b));
    for i in 0..x.len().max(y.len()) {
        let (xi, yi) = (
            x.get(i).cloned().unwrap_or_default(),
            y.get(i).cloned().unwrap_or_default(),
        );
        match (xi.parse::<u64>(), yi.parse::<u64>()) {
            (Ok(xn), Ok(yn)) => {
                if xn != yn {
                    return if xn > yn { 1 } else { -1 };
                }
            }
            _ => {
                if xi != yi {
                    return if xi > yi { 1 } else { -1 };
                }
            }
        }
    }
    0
}
