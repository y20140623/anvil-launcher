//! 模组加载器安装：Fabric / Quilt 走官方 meta 的 profile json（纯 JSON 拼装，无需跑安装器），
//! Forge / NeoForge 下载官方 installer jar 后用本地 Java 执行 --installClient。

use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;

use crate::state::App;

pub const FABRIC_META: &str = "https://meta.fabricmc.net/v2/versions/loader";
pub const QUILT_META: &str = "https://meta.quiltmc.org/v3/versions/loader";
pub const FORGE_MAVEN: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";
pub const NEOFORGE_MAVEN: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge";
pub const NEOFORGE_PROXY: &str = "https://bmclapi2.bangbang93.com/maven/net/neoforged/neoforge";

/// NeoForge 版本号 -> 对应 Minecraft 前缀（1.21.1 -> "21.1."）
fn neo_prefix(mc: &str) -> String {
    let m = mc.strip_prefix("1.").unwrap_or(mc);
    format!("{}.", m)
}

/// 列出某个版本可用的加载器版本号（新到旧）
pub fn list(mc: &str, kind: &str) -> Result<Value, String> {
    match kind {
        "fabric" => {
            let v: Value = match crate::mc::fetch_json(&[format!("{}/{}", FABRIC_META, mc)]) {
                Ok(v) => v,
                Err(e) => {
                    // Fabric 官方接口对不支持的版本直接 400：这里换成人话，别把 URL 甩给用户
                    if e.contains("400") || e.contains("404") {
                        return Err(crate::i18n::tf(
                            format!("Fabric 不支持 {} 这个游戏版本（Fabric 只支持 1.14 及以上，更老的请用 Forge）", mc),
                            format!("Fabric does not support game version {} (it starts at 1.14; use Forge for older versions)", mc),
                        ));
                    }
                    return Err(e);
                }
            };
            let arr = v.as_array().cloned().unwrap_or_default();
            let mut out = Vec::new();
            for it in arr {
                let ver = it
                    .get("loader")
                    .and_then(|l| l.get("version"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let stable = it.get("loader").and_then(|l| l.get("stable")).and_then(|x| x.as_bool()).unwrap_or(false);
                if !ver.is_empty() {
                    out.push(json!({"version": ver, "stable": stable}));
                }
            }
            Ok(json!({"ok": true, "versions": out}))
        }
        "quilt" => {
            let v: Value = crate::mc::fetch_json(&[format!("{}/{}", QUILT_META, mc)])?;
            let arr = v.as_array().cloned().unwrap_or_default();
            let mut out = Vec::new();
            for it in arr {
                let ver = it
                    .get("loader")
                    .and_then(|l| l.get("version"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                if !ver.is_empty() {
                    out.push(json!({"version": ver, "stable": !ver.contains("beta") && !ver.contains("alpha")}));
                }
            }
            Ok(json!({"ok": true, "versions": out}))
        }
        "forge" => {
            let xml = crate::mc::fetch_text(&[format!("{}/maven-metadata.xml", FORGE_MAVEN)])?;
            let text = String::from_utf8_lossy(&xml).to_string();
            let mut out = Vec::new();
            let prefix = format!("{}-", mc);
            for v in extract_xml_versions(&text) {
                if let Some(fv) = v.strip_prefix(&prefix) {
                    out.push(json!({"version": fv, "stable": true}));
                }
            }
            out.sort_by(|a, b| b["version"].as_str().unwrap_or("").cmp(a["version"].as_str().unwrap_or("")));
            Ok(json!({"ok": true, "versions": out}))
        }
        "neoforge" => {
            let px = neo_prefix(mc);
            let mut text = String::new();
            for u in [
                format!("{}/maven-metadata.xml", NEOFORGE_PROXY),
                format!("{}/maven-metadata.xml", NEOFORGE_MAVEN),
            ] {
                if let Ok(b) = crate::mc::fetch_text(&[u]) {
                    let t = String::from_utf8_lossy(&b).to_string();
                    if t.contains("<version>") {
                        text = t;
                        break;
                    }
                }
            }
            let mut out = Vec::new();
            for v in extract_xml_versions(&text) {
                if v.starts_with(&px) {
                    out.push(json!({"version": v, "stable": true}));
                }
            }
            out.sort_by(|a, b| b["version"].as_str().unwrap_or("").cmp(a["version"].as_str().unwrap_or("")));
            Ok(json!({
                "ok": true,
                "versions": out,
                "note": if out.is_empty() { crate::i18n::t("这个版本暂时拿不到 NeoForge 列表，可以手动填版本号", "No NeoForge list available for this version — enter a version manually") } else { String::new() }
            }))
        }
        _ => Err(crate::i18n::t("未知的加载器类型", "Unknown loader type")),
    }
}

fn extract_xml_versions(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<version>") {
        let after = &rest[i + 9..];
        if let Some(j) = after.find("</version>") {
            out.push(after[..j].trim().to_string());
            rest = &after[j..];
        } else {
            break;
        }
    }
    out
}

/// 安装加载器，返回新版本 id
pub fn install(app: &Arc<App>, mc: &str, kind: &str, ver: &str) -> Result<String, String> {
    if mc.is_empty() || ver.is_empty() {
        return Err(crate::i18n::t("请先选择游戏版本和加载器版本", "Choose a game version and a loader version first"));
    }
    // 原版必须先装好（加载器版本要继承它）
    {
        let cfg = app.config.lock().unwrap().clone();
        let has = crate::mc::scan_installed(&cfg).iter().any(|i| i.as_str() == mc);
        if !has {
            app.log_t(format!("先安装原版 {} 作为底座", mc), format!("Installing vanilla {} first", mc));
            crate::mc::install(app, mc)?;
        }
    }
    match kind {
        "fabric" => install_profile(app, mc, ver, "fabric", FABRIC_META),
        "quilt" => install_profile(app, mc, ver, "quilt", QUILT_META),
        "forge" | "neoforge" => install_installer(app, mc, kind, ver),
        _ => Err(crate::i18n::t("未知的加载器类型", "Unknown loader type")),
    }
}

/// Fabric / Quilt：拉 profile json，改 id 落盘，再把库下全
fn install_profile(app: &Arc<App>, mc: &str, ver: &str, kind: &str, base: &str) -> Result<String, String> {
    let id = format!("{}-{}{}", mc, kind, ver);
    app.stage_t(format!("获取 {} profile", kind), format!("Fetching the {} profile", kind));
    let url = format!("{}/{}/{}/profile/json", base, mc, ver);
    let mut profile: Value = crate::mc::fetch_json(&[url.clone()]).map_err(|e| {
        crate::i18n::tf(format!("获取 {} 安装配置失败: {}", kind, e), format!("Failed to fetch the {} profile: {}", kind, e))
    })?;
    if let Some(obj) = profile.as_object_mut() {
        obj.insert("id".into(), json!(id));
        obj.insert("inheritsFrom".into(), json!(mc));
        obj.insert("type".into(), json!("release"));
    }
    let cfg = app.config.lock().unwrap().clone();
    let vdir = crate::mc::game_dir(&cfg).join("versions").join(&id);
    fs::create_dir_all(&vdir).map_err(|e| e.to_string())?;
    fs::write(vdir.join(format!("{}.json", id)), profile.to_string())
        .map_err(|e| crate::i18n::tf(format!("写入版本配置失败: {}", e), format!("Failed to write version profile: {}", e)))?;
    app.log_t(format!("{} 配置已写入 {}", kind, id), format!("{} profile written: {}", kind, id));
    // 复用主安装流程把加载器依赖库下全
    crate::mc::install(app, &id)?;
    Ok(id)
}

fn installer_url(kind: &str, mc: &str, ver: &str) -> Vec<String> {
    match kind {
        "forge" => {
            let full = format!("{}-{}", mc, ver);
            vec![
                format!("https://bmclapi2.bangbang93.com/maven/net/minecraftforge/forge/{f}/forge-{f}-installer.jar", f = full),
                format!("{}/{}/{}-installer.jar", FORGE_MAVEN, full, format!("forge-{}", full)),
            ]
        }
        _ => vec![
            format!("{}/{}/neoforge-{}-installer.jar", NEOFORGE_PROXY, ver, ver),
            format!("{}/{}/neoforge-{}-installer.jar", NEOFORGE_MAVEN, ver, ver),
        ],
    }
}

fn download_to(app: &Arc<App>, urls: &[String], dest: &Path) -> Result<(), String> {
    if let Some(p) = dest.parent() {
        let _ = fs::create_dir_all(p);
    }
    let a = ureq::AgentBuilder::new().timeout_read(std::time::Duration::from_secs(120)).build();
    let mut last = String::new();
    for u in urls {
        match a.get(u).call() {
            Ok(resp) => {
                let mut reader = resp.into_reader();
                let mut f = File::create(dest).map_err(|e| e.to_string())?;
                let mut buf = [0u8; 128 * 1024];
                let mut written = 0u64;
                let mut last_mb = 0u64;
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                            written += n as u64;
                            let cur = written >> 20;
                            if cur > last_mb {
                                app.inc(cur - last_mb);
                                last_mb = cur;
                            }
                        }
                        Err(e) => {
                            last = e.to_string();
                            break;
                        }
                    }
                }
                drop(f);
                if written > 1024 {
                    return Ok(());
                }
            }
            Err(e) => last = format!("{}: {}", u, e),
        }
    }
    Err(crate::i18n::tf(format!("安装器下载失败: {}", last), format!("Failed to download the installer: {}", last)))
}

