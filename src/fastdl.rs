//! 国内网络下的 GitHub 加速下载。
//!
//! 为什么要有这个模块（都是在国内无梯子的真实线路上量出来的）：
//!   * 直连 github.com：TLS 能握手、数据 0 字节，等于永远下不来；
//!   * 常见镜像 ghfast / ghproxy.net / gh.llkk.cc / moeyy / gitmirror：同样 0 字节；
//!   * gh-proxy.com：唯一稳定出数据的，但单连接只有 37~141 KB/s 且会抖；
//!   * 同一份文件、同一条线路，gh-proxy 开 4 条 Range 连接能到 469 KB/s（约 4 倍）。
//! 结论：这里唯一有效的加速手段是「短连接竞速选源 + 多连接分段并发」。
//!
//! 另外 jsDelivr 的 cdn.jsdelivr.net 在国内基本不可用，但 testingcf / gcore / fastly
//! 这几个备用域能通。发版时把单文件 exe 一起提交到仓库 dist/ 目录，就能多一条
//! 完全不经过 GitHub 的 CDN 通道（探不到就自动跳过，不影响别的源）。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 内置镜像前缀。顺序不代表优先级——真正的优先级由竞速结果决定。
const PREFIXES: &[&str] = &[
    "https://gh-proxy.com/",
    "https://ghfast.top/",
    "https://ghproxy.net/",
    "https://gh.llkk.cc/",
];

/// jsDelivr 的备用域（cdn.jsdelivr.net 在国内基本打不开）
const JSD_HOSTS: &[&str] = &[
    "testingcf.jsdelivr.net",
    "gcore.jsdelivr.net",
    "fastly.jsdelivr.net",
];

/// 分段数。实测 4 段能线性叠加，8 段会被镜像直接掐掉（返回 0 字节）。
const SEGMENTS: u64 = 4;
/// 小于这个体积的文件分段没有收益，直接单连接。
const SEG_MIN_BYTES: u64 = 1024 * 1024;
/// 竞速时每个源只取这么多字节，够区分快慢就行。
const PROBE_BYTES: u64 = 256 * 1024;
/// 竞速总等待上限。
const PROBE_WAIT: Duration = Duration::from_secs(6);
/// 单次下载总预算。
const BUDGET: Duration = Duration::from_secs(600);

fn file_len(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

fn host_of(u: &str) -> String {
    u.split("//")
        .nth(1)
        .unwrap_or(u)
        .split('/')
        .next()
        .unwrap_or(u)
        .to_string()
}

/// 把 release 资产地址展开成候选下载地址（自定义镜像 → 内置镜像 → jsDelivr → 直连）
fn candidates(url: &str, extra: &[String]) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = Vec::new();
    for e in extra {
        let e = e.trim().trim_end_matches('/');
        if e.is_empty() {
            continue;
        }
        v.push((host_of(e), format!("{}/{}", e, url)));
    }
    for p in PREFIXES {
        v.push((host_of(p).to_string(), format!("{}{}", p, url)));
    }
    v.extend(jsd_urls(url));
    v.push(("直连".to_string(), url.to_string()));
    v
}

/// github.com/{owner}/{repo}/releases/download/{tag}/{file}
///   → https://{jsd}/gh/{owner}/{repo}@{tag}/dist/{file}
fn jsd_urls(url: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let rest = match url.split("github.com/").nth(1) {
        Some(r) => r,
        None => return out,
    };
    let p: Vec<&str> = rest.split('/').collect();
    if p.len() < 6 || p[2] != "releases" || p[3] != "download" {
        return out;
    }
    let (owner, repo, tag, file) = (p[0], p[1], p[4], p[5]);
    for h in JSD_HOSTS {
        let short = h.split('.').next().unwrap_or(h);
        out.push((
            format!("jsd:{}", short),
            format!(
                "https://{}/gh/{}/{}@{}/dist/{}",
                h, owner, repo, tag, file
            ),
        ));
    }
    out
}

