//! 下载节点自动选择：启动时测一次官方源与 BMCLAPI 的往返延迟，谁快用谁，
//! 结果写进配置，界面不再需要用户手动勾「国内镜像」。

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::state::App;

/// 官方源（Mojang 版本清单）
pub const OFFICIAL_PROBE: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
/// 国内镜像（同一个版本清单，BMCLAPI 有镜像）
pub const MIRROR_PROBE: &str = "https://bmclapi2.bangbang93.com/mc/game/version_manifest_v2.json";

/// 只取首字节延迟：先试 HEAD（不读 body，最公平），不支持再退回 GET。
/// 3xx 也算通——镜像域名常直接 302 到官方，能快速回 302 就说明链路是活的。
fn timed_get(url: &str) -> Option<u64> {
    let a = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(8))
        .redirects(0)
        .user_agent("AnvilLauncher/0.1")
        .build();
    for method in ["HEAD", "GET"] {
        let t0 = Instant::now();
        let r = a.request(method, url).call();
        let ms = t0.elapsed().as_millis() as u64;
        match r {
            Ok(_) => return Some(ms),
            Err(ureq::Error::Status(code, _)) if (200..400).contains(&code) => return Some(ms),
            Err(_) => continue,
        }
    }
    None
}

/// 取两次里最快的一次，减少抖动
fn best_of_two(url: &str) -> Option<u64> {
    let a = timed_get(url);
    let b = timed_get(url);
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (Some(x), None) => Some(x),
        (None, Some(y)) => Some(y),
        (None, None) => None,
    }
}

pub struct Probe {
    pub official_ms: Option<u64>,
    pub mirror_ms: Option<u64>,
    pub use_mirror: bool,
}

/// 纯测速，不写配置
pub fn probe() -> Probe {
    // 两个请求并行，总耗时约等于慢的那个，不会让启动多等一倍
    let h1 = std::thread::spawn(|| best_of_two(OFFICIAL_PROBE));
    let h2 = std::thread::spawn(|| best_of_two(MIRROR_PROBE));
    let official = h1.join().unwrap_or(None);
    let mirror = h2.join().unwrap_or(None);
    let use_mirror = match (official, mirror) {
        // 只有一边连通，直接用连通的那边
        (None, Some(_)) => true,
        (Some(_), None) => false,
        // 两边都通：镜像明显更快（快过官方 8 成以上）才走镜像，避免国内好网络被绕远
        (Some(o), Some(m)) => m * 10 < o * 8,
        // 都失败：保守沿用官方源
        (None, None) => false,
    };
    Probe { official_ms: official, mirror_ms: mirror, use_mirror }
}

/// 测速并落到配置里（会 save），返回测速结果
pub fn apply(app: &Arc<App>) -> Probe {
    let p = probe();
    {
        let mut cfg = app.config.lock().unwrap();
        cfg.mirror = p.use_mirror;
        cfg.mirror_ms_official = p.official_ms.unwrap_or(0);
        cfg.mirror_ms_local = p.mirror_ms.unwrap_or(0);
        cfg.mirror_probe_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        crate::config::save(&cfg);
    }
    app.log_t(
        format!(
            "下载节点已选定：{}（官方 {}ms / 国内镜像 {}ms）",
            if p.use_mirror { "BMCLAPI 国内镜像" } else { "官方源" },
            p.official_ms.map(|v| v.to_string()).unwrap_or_else(|| "不通".into()),
            p.mirror_ms.map(|v| v.to_string()).unwrap_or_else(|| "不通".into())
        ),
        format!(
            "Download source chosen: {} (official {}ms / mirror {}ms)",
            if p.use_mirror { "BMCLAPI" } else { "official" },
            p.official_ms.map(|v| v.to_string()).unwrap_or_else(|| "unreachable".into()),
            p.mirror_ms.map(|v| v.to_string()).unwrap_or_else(|| "unreachable".into())
        ),
    );
    p
}
