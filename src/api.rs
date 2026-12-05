use serde_json::{json, Value};

// 界面图标素材。默认嵌 Minecraft 原版贴图（视觉最接近）；关闭 official-art 时
// 改用 assets/fallback/ 里的自绘像素图，像素与色值都不同，但风格一致。
#[cfg(feature = "official-art")]
mod art {
    pub const ICON: &[u8] = include_bytes!("../assets/icon-128.png");
    pub const GRASS: &[u8] = include_bytes!("../assets/grass-block.png");
    pub const CMD: &[u8] = include_bytes!("../assets/cmd-block.png");
    pub const COBBLE: &[u8] = include_bytes!("../assets/cobble-block.png");
    pub const GOLD: &[u8] = include_bytes!("../assets/gold-block.png");
    pub const SIDE: &[u8] = include_bytes!("../web/img/grass_block_side.png");
    pub const TOP: &[u8] = include_bytes!("../web/img/grass_block_top.png");
    pub const AVATAR: &[u8] = include_bytes!("../assets/steve-head.png");
}

#[cfg(not(feature = "official-art"))]
mod art {
    pub const ICON: &[u8] = include_bytes!("../assets/fallback/grass-block.png");
    pub const GRASS: &[u8] = include_bytes!("../assets/fallback/grass-block.png");
    pub const CMD: &[u8] = include_bytes!("../assets/fallback/cmd-block.png");
    pub const COBBLE: &[u8] = include_bytes!("../assets/fallback/cobble-block.png");
    pub const GOLD: &[u8] = include_bytes!("../assets/fallback/gold-block.png");
    pub const SIDE: &[u8] = include_bytes!("../assets/fallback/grass_block_side.png");
    pub const TOP: &[u8] = include_bytes!("../assets/fallback/grass_block_top.png");
    pub const AVATAR: &[u8] = include_bytes!("../assets/fallback/steve-head.png");
}
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::config::{self, Config};
use crate::http::{Reply, Request, Response};
use crate::mc;
use crate::state::App;

/// 内置壁纸：id、显示名、内嵌图片数据
const WALLS: &[(&str, &str, &str, &[u8])] = &[
    ("w1", "樱花水畔", "Sakura Shore", include_bytes!("../assets/walls/w1.jpg")),
    ("w2", "樱花村落", "Sakura Village", include_bytes!("../assets/walls/w2.jpg")),
    ("w3", "樱花山坡", "Sakura Hillside", include_bytes!("../assets/walls/w3.jpg")),
];

fn is_video(ext: &str) -> bool {
    matches!(ext, "mp4" | "webm" | "mov")
}

/// 文件选择框是模态的，连点按钮会叠出好几个框、各自跑一套消息循环，很容易把界面搞死。
/// 用一把锁保证同一时刻只有一个框。
static WALL_PICK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn mime_for(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        _ => "image/jpeg",
    }
}


/// 存档相关的操作要跟着实例走：开了隔离就读写 instances/<版本>/saves
fn saves_cfg(cfg: &Config) -> Config {
    let mut c = cfg.clone();
    if c.isolate && !c.version.is_empty() {
        c.game_dir = crate::mc::instance_dir(cfg, &c.version).to_string_lossy().to_string();
    }
    c
}

pub fn handle(app: &Arc<App>, req: &Request) -> Reply {
    let path = req.path.as_str();
    let method = req.method.as_str();

    // 更新检查结果同步进 state.update：手动点「检查更新」和启动后的自动检查，
    // 首页提示条才能都读到同一份结果。
    if method == "GET" && path == "/api/update/check" {
        let reply = route(app, req);
        if let Reply::Full(r) = &reply {
            if let Ok(v) = serde_json::from_slice::<Value>(&r.body) {
                if v.get("skipped").and_then(|x| x.as_bool()) != Some(true) {
                    *app.update.lock().unwrap() = Some(v);
                }
            }
        }
        return reply;
    }

    route(app, req)
}

