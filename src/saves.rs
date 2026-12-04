//! 世界（存档）管理：扫描 saves 目录、解析 level.dat、导入 zip 世界包、备份与删除。
//!
//! 只依赖存档目录本身，不联网 —— 所以“能加载”的范围与 PCL 一致：任何符合
//! Minecraft Java 版存档结构的文件夹（原版、模组、旧版本存档都认），
//! 只要有 level.dat 就会被读出来。

use flate2::read::GzDecoder;
use serde_json::{json, Value};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::config::Config;
use crate::state::App;

// ---------------- 最小 NBT 读取 ----------------
// level.dat 是 gzip 压缩的 NBT。这里不需要完整的 NBT 库，只要能安全地
// 遍历并取出 Data 里的几个字段即可。

#[derive(Debug, Clone)]
enum Tag {
    Int(i32),
    Long(i64),
    Str(String),
    Comp(Vec<(String, Tag)>),
    /// 其它类型用「读到了但没解析」占位，跳过就行
    Skip,
}

struct Rd<'a> {
    d: &'a [u8],
    i: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.i.checked_add(n)?;
        let s = self.d.get(self.i..end)?;
        self.i = end;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        let v = *self.d.get(self.i)?;
        self.i += 1;
        Some(v)
    }
    fn u16v(&mut self) -> Option<u16> {
        let b = self.take(2)?;
        Some(u16::from_be_bytes([b[0], b[1]]))
    }
    fn u32v(&mut self) -> Option<u32> {
        let b = self.take(4)?;
        Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64v(&mut self) -> Option<u64> {
        let b = self.take(8)?;
        Some(u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }
    fn string(&mut self) -> Option<String> {
        let n = self.u16v()? as usize;
        let b = self.take(n)?;
        Some(String::from_utf8_lossy(b).to_string())
    }
    fn step(&mut self, by: usize) -> Option<()> {
        self.take(by).map(|_| ())
    }
}

/// 跳过（parse 出我们需要的结构，其它类型直接越过）
fn read_payload(rd: &mut Rd, ty: u8, depth: u32) -> Option<Tag> {
    if depth > 256 {
        return None;
    }
    Some(match ty {
        1 => Tag::Int(rd.u8()? as i8 as i32),
        2 => {
            let v = rd.u16v()? as i16;
            Tag::Int(v as i32)
        }
        3 => Tag::Int(rd.u32v()? as i32),
        4 => Tag::Long(rd.u64v()? as i64),
        5 => {
            rd.step(4)?;
            Tag::Skip
        }
        6 => {
            rd.step(8)?;
            Tag::Skip
        }
        7 => {
            let n = rd.u32v()? as usize;
            rd.step(n)?;
            Tag::Skip
        }
        8 => Tag::Str(rd.string()?),
        9 => {
            let et = rd.u8()?;
            let n = rd.u32v()? as usize;
            if n > 1_000_000 {
                return None;
            }
            for _ in 0..n {
                read_payload(rd, et, depth + 1)?;
            }
            Tag::Skip
        }
        10 => {
            let mut fields: Vec<(String, Tag)> = Vec::new();
            loop {
                let t = rd.u8()?;
                if t == 0 {
                    break;
                }
                let name = rd.string()?;
                let val = read_payload(rd, t, depth + 1)?;
                if fields.len() < 512 {
                    fields.push((name, val));
                }
            }
            Tag::Comp(fields)
        }
        11 => {
            let n = rd.u32v()? as usize;
            rd.step(n.checked_mul(4)?)?;
            Tag::Skip
        }
        12 => {
            let n = rd.u32v()? as usize;
            rd.step(n.checked_mul(8)?)?;
            Tag::Skip
        }
        _ => return None,
    })
}

fn parse_nbt(bytes: &[u8]) -> Option<Tag> {
    // 有的存档工具会把 level.dat 存成未压缩的裸 NBT，两种都要认
    let owned;
    let data: &[u8] = if bytes.len() > 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        let mut out = Vec::new();
        GzDecoder::new(Cursor::new(bytes)).read_to_end(&mut out).ok()?;
        owned = out;
        &owned
    } else {
        bytes
    };
    let mut rd = Rd { d: data, i: 0 };
    if rd.u8()? != 10 {
        return None;
    }
    let _root_name = rd.string()?;
    read_payload(&mut rd, 10, 0)
}

