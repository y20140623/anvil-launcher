//! 模组下载：从 Modrinth 搜索并按当前游戏版本/模组加载器安装单个 mod（含必需依赖）。

use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::config::Config;
use crate::mc;
use crate::state::App;

const API: &str = "https://api.modrinth.com/v2";
const MAX_DEPTH: u32 = 3;

fn agent() -> ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT
        .get_or_init(|| {
            ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(12))
                .timeout_read(Duration::from_secs(90))
                .user_agent("AnvilLauncher/0.1 (launcher)")
                .max_idle_connections_per_host(8)
                .build()
        })
        .clone()
}

fn get_json(url: &str) -> Result<Value, String> {
    match agent().get(url).call() {
        Ok(r) => r
            .into_json::<Value>()
            .map_err(|e| format!("{} 解析失败: {}", url, e)),
        Err(e) => Err(format!("{} 请求失败: {}", url, e)),
    }
}

fn pct(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '[' => "%5B".to_string(),
            ']' => "%5D".to_string(),
            '"' => "%22".to_string(),
            ' ' => "%20".to_string(),
            _ => c.to_string(),
        })
        .collect()
}

/// 从版本 id / json 解析出底层游戏版本号（Fabric 壳版本继承父版本）。
pub fn resolve_game_version(cfg: &Config, version_id: &str) -> String {
    let gd = PathBuf::from(&cfg.game_dir);
    // 版本 json 有两个可能的位置：普通模式在 versions/<id>，实例隔离在 instances/<id>
    let candidates = [
        gd.join("versions").join(version_id).join(format!("{}.json", version_id)),
        crate::mc::instance_dir(cfg, version_id).join(format!("{}.json", version_id)),
    ];
    for p in candidates {
        if let Ok(raw) = fs::read_to_string(p) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                if let Some(g) = v.get("inheritsFrom").and_then(|x| x.as_str()) {
                    return g.to_string();
                }
            }
        }
    }
    // 读不到 json 时从 id 里抠出真正的游戏版本号。
    // "1.21.5-fabric0.16.9" 不能整串丢给 Modrinth，那个游戏版本不存在，会一个文件都筛不出来
    game_from_id(version_id).unwrap_or_else(|| version_id.to_string())
}

/// 从版本 id 里取出像 Minecraft 版本号的那一段（1.21.5 / 26.1 / 1.20.1 …）
fn game_from_id(id: &str) -> Option<String> {
    let chars: Vec<char> = id.chars().collect();
    let mut cands: Vec<String> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let mut j = i;
            let mut dots = 0;
            while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '.') {
                if chars[j] == '.' {
                    dots += 1;
                }
                j += 1;
            }
            let piece: String = chars[i..j].iter().collect();
            let t = piece.trim_end_matches('.').to_string();
            if dots >= 1 && t.len() >= 3 {
                cands.push(t);
            }
            i = j;
            continue;
        }
        i += 1;
    }
    // 优先 1.x / 26.x 这种真正的游戏版本，加载器版本号（0.16.9 / 20.1.4）放后面
    if let Some(c) = cands.iter().find(|c| c.starts_with("1.") || c.starts_with("26.")) {
        return Some(c.clone());
    }
    cands.into_iter().last()
}

/// 根据版本 id 判断模组加载器；识别不出返回 None。
pub fn detect_loader(version_id: &str) -> Option<String> {
    let s = version_id.to_ascii_lowercase();
    if s.contains("fabric") || s.contains("quilt") {
        Some(if s.contains("quilt") { "quilt" } else { "fabric" }.to_string())
    } else if s.contains("neoforge") {
        Some("neoforge".to_string())
    } else if s.contains("forge") {
        Some("forge".to_string())
    } else {
        None
    }
}

fn game_facet(game: &str, loader: &str) -> String {
    pct(&format!("[\"{}\"]", game))
        + "&loaders="
        + &pct(&format!("[\"{}\"]", loader))
}