fn route(app: &Arc<App>, req: &Request) -> Reply {
    let path = req.path.as_str();
    let method = req.method.as_str();
    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => {
            Reply::Full(Response::html(include_str!("../web/index.html")))
        }
        ("GET", "/favicon.ico") => Reply::Full(Response::new(204, "text/plain", Vec::new())),
        ("GET", "/app.js") => Reply::Full(Response::new(
            200,
            "text/javascript; charset=utf-8",
            include_str!("../web/app.js").as_bytes().to_vec(),
        )),
        ("GET", "/i18n.js") => Reply::Full(Response::new(
            200,
            "text/javascript; charset=utf-8",
            include_str!("../web/i18n.js").as_bytes().to_vec(),
        )),
        ("GET", "/style.css") => Reply::Full(Response::new(
            200,
            "text/css; charset=utf-8",
            include_str!("../web/style.css").as_bytes().to_vec(),
        )),
        ("GET", "/bg.jpg") => Reply::Full(Response::new(
            200,
            "image/jpeg",
            include_bytes!("../assets/bg.jpg").to_vec(),
        )),
        ("GET", "/icon.png") => Reply::Full(Response::new(
            200,
            "image/png",
            art::ICON.to_vec(),
        )),
        ("GET", "/grass.png") => Reply::Full(Response::new(
            200,
            "image/png",
            art::GRASS.to_vec(),
        )),
        ("GET", "/cmd.png") => Reply::Full(Response::new(
            200,
            "image/png",
            art::CMD.to_vec(),
        )),
        ("GET", "/cobble.png") => Reply::Full(Response::new(
            200,
            "image/png",
            art::COBBLE.to_vec(),
        )),
        ("GET", "/gold.png") => Reply::Full(Response::new(
            200,
            "image/png",
            art::GOLD.to_vec(),
        )),
        // 默认头像也走服务端：素材可随 feature 切换，前端不用再内嵌 base64
        ("GET", "/avatar.png") => Reply::Full(Response::new(
            200,
            "image/png",
            art::AVATAR.to_vec(),
        )),
        ("GET", "/img/grass_block_side.png") => Reply::Full(Response::new(
            200,
            "image/png",
            art::SIDE.to_vec(),
        )),
        ("GET", "/img/grass_block_top.png") => Reply::Full(Response::new(
            200,
            "image/png",
            art::TOP.to_vec(),
        )),
        ("GET", "/img/stone.png") => Reply::Full(Response::new(
            200,
            "image/png",
            include_bytes!("../web/img/stone.png").to_vec(),
        )),
        ("GET", "/img/cobblestone.png") => Reply::Full(Response::new(
            200,
            "image/png",
            include_bytes!("../web/img/cobblestone.png").to_vec(),
        )),
        ("GET", "/img/crafting_table_front.png") => Reply::Full(Response::new(
            200,
            "image/png",
            include_bytes!("../web/img/crafting_table_front.png").to_vec(),
        )),
        ("GET", "/img/dirt.png") => Reply::Full(Response::new(
            200,
            "image/png",
            include_bytes!("../web/img/dirt.png").to_vec(),
        )),
        ("GET", "/api/state") => {
            let cfg = app.config.lock().unwrap().clone();
            let installed = mc::scan_installed(&cfg);
            *app.installed.lock().unwrap() = installed.clone();
            let task = app.task.lock().unwrap().clone();
            let java = app.java_ver.lock().unwrap().clone();
            let running = app.child.lock().unwrap().is_some();
            let app_ver = env!("CARGO_PKG_VERSION");
            let meta = if cfg.version.is_empty() {
                json!(null)
            } else {
                match mc::load_version_json(&cfg, &cfg.version) {
                    Some(v) => json!({
                        "id": v.id,
                        "main_class": v.main_class.unwrap_or_default(),
                        "assets": v.assets.unwrap_or_default(),
                        "java": v.java_version.and_then(|j| j.major_version).unwrap_or(0),
                        "libs": v.libraries.len(),
                        "type": v.vtype.unwrap_or_default(),
                    }),
                    None => json!(null),
                }
            };
            let versions = {
                let m = app.manifest.lock().unwrap();
                m.as_ref()
                    .and_then(|v| v.get("versions").and_then(|x| x.as_array()).cloned())
                    .unwrap_or_default()
            };
            let (mem_tot, mem_avail) = crate::win::mem_info();
            let mem_heap = mc::calc_heap(&cfg, mem_tot, mem_avail);
            Reply::Full(Response::json(json!({
                "ok": true,
                "app": {
                    "name": "Anvil Launcher",
                    "version": crate::diag::version_label(),
                    "os": mc::os_name(),
                    "arch": mc::os_arch(),
                    "beta": true,
                    "repo": crate::diag::REPO,
                },
                "config": cfg,
                "installed": installed,
                "versions": versions,
                "task": task,
                "java": java,
                "ram_mb": mem_tot,
                "mem": {
                    "total_mb": mem_tot,
                    "avail_mb": mem_avail,
                    "heap_preview_mb": mem_heap,
                },
                "busy": app.is_busy(),
                "app_version": app_ver,
                "app_version_label": crate::diag::version_label(),
                "update_applied": get_update_applied(),
                "game_running": running,
                "last_exit": app.last_exit.lock().unwrap().clone(),
                "version_meta": meta,
                "account": app.active_account(),
                "accounts": app.accounts.lock().unwrap().clone(),
                "ms": app.ms.lock().unwrap().clone(),
                "update": app.update.lock().unwrap().clone(),
            })))
        }
        ("POST", "/api/config") => {
            let body = match req.json::<Value>() {
                Some(v) => v,
                None => return Reply::Full(Response::err(&crate::i18n::t("请求体不是合法 JSON", "Malformed JSON body"))),
            };
            let cfgv = body.get("config").cloned().unwrap_or(body.clone());
            let mut cfg: Config = match serde_json::from_value(cfgv) {
                Ok(c) => c,
                Err(e) => return Reply::Full(Response::err(&crate::i18n::tf(format!("配置格式错误: {}", e), format!("Invalid config: {}", e)))),
            };
            if cfg.memory_mb < 512 {
                cfg.memory_mb = 512;
            }
            if cfg.memory_mb > 16384 {
                cfg.memory_mb = 16384;
            }
            if cfg.mem_mode != "custom" {
                cfg.mem_mode = "auto".to_string();
            }
            if cfg.mem_reserved_mb < 512 {
                cfg.mem_reserved_mb = 512;
            }
            if cfg.mem_reserved_mb > 8192 {
                cfg.mem_reserved_mb = 8192;
            }
            if !["idle", "below_normal", "normal", "above_normal", "high"]
                .contains(&cfg.process_priority.as_str())
            {
                cfg.process_priority = "normal".to_string();
            }
            if !["auto", "official", "mirror"].contains(&cfg.mirror_mode.as_str()) {
                cfg.mirror_mode = "auto".to_string();
            }
            if cfg.width < 320 || cfg.width > 7680 {
                cfg.width = 854;
            }
            if cfg.height < 240 || cfg.height > 4320 {
                cfg.height = 480;
            }
            // 下载源由测速决定，前端保存设置时不能把它覆盖回去
            {
                let cur = app.config.lock().unwrap();
                cfg.mirror = cur.mirror;
                cfg.mirror_ms_official = cur.mirror_ms_official;
                cfg.mirror_ms_local = cur.mirror_ms_local;
                cfg.mirror_probe_at = cur.mirror_probe_at;
            }
            config::save(&cfg);
            crate::i18n::set_lang(&cfg.lang);
            let installed = mc::scan_installed(&cfg);
            *app.installed.lock().unwrap() = installed.clone();
            let java = config::java_version(&cfg.java_path);
            *app.java_ver.lock().unwrap() = java.clone();
            *app.config.lock().unwrap() = cfg.clone();
            app.log_t(format!("配置已保存（版本 {}，玩家 {}，内存 {}MB）", cfg.version, cfg.player, cfg.memory_mb), format!("config saved (version {}, player {}, memory {}MB)", cfg.version, cfg.player, cfg.memory_mb));
            Reply::Full(Response::json(json!({"ok": true, "java": java, "installed": installed})))
        }
        // ---------- 壁纸 ----------
        ("GET", "/api/walls") => {
            let cfg = app.config.lock().unwrap().clone();
            let items: Vec<Value> = WALLS
                .iter()
                .map(|(id, zh, en, _)| json!({ "id": id, "title": crate::i18n::t(zh, en), "url": format!("/wall/{}", id) }))
                .collect();
            Reply::Full(Response::json(json!({
                "ok": true,
                "current": cfg.wall,
                "custom": cfg.wall_custom,
                "custom_video": is_video(
                    std::path::Path::new(&cfg.wall_custom)
                        .extension()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                ),
                "items": items,
            })))
        }
        ("POST", "/api/wall/set") => {
            let id = req
                .json::<Value>()
                .and_then(|v| v.get("id").and_then(|x| x.as_str()).map(|s| s.to_string()))
                .unwrap_or_default();
            let known = WALLS.iter().any(|(w, _, _, _)| *w == id) || id == "custom";
            if !known {
                return Reply::Full(Response::err(&crate::i18n::t("未知壁纸", "Unknown wallpaper")));
            }
            let mut cfg = app.config.lock().unwrap().clone();
            if id == "custom" && cfg.wall_custom.is_empty() {
                return Reply::Full(Response::err(&crate::i18n::t("还没有选择自定义壁纸", "No custom wallpaper selected")));
            }
            cfg.wall = id.clone();
            config::save(&cfg);
            *app.config.lock().unwrap() = cfg;
            Reply::Full(Response::json(json!({"ok": true, "current": id})))
        }
        ("POST", "/api/wall/pick") => {
            // 选一张本地图片 / 动图 / 视频作为自定义壁纸
            const FILTER: &str =
                "图片与视频 (*.jpg;*.jpeg;*.png;*.webp;*.gif;*.bmp;*.mp4;*.webm;*.mov)\0*.jpg;*.jpeg;*.png;*.webp;*.gif;*.bmp;*.mp4;*.webm;*.mov\0全部文件 (*.*)\0*.*\0\0";
            let _pick_guard = match WALL_PICK_LOCK.try_lock() {
                Ok(g) => g,
                Err(_) => {
                    return Reply::Full(Response::err(&crate::i18n::t(
                        "文件选择框已经打开了，请先关掉它再点",
                        "A file picker is already open, please close it first",
                    )))
                }
            };
            let picked = crate::win::pick_file_dialog(
                FILTER,
                &crate::i18n::t("选择壁纸", "Pick a wallpaper"),
            );
            let src = match picked {
                Some(p) => p,
                None => return Reply::Full(Response::json(json!({"ok": false, "cancelled": true}))),
            };
            let ext = src
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_else(|| "jpg".into());
            // 壁纸会被反复读取和渲染，超过 128MB 的动图/视频既卡又费内存，直接劝退
            if let Ok(meta) = std::fs::metadata(&src) {
                if meta.len() > 128 * 1024 * 1024 {
                    return Reply::Full(Response::err(&crate::i18n::t(
                        "这个文件太大了（超过 128MB），请换一张小一点的图片或视频",
                        "This file is too large (over 128MB). Please pick a smaller image or video",
                    )));
                }
            }
            let dir = config::wall_dir();
            // 清掉旧的自定义壁纸，避免堆积
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    if e.file_name().to_string_lossy().starts_with("custom.") {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
            }
            let name = format!("custom.{}", ext);
            let dst = dir.join(&name);
            if std::fs::copy(&src, &dst).is_err() {
                return Reply::Full(Response::err(&crate::i18n::t("复制壁纸文件失败", "Failed to copy the wallpaper file")));
            }
            let mut cfg = app.config.lock().unwrap().clone();
            cfg.wall = "custom".into();
            cfg.wall_custom = name.clone();
            config::save(&cfg);
            *app.config.lock().unwrap() = cfg.clone();
            app.log_t(format!("壁纸已更换为自定义文件：{}", src.display()), format!("wallpaper changed to custom file: {}", src.display()));
            Reply::Full(Response::json(json!({
                "ok": true,
                "current": "custom",
                "url": "/wall/custom",
                "file": name,
                "video": is_video(&ext),
            })))
        }
        ("GET", p) if p.starts_with("/wall/") => {
            let id = &p[6..];
            if let Some((_, _, _, bytes)) = WALLS.iter().find(|(w, _, _, _)| *w == id) {
                return Reply::Full(Response::new(200, "image/jpeg", bytes.to_vec()));
            }
            if id == "custom" {
                let cfg = app.config.lock().unwrap().clone();
                if cfg.wall_custom.is_empty() {
                    return Reply::Full(Response::new(404, "text/plain", b"no custom wallpaper".to_vec()));
                }
                let path = config::wall_dir().join(&cfg.wall_custom);
                let ext = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("jpg")
                    .to_ascii_lowercase();
                return Reply::Full(serve_wall_file(&path, mime_for(&ext), req.headers.get("range")));
            }
            Reply::Full(Response::new(404, "text/plain", b"not found".to_vec()))
        }
        // ---------- 世界（本地存档） ----------
        ("GET", "/api/saves") => {
            let cfg = app.config.lock().unwrap().clone();
            let list = crate::saves::scan(&saves_cfg(&cfg));
            Reply::Full(Response::json(json!({
                "ok": true,
                "dir": PathBuf::from(&saves_cfg(&cfg).game_dir).join("saves").to_string_lossy(),
                "saves": list,
            })))
        }
        ("GET", "/saves/icon") => {
            let name = query_param(req, "name").unwrap_or_default();
            let cfg = app.config.lock().unwrap().clone();
            match crate::saves::icon_bytes(&saves_cfg(&cfg), &name) {
                Some(b) => Reply::Full(Response::new(200, "image/png", b)),
                None => Reply::Full(Response::new(404, "text/plain", b"no icon".to_vec())),
            }
        }
        ("POST", "/api/saves/import") => {
            const FILTER: &str =
                "世界压缩包 (*.zip)\0*.zip\0全部文件 (*.*)\0*.*\0\0";
            let _pick_guard = match WALL_PICK_LOCK.try_lock() {
                Ok(g) => g,
                Err(_) => {
                    return Reply::Full(Response::err(&crate::i18n::t(
                        "文件选择框已经打开了，请先关掉它再点",
                        "A file picker is already open, please close it first",
                    )))
                }
            };
            let picked = crate::win::pick_file_dialog(
                FILTER,
                &crate::i18n::t("选择要导入的世界包", "Pick a world archive to import"),
            );
            let src = match picked {
                Some(p) => p,
                None => return Reply::Full(Response::json(json!({"ok": false, "cancelled": true}))),
            };
            let cfg = app.config.lock().unwrap().clone();
            match crate::saves::import_zip(&saves_cfg(&cfg), &src) {
                Ok(name) => {
                    app.log_t(
                        format!("导入世界成功：{}", name),
                        format!("world imported: {}", name),
                    );
                    Reply::Full(Response::json(json!({"ok": true, "folder": name})))
                }
                Err(e) => Reply::Full(Response::err(&e)),
            }
        }
        ("POST", "/api/saves/backup") => {
            let name = body_str(req, "name");
            let cfg = app.config.lock().unwrap().clone();
            match crate::saves::backup(&saves_cfg(&cfg), &name) {
                Ok(path) => {
                    app.log_t(format!("世界已备份：{}", path), format!("world backed up: {}", path));
                    Reply::Full(Response::json(json!({"ok": true, "path": path})))
                }
                Err(e) => Reply::Full(Response::err(&e)),
            }
        }
        ("POST", "/api/saves/rename") => {
            let name = body_str(req, "name");
            let to = body_str(req, "to");
            let cfg = app.config.lock().unwrap().clone();
            match crate::saves::rename(&saves_cfg(&cfg), &name, &to) {
                Ok(new_name) => Reply::Full(Response::json(json!({"ok": true, "folder": new_name}))),
                Err(e) => Reply::Full(Response::err(&e)),
            }
        }
        ("POST", "/api/saves/delete") => {
            let name = body_str(req, "name");
            let cfg = app.config.lock().unwrap().clone();
            match crate::saves::delete(&saves_cfg(&cfg), &name) {
                Ok(()) => {
                    app.log_t(format!("已删除存档：{}", name), format!("world deleted: {}", name));
                    Reply::Full(Response::json(json!({"ok": true})))
                }
                Err(e) => Reply::Full(Response::err(&e)),
            }
        }
        ("POST", "/api/saves/open") => {
            let name = body_str(req, "name");
            let cfg = app.config.lock().unwrap().clone();
            let base = PathBuf::from(&cfg.game_dir).join("saves");
            let p = if name.trim().is_empty() {
                let _ = std::fs::create_dir_all(&base);
                base.clone()
            } else if crate::saves::safe_name(&name) {
                base.join(&name)
            } else {
                return Reply::Full(Response::err(&crate::i18n::t("名字不合法", "Invalid name")));
            };
            if !p.is_dir() {
                return Reply::Full(Response::err(&crate::i18n::t("目录不存在", "Folder not found")));
            }
            open_path(&p.to_string_lossy());
            Reply::Full(Response::json(json!({"ok": true})))
        }
        ("GET", "/api/installed") => {
            let cfg = app.config.lock().unwrap().clone();
            let root = mc::game_dir(&cfg);
            let mut items: Vec<Value> = Vec::new();
            for id in mc::scan_installed(&cfg) {
                let dir = root.join("versions").join(&id);
                let jf = dir.join(format!("{}.json", id));
                let raw = std::fs::read_to_string(&jf)
                    .ok()
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok());
                let mut vtype = String::from("release");
                let mut base = String::new();
                if let Some(v) = &raw {
                    if let Some(t) = v.get("type").and_then(|x| x.as_str()) {
                        vtype = t.to_string();
                    }
                    base = v
                        .get("inheritsFrom")
                        .and_then(|x| x.as_str())
                        .or_else(|| v.get("id").and_then(|x| x.as_str()))
                        .unwrap_or("")
                        .to_string();
                }
                let lower = id.to_lowercase();
                let loader = if lower.contains("neoforge") {
                    "neoforge"
                } else if lower.contains("forge") {
                    "forge"
                } else if lower.contains("quilt") {
                    "quilt"
                } else if lower.contains("fabric") {
                    "fabric"
                } else if lower.contains("optifine") {
                    "optifine"
                } else {
                    "vanilla"
                };
                let size = crate::saves::dir_size(&dir);
                let mtime = std::fs::metadata(&jf)
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                items.push(json!({
                    "id": id,
                    "type": vtype,
                    "base": base,
                    "loader": loader,
                    "size": size,
                    "mtime": mtime,
                    "current": id == cfg.version,
                }));
            }
            Reply::Full(Response::json(json!({"ok": true, "installed": items})))
        }
        ("POST", "/api/versions/open") => {
            let name = body_str(req, "name");
            let cfg = app.config.lock().unwrap().clone();
            let base = PathBuf::from(&cfg.game_dir).join("versions");
            let p = if name.trim().is_empty() {
                base.clone()
            } else if crate::saves::safe_name(&name) {
                base.join(&name)
            } else {
                return Reply::Full(Response::err(&crate::i18n::t(
                    "版本名非法",
                    "Invalid version name",
                )));
            };
            if !p.exists() {
                return Reply::Full(Response::err(&crate::i18n::t(
                    "版本目录不存在",
                    "Version folder not found",
                )));
            }
            open_path(&p.to_string_lossy());
            Reply::Full(Response::json(json!({"ok": true})))
        }
        ("GET", "/api/versions") => {
            let installed = mc::scan_installed(&app.config.lock().unwrap());
            let force = req.query.contains("refresh=1");
            if force {
                *app.manifest.lock().unwrap() = None;
            }
            match mc::manifest_versions(app) {
                Ok(list) => {
                    let items: Vec<Value> = list
                        .into_iter()
                        .map(|v| {
                            let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
                            let prefix = format!("{}-", id);
                            let local = installed
                                .iter()
                                .find(|i| **i == id || i.starts_with(&prefix));
                            json!({
                                "id": id.clone(),
                                "type": v.get("type").cloned().unwrap_or(json!("release")),
                                "releaseTime": v.get("releaseTime").cloned().unwrap_or(json!("")),
                                "installed": local.is_some(),
                                "localId": local.cloned().unwrap_or_default(),
                            })
                        })
                        .collect();
                    Reply::Full(Response::json(json!({"ok": true, "versions": items})))
                }
                Err(e) => Reply::Full(Response::err(&crate::i18n::tf(format!("获取版本清单失败: {}", e), format!("Failed to fetch the version list: {}", e)))),
            }
        }
        ("POST", "/api/install") => {
            if app.is_busy() {
                return Reply::Full(Response::err(&crate::i18n::t("已有任务在进行中", "Another task is already running")));
            }
            let body = req.json::<Value>().unwrap_or(json!({}));
            let id = body
                .get("version")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if id.is_empty() {
                return Reply::Full(Response::err(&crate::i18n::t("未指定版本", "No version specified")));
            }
            {
                let mut cfg = app.config.lock().unwrap();
                cfg.version = id.clone();
                config::save(&cfg);
            }
            app.set_busy(true);
            app.begin("install");
            let app2 = app.clone();
            thread::spawn(move || {
                let r = mc::install(&app2, &id);
                match r {
                    Ok(_) => {
                        let installed = mc::scan_installed(&app2.config.lock().unwrap());
                        *app2.installed.lock().unwrap() = installed;
                        app2.finish(true, None);
                    }
                    Err(e) => {
                        app2.log_t(format!("安装失败：{}", e), format!("Install failed: {}", e));
                        app2.finish(false, Some(e));
                    }
                }
                app2.set_busy(false);
            });
            Reply::Full(Response::json(json!({"ok": true, "started": true})))
        }
        // ---------- 下载节点（自动测速） ----------
        ("GET", "/api/mirror") => {
            let cfg = app.config.lock().unwrap().clone();
            Reply::Full(Response::json(json!({
                "ok": true,
                "mirror": cfg.mirror,
                "official_ms": cfg.mirror_ms_official,
                "local_ms": cfg.mirror_ms_local,
                "at": cfg.mirror_probe_at,
                "source": if cfg.mirror { "bmclapi" } else { "official" },
            })))
        }
        ("POST", "/api/mirror/probe") => {
            let p = crate::mirror::apply(app);
            Reply::Full(Response::json(json!({
                "ok": true,
                "mirror": p.use_mirror,
                "official_ms": p.official_ms.unwrap_or(0),
                "local_ms": p.mirror_ms.unwrap_or(0),
                "source": if p.use_mirror { "bmclapi" } else { "official" },
            })))
        }
        // ---------- Java 运行时 ----------
        ("GET", "/api/java/runtimes") => {
            let cfg = app.config.lock().unwrap().clone();
            let locals = crate::java::local_runtimes();
            Reply::Full(Response::json(json!({
                "ok": true,
                "current": cfg.java_path,
                "version": config::java_version(&cfg.java_path),
                "runtimes": locals,
                "candidates": config::java_candidates(&cfg.game_dir),
            })))
        }
        ("POST", "/api/java/install") => {
            if app.is_busy() {
                return Reply::Full(Response::err(&crate::i18n::t("已有任务在进行中", "Another task is already running")));
            }
            let body = req.json::<Value>().unwrap_or(json!({}));
            let major = body.get("major").and_then(|v| v.as_u64()).unwrap_or(21) as u32;
            app.begin("java");
            app.set_busy(true);
            let app2 = app.clone();
            thread::spawn(move || {
                match crate::java::install(&app2, major) {
                    Ok(p) => {
                        app2.finish(true, None);
                        app2.log_t(format!("Java {} 安装完成：{}", major, p), format!("Java {} installed: {}", major, p));
                    }
                    Err(e) => {
                        app2.log_t(format!("Java 安装失败：{}", e), format!("Java install failed: {}", e));
                        app2.finish(false, Some(e));
                    }
                }
                app2.set_busy(false);
            });
            Reply::Full(Response::json(json!({"ok": true, "started": true})))
        }
        // ---------- 模组加载器 ----------
        ("GET", "/api/loader/list") => {
            let mc = query_param(req, "mc").unwrap_or_default();
            let kind = query_param(req, "kind").unwrap_or_else(|| "fabric".into());
            if mc.is_empty() {
                return Reply::Full(Response::err(&crate::i18n::t("缺少游戏版本", "Missing game version")));
            }
            match crate::loader::list(&mc, &kind) {
                Ok(v) => Reply::Full(Response::json(v)),
                Err(e) => Reply::Full(Response::err(&e)),
            }
        }
        ("GET", "/api/loader/installed") => {
            let cfg = app.config.lock().unwrap().clone();
            Reply::Full(Response::json(json!({"ok": true, "loaders": crate::loader::installed_loaders(&cfg)})))
        }
        ("POST", "/api/loader/install") => {
            if app.is_busy() {
                return Reply::Full(Response::err(&crate::i18n::t("已有任务在进行中", "Another task is already running")));
            }
            let body = req.json::<Value>().unwrap_or(json!({}));
            let mc = body.get("mc").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let kind = body.get("kind").and_then(|v| v.as_str()).unwrap_or("fabric").to_string();
            let ver = body.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if mc.is_empty() || ver.is_empty() {
                return Reply::Full(Response::err(&crate::i18n::t("请选择游戏版本和加载器版本", "Choose a game version and a loader version")));
            }
            app.begin("loader");
            app.set_busy(true);
            let app2 = app.clone();
            thread::spawn(move || {
                match crate::loader::install(&app2, &mc, &kind, &ver) {
                    Ok(id) => {
                        let mut cfg = app2.config.lock().unwrap().clone();
                        cfg.version = id.clone();
                        config::save(&cfg);
                        *app2.config.lock().unwrap() = cfg;
                        let installed = mc::scan_installed(&app2.config.lock().unwrap());
                        *app2.installed.lock().unwrap() = installed;
                        app2.finish(true, None);
                        app2.log_t(format!("加载器安装完成：{}", id), format!("Loader installed: {}", id));
                    }
                    Err(e) => {
                        app2.log_t(format!("加载器安装失败：{}", e), format!("Loader install failed: {}", e));
                        app2.finish(false, Some(e));
                    }
                }
                app2.set_busy(false);
            });
            Reply::Full(Response::json(json!({"ok": true, "started": true})))
        }
        // ---------- 崩溃归类 ----------
        ("GET", "/api/crash") => {
            let cfg = app.config.lock().unwrap().clone();
            let version = query_param(req, "version").unwrap_or_else(|| cfg.version.clone());
            let exit_code = query_param(req, "exit").and_then(|s| s.parse::<i64>().ok());
            Reply::Full(Response::json(crate::crash::analyze(&cfg, &version, exit_code)))
        }
        // 一键修复崩溃：补前置模组 / 装 Java / 补全游戏文件
        ("POST", "/api/crash/fix") => {
            if app.is_busy() {
                return Reply::Full(Response::err(&crate::i18n::t("已有任务在进行中", "Another task is already running")));
            }
            let cfg = app.config.lock().unwrap().clone();
            let body = req.json::<Value>().unwrap_or(json!({}));
            let version = body
                .get("version")
                .and_then(|v| v.as_str())
                .unwrap_or(&cfg.version)
                .to_string();
            let fix = body
                .get("fix")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let mods: Vec<String> = body
                .get("mods")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                .unwrap_or_default();
            if fix.is_empty() {
                return Reply::Full(Response::err(&crate::i18n::t(
                    "这个错误没有一键修复，按下面的步骤手动处理",
                    "This error has no auto-fix — follow the steps manually",
                )));
            }
            app.set_busy(true);
            app.begin("mod");
            let app2 = app.clone();
            thread::spawn(move || {
                let r: Result<String, String> = match fix.as_str() {
                    "deps" => {
                        if mods.is_empty() {
                            Err(crate::i18n::t(
                                "日志里没识别出缺哪个模组，请手动补前置",
                                "Couldn't identify the missing mod in the log — install it manually",
                            ))
                        } else {
                            let mut ok: Vec<String> = Vec::new();
                            let mut errs: Vec<String> = Vec::new();
                            for m in &mods {
                                match crate::modpack::install_one(&app2, m, &version, "mod") {
                                    Ok(list) => ok.extend(list),
                                    Err(e) => errs.push(format!("{}: {}", m, e)),
                                }
                            }
                            if ok.is_empty() {
                                Err(if errs.is_empty() {
                                    crate::i18n::t(
                                        "没找到能装的版本：模组下载站上没有适配当前游戏版本的构建，可能要手动下载",
                                        "No matching build on the mod site for this game version — download it manually",
                                    )
                                } else {
                                    errs.join(" / ")
                                })
                            } else {
                                Ok(crate::i18n::tf(
                                    format!("已补上：{}", ok.join("、")),
                                    format!("Installed: {}", ok.join(", ")),
                                ))
                            }
                        }
                    }
                    "java" => {
                        let major = java_major_of(&cfg, &version);
                        crate::java::install(&app2, major)
                            .map(|_| crate::i18n::t("Java 已装好并自动切换", "Java installed and selected"))
                    }
                    "complete" => crate::mc::install(&app2, &version)
                        .map(|_| crate::i18n::t("游戏文件已补全", "Game files verified and completed")),
                    _ => Err(crate::i18n::t("未知的修复类型", "Unknown fix type")),
                };
                match r {
                    Ok(msg) => {
                        app2.log(msg);
                        app2.finish(true, None);
                    }
                    Err(e) => {
                        app2.log_t(format!("一键修复失败：{}", e), format!("Auto-fix failed: {}", e));
                        app2.finish(false, Some(e));
                    }
                }
                app2.set_busy(false);
            });
            Reply::Full(Response::json(json!({"ok": true, "started": true})))
        }
        ("POST", "/api/launch") => {
            if app.is_busy() {
                return Reply::Full(Response::err(&crate::i18n::t("已有任务在进行中", "Another task is already running")));
            }
            if app.child.lock().unwrap().is_some() {
                return Reply::Full(Response::err(&crate::i18n::t("游戏已经在运行了", "The game is already running")));
            }
            let cfg = app.config.lock().unwrap().clone();
            let body = req.json::<Value>().unwrap_or(json!({}));
            let id = body
                .get("version")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| cfg.version.clone());
            if id.is_empty() {
                return Reply::Full(Response::err(&crate::i18n::t("请选择一个版本", "Please choose a version")));
            }
            // 兜底：配置里写了不存在的版本时，直接给出人话报错，而不是让启动流程抛出异常（BUG-04）
            if !mc::scan_installed(&cfg).iter().any(|i| i == &id) {
                return Reply::Full(Response::err(&crate::i18n::t(
                    "这个版本没有安装：找不到对应的版本目录，请先在「下载」里装好再启动",
                    "This version is not installed: no such version folder. Install it on the Download page first",
                )));
            }
            app.begin("launch");
            app.set_busy(true);
            let app2 = app.clone();
            thread::spawn(move || {
                let r = mc::launch(&app2, &id, &cfg);
                match r {
                    Ok(_) => app2.finish(true, None),
                    Err(e) => {
                        app2.log_t(format!("启动失败：{}", e), format!("Launch failed: {}", e));
                        app2.finish(false, Some(e));
                    }
                }
                app2.set_busy(false);
            });
            Reply::Full(Response::json(json!({"ok": true, "started": true})))
        }
        ("GET", "/api/mods") => {
            let cfg = app.config.lock().unwrap().clone();
            let version_id = query_param(req, "version").unwrap_or_else(|| cfg.version.clone());
            if version_id.is_empty() {
                return Reply::Full(Response::err(&crate::i18n::t("请先在首页选择一个版本", "Please choose a version on the Home page first")));
            }
            let kind = query_param(req, "kind").unwrap_or_else(|| "mod".to_string());
            let loader = crate::modpack::detect_loader(&version_id).unwrap_or_default();
            let game = crate::modpack::resolve_game_version(&cfg, &version_id);
            let q = query_param(req, "query").unwrap_or_default();
            match crate::modpack::search(&q, &game, &loader, &kind) {
                Ok(mods) => Reply::Full(Response::json(json!({
                    "ok": true, "mods": mods, "game": game, "loader": loader, "kind": kind
                }))),
                Err(e) => Reply::Full(Response::err(&e)),
            }
        }
        ("POST", "/api/mod/install") => {
            if app.is_busy() {
                return Reply::Full(Response::err(&crate::i18n::t("已有任务在进行中", "Another task is already running")));
            }
            let body = req.json::<Value>().unwrap_or(json!({}));
            let slug = body
                .get("slug")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let mut version_id = body
                .get("version")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_default();
            if version_id.is_empty() {
                version_id = app.config.lock().unwrap().version.clone();
            }
            let kind = body
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("mod")
                .to_string();
            if slug.is_empty() || version_id.is_empty() {
                return Reply::Full(Response::err(&crate::i18n::t("缺少资源或版本参数", "Missing resource or version parameter")));
            }
            app.begin("mod");
            app.set_busy(true);
            let app2 = app.clone();
            thread::spawn(move || {
                match crate::modpack::install_one(&app2, &slug, &version_id, &kind) {
                    Ok(_) => app2.finish(true, None),
                    Err(e) => {
                        app2.log_t(format!("模组安装失败：{}", e), format!("Mod install failed: {}", e));
                        app2.finish(false, Some(e));
                    }
                }
                app2.set_busy(false);
            });
            Reply::Full(Response::json(json!({"ok": true, "started": true})))
        }
        ("GET", "/api/mod/versions") => {
            let slug = query_param(req, "slug").unwrap_or_default();
            if slug.is_empty() {
                return Reply::Full(Response::err(&crate::i18n::t("缺少 slug", "Missing slug")));
            }
            match crate::modpack::list_versions(&slug) {
                Ok(v) => Reply::Full(Response::json(v)),
                Err(e) => Reply::Full(Response::err(&e)),
            }
        }
        ("POST", "/api/mod/save-file") => {
            let body = req.json::<Value>().unwrap_or(json!({}));
            let url = body
                .get("url")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let filename = body
                .get("filename")
                .and_then(|x| x.as_str())
                .unwrap_or("download")
                .to_string();
            if url.is_empty() {
                return Reply::Full(Response::err(&crate::i18n::t("缺少下载地址", "Missing download URL")));
            }
            match crate::win::save_as_dialog(&filename) {
                Some(dest) => match crate::modpack::download_to(&url, &dest) {
                    Ok(_) => Reply::Full(Response::json(json!({
                        "ok": true, "path": dest.to_string_lossy()
                    }))),
                    Err(e) => Reply::Full(Response::err(&e)),
                },
                None => Reply::Full(Response::json(json!({ "ok": false, "cancelled": true }))),
            }
        }
        ("POST", "/api/mem/optimize") => {
            let before = crate::win::mem_info();
            let (n, freed) = crate::win::optimize_memory();
            let after = crate::win::mem_info();
            app.log(format!(
                "内存优化：处理 {} 个进程，可用内存 {} MB → {} MB",
                n, before.1, after.1
            ));
            Reply::Full(Response::json(json!({
                "ok": true,
                "processed": n,
                "freed_mb": freed,
                "total_mb": after.0,
                "avail_mb": after.1,
            })))
        }
        ("POST", "/api/kill") => {
            let mut slot = app.child.lock().unwrap();
            if let Some(c) = slot.as_mut() {
                let _ = c.kill();
                app.log("已请求结束游戏进程");
                Reply::Full(Response::json(json!({"ok": true})))
            } else {
                Reply::Full(Response::err(&crate::i18n::t("没有正在运行的游戏", "No game is running")))
            }
        }
        ("POST", "/api/open") => {
            let body = req.json::<Value>().unwrap_or(Value::Null);
            // 可选：传 url 时用系统默认浏览器打开外部链接（内嵌 WebView 内 window.open 不可靠）
            if let Some(url) = body.get("url").and_then(|u| u.as_str()) {
                if url.starts_with("http://") || url.starts_with("https://") {
                    open_path(url);
                    return Reply::Full(Response::json(json!({"ok": true, "url": url})));
                }
            }
            let cfg = app.config.lock().unwrap().clone();
            let target = body
                .get("target")
                .and_then(|t| t.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| "game".into());
            let dir = match target.as_str() {
                "logs" => std::path::PathBuf::from(&cfg.game_dir).join("logs"),
                "update" => crate::config::exe_dir().join("update"),
                _ => std::path::PathBuf::from(&cfg.game_dir),
            };
            let _ = std::fs::create_dir_all(&dir);
            open_path(&dir.to_string_lossy());
            Reply::Full(Response::json(json!({"ok": true, "path": dir.to_string_lossy()})))
        }
        ("POST", "/api/detect_java") => {
            let game_dir = app.config.lock().unwrap().game_dir.clone();
            let found: Vec<Value> = detect_java_candidates(&game_dir)
                .into_iter()
                .map(|p| {
                    let ver = config::java_version(&p);
                    json!({"path": p, "version": ver})
                })
                .collect();
            Reply::Full(Response::json(json!({"ok": true, "candidates": found})))
        }
        ("GET", "/api/logs") => {
            // 带 tail=N 时返回纯文本（一行一条），供前端在 SSE 不可用时轮询用
            let tail_n = req.query.split('&').find_map(|p| {
                p.strip_prefix("tail=").and_then(|v| v.parse::<usize>().ok())
            });
            if let Some(n) = tail_n {
                let logs = app.logs.lock().unwrap();
                let skip = logs.len().saturating_sub(n);
                let text = logs[skip..].join("\n");
                return Reply::Full(Response::text(&text));
            }
            let (rx, snap) = app.subscribe();
            Reply::EventStream(rx, snap)
        }
        ("GET", "/api/update/progress") => {
            let p = upd_prog_get();
            let v = match p {
                Some(p) => json!({
                    "ok": true,
                    "running": p.running,
                    "stage": p.stage,
                    "done": p.done,
                    "total": p.total,
                    "bytes": p.bytes,
                    "sha256": p.sha,
                    "version": p.version,
                    "verified": p.verified,
                    "error": p.err,
                }),
                None => json!({ "ok": true, "running": false, "stage": "idle", "done": 0, "total": 0 }),
            };
            Reply::Full(Response::json(v))
        }
        ("GET", "/api/update/check") => {
            // 统一交给 update::check：清单 → GitHub Releases（含预发布）→ 兜底，
            // 避免这里和历史逻辑各判一套、结果对不上。
            Reply::Full(Response::json(crate::update::check(&app)))
        }
        ("POST", "/api/update/download") => {
            let cfg = app.config.lock().unwrap().clone();
            let src = cfg.update_repo.trim().to_string();
            if src.is_empty() {
                return Reply::Full(Response::err(&crate::i18n::t(
                    "先在设置里填更新地址",
                    "Set an update source in Settings first",
                )));
            }
            // 1) 解析清单：拿到下载直链、期望的 sha256、版本号
            let mut dl = String::new();
            let mut want_sha = String::new();
            let mut want_ver = String::new();
            let mut want_bytes: u64 = 0;
            let mut want_mirrors: Vec<String> = Vec::new();
            if src.starts_with("http://") || src.starts_with("https://") {
                let r = ureq::get(&src)
                    .set("User-Agent", "AnvilLauncher")
                    .timeout(std::time::Duration::from_secs(10))
                    .call();
                match r {
                    Ok(r) => {
                        let v: Value = r.into_json().unwrap_or(Value::Null);
                        dl = v.get("url").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        want_sha = v
                            .get("sha256")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_ascii_lowercase();
                        want_bytes = v.get("size").and_then(|x| x.as_u64()).unwrap_or(0);
                        // 清单可以带 mirrors：[前缀, ...]，客户端不重发就能换线路
                        if let Some(list) = v.get("mirrors").and_then(|x| x.as_array()) {
                            want_mirrors = list
                                .iter()
                                .filter_map(|x| x.as_str())
                                .map(|s| s.trim().to_string())
                                .filter(|s| s.starts_with("http"))
                                .collect();
                        }
                        want_ver = v
                            .get("version")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .trim_start_matches('v')
                            .to_string();
                    }
                    Err(e) => {
                        return Reply::Full(Response::err(&crate::i18n::tf(
                            format!("拉取清单失败：{}", e),
                            format!("Failed to fetch manifest: {}", e),
                        )))
                    }
                }
            } else {
                // owner/repo：从最新 Release 里挑第一个 exe 资产
                let api = format!("https://api.github.com/repos/{}/releases?per_page=20", src);
                let r = ureq::get(&api)
                    .set("User-Agent", "AnvilLauncher")
                    .set("Accept", "application/vnd.github+json")
                    .timeout(std::time::Duration::from_secs(10))
                    .call();
                match r {
                    Ok(r) => {
                        let v: Value = r.into_json().unwrap_or(Value::Null);
                        // 只发 Pre-release 的项目，releases/latest 会指到很早的正式版，
                        // 所以从最近 20 条里挑版本号最大的那条来下载。
                        let empty: Vec<Value> = Vec::new();
                        let rels = v.as_array().unwrap_or(&empty);
                        let mut best: Option<&Value> = None;
                        let mut best_ver = String::new();
                        for rel in rels {
                            if rel.get("draft").and_then(|x| x.as_bool()).unwrap_or(false) {
                                continue;
                            }
                            let ver = rel
                                .get("tag_name")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .trim_start_matches('v')
                                .to_string();
                            if ver.is_empty() {
                                continue;
                            }
                            if best.is_none() || crate::update::vnewer(&ver, &best_ver) {
                                best_ver = ver;
                                best = Some(rel);
                            }
                        }
                        want_ver = best_ver;
                        if let Some(list) = best.and_then(|r| r.get("assets")).and_then(|a| a.as_array()) {
                            if let Some(a) = list.iter().find(|a| {
                                a.get("name")
                                    .and_then(|n| n.as_str())
                                    .map(|n| n.to_lowercase().ends_with(".exe"))
                                    .unwrap_or(false)
                            }) {
                                dl = a
                                    .get("browser_download_url")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                // 新版 GitHub API 会带 digest，形如 sha256:xxxx
                                want_bytes = a.get("size").and_then(|x| x.as_u64()).unwrap_or(0);
                                want_sha = a
                                    .get("digest")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("")
                                    .trim_start_matches("sha256:")
                                    .to_ascii_lowercase();
                            }
                        }
                    }
                    Err(e) => {
                        return Reply::Full(Response::err(&crate::i18n::tf(
                            format!("读取 Release 失败：{}", e),
                            format!("Failed to read releases: {}", e),
                        )))
                    }
                }
            }
            if dl.is_empty() || !(dl.starts_with("http://") || dl.starts_with("https://")) {
                return Reply::Full(Response::err(&crate::i18n::t(
                    "清单里没有可用的下载地址（url 字段）",
                    "No downloadable url in the manifest",
                )));
            }

            // 2) 后台线程下载，接口立刻返回。
            //    整个下载在这台机器上可能要几分钟（GitHub 镜像只有十几 KB/s），
            //    同步接口会让前端 fetch 先超时，用户看到的就是「点了一键更新就报错/卡住」。
            {
                let mut g = UPDATE_PROG.lock().unwrap();
                if g.as_ref().map(|p| p.running).unwrap_or(false) {
                    return Reply::Full(Response::err(&crate::i18n::t(
                        "已经在下载了，请稍候",
                        "A download is already running, please wait",
                    )));
                }
                *g = Some(UpdProg {
                    running: true,
                    done: file_len(crate::config::exe_dir().join("update").join("AnvilLauncher-new.exe").as_path()),
                    total: want_bytes,
                    stage: "download".to_string(),
                    ok: false,
                    err: String::new(),
                    version: want_ver.clone(),
                    bytes: 0,
                    sha: String::new(),
                    verified: false,
                });
            }
            let dl2 = dl.clone();
            let sha2 = want_sha.clone();
            let ver2 = want_ver.clone();
            let mirrors2 = want_mirrors.clone();
            std::thread::spawn(move || {
                let dir = crate::config::exe_dir().join("update");
                let _ = std::fs::create_dir_all(&dir);
                let tmp = dir.join("AnvilLauncher-new.exe");
                // 注意：这里绝不删除半截文件，断点续传全靠它
                // （之前每点一次都 remove_file，等于每次从 0 开始，慢到像卡死）
                // 没有半截文件时走「竞速选源 + 多连接分段」——国内没梯子时这一步决定
                // 是 10 秒还是 2 分钟；已经有半截文件就走老的单连接续传，不浪费已下的部分。
                let got = if file_len(&tmp) == 0 {
                    crate::fastdl::download(&dl2, &mirrors2, &tmp, &sha2, want_bytes, &|d, t| {
                        upd_prog_bytes(d, t)
                    })
                    .or_else(|e0| {
                        curl_download_prog(&dl2, &tmp, &sha2, want_bytes)
                            .map_err(|e1| format!("{}；{}", e0, e1))
                    })
                } else {
                    curl_download_prog(&dl2, &tmp, &sha2, want_bytes)
                }
                .or_else(|e1| {
                    ureq_download(&dl2, &tmp).map_err(|e2| format!("{}；内置下载也失败：{}", e1, e2))
                });
                match got {
                    Ok((n, sha)) => {
                        if !sha2.is_empty() && sha2 != sha {
                            let _ = std::fs::remove_file(&tmp);
                            upd_prog_finish(
                                false,
                                crate::i18n::t(
                                    "校验不通过：下载的文件不完整或被改动过，已删除，请重试",
                                    "Checksum mismatch: the file was altered or truncated; deleted, please retry",
                                )
                                .to_string(),
                                n,
                                sha,
                                true,
                            );
                        } else if n == 0 {
                            let _ = std::fs::remove_file(&tmp);
                            upd_prog_finish(
                                false,
                                crate::i18n::t("下载到的文件是空的，请重试", "Downloaded file is empty, please retry")
                                    .to_string(),
                                0,
                                sha,
                                false,
                            );
                        } else {
                            // 版本号写成标记文件，下次启动时由程序自己替换
                            let _ = std::fs::write(dir.join("version.txt"), &ver2);
                            upd_prog_finish(true, String::new(), n, sha, !sha2.is_empty());
                        }
                    }
                    Err(e) => upd_prog_finish(false, e, file_len(&tmp), String::new(), false),
                }
            });
            Reply::Full(Response::json(json!({
                "ok": true,
                "started": true,
                "version": want_ver,
                "total": want_bytes,
            })))
        }
        ("GET", "/api/feedback") => {
            Reply::Full(Response::json(json!({
                "ok": true,
                "report": crate::diag::report(app),
                "version": crate::diag::version_label(),
                "repo": crate::diag::REPO,
            })))
        }
        ("POST", "/api/feedback/pack") => {
            match crate::diag::pack(app) {
                Ok(p) => {
                    if let Some(dir) = p.parent() {
                        open_path(&dir.to_string_lossy());
                    }
                    app.log_t(
                        format!("诊断文件已生成：{}", p.display()),
                        format!("Diagnostics written to {}", p.display()),
                    );
                    Reply::Full(Response::json(json!({"ok": true, "path": p.to_string_lossy()})))
                }
                Err(e) => Reply::Full(Response::err(&crate::i18n::tf(
                    format!("生成诊断文件失败: {}", e),
                    format!("Failed to write diagnostics: {}", e),
                ))),
            }
        }
        ("POST", "/api/clear_logs") => {
            app.logs.lock().unwrap().clear();
            Reply::Full(Response::json(json!({"ok": true})))
        }
        ("POST", "/api/ms/start") => {
            {
                let cur = app.ms.lock().unwrap();
                if cur.state == "waiting" {
                    return Reply::Full(Response::err(&crate::i18n::t("登录流程正在进行中，请稍候", "A sign-in is already in progress, please wait")));
                }
            }
            let app2 = app.clone();
            thread::spawn(move || {
                let cfg = app2.config.lock().unwrap().clone();
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                match crate::msauth::start_device_flow(&cfg.ms_client_id) {
                    Ok(flow) => {
                        {
                            let mut m = app2.ms.lock().unwrap();
                            m.state = "waiting".into();
                            m.message = crate::i18n::t("请在浏览器打开链接并输入代码", "Open the link in your browser and enter the code");
                            m.user_code = flow.user_code.clone();
                            m.verification_uri = flow.verification_uri.clone();
                            m.expires_at = now + flow.expires_in;
                        }
                        let interval = flow.interval.max(2);
                        let deadline = now + flow.expires_in;
                        loop {
                            let now2 = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs())
                                .unwrap_or(0);
                            if now2 > deadline {
                                let mut m = app2.ms.lock().unwrap();
                                m.state = "error".into();
                                m.message = crate::i18n::t("设备码已过期，请重新发起登录", "The device code expired, please start sign-in again");
                                break;
                            }
                            match crate::msauth::poll_token(&cfg.ms_client_id, &flow.device_code) {
                                Ok(crate::msauth::Poll::Pending) => {
                                    thread::sleep(Duration::from_secs(interval));
                                }
                                Ok(crate::msauth::Poll::Authorized(ms)) => {
                                    app2.log_t("已获得微软令牌，正在换取 Xbox / XSTS / MC 凭证…", "got Microsoft token, exchanging for Xbox / XSTS / MC credentials…");
                                    match crate::msauth::login_with_ms_token(&ms, "") {
                                        Ok(acc) => {
                                            app2.upsert_account(acc.clone());
                                            let mut m = app2.ms.lock().unwrap();
                                            m.state = "done".into();
                                            m.message = crate::i18n::tf(format!("已登录：{}", acc.username), format!("Signed in: {}", acc.username));
                                            app2.log(format!(
                                                "微软账号登录成功：{}（{}）",
                                                acc.username, acc.uuid
                                            ));
                                        }
                                        Err(e) => {
                                            let mut m = app2.ms.lock().unwrap();
                                            m.state = "error".into();
                                            m.message = e.clone();
                                            app2.log_t(format!("登录失败：{}", e), format!("Sign-in failed: {}", e));
                                        }
                                    }
                                    break;
                                }
                                Err(e) => {
                                    let mut m = app2.ms.lock().unwrap();
                                    m.state = "error".into();
                                    m.message = e.clone();
                                    app2.log_t(format!("登录失败：{}", e), format!("Sign-in failed: {}", e));
                                    break;
                                }
                            }
                        }
                    }
                    Err(e) => {
                        let mut m = app2.ms.lock().unwrap();
                        m.state = "error".into();
                        m.message = e.clone();
                        app2.log_t(format!("登录失败：{}", e), format!("Sign-in failed: {}", e));
                    }
                }
            });
            Reply::Full(Response::json(json!({"ok": true})))
        }
        ("POST", "/api/ms/logout") => {
            app.logout();
            let mut m = app.ms.lock().unwrap();
            m.state = "idle".into();
            m.message = crate::i18n::t("已退出登录", "Signed out");
            m.user_code.clear();
            m.verification_uri.clear();
            app.log_t("已退出微软账号", "signed out of Microsoft account");
            Reply::Full(Response::json(json!({"ok": true})))
        }
        ("POST", "/api/ms/cancel") => {
            let mut m = app.ms.lock().unwrap();
            m.state = "idle".into();
            m.message = crate::i18n::t("已取消", "Cancelled");
            m.user_code.clear();
            m.verification_uri.clear();
            Reply::Full(Response::json(json!({"ok": true})))
        }
        _ => Reply::Full(Response::new(404, "text/plain; charset=utf-8", b"not found".to_vec())),
    }
}

