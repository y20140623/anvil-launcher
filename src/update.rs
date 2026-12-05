//! 自动检查更新：新手不会去点「检查更新」，所以启动后自己查一次，
//! 有新版就在界面上挂一条显眼提示。默认仓库就是本项目的官方仓库。

use serde_json::{json, Value};
use std::sync::Arc;

use crate::state::App;

pub const DEFAULT_REPO: &str = "y20140623/anvil-launcher";
/// 仓库里维护的更新清单（含下载直链与 sha256）
pub const DEFAULT_MANIFEST: &str =
    "https://raw.githubusercontent.com/y20140623/anvil-launcher/main/anvil.json";

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 数字版本号比较，容忍 -beta 之类后缀（对外也给挑 Release 用）
pub fn vnewer(a: &str, b: &str) -> bool {
    newer(a, b)
}

/// 从「owner/repo」或清单 URL 里还原出 owner/repo。
/// 配置项可能被写成 raw.githubusercontent.com/OWNER/REPO/main/anvil.json，
/// 直接拿它去请求 GitHub API 会 404。
fn repo_slug(repo: &str) -> String {
    if !(repo.starts_with("http://") || repo.starts_with("https://")) {
        return repo.trim_end_matches('/').to_string();
    }
    let rest = repo.split("://").nth(1).unwrap_or("");
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() >= 3 && parts[0].contains("github") {
        let owner = parts[1];
        let name = parts[2].trim_end_matches(".git");
        if !owner.is_empty() && !name.is_empty() {
            return format!("{}/{}", owner, name);
        }
    }
    DEFAULT_REPO.to_string()
}

/// 数字版本号比较，容忍 -beta 之类后缀
fn newer(a: &str, b: &str) -> bool {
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

fn fetch_json(url: &str) -> Option<Value> {
    ureq::get(url)
        .set("User-Agent", "AnvilLauncher")
        .timeout(std::time::Duration::from_secs(10))
        .call()
        .ok()
        .and_then(|r| r.into_json::<Value>().ok())
}

/// 拿 JSON 时先直连、再走镜像。
/// raw.githubusercontent.com 在国内大概率拉不动，而更新清单就放在那儿；
/// 清单拉不到 = 玩家永远看不到有新版本。
pub fn fetch_json_any(url: &str) -> Option<Value> {
    if let Some(v) = fetch_json(url) {
        return Some(v);
    }
    for p in ["https://gh-proxy.com/", "https://ghfast.top/"] {
        if let Some(v) = fetch_json(&format!("{}{}", p, url)) {
            return Some(v);
        }
    }
    None
}

/// 依次尝试：仓库里的 anvil.json 清单 → GitHub API → releases/latest 跳转
pub fn check(app: &Arc<App>) -> Value {
    let repo = {
        let cfg = app.config.lock().unwrap();
        let r = cfg.update_repo.trim().to_string();
        if r.is_empty() { DEFAULT_REPO.to_string() } else { r }
    };
    let current = env!("CARGO_PKG_VERSION");

    // 1) 用户填的是清单地址，或默认仓库的 anvil.json
    let manifest_url = if repo.starts_with("http://") || repo.starts_with("https://") {
        repo.clone()
    } else if repo == DEFAULT_REPO {
        DEFAULT_MANIFEST.to_string()
    } else {
        String::new()
    };
    if !manifest_url.is_empty() {
        if let Some(v) = fetch_json_any(&manifest_url) {
            let ver = v
                .get("version")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim_start_matches('v')
                .trim()
                .to_string();
            if !ver.is_empty() {
                let out = json!({
                    "ok": true,
                    "current": current,
                    "latest": ver,
                    "tag": format!("v{}", ver),
                    "url": v.get("url").and_then(|x| x.as_str()).unwrap_or(""),
                    "notes": v.get("notes").and_then(|x| x.as_str()).unwrap_or(""),
                    "has_update": newer(&ver, current),
                    "source": "manifest",
                });
                remember(app, &out, &manifest_url);
                return out;
            }
        }
    }

    // 2) GitHub API：拉最近 20 条 Release，自己挑版本号最大的。
    //    本项目只发 Pre-release，/releases/latest 永远指向很早的正式版，
    //    用它会导致「明明发了新版却检测不到」。
    let slug = repo_slug(&repo);
    if !slug.is_empty() {
        if let Some(v) = fetch_json(&format!(
            "https://api.github.com/repos/{}/releases?per_page=20",
            slug
        )) {
            if let Some(list) = v.as_array() {
                let mut best: Option<(String, String, String, String)> = None;
                for rel in list {
                    if rel.get("draft").and_then(|x| x.as_bool()).unwrap_or(false) {
                        continue;
                    }
                    let tag = rel
                        .get("tag_name")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let ver = tag.trim_start_matches('v').trim().to_string();
                    if ver.is_empty() {
                        continue;
                    }
                    let better = match &best {
                        Some(b) => newer(&ver, &b.0),
                        None => true,
                    };
                    if better {
                        best = Some((
                            ver,
                            tag,
                            rel.get("html_url")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            rel.get("body")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                        ));
                    }
                }
                if let Some((ver, tag, url, notes)) = best {
                    let out = json!({
                        "ok": true,
                        "current": current,
                        "latest": ver,
                        "tag": tag,
                        "url": url,
                        "notes": notes,
                        "has_update": newer(&ver, current),
                        "source": "github",
                    });
                    remember(app, &out, &slug);
                    return out;
                }
            }
        }
    }

    // 3) 兜底：GitHub API 的 latest
    if let Some(v) = fetch_json(&format!("https://api.github.com/repos/{}/releases/latest", slug)) {
        let tag = v.get("tag_name").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let latest = tag.trim_start_matches('v').trim().to_string();
        if !latest.is_empty() {
            let out = json!({
                "ok": true,
                "current": current,
                "latest": latest,
                "tag": tag,
                "url": v.get("html_url").and_then(|x| x.as_str()).unwrap_or(""),
                "notes": v.get("body").and_then(|x| x.as_str()).unwrap_or(""),
                "has_update": newer(&latest, current),
                "source": "github",
            });
            remember(app, &out, &slug);
            return out;
        }
    }

    json!({"ok": true, "current": current, "has_update": false, "error": "unreachable"})
}

/// 存结果到状态；如果用户从没配置过更新源，把这次用通的源写回配置，
/// 这样点「立即更新」时原来的下载流程能直接用，不用新手手动填地址。
fn remember(app: &Arc<App>, out: &Value, source: &str) {
    *app.update.lock().unwrap() = Some(out.clone());
    let mut cfg = app.config.lock().unwrap();
    cfg.update_check_at = now();
    if cfg.update_repo.trim().is_empty() {
        cfg.update_repo = source.to_string();
    }
    crate::config::save(&cfg);
}

/// 启动后的自动检查（有更新时写一条日志，前端读 state 里的 update 字段弹提示）
pub fn auto_check(app: &Arc<App>) {
    if !app.config.lock().unwrap().update_auto {
        return;
    }
    let out = check(app);
    if out.get("has_update").and_then(|v| v.as_bool()).unwrap_or(false) {
        let latest = out.get("latest").and_then(|v| v.as_str()).unwrap_or("");
        app.log_t(
            format!("发现新版本 v{}，可在首页提示条或设置里一键更新", latest),
            format!("Version {} is available — update from the banner or Settings", latest),
        );
    } else {
        app.log_t(
            format!("已检查更新：当前 v{} 是最新", env!("CARGO_PKG_VERSION")),
            format!("Update check: v{} is up to date", env!("CARGO_PKG_VERSION")),
        );
    }
}