/// Modrinth 搜索（只按项目类型过滤；不限制游戏版本与加载器，展示全部资源）。
pub fn search(query: &str, _game: &str, _loader: &str, kind: &str) -> Result<Vec<Value>, String> {
    let q = url_encode(query);
    let groups: Vec<String> = vec![format!("[\"project_type:{}\"]", kind)];
    let facets = pct(&format!("[{}]", groups.join(",")));
    let url = format!("{}/search?query={}&facets={}&limit=30", API, q, facets);
    let v = get_json(&url)?;
    let hits = v
        .get("hits")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();
    let out: Vec<Value> = hits
        .into_iter()
        .map(|h| {
            json!({
                "slug": h.get("slug").cloned().unwrap_or(json!("")),
                "title": h.get("title").cloned().unwrap_or(json!("")),
                "description": h.get("description").cloned().unwrap_or(json!("")),
                "downloads": h.get("downloads").cloned().unwrap_or(json!(0)),
                "icon_url": h.get("icon_url").cloned().unwrap_or(json!(null)),
                "author": h.get("author").cloned().unwrap_or(json!("")),
            })
        })
        .collect();
    Ok(out)
}

/// 列出某项目的全部版本，按支持的 MC 版本分组（组内新→旧）。
pub fn list_versions(slug: &str) -> Result<Value, String> {
    let url = format!("{}/project/{}/version", API, slug);
    let versions = get_json(&url)?;
    let arr = versions.as_array().cloned().unwrap_or_default();

    use std::collections::BTreeMap;
    let mut map: BTreeMap<String, Vec<Value>> = BTreeMap::new();

    for v in arr {
        let gvs = v
            .get("game_versions")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        let loaders = v
            .get("loaders")
            .and_then(|x| x.as_array())
            .and_then(|a| {
                Some(
                    a.iter()
                        .filter_map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join("/"),
                )
            })
            .unwrap_or_default();
        let file = find_file(&v);
        let file_obj = file.map(|f| {
            json!({
                "filename": f.get("filename").and_then(|x| x.as_str()).unwrap_or("file"),
                "url": f.get("url").and_then(|x| x.as_str()).unwrap_or(""),
                "size": f.get("size").and_then(|x| x.as_i64()).unwrap_or(0),
            })
        });
        let entry = json!({
            "id": v.get("id").cloned().unwrap_or(json!("")),
            "name": v.get("name").cloned().unwrap_or(json!("")),
            "version": v.get("version_number").cloned().unwrap_or(json!("")),
            "loader": loaders,
            "date": v.get("date_published").cloned().unwrap_or(json!("")),
            "file": file_obj,
        });
        let mut gv_list: Vec<String> = gvs
            .iter()
            .filter_map(|s| s.as_str().map(|x| x.to_string()))
            .collect();
        if gv_list.is_empty() {
            gv_list.push("其他".to_string());
        }
        for gv in gv_list {
            map.entry(gv).or_default().push(entry.clone());
        }
    }

    let groups: Vec<Value> = map
        .into_iter()
        .rev()
        .map(|(g, vs)| json!({ "game_version": g, "versions": vs }))
        .collect();
    Ok(json!({ "ok": true, "groups": groups }))
}

/// 把指定 URL 下载到用户选定的本地路径。
pub fn download_to(url: &str, dest: &Path) -> Result<u64, String> {
    download(url, dest, None)
}

fn url_encode(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
            _ => format!("%{:02X}", c as u32),
        })
        .collect()
}

fn find_file<'a>(pick: &'a Value) -> Option<Value> {
    let files = pick.get("files").and_then(|x| x.as_array())?;
    files
        .iter()
        .find(|f| f.get("primary").and_then(|p| p.as_bool()).unwrap_or(false))
        .or_else(|| files.first())
        .cloned()
}

fn has_sha1(path: &Path, sha1: &str) -> bool {
    if !path.exists() {
        return false;
    }
    mc::sha1_of_file(path).map(|h| h == sha1).unwrap_or(false)
}