/// 从 JSON 请求体里取一个字符串字段
fn body_str(req: &Request, key: &str) -> String {
    req.json::<Value>()
        .and_then(|v| v.get(key).and_then(|x| x.as_str()).map(|s| s.to_string()))
        .unwrap_or_default()
}

fn query_param(req: &Request, key: &str) -> Option<String> {
    req.query.split('&').find_map(|p| {
        let (k, v) = p.split_once('=')?;
        if k == key { Some(urldecode(v)) } else { None }
    })
}

fn urldecode(s: &str) -> String {
    // 按字节解码：中文参数是多个 %XX 连起来的多字节序列，逐个字节还原再整体转字符串，
    // 逐个 char 拼会得到乱码（早前中文搜索、中文存档名都踩过这个坑）。
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn open_path(path: &str) {
    let _ = if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", path]);
        crate::win::hide_window(&mut c);
        c.spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(path).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(path).spawn()
    };
}

fn detect_java_candidates(game_dir: &str) -> Vec<String> {
    let mut out = config::java_candidates(game_dir);
    // 按主版本号从高到低排，新版游戏优先用 Java 21/25
    out.sort_by_key(|p| std::cmp::Reverse(config::java_major(p)));
    out
}

// ---------- 壁纸文件输出 ----------
// 之前这里是把整个文件 read 进内存一次吐出：选个几十上百 MB 的动图/视频壁纸，
// 浏览器会反复发请求重新读全文，内存直接飙满把进程顶崩。改成支持 Range 的分块读取，
// 单次最多吐 8MB，视频播放器按需拿片段，内存占用可控。
const WALL_CHUNK: u64 = 8 * 1024 * 1024;
const WALL_MAX_FULL: u64 = 96 * 1024 * 1024;

