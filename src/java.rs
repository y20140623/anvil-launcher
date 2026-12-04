//! Java 运行时下载：从 Adoptium 拉取指定主版本的 JDK，解压到 data_dir/runtime 并登记到配置。

use serde_json::Value;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::state::App;

pub const ADOPTIUM_LATEST: &str = "https://api.adoptium.net/v3/assets/latest";

/// 国内镜像：清华 TUNA 的 Adoptium 镜像（目录可直接列，zip 与官方一致）
const TUNA_MIRROR: &str = "https://mirrors.tuna.tsinghua.edu.cn/Adoptium";

fn os_dir() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "mac"
    } else {
        "linux"
    }
}

/// 从文件名里取出版本数字，用于挑最新（OpenJDK21U-...-hotspot_21.0.13.1_2.zip → [21,0,13,1,2]）
fn ver_key(name: &str) -> Vec<u64> {
    let tail = name.split_once("hotspot_").map(|(_, t)| t).unwrap_or(name);
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in tail.chars() {
        if ch.is_ascii_digit() {
            cur.push(ch);
        } else if !cur.is_empty() {
            out.push(cur.parse().unwrap_or(0));
            cur.clear();
        }
    }
    if !cur.is_empty() {
        out.push(cur.parse().unwrap_or(0));
    }
    out
}

/// 从目录页 HTML 里挑出 zip 文件名
fn names_in_dir(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut idx = 0usize;
    while idx < html.len() {
        let Some(rel) = html[idx..].find("OpenJDK") else { break };
        let start = idx + rel;
        let rest = &html[start..];
        let zip_end = rest.find(".zip").map(|e| e + 4);
        let tgz_end = rest.find(".tar.gz").map(|e| e + 7);
        let end_rel = match (zip_end, tgz_end) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let Some(end_rel) = end_rel else { break };
        let end = start + end_rel;
        let name = &html[start..end];
        let ok = name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'));
        if ok && !out.iter().any(|x| x == name) {
            out.push(name.to_string());
        }
        idx = end;
    }
    out
}

/// 国内镜像里该主版本最新的 zip
fn asset_mirror(major: u32) -> Result<(String, String, u64), String> {
    let dir = format!("{}/{}/jdk/{}/{}/", TUNA_MIRROR, major, arch_tag(), os_dir());
    let raw = crate::mc::fetch_text(&[dir.clone()]).map_err(|e| {
        crate::i18n::tf(
            format!("访问镜像目录失败: {}", e),
            format!("Cannot reach the mirror directory: {}", e),
        )
    })?;
    let html = String::from_utf8_lossy(&raw);
    let best = names_in_dir(&html)
        .into_iter()
        .max_by_key(|n| ver_key(n))
        .ok_or_else(|| {
            crate::i18n::tf(
                format!("镜像里没有 Java {} 的安装包", major),
                format!("The mirror has no Java {} package", major),
            )
        })?;
    let link = format!("{}{}", dir, best);
    Ok((best, link, 0))
}

/// 把安装包下到本地，按 Content-Length 校验完整性
fn download_pkg(app: &Arc<App>, link: &str, dest: &Path, hint: u64) -> Result<u64, String> {
    let a = agent();
    let resp = a.get(link).call().map_err(|e| {
        crate::i18n::tf(
            format!("连接下载地址失败: {}", e),
            format!("Cannot reach the download URL: {}", e),
        )
    })?;
    let total = resp
        .header("Content-Length")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(hint);
    if total > 0 {
        app.add_total((total >> 20).max(1));
    }
    let mut reader = resp.into_reader();
    let mut file = File::create(dest).map_err(|e| e.to_string())?;
    let mut buf = [0u8; 128 * 1024];
    let mut written: u64 = 0;
    let mut last_mb: u64 = 0;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                written += n as u64;
                let cur_mb = written >> 20;
                if cur_mb > last_mb {
                    app.inc(cur_mb - last_mb);
                    last_mb = cur_mb;
                }
            }
            Err(e) => {
                let _ = fs::remove_file(dest);
                return Err(crate::i18n::tf(
                    format!("下载中断: {}", e),
                    format!("Download interrupted: {}", e),
                ));
            }
        }
    }
    drop(file);
    if total > 0 && written != total {
        let _ = fs::remove_file(dest);
        return Err(crate::i18n::tf(
            format!("下载不完整（{} / {} 字节）", written, total),
            format!("Incomplete download ({} / {} bytes)", written, total),
        ));
    }
    Ok(written)
}

fn os_tag() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "mac"
    } else {
        "linux"
    }
}

fn arch_tag() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "aarch64",
        "x86" => "x86",
        _ => "x64",
    }
}

fn java_exe() -> &'static str {
    if cfg!(windows) {
        "java.exe"
    } else {
        "java"
    }
}