fn fields(t: &Tag) -> &[(String, Tag)] {
    match t {
        Tag::Comp(v) => v,
        _ => &[],
    }
}

fn get<'a>(c: &'a [(String, Tag)], k: &str) -> Option<&'a Tag> {
    c.iter().find(|(n, _)| n == k).map(|(_, v)| v)
}

fn as_i64(t: Option<&Tag>) -> i64 {
    match t {
        Some(Tag::Int(v)) => *v as i64,
        Some(Tag::Long(v)) => *v,
        _ => 0,
    }
}

fn as_str(t: Option<&Tag>) -> String {
    match t {
        Some(Tag::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

// ---------------- 扫描 ----------------

fn saves_dir(cfg: &Config) -> PathBuf {
    PathBuf::from(&cfg.game_dir).join("saves")
}

/// 递归统计目录大小（限制文件数，防止超大存档把 UI 卡住）
pub fn dir_size(p: &Path) -> u64 {
    let mut total = 0u64;
    let mut visited = 0u32;
    let mut stack = vec![p.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(rd) = fs::read_dir(&cur) else { continue };
        for e in rd.flatten() {
            visited += 1;
            if visited > 20_000 {
                return total;
            }
            let Ok(md) = e.metadata() else { continue };
            if md.is_dir() {
                stack.push(e.path());
            } else {
                total += md.len();
            }
        }
    }
    total
}

pub fn scan(cfg: &Config) -> Vec<Value> {
    let root = saves_dir(cfg);
    let mut out: Vec<Value> = Vec::new();
    let Ok(rd) = fs::read_dir(&root) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        let folder = e.file_name().to_string_lossy().to_string();
        if folder.starts_with('.') {
            continue;
        }
        let lv = p.join("level.dat");
        if !p.is_dir() || !lv.is_file() {
            continue;
        }
        let raw = fs::read(&lv).ok();
        let tag = raw.as_deref().and_then(parse_nbt);
        let empty: Vec<(String, Tag)> = Vec::new();
        let data: &[(String, Tag)] = match tag.as_ref() {
            Some(t) => match get(fields(t), "Data") {
                Some(d) => fields(d),
                None => fields(t),
            },
            None => &empty,
        };

        let title = {
            let n = as_str(get(data, "LevelName"));
            if n.trim().is_empty() {
                folder.clone()
            } else {
                n
            }
        };
        let version = {
            let v = get(data, "Version");
            let name = v.map(|x| as_str(get(fields(x), "Name"))).unwrap_or_default();
            if name.is_empty() {
                as_str(get(data, "VersionName"))
            } else {
                name
            }
        };
        let game_type = as_i64(get(data, "GameType")) as i32;
        let hardcore = matches!(get(data, "hardcore"), Some(Tag::Int(1)));
        let last_played = as_i64(get(data, "LastPlayed"));
        let day = as_i64(get(data, "DayTime"));
        let icon = p.join("icon.png").is_file();
        let size = dir_size(&p);
        let modified = p
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);

        out.push(json!({
            "folder": folder,
            "title": title,
            "version": version,
            "game_type": game_type,
            "hardcore": hardcore,
            "last_played": last_played,
            "day": day,
            "size": size,
            "icon": icon,
            "modified": modified,
        }));
    }
    out.sort_by_key(|v| -(v.get("last_played").and_then(|x| x.as_i64()).unwrap_or(0)));
    out
}

// ---------------- 操作 ----------------

pub fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && name != "."
}

fn world_dir(cfg: &Config, name: &str) -> Option<PathBuf> {
    if !safe_name(name) {
        return None;
    }
    let p = saves_dir(cfg).join(name);
    if p.is_dir() {
        Some(p)
    } else {
        None
    }
}

/// 生成不重名的目标目录
fn unique_dir(root: &Path, stem: &str) -> PathBuf {
    let mut p = root.join(stem);
    if !p.exists() {
        return p;
    }
    for i in 2..9999 {
        p = root.join(format!("{} ({})", stem, i));
        if !p.exists() {
            return p;
        }
    }
    root.join(format!("{}-{}", stem, std::process::id()))
}