/// 用 curl.exe 拉一小段，谁快用谁。
/// 返回 (候选下标, 本轮字节数, 是否支持 Range)。
/// 注意：jsDelivr 这类 CDN 会忽略 Range、直接回整个文件（HTTP 200），
/// 这种源只能单连接下，硬拆分会拼出四个完整文件。
fn probe(cands: &[(String, String)], dir: &Path) -> Option<(usize, u64, bool)> {
    let _ = std::fs::create_dir_all(dir);
    let mut kids: Vec<(usize, std::process::Child, PathBuf, PathBuf)> = Vec::new();
    for (i, (_, u)) in cands.iter().enumerate() {
        let pf = dir.join(format!("p{}.bin", i));
        let hf = dir.join(format!("p{}.hdr", i));
        let _ = std::fs::remove_file(&pf);
        let _ = std::fs::remove_file(&hf);
        let mut cmd = std::process::Command::new("curl.exe");
        cmd.args([
            "-L",
            "--silent",
            "--show-error",
            "--ssl-no-revoke",
            "--connect-timeout",
            "5",
            "--max-time",
            "8",
            "-A",
            "AnvilLauncher",
            "-r",
            &format!("0-{}", PROBE_BYTES - 1),
            "-D",
        ])
        .arg(&hf)
        .arg("-o")
        .arg(&pf)
        .arg(u);
        crate::win::hide_window(&mut cmd);
        if let Ok(c) = cmd.spawn() {
            kids.push((i, c, pf, hf));
        }
    }
    let t0 = Instant::now();
    while t0.elapsed() < PROBE_WAIT {
        std::thread::sleep(Duration::from_millis(200));
        let mut all_exited = true;
        for (_, c, _, _) in kids.iter_mut() {
            if matches!(c.try_wait(), Ok(None)) {
                all_exited = false;
            }
        }
        if all_exited {
            break;
        }
    }
    let mut best: Option<(usize, u64, bool)> = None;
    for (i, mut c, pf, hf) in kids {
        let _ = c.kill();
        let _ = c.wait();
        let n = file_len(&pf);
        let hdr = std::fs::read_to_string(&hf).unwrap_or_default();
        let ranges_ok = hdr.lines().any(|l| l.starts_with("HTTP/") && l.contains(" 206 "));
        let _ = std::fs::remove_file(&pf);
        let _ = std::fs::remove_file(&hf);
        if n > 0 && best.map(|(_, b, _)| n > b).unwrap_or(true) {
            best = Some((i, n, ranges_ok));
        }
    }
    best
}

/// 问一下远端文件多大（优先用 Content-Range 里的总长度）。
fn remote_len(url: &str) -> u64 {
    let mut cmd = std::process::Command::new("curl.exe");
    cmd.args([
        "-s",
        "-L",
        "--ssl-no-revoke",
        "--connect-timeout",
        "8",
        "--max-time",
        "20",
        "-A",
        "AnvilLauncher",
        "-r",
        "0-0",
        "-D",
        "-",
        "-o",
    ])
    .arg(std::env::temp_dir().join("anvil-len.bin"))
    .arg(url);
    crate::win::hide_window(&mut cmd);
    let out = match cmd.output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
        Err(_) => return 0,
    };
    for line in out.lines() {
        let l = line.to_ascii_lowercase();
        if l.starts_with("content-range:") {
            if let Some(total) = line.rsplit('/').next() {
                if let Ok(n) = total.trim().parse::<u64>() {
                    return n;
                }
            }
        }
    }
    0
}

/// 多连接分段下载到 out，成功返回总字节数。
fn seg_download(
    url: &str,
    out: &Path,
    size_hint: u64,
    prog: &dyn Fn(u64, u64),
) -> Result<u64, String> {
    let total = if size_hint > 0 { size_hint } else { remote_len(url) };
    if total == 0 {
        return Err("拿不到文件大小".to_string());
    }
    let segs = if total >= SEG_MIN_BYTES {
        SEGMENTS.min(total / (256 * 1024)).max(1)
    } else {
        1
    };
    let dir = out
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("parts");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let _ = std::fs::remove_file(e.path());
        }
    }

    let stop = Arc::new(AtomicBool::new(false));
    let per = (total + segs - 1) / segs;
    let mut handles = Vec::new();
    for i in 0..segs {
        let s = i * per;
        let e = ((i + 1) * per - 1).min(total - 1);
        let part = dir.join(format!("{}.part", i));
        let u = url.to_string();
        let stop2 = stop.clone();
        handles.push(std::thread::spawn(move || -> Result<(), String> {
            let want = e - s + 1;
            let mut last = String::from("未知原因");
            for attempt in 0..3 {
                if stop2.load(Ordering::Relaxed) {
                    return Err("已取消".to_string());
                }
                let _ = std::fs::remove_file(&part);
                let mut cmd = std::process::Command::new("curl.exe");
                cmd.args([
                    "-L",
                    "--silent",
                    "--show-error",
                    "--ssl-no-revoke",
                    "--connect-timeout",
                    "8",
                    "--max-time",
                    &BUDGET.as_secs().to_string(),
                    "-A",
                    "AnvilLauncher",
                    "-r",
                    &format!("{}-{}", s, e),
                    "-o",
                ])
                .arg(&part)
                .arg(&u);
                crate::win::hide_window(&mut cmd);
                match cmd.spawn() {
                    Ok(mut c) => {
                        let _ = c.wait();
                    }
                    Err(e) => {
                        last = format!("curl 启动失败: {}", e);
                        continue;
                    }
                }
                let got = file_len(&part);
                if got >= want {
                    return Ok(());
                }
                last = format!("第{}段第{}次只到 {} / {} 字节", i, attempt + 1, got, want);
            }
            Err(last)
        }));
    }

    let t0 = Instant::now();
    loop {
        let mut got = 0u64;
        for i in 0..segs {
            got += file_len(&dir.join(format!("{}.part", i)));
        }
        prog(got, total);
        if handles.iter().all(|h| h.is_finished()) {
            break;
        }
        if t0.elapsed() > BUDGET {
            stop.store(true, Ordering::Relaxed);
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }

    let mut first_err: Option<String> = None;
    for h in handles {
        if let Ok(Err(e)) = h.join() {
            if first_err.is_none() {
                first_err = Some(e);
            }
        }
    }

    // 拼装（先拼到 .merge，成功再改名，避免留下半成品冒充完整文件）
    let merge = out.with_extension("merge");
    let mut merged = 0u64;
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&merge).map_err(|e| format!("创建文件失败: {}", e))?;
        for i in 0..segs {
            let part = dir.join(format!("{}.part", i));
            let mut pf = match std::fs::File::open(&part) {
                Ok(f) => f,
                Err(e) => return Err(format!("读第{}段失败: {}", i, e)),
            };
            merged += std::io::copy(&mut pf, &mut f).map_err(|e| format!("写文件失败: {}", e))?;
        }
        let _ = f.flush();
    }
    if merged != total {
        let _ = std::fs::remove_file(&merge);
        return Err(first_err.unwrap_or_else(|| {
            format!("拼装后 {} 字节，与预期 {} 不一致", merged, total)
        }));
    }
    std::fs::rename(&merge, out).map_err(|e| format!("落盘失败: {}", e))?;
    let _ = std::fs::remove_dir_all(&dir);
    prog(total, total);
    Ok(total)
}