fn install_installer(app: &Arc<App>, mc: &str, kind: &str, ver: &str) -> Result<String, String> {
    let cfg = app.config.lock().unwrap().clone();
    // 安装器要跑 Java，先确认有一个能用的
    let java = if !cfg.java_path.is_empty() && Path::new(&cfg.java_path).exists() {
        cfg.java_path.clone()
    } else {
        crate::config::detect_java().ok_or_else(|| {
            crate::i18n::t(
                "没有可用的 Java，先在「设置」里下载一个 Java 再装 Forge/NeoForge",
                "No usable Java found — download one in Settings before installing Forge/NeoForge",
            )
        })?
    };
    // Forge 的安装器要求游戏目录里已经有 launcher_profiles.json，
    // 干净目录（刚装启动器的用户）没有这个文件，安装器会直接退出。
    let gd0 = crate::mc::game_dir(&cfg);
    let _ = fs::create_dir_all(&gd0);
    let lp = gd0.join("launcher_profiles.json");
    if !lp.exists() {
        let _ = fs::write(
            &lp,
            format!(
                "{{\"profiles\":{{}},\"settings\":{{\"language\":\"{}\",\"launcherVersion\":\"{}\"}},\"version\":3}}",
                cfg.lang, env!("CARGO_PKG_VERSION")
            ),
        );
    }
    // 安装器本身也要用和目标版本匹配的 Java（Forge 55.x 装在 jdk8 上必然失败）
    let need = java_major_for_mc(mc);
    let cur = crate::config::java_major(&java);
    let mut java = java;
    if cur != need {
        if let Some(p) = crate::mc::find_runtime_java(need) {
            app.log_t(
                format!("安装器改用 Java {}：{}", need, p),
                format!("Installer will use Java {}: {}", need, p),
            );
            java = p;
        }
    }
    let cache = crate::config::data_dir().join("cache");
    let jar = cache.join(format!("{}-{}-installer.jar", kind, ver));
    app.stage_t(format!("下载 {} 安装器", kind), format!("Downloading the {} installer", kind));
    app.add_total(1 << 12); // 预留进度刻度（安装器几百 MB 以内）
    download_to(app, &installer_url(kind, mc, ver), &jar)?;
    app.log_t(format!("{} 安装器已下载: {}", kind, jar.display()), format!("{} installer downloaded: {}", kind, jar.display()));

    app.stage_t(format!("运行 {} 安装器", kind), format!("Running the {} installer", kind));
    let gd = crate::mc::game_dir(&cfg);
    let _ = fs::create_dir_all(&gd);
    let mut cmd = std::process::Command::new(&java);
    cmd.arg("-jar")
        .arg(&jar)
        .arg("--installClient")
        .arg(&gd)
        .current_dir(&gd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::win::hide_window(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| {
        crate::i18n::tf(format!("启动安装器失败: {}", e), format!("Failed to start the installer: {}", e))
    })?;
    if let Some(out) = child.stdout.take() {
        let app2 = app.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().flatten() {
                if !line.trim().is_empty() {
                    app2.log(format!("[installer] {}", line));
                }
            }
        });
    }
    if let Some(err) = child.stderr.take() {
        let app2 = app.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().flatten() {
                if !line.trim().is_empty() {
                    app2.log(format!("[installer] {}", line));
                }
            }
        });
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(crate::i18n::tf(
            format!("{} 安装器执行失败（退出码 {:?}），日志里有详细原因", kind, status.code()),
            format!("The {} installer failed (exit code {:?}) — check the log for details", kind, status.code()),
        ));
    }
    // 找安装器产出的版本目录（forge 通常叫 <mc>-forge-<ver>，neoforge 叫 neoforge-<ver>）
    let installed = crate::mc::scan_installed(&cfg);
    let candidates = [
        format!("{}-forge-{}", mc, ver),
        format!("{}-{}", mc, ver),
        format!("neoforge-{}", ver),
    ];
    for c in candidates {
        if installed.iter().any(|i| i == &c) {
            app.log_t(format!("{} 安装完成，版本 id 为 {}", kind, c), format!("{} installed as {}", kind, c));
            return Ok(c);
        }
    }
    let hit = installed
        .iter()
        .find(|i| i.contains("forge") && i.contains(ver))
        .cloned();
    hit.ok_or_else(|| {
        crate::i18n::tf(
            format!("安装器跑完了，但没在 versions 目录里找到新版本，请查看日志"),
            format!("The installer finished but no new version appeared in versions/ — check the log"),
        )
    })
}

/// 供 UI 显示：已装的加载器壳版本
pub fn installed_loaders(cfg: &crate::config::Config) -> Vec<Value> {
    let mut out = Vec::new();
    for id in crate::mc::scan_installed(cfg) {
        let parent = crate::mc::load_parent_id(cfg, &id);
        let Some(parent) = parent else { continue };
        let lower = id.to_lowercase();
        let kind = if lower.contains("fabric") {
            "fabric"
        } else if lower.contains("quilt") {
            "quilt"
        } else if lower.contains("neoforge") {
            "neoforge"
        } else if lower.contains("forge") {
            "forge"
        } else {
            continue;
        };
        out.push(json!({"id": id, "kind": kind, "base": parent}));
    }
    out
}

/// 目标游戏版本需要的 Java 主版本（粗略规则，够安装器用）
fn java_major_for_mc(mc: &str) -> u32 {
    let v: Vec<u32> = mc
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u32>().ok())
        .collect();
    let minor = v.get(1).copied().unwrap_or(0);
    let patch = v.get(2).copied().unwrap_or(0);
    if minor >= 21 || (minor == 20 && patch >= 5) {
        21
    } else if minor >= 17 {
        17
    } else {
        8
    }
}