fn serve_wall_file(path: &std::path::Path, mime: &str, range: Option<&String>) -> Response {
    use std::io::{Read, Seek, SeekFrom};

    let total = match std::fs::metadata(path) {
        Ok(m) if m.is_file() => m.len(),
        _ => return Response::new(404, "text/plain", b"not found".to_vec()),
    };
    let accept = vec![("Accept-Ranges".to_string(), "bytes".to_string())];

    if let Some(rh) = range {
        let spec = rh.trim();
        if let Some(spec) = spec.strip_prefix("bytes=") {
            let spec = spec.split(',').next().unwrap_or("").trim();
            let mut it = spec.splitn(2, '-');
            let s = it.next().unwrap_or("").trim();
            let e = it.next().unwrap_or("").trim();

            let (start, end) = if s.is_empty() {
                let n: u64 = e.parse().unwrap_or(0);
                (total.saturating_sub(n), total.saturating_sub(1))
            } else {
                let st: u64 = s.parse().unwrap_or(0);
                let mut en: u64 = if e.is_empty() {
                    total.saturating_sub(1)
                } else {
                    e.parse().unwrap_or(total.saturating_sub(1))
                };
                if en >= total {
                    en = total.saturating_sub(1);
                }
                (st, en)
            };

            if total == 0 || start >= total || start > end {
                return Response::with_headers(
                    416,
                    "text/plain",
                    Vec::new(),
                    vec![("Content-Range".to_string(), format!("bytes */{}", total))],
                );
            }
            let end = end.min(start.saturating_add(WALL_CHUNK - 1));
            let len = (end - start + 1) as usize;

            let mut f = match std::fs::File::open(path) {
                Ok(f) => f,
                Err(_) => return Response::new(404, "text/plain", b"not found".to_vec()),
            };
            if f.seek(SeekFrom::Start(start)).is_err() {
                return Response::new(404, "text/plain", b"not found".to_vec());
            }
            let mut buf = vec![0u8; len];
            let mut got = 0usize;
            while got < len {
                match f.read(&mut buf[got..]) {
                    Ok(0) => break,
                    Ok(n) => got += n,
                    Err(_) => break,
                }
            }
            if got == 0 {
                return Response::with_headers(
                    416,
                    "text/plain",
                    Vec::new(),
                    vec![("Content-Range".to_string(), format!("bytes */{}", total))],
                );
            }
            buf.truncate(got);
            let mut headers = vec![
                (
                    "Content-Range".to_string(),
                    format!("bytes {}-{}/{}", start, start + got as u64 - 1, total),
                ),
            ];
            headers.extend(accept);
            return Response::with_headers(206, mime, buf, headers);
        }
    }

    if total > WALL_MAX_FULL {
        return Response::with_headers(
            413,
            "text/plain; charset=utf-8",
            crate::i18n::t(
                "壁纸文件过大（超过 96MB），请换小一点的图片或视频",
                "Wallpaper file is too large (over 96MB), please pick a smaller one",
            )
            .as_bytes()
            .to_vec(),
            accept,
        );
    }

    match std::fs::read(path) {
        Ok(bytes) => Response::with_headers(200, mime, bytes, accept),
        Err(_) => Response::new(404, "text/plain", b"not found".to_vec()),
    }
}