/// 不认 Range 的 CDN（jsDelivr 这类）：只能单连接整份拉，续传没意义，先清空再下。
fn single_download(
    url: &str,
    out: &Path,
    total: u64,
    prog: &dyn Fn(u64, u64),
) -> Result<u64, String> {
    let mut last = String::from("未知原因");
    let _ = std::fs::remove_file(out);
    for attempt in 0..3 {
        let mut cmd = std::process::Command::new("curl.exe");
        cmd.args([
            "-L",
            "--silent",
            "--show-error",
            "--ssl-no-revoke",
            "--connect-timeout",
            "8",
            "--max-time",
            &BUDGET.as_secs().to_string(),
            "-A",
            "AnvilLauncher",
            "-o",
        ])
        .arg(out)
        .arg(url);
        crate::win::hide_window(&mut cmd);
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                last = format!("curl 启动失败: {}", e);
                continue;
            }
        };
        let t0 = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(300));
            prog(file_len(out), total);
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) => {
                    if t0.elapsed() > BUDGET {
                        let _ = child.kill();
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let n = file_len(out);
        prog(n, total);
        if n > 0 && (total == 0 || n >= total) {
            return Ok(n);
        }
        last = format!("第{}次只到 {} / {} 字节", attempt + 1, n, total);
        let _ = std::fs::remove_file(out);
    }
    Err(last)
}

fn sha256_file(p: &Path) -> Result<(u64, String), String> {
    use sha2::Digest;
    use std::io::Read;
    let mut f = std::fs::File::open(p).map_err(|e| format!("读文件失败: {}", e))?;
    let mut h = sha2::Sha256::new();
    let mut buf = vec![0u8; 128 * 1024];
    let mut n = 0u64;
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(k) => {
                h.update(&buf[..k]);
                n += k as u64;
            }
            Err(e) => return Err(format!("读文件失败: {}", e)),
        }
    }
    Ok((n, format!("{:x}", h.finalize())))
}

/// 对外入口：竞速选源 → 分段下载 → sha256 兜底校验。
/// `extra` 是清单里的 mirrors 字段（运营可随时改，客户端不用重发）。
pub fn download(
    url: &str,
    extra: &[String],
    out: &Path,
    want_sha: &str,
    size_hint: u64,
    prog: &dyn Fn(u64, u64),
) -> Result<(u64, String), String> {
    let cands = candidates(url, extra);
    let tmpdir = out
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("probe");
    let (idx, _, ranges) = probe(&cands, &tmpdir).ok_or_else(|| "所有下载源都没有响应".to_string())?;
    let _ = std::fs::remove_dir_all(&tmpdir);
    let (label, target) = &cands[idx];
    if ranges && (size_hint == 0 || size_hint >= SEG_MIN_BYTES) {
        seg_download(target, out, size_hint, prog).map_err(|e| format!("{}: {}", label, e))?;
    } else {
        single_download(target, out, size_hint, prog).map_err(|e| format!("{}: {}", label, e))?;
    }
    let (n, sha) = sha256_file(out)?;
    if !want_sha.is_empty() && sha != want_sha {
        let _ = std::fs::remove_file(out);
        return Err(format!("{} 下完了但 sha256 对不上，已删除", label));
    }
    Ok((n, sha))
}