/// 启动器自己的运行目录：<配置目录>/runtime
pub fn runtime_dir() -> PathBuf {
    crate::config::data_dir().join("runtime")
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(45))
        .user_agent("AnvilLauncher/0.1")
        .build()
}

/// 查询某个主版本对应的 JDK 包信息（版本名、下载地址、大小）
fn asset_for(major: u32) -> Result<(String, String, u64), String> {
    let url = format!(
        "{}/{}/hotspot?os={}&architecture={}&image_type=jdk&vendor=eclipse",
        ADOPTIUM_LATEST,
        major,
        os_tag(),
        arch_tag()
    );
    let v: Value = crate::mc::fetch_json(&[url.clone()])
        .map_err(|e| crate::i18n::tf(format!("查询 Java {} 失败: {}", major, e), format!("Failed to look up Java {}: {}", major, e)))?;
    let arr = v.as_array().cloned().unwrap_or_default();
    let first = arr
        .first()
        .ok_or_else(|| crate::i18n::tf(format!("没有找到 Java {} 的安装包", major), format!("No Java {} package found", major)))?;
    let binary = first.get("binary").ok_or_else(|| "响应缺少 binary 字段".to_string())?;
    let package = binary.get("package").ok_or_else(|| "响应缺少 package 字段".to_string())?;
    let link = package
        .get("link")
        .and_then(|x| x.as_str())
        .ok_or_else(|| "响应缺少下载地址".to_string())?
        .to_string();
    let name = package
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("jdk.zip")
        .to_string();
    let size = package.get("size").and_then(|x| x.as_u64()).unwrap_or(0);
    Ok((name, link, size))
}

/// 已下载可用的本地 Java 列表（runtime 目录下的）
pub fn local_runtimes() -> Vec<Value> {
    let root = runtime_dir();
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(&root) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            if let Some(j) = find_java_in(&p) {
                out.push(serde_json::json!({
                    "dir": e.file_name().to_string_lossy().to_string(),
                    "path": j.to_string_lossy().to_string(),
                    "major": crate::config::java_major(&j.to_string_lossy()),
                }));
            }
        }
    }
    out.sort_by(|a, b| {
        b["major"].as_u64().unwrap_or(0).cmp(&a["major"].as_u64().unwrap_or(0))
    });
    out
}

/// 在解压后的目录里找 java 可执行文件（zip 通常带一层顶级目录）
pub fn find_java_in(root: &Path) -> Option<PathBuf> {
    let direct = root.join("bin").join(java_exe());
    if direct.exists() {
        return Some(direct);
    }
    if let Ok(rd) = fs::read_dir(root) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let c = p.join("bin").join(java_exe());
                if c.exists() {
                    return Some(c);
                }
                // 再深一层（jdk-21.0.1+12-jre/bin）
                if let Ok(rd2) = fs::read_dir(&p) {
                    for e2 in rd2.flatten() {
                        let c2 = e2.path().join("bin").join(java_exe());
                        if c2.exists() {
                            return Some(c2);
                        }
                    }
                }
            }
        }
    }
    None
}

fn untar_gz(path: &Path, dest: &Path) -> Result<(), String> {
    let f = File::open(path).map_err(|e| crate::i18n::tf(format!("打开安装包失败: {}", e), format!("Failed to open the package: {}", e)))?;
    let gz = flate2::read::GzDecoder::new(f);
    let mut ar = tar::Archive::new(gz);
    ar.unpack(dest).map_err(|e| crate::i18n::tf(format!("解压失败: {}", e), format!("Extraction failed: {}", e)))?;
    Ok(())
}

/// 按后缀选解压方式：Windows 给 zip，Linux/mac 给 tar.gz
fn extract_archive(path: &Path, dest: &Path) -> Result<(), String> {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
    if name.ends_with(".zip") {
        unzip(path, dest)
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        untar_gz(path, dest)
    } else {
        // 未知后缀：先试 zip，失败再试 tar.gz
        unzip(path, dest).or_else(|_| untar_gz(path, dest))
    }
}