/// 从版本 json 里读需要的 Java 大版本，读不到就按 21 兜底
fn java_major_of(cfg: &crate::config::Config, version: &str) -> u32 {
    let p = crate::mc::game_dir(cfg)
        .join("versions")
        .join(version)
        .join(format!("{}.json", version));
    if let Ok(text) = std::fs::read_to_string(&p) {
        if let Some(i) = text.find("\"majorVersion\"") {
            let rest = &text[i + "\"majorVersion\"".len()..];
            let num: String = rest
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(n) = num.parse::<u32>() {
                return n;
            }
        }
    }
    21
}

/// 语义化版本比较：返回 a 是否比 b 新。只比较数字段，忽略预发布后缀。
fn version_newer(a: &str, b: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.split(|c: char| c == '.' || c == '-' || c == '+')
            .take(3)
            .map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>())
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let (x, y) = (parse(a), parse(b));
    for i in 0..3 {
        let (xi, yi) = (x.get(i).copied().unwrap_or(0), y.get(i).copied().unwrap_or(0));
        if xi != yi {
            return xi > yi;
        }
    }
    false
}

/// 走 https://github.com/{repo}/releases/latest 的 302 跳转，从落地地址里抠出 tag。
/// 不依赖 api.github.com，国内网络下也能用。
fn latest_tag_by_redirect(repo: &str) -> Option<String> {
    let url = format!("https://github.com/{}/releases/latest", repo);
    let r = ureq::get(&url)
        .set("User-Agent", "AnvilLauncher")
        .timeout(std::time::Duration::from_secs(8))
        .call()
        .ok()?;
    let landed = r.get_url().to_string();
    let tag = landed.split("/tag/").nth(1)?.split(['?', '#']).next()?.to_string();
    if tag.is_empty() || tag == "latest" {
        None
    } else {
        Some(tag)
    }
}