/// 导入一个 zip 世界包。返回最终使用的目录名。
pub fn import_zip(cfg: &Config, src: &Path) -> Result<String, String> {
    let root = saves_dir(cfg);
    fs::create_dir_all(&root).map_err(|e| format!("创建 saves 目录失败：{}", e))?;

    let file = fs::File::open(src).map_err(|e| format!("打开压缩包失败：{}", e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("不是有效的 zip 世界包：{}", e))?;

    // 先看压缩包结构：如果所有文件都在同一个顶层文件夹里、而且它下面有 level.dat，
    // 就把顶层剥掉，直接落到 saves/<那个名字>，避免多套一层目录。
    let mut tops: Vec<String> = Vec::new();
    let mut has_level_at_root = false;
    for i in 0..zip.len() {
        let Ok(e) = zip.by_index(i) else { continue };
        let Some(p) = e.enclosed_name() else { continue }; // 自带 zip-slip 防护
        let segs: Vec<String> = p
            .components()
            .filter_map(|c| match c {
                std::path::Component::Normal(s) => Some(s.to_string_lossy().to_string()),
                _ => None,
            })
            .collect();
        if segs.is_empty() {
            continue;
        }
        if segs.len() >= 2 && segs[1] == "level.dat" && segs.len() == 2 {
            if !tops.contains(&segs[0]) {
                tops.push(segs[0].clone());
            }
        }
        if segs.len() == 1 && segs[0] == "level.dat" {
            has_level_at_root = true;
        }
    }

    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "world".into());
    let (dest, strip): (PathBuf, Option<String>) = if !has_level_at_root && tops.len() == 1 {
        let top = tops[0].clone();
        (unique_dir(&root, &top), Some(top))
    } else {
        (unique_dir(&root, &stem), None)
    };
    extract_into(&mut zip, &dest, strip.as_deref())
}

fn extract_into(
    zip: &mut zip::ZipArchive<fs::File>,
    dest: &Path,
    strip: Option<&str>,
) -> Result<String, String> {
    let name = dest
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    fs::create_dir_all(dest).map_err(|e| format!("创建存档目录失败：{}", e))?;
    for i in 0..zip.len() {
        let mut e = match zip.by_index(i) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let Some(rel) = e.enclosed_name() else { continue };
        let segs: Vec<String> = rel
            .components()
            .filter_map(|c| match c {
                std::path::Component::Normal(s) => Some(s.to_string_lossy().to_string()),
                _ => None,
            })
            .collect();
        if segs.is_empty() {
            continue;
        }
        let skip = strip.map(|s| segs[0] != s).unwrap_or(false);
        if skip {
            continue;
        }
        let rel_segs: &[String] = if strip.is_some() { &segs[1..] } else { &segs[..] };
        if rel_segs.is_empty() {
            continue;
        }
        let mut out = dest.to_path_buf();
        for s in rel_segs {
            out.push(s);
        }
        if e.is_dir() {
            let _ = fs::create_dir_all(&out);
            continue;
        }
        if let Some(parent) = out.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut f = match fs::File::create(&out) {
            Ok(f) => f,
            Err(_) => continue,
        };
        let mut buf = Vec::with_capacity(e.size() as usize);
        if e.read_to_end(&mut buf).is_ok() {
            let _ = f.write_all(&buf);
        }
    }
    if !dest.join("level.dat").is_file() {
        return Err(format!("这个压缩包里没找到 level.dat（{}）", name));
    }
    Ok(name)
}

/// 备份某个存档成 zip，返回备份文件路径
pub fn backup(cfg: &Config, name: &str) -> Result<String, String> {
    let dir = world_dir(cfg, name).ok_or_else(|| format!("存档不存在：{}", name))?;
    let out_dir = PathBuf::from(&cfg.game_dir).join("backups").join("worlds");
    fs::create_dir_all(&out_dir).map_err(|e| format!("创建备份目录失败：{}", e))?;
    let safe: String = name
        .chars()
        .map(|c| if r#"\/*?"<>|:"#.contains(c) { '_' } else { c })
        .collect();
    let path = out_dir.join(format!("{}-{}.zip", safe, stamp()));

    let f = fs::File::create(&path).map_err(|e| format!("创建备份文件失败：{}", e))?;
    let mut zw = zip::ZipWriter::new(f);
    let opts: zip::write::FileOptions<'_, ()> = zip::write::FileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    // 递归收集目录
    fn collect(base: &Path, cur: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = fs::read_dir(cur) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                collect(base, &p, out);
            } else {
                out.push(p);
            }
        }
    }
    let mut files: Vec<PathBuf> = Vec::new();
    collect(&dir, &dir, &mut files);
    for p in files {
        let rel = p.strip_prefix(&dir).unwrap_or(&p);
        let rel_s = rel.to_string_lossy().replace('\\', "/");
        if zw.start_file(rel_s, opts).is_ok() {
            if let Ok(mut src) = fs::File::open(&p) {
                let mut buf = Vec::new();
                if src.read_to_end(&mut buf).is_ok() {
                    let _ = zw.write_all(&buf);
                }
            }
        }
    }
    let _ = zw.finish();
    Ok(path.to_string_lossy().to_string())
}