fn unzip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let f = File::open(zip_path).map_err(|e| crate::i18n::tf(format!("打开安装包失败: {}", e), format!("Failed to open the package: {}", e)))?;
    let mut archive = zip::ZipArchive::new(f).map_err(|e| crate::i18n::tf(format!("安装包损坏: {}", e), format!("Package is corrupt: {}", e)))?;
    for i in 0..archive.len() {
        let mut entry = match archive.by_index(i) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let raw = entry.name().to_string();
        if raw.contains("..") {
            continue;
        }
        let out = dest.join(&raw);
        if entry.is_dir() {
            let _ = fs::create_dir_all(&out);
            continue;
        }
        if let Some(p) = out.parent() {
            let _ = fs::create_dir_all(p);
        }
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        let mut f = File::create(&out).map_err(|e| crate::i18n::tf(format!("解压失败: {}", e), format!("Extraction failed: {}", e)))?;
        f.write_all(&buf).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 下载并安装一个 JDK，返回 java 可执行文件路径。
/// 两个源都会试：国内镜像（清华 TUNA）与官方 Adoptium，谁先成功用谁，
/// 这样即使 GitHub / api.adoptium.net 被拦，也能装上 Java。
pub fn install(app: &Arc<App>, major: u32) -> Result<String, String> {
    app.stage_t(
        format!("查询 Java {} 安装包", major),
        format!("Looking up the Java {} package", major),
    );
    let order: [&str; 2] = match app.config.lock().unwrap().mirror_mode() {
        "mirror" => ["mirror", "official"],
        _ => ["official", "mirror"],
    };
    let root = runtime_dir();
    fs::create_dir_all(&root).map_err(|e| {
        crate::i18n::tf(
            format!("无法创建运行目录: {}", e),
            format!("Cannot create the runtime directory: {}", e),
        )
    })?;

    let mut errors: Vec<String> = Vec::new();
    for kind in order {
        let is_mirror = kind == "mirror";
        let label = if is_mirror { "国内镜像" } else { "官方源" };
        let asset = if is_mirror { asset_mirror(major) } else { asset_for(major) };
        let (name, link, size) = match asset {
            Ok(v) => v,
            Err(e) => {
                errors.push(format!("{}: {}", label, e));
                continue;
            }
        };
        app.log_t(
            format!(
                "Java {} 安装包（{}）：{}{}",
                major,
                label,
                name,
                if size > 0 {
                    format!("（{:.1} MB）", size as f64 / 1048576.0)
                } else {
                    String::new()
                }
            ),
            format!(
                "Java {} package ({}): {}{}",
                major,
                if is_mirror { "mirror" } else { "official" },
                name,
                if size > 0 {
                    format!(" ({:.1} MB)", size as f64 / 1048576.0)
                } else {
                    String::new()
                }
            ),
        );
        let ext = if name.to_lowercase().ends_with(".tar.gz") { "tar.gz" } else { "zip" };
        let pkg_path = root.join(format!("jdk{}-download.{}", major, ext));
        app.stage_t(
            format!("从{}下载 Java {}", label, major),
            format!("Downloading Java {} from {}", major, if is_mirror { "the mirror" } else { "the official source" }),
        );
        if let Err(e) = download_pkg(app, &link, &pkg_path, size) {
            let _ = fs::remove_file(&pkg_path);
            app.log_t(
                format!("{}下载失败，换另一个源重试：{}", label, e),
                format!("{} failed, trying the other source: {}", label, e),
            );
            errors.push(format!("{}: {}", label, e));
            continue;
        }

        let dest = root.join(format!("jdk{}", major));
        let _ = fs::remove_dir_all(&dest);
        app.stage_t("解压 Java 运行环境", "Extracting the Java runtime");
        if let Err(e) = extract_archive(&pkg_path, &dest) {
            let _ = fs::remove_file(&pkg_path);
            let _ = fs::remove_dir_all(&dest);
            errors.push(format!("{}: {}", label, e));
            continue;
        }
        let _ = fs::remove_file(&pkg_path);

        let java = match find_java_in(&dest) {
            Some(j) => j,
            None => {
                let _ = fs::remove_dir_all(&dest);
                errors.push(format!(
                    "{}: {}",
                    label,
                    crate::i18n::t("解压后没有找到 java 可执行文件", "java executable not found after extraction")
                ));
                continue;
            }
        };
        {
            let mut cfg = app.config.lock().unwrap();
            cfg.java_path = java.to_string_lossy().to_string();
            crate::config::save(&cfg);
        }
        let ver = crate::config::java_version(&java.to_string_lossy());
        if let Some(v) = &ver {
            *app.java_ver.lock().unwrap() = Some(v.clone());
            app.log_t(
                format!("Java {} 已就绪（{}）：{}", major, label, v),
                format!("Java {} is ready ({}): {}", major, if is_mirror { "mirror" } else { "official" }, v),
            );
        } else {
            app.log_t(
                format!("Java {} 已解压到 {}（{}）", major, java.display(), label),
                format!("Java {} extracted to {} ({})", major, java.display(), if is_mirror { "mirror" } else { "official" }),
            );
        }
        return Ok(java.to_string_lossy().to_string());
    }

    Err(crate::i18n::tf(
        format!("下载 Java {} 失败，国内镜像和官方源都不可用：{}", major, errors.join("；")),
        format!("Failed to install Java {}; both the mirror and the official source failed: {}", major, errors.join("; ")),
    ))
}