/// 启动时替换好的版本号（给 /api/state 用）
static UPDATE_APPLIED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// 一键更新的下载进度：前端不再死等一个几分钟才返回的请求，
/// 而是先让 /api/update/download 立刻回 started，再轮询这里。
#[derive(Clone, Default)]
struct UpdProg {
    running: bool,
    done: u64,
    total: u64,
    stage: String, // download / verify / done / fail
    ok: bool,
    err: String,
    version: String,
    bytes: u64,
    sha: String,
    verified: bool,
}

static UPDATE_PROG: std::sync::Mutex<Option<UpdProg>> = std::sync::Mutex::new(None);

fn upd_prog_get() -> Option<UpdProg> {
    UPDATE_PROG.lock().ok().and_then(|g| g.clone())
}

/// 只推进「已下载字节」，别把其它字段冲掉
fn upd_prog_bytes(done: u64, total: u64) {
    if let Ok(mut g) = UPDATE_PROG.lock() {
        if let Some(p) = g.as_mut() {
            p.done = done;
            if total > 0 {
                p.total = total;
            }
            p.stage = "download".to_string();
        }
    }
}

fn upd_prog_finish(ok: bool, err: String, bytes: u64, sha: String, verified: bool) {
    if let Ok(mut g) = UPDATE_PROG.lock() {
        let ver = g.as_ref().map(|p| p.version.clone()).unwrap_or_default();
        *g = Some(UpdProg {
            running: false,
            done: bytes,
            total: bytes,
            stage: if ok { "done".to_string() } else { "fail".to_string() },
            ok,
            err,
            version: ver,
            bytes,
            sha,
            verified,
        });
    }
}