fn stamp() -> String {
    // 不引入时间库：把 UNIX 秒手动折成 UTC 的 YYYYMMDD-HHMMSS
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs / 86400;
    let rem = secs % 86400;
    let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // days -> y/m/d（civil_from_days 算法）
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", y, m, d, h, mi, s)
}

pub fn delete(cfg: &Config, name: &str) -> Result<(), String> {
    let dir = world_dir(cfg, name).ok_or_else(|| format!("存档不存在：{}", name))?;
    fs::remove_dir_all(&dir).map_err(|e| format!("删除失败（游戏正在占用？）：{}", e))
}

pub fn rename(cfg: &Config, name: &str, to: &str) -> Result<String, String> {
    let dir = world_dir(cfg, name).ok_or_else(|| format!("存档不存在：{}", name))?;
    let to = to.trim();
    if !safe_name(to) {
        return Err("名字里不能有斜杠、冒号之类的字符".into());
    }
    let dst = saves_dir(cfg).join(to);
    if dst.exists() {
        return Err("已经有同名的存档了".into());
    }
    fs::rename(&dir, &dst).map_err(|e| format!("重命名失败：{}", e))?;
    Ok(to.to_string())
}

pub fn icon_bytes(cfg: &Config, name: &str) -> Option<Vec<u8>> {
    let dir = world_dir(cfg, name)?;
    fs::read(dir.join("icon.png")).ok()
}

/// 存档数量（用于界面上提示）
pub fn count(cfg: &Config) -> usize {
    scan(cfg).len()
}

/// 扫描结果的精简版（给启动页显示“最近玩的世界”用）
pub fn latest(cfg: &Config) -> Option<Value> {
    scan(cfg).into_iter().next()
}

// 让 App 在需要时能直接调用
#[allow(dead_code)]
pub fn scan_app(app: &Arc<App>) -> Vec<Value> {
    let cfg = app.config.lock().unwrap().clone();
    scan(&cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        serde_json::from_str(
            r#"{"game_dir":"/tmp/.minecraft-test","version":"","player":"Steve",
               "memory_mb":4096,"java_path":"","jvm_args":"","width":854,"height":480,
               "fullscreen":false,"mirror":true,"download_assets":true,"keep_log":true,"port":7410,"ms_client_id":""}"#,
        )
        .unwrap()
    }

    #[test]
    fn reads_level_dat() {
        let list = scan(&cfg());
        assert!(!list.is_empty(), "应该扫到存档");
        let hit = list
            .iter()
            .find(|v| v["folder"] == "hardcore_run")
            .expect("hardcore_run 应该被扫到");
        assert_eq!(hit["title"], "极限模式存档");
        assert_eq!(hit["version"], "1.19.2");
        assert_eq!(hit["hardcore"], true);
    }

    #[test]
    fn imports_zip_world() {
        let name = import_zip(&cfg(), Path::new("/tmp/测试世界包.zip")).expect("导入应成功");
        let dir = saves_dir(&cfg()).join(&name);
        assert!(dir.join("level.dat").is_file());
        assert!(dir.join("region").join("r.0.0.mca").is_file(), "region 也要解出来");
        // 再导一次应该生成重名后缀而不是覆盖
        let again = import_zip(&cfg(), Path::new("/tmp/测试世界包.zip")).expect("第二次导入应成功");
        assert_ne!(again, name, "重名应自动加序号");
    }

    #[test]
    fn backups_world() {
        let p = backup(&cfg(), "樱花生存世界").expect("备份应成功");
        assert!(Path::new(&p).is_file());
        let size = fs::metadata(&p).unwrap().len();
        assert!(size > 0, "备份文件不应该为空");
        let mut z = zip::ZipArchive::new(fs::File::open(&p).unwrap()).unwrap();
        assert!(z.by_name("level.dat").is_ok(), "备份里应该有 level.dat");
        assert!(z.by_name("region/r.0.0.mca").is_ok(), "备份里应该有 region");
    }
}