fn download(url: &str, dest: &Path, app: Option<&Arc<App>>) -> Result<u64, String> {
    let resp = agent().get(url).call().map_err(|e| format!("下载失败 {}: {}", url, e))?;
    let mut reader = resp.into_reader();
    let tmp = dest.with_extension("part");
    {
        let mut f = File::create(&tmp).map_err(|e| format!("写临时文件失败: {}", e))?;
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = reader.read(&mut buf).map_err(|e| format!("读取出错: {}", e))?;
            if n == 0 {
                break;
            }
            f.write_all(&buf[..n]).map_err(|e| format!("写文件出错: {}", e))?;
            if let Some(a) = app {
                a.add_bytes(n as u64);
            }
        }
    }
    fs::rename(&tmp, dest).map_err(|e| format!("重命名失败: {}", e))?;
    Ok(0)
}

fn install_slug(
    app: &Arc<App>,
    slug: &str,
    game: &str,
    loader: &str,
    depth: u32,
    mods_dir: &Path,
    visited: &mut Vec<String>,
    installed: &mut Vec<String>,
) -> Result<(), String> {
    if visited.iter().any(|s| s == slug) {
        return Ok(());
    }
    visited.push(slug.to_string());

    let url = format!(
        "{}/project/{}/version?game_versions={}",
        API,
        slug,
        game_facet(game, loader)
    );
    let versions = get_json(&url)?;
    let arr = versions.as_array().cloned().unwrap_or_default();
    if arr.is_empty() {
        if depth == 0 {
            return Err(format!(
                "{} 在模组站上没有适配 {} 的 {} 版本",
                slug, game, loader
            ));
        }
        app.log(format!("  · {} 没有适配 {} 的 {} 版本，跳过", slug, game, loader));
        return Ok(());
    }
    let pick = &arr[0];
    let file = match find_file(pick) {
        Some(f) => f,
        None => return Ok(()),
    };
    let dl = file.get("url").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let name = file
        .get("filename")
        .and_then(|x| x.as_str())
        .unwrap_or("mod.jar")
        .to_string();
    let sha1 = file
        .get("hashes")
        .and_then(|h| h.get("sha1"))
        .and_then(|x| x.as_str())
        .unwrap_or("");
    if dl.is_empty() || name.is_empty() {
        return Ok(());
    }

    let dest = mods_dir.join(&name);
    app.add_total(1);
    if sha1.is_empty() || has_sha1(&dest, sha1) {
        app.inc(1);
        app.log(format!("  ✓ {} 已存在", name));
    } else {
        app.stage(format!("下载 {}", name));
        match download(&dl, &dest, Some(app)) {
            Ok(_) => {
                app.inc(1);
                installed.push(name.clone());
                app.log(format!("  ↓ {} 装好了", name));
            }
            Err(e) => {
                app.inc(1);
                app.log(format!("  ✗ {} 下载失败：{}", name, e));
                if depth == 0 {
                    return Err(format!("{} 下载失败：{}", name, e));
                }
            }
        }
    }

    if depth < MAX_DEPTH {
        if let Some(deps) = pick.get("dependencies").and_then(|x| x.as_array()) {
            for d in deps {
                if d.get("dependency_type").and_then(|x| x.as_str()) != Some("required") {
                    continue;
                }
                if let Some(pid) = d.get("project_id").and_then(|x| x.as_str()) {
                    if let Ok(proj) = get_json(&format!("{}/project/{}", API, pid)) {
                        if let Some(s) = proj.get("slug").and_then(|x| x.as_str()) {
                            let _ = install_slug(app, s, game, loader, depth + 1, mods_dir, visited, installed);
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// 按项目类型返回落地目录。
fn target_dir(cfg: &Config, kind: &str) -> PathBuf {
    let root = PathBuf::from(&cfg.game_dir);
    match kind {
        "resourcepack" => root.join("resourcepacks"),
        "shader" => root.join("shaderpacks"),
        "datapack" => newest_save_dir(cfg).join("datapacks"),
        "modpack" => root.join("modpacks"),
        _ => root.join("mods"),
    }
}

/// 存档目录里最新修改的世界；没有存档时回退到游戏目录。
fn newest_save_dir(cfg: &Config) -> PathBuf {
    let saves = PathBuf::from(&cfg.game_dir).join("saves");
    let mut best: Option<PathBuf> = None;
    let mut best_time = std::time::SystemTime::UNIX_EPOCH;
    if let Ok(entries) = fs::read_dir(&saves) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Ok(mt) = p.metadata().and_then(|m| m.modified()) {
                    if mt > best_time {
                        best_time = mt;
                        best = Some(p);
                    }
                }
            }
        }
    }
    best.unwrap_or_else(|| root_dir(cfg))
}

fn root_dir(cfg: &Config) -> PathBuf {
    PathBuf::from(&cfg.game_dir)
}

/// 安装非模组类资源（资源包/光影/数据包/整合包）：只取最新版本文件，不解析依赖。
fn install_nonmod(
    app: &Arc<App>,
    slug: &str,
    game: &str,
    dest: &Path,
    kind_label: &str,
) -> Result<Vec<String>, String> {
    let url = format!(
        "{}/project/{}/version?game_versions={}",
        API,
        slug,
        pct(&format!("[\"{}\"]", game))
    );
    let versions = get_json(&url)?;
    let arr = versions.as_array().cloned().unwrap_or_default();
    if arr.is_empty() {
        app.log(format!("  · {} 没有适配 {} 的版本，跳过", slug, game));
        return Ok(Vec::new());
    }
    let pick = &arr[0];
    let file = match find_file(pick) {
        Some(f) => f,
        None => return Ok(Vec::new()),
    };
    let dl = file.get("url").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let name = file
        .get("filename")
        .and_then(|x| x.as_str())
        .unwrap_or("file.zip")
        .to_string();
    let sha1 = file
        .get("hashes")
        .and_then(|h| h.get("sha1"))
        .and_then(|x| x.as_str())
        .unwrap_or("");
    if dl.is_empty() {
        return Ok(Vec::new());
    }

    fs::create_dir_all(dest).map_err(|e| format!("创建目录失败: {}", e))?;
    let out = dest.join(&name);
    app.add_total(1);
    if sha1.is_empty() || !has_sha1(&out, sha1) {
        app.stage(format!("下载 {}", name));
        match download(&dl, &out, Some(app)) {
            Ok(_) => {
                app.inc(1);
                app.log(format!("  ↓ {} 装好了（{}）", name, kind_label));
            }
            Err(e) => {
                app.inc(1);
                app.log(format!("  ✗ {} 下载失败：{}", name, e));
            }
        }
    } else {
        app.inc(1);
        app.log(format!("  ✓ {} 已存在", name));
    }
    Ok(vec![name])
}

/// 安装指定 slug 的资源；kind 为 mod/resourcepack/shader/datapack/modpack。
pub fn install_one(
    app: &Arc<App>,
    slug: &str,
    version_id: &str,
    kind: &str,
) -> Result<Vec<String>, String> {
    let cfg = app.config.lock().unwrap().clone();
    let game = resolve_game_version(&cfg, version_id);

    // 模组需要加载器并解析依赖
    if kind == "mod" {
        let loader = detect_loader(version_id).ok_or_else(|| {
            "当前版本没有模组加载器：请先在版本库装一个 Fabric 版本（例如 fabric-loader-0.20.1-26.3）"
        })?;
        // 实例隔离时模组要装进该实例自己的 mods，否则隔离就没意义
        let mods_dir = crate::mc::instance_dir(&cfg, version_id).join("mods");
        fs::create_dir_all(&mods_dir).map_err(|e| format!("创建 mods 目录失败: {}", e))?;

        app.stage("查询模组版本");
        app.log(format!("模组 {}：{} / {} → {}", slug, game, loader, mods_dir.display()));

        let mut visited = Vec::new();
        let mut installed = Vec::new();
        install_slug(app, slug, &game, &loader, 0, &mods_dir, &mut visited, &mut installed)?;
        return Ok(installed);
    }

    let dest = target_dir(&cfg, kind);
    app.stage("查询资源版本");
    app.log(format!("{} {}：{} → {}", kind_label(kind), slug, game, dest.display()));
    install_nonmod(app, slug, &game, &dest, kind_label(kind))
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "resourcepack" => "资源包",
        "shader" => "光影包",
        "datapack" => "数据包",
        "modpack" => "整合包",
        _ => "模组",
    }
}