fn file_len(p: &std::path::Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

pub fn set_update_applied(v: Option<String>) {
    *UPDATE_APPLIED.lock().unwrap() = v;
}

pub fn get_update_applied() -> Option<String> {
    UPDATE_APPLIED.lock().unwrap().clone()
}

/// 启动最早一步调用：把 update/ 里下载好的新版本换上来。
/// - 单文件版：直接覆盖用户双击的那个外壳 exe（外壳启动后就退出了，文件不锁）
/// - 独立版：Windows 下运行中的 exe 不能覆盖，先改名成 .old 再写入新文件
pub fn apply_pending_update() -> Option<String> {
    let dir = crate::config::exe_dir().join("update");
    let newp = dir.join("AnvilLauncher-new.exe");
    // 顺手清掉上次留下的旧文件
    let _ = std::fs::remove_file(dir.join("update.bat"));
    let _ = std::fs::remove_file(crate::config::exe_dir().join("AnvilLauncher.old.exe"));
    if !newp.exists() {
        return None;
    }
    let ver = std::fs::read_to_string(dir.join("version.txt"))
        .unwrap_or_default()
        .trim()
        .to_string();

    // 目标是“用户实际双击的那个 exe”：单文件版由引导器通过环境变量告诉我们
    let selfp = std::env::current_exe().ok();
    let target = std::env::var("ANVIL_SFX_EXE")
        .ok()
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_file())
        .unwrap_or_else(|| {
            selfp
                .clone()
                .unwrap_or_else(|| crate::config::exe_dir().join("AnvilLauncher.exe"))
        });
    let same = match (&selfp, std::fs::canonicalize(&target)) {
        (Some(a), Ok(b)) => std::fs::canonicalize(a).map(|x| x == b).unwrap_or(false),
        _ => false,
    };

    if !same {
        // 外壳不在运行，直接覆盖
        if std::fs::copy(&newp, &target).is_ok() {
            let _ = std::fs::remove_file(&newp);
            return if ver.is_empty() { Some("新的".into()) } else { Some(ver) };
        }
        return None;
    }

    // 要换的就是自己：改名 → 写入 → 留旧文件到下次启动再删
    let old = target.with_file_name("AnvilLauncher.old.exe");
    if std::fs::rename(&target, &old).is_ok() {
        if std::fs::copy(&newp, &target).is_ok() {
            let _ = std::fs::remove_file(&newp);
            return if ver.is_empty() { Some("新的".into()) } else { Some(ver) };
        }
        let _ = std::fs::rename(&old, &target); // 写失败就回滚，别把启动器弄没了
    }
    None
}

/// 用系统自带的 curl.exe 下载（Windows 10 1803+ 内置），带实时进度。
/// 实测这台机器：直连 github.com「TLS 通、数据 0 字节」；
/// 9 个常见 GitHub 镜像里只有 gh-proxy.com 真能出数据（约 8~20 KB/s），
/// 所以策略是「镜像优先 + 多轮断点续传」：单轮限时 120 秒，只要还在长就继续续，
/// 一整轮都不长才判定全挂。是否可信最后统一用清单里的 sha256 兜底校验。
fn curl_download_prog(
    url: &str,
    out: &std::path::Path,
    want_sha: &str,
    total: u64,
) -> Result<(u64, String), String> {
    let sources = [
        "https://gh-proxy.com/".to_string(),
        String::new(),
        "https://ghproxy.net/".to_string(),
    ];
    let start = std::time::Instant::now();
    let budget = std::time::Duration::from_secs(600);
    let mut last_err = String::from("没有可用下载源");
    let mut prev_round = 0u64;
    for pass in 0..4 {
        for pref in sources.iter() {
            if start.elapsed() > budget {
                last_err = format!("下载超时（已传 {} 字节）", file_len(out));
                break;
            }
            let target = format!("{}{}", pref, url);
            let label = if pref.is_empty() { "直连".to_string() } else { pref.replace("https://", "") };
            let before = file_len(out);
            let mut cmd = std::process::Command::new("curl.exe");
            cmd.args([
                "-L",
                "--fail",
                "--silent",
                "--show-error",
                "--ssl-no-revoke", // 本机常因吊销列表拉不到而直接失败（curl 35）
                "--connect-timeout",
                "8",
                "--max-time",
                "120",
                "-A",
                "AnvilLauncher",
                "-C",
                "-",
                "-o",
            ])
            .arg(out)
            .arg(&target);
            crate::win::hide_window(&mut cmd);
            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    last_err = format!("curl 不可用: {}", e);
                    continue;
                }
            };
            loop {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let now = file_len(out);
                upd_prog_bytes(now, total);
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) => {
                        if start.elapsed() > budget {
                            let _ = child.kill();
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let now = file_len(out);
            upd_prog_bytes(now, total);
            if let Ok((n, sha)) = hash_file(out) {
                if !want_sha.is_empty() && sha == want_sha {
                    return Ok((n, sha));
                }
            }
            if now > before {
                last_err = format!("{} 第{}轮已传 {} 字节", label, pass + 1, now);
            } else {
                last_err = format!("{} 无进展（{} 字节）", label, now);
            }
        }
        let cur = file_len(out);
        if cur == prev_round {
            last_err = format!("所有下载源都没有进展（{} 字节）", cur);
            break;
        }
        prev_round = cur;
    }
    // 没给 sha256 的清单：只要下到一个非空文件就交给上层判断
    if want_sha.is_empty() {
        if let Ok((n, sha)) = hash_file(out) {
            if n > 0 {
                return Ok((n, sha));
            }
        }
    }
    Err(last_err)
}

/// 读文件算 sha256，顺便返回字节数
fn hash_file(p: &std::path::Path) -> Result<(u64, String), String> {
    use sha2::Digest;
    let bytes = std::fs::read(p).map_err(|e| format!("读文件失败: {}", e))?;
    let mut h = sha2::Sha256::new();
    h.update(&bytes);
    Ok((bytes.len() as u64, format!("{:x}", h.finalize())))
}

/// 内置 ureq 下载：curl 不存在或失败时的兜底。
fn ureq_download(url: &str, out: &std::path::Path) -> Result<(u64, String), String> {
    use sha2::Digest;
    use std::io::{Read, Write};
    let resp = ureq::get(url)
        .set("User-Agent", "AnvilLauncher")
        .timeout(std::time::Duration::from_secs(180))
        .call()
        .map_err(|e| format!("{}", e))?;
    let mut reader = resp.into_reader();
    let mut f = std::fs::File::create(out).map_err(|e| format!("写文件失败: {}", e))?;
    let mut hasher = sha2::Sha256::new();
    let mut got: u64 = 0;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                hasher.update(&buf[..n]);
                let _ = f.write_all(&buf[..n]);
                got += n as u64;
            }
            Err(e) => return Err(format!("下载中断: {}", e)),
        }
    }
    drop(f);
    Ok((got, format!("{:x}", hasher.finalize())))
}
