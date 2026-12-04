use serde::Serialize;
use serde_json::Value;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;

use crate::config::Config;
use crate::msauth::SavedAccount;

#[derive(Serialize, Clone, Default, Debug)]
pub struct MsFlow {
    pub state: String,
    pub message: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_at: u64,
}

#[derive(Serialize, Clone, Default, Debug)]
pub struct Task {
    pub running: bool,
    pub stage: String,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
    /// "install" / "launch" / "check"
    pub kind: String,
    pub bytes: u64,
    /// 实时下载速率（字节/秒，指数平滑），前端直接显示
    pub speed: f64,
    #[serde(skip)]
    pub last_tick: Option<std::time::Instant>,
    #[serde(skip)]
    pub last_bytes: u64,
}

pub struct App {
    pub config: Mutex<Config>,
    pub task: Mutex<Task>,
    pub logs: Mutex<Vec<String>>,
    pub sse: Mutex<Vec<Sender<String>>>,
    pub installed: Mutex<Vec<String>>,
    pub java_ver: Mutex<Option<String>>,
    pub manifest: Mutex<Option<Value>>,
    pub child: Mutex<Option<Child>>,
    pub busy: AtomicBool,
    pub accounts: Mutex<Vec<SavedAccount>>,
    pub active: Mutex<Option<String>>,
    pub ms: Mutex<MsFlow>,
    /// 上一次游戏进程的退出码（崩溃归类要用）
    pub last_exit: Mutex<Option<i64>>,
    /// 最近一次更新检查的结果（启动后自动检查也会写这里）
    pub update: Mutex<Option<Value>>,
}

impl App {
    pub fn new(cfg: Config, accounts: Vec<SavedAccount>) -> Self {
        let initial_active = accounts.first().map(|a| a.username.clone());
        App {
            config: Mutex::new(cfg),
            task: Mutex::new(Task::default()),
            logs: Mutex::new(Vec::new()),
            sse: Mutex::new(Vec::new()),
            installed: Mutex::new(Vec::new()),
            java_ver: Mutex::new(None),
            manifest: Mutex::new(None),
            child: Mutex::new(None),
            busy: AtomicBool::new(false),
            accounts: Mutex::new(accounts),
            active: Mutex::new(initial_active),
            ms: Mutex::new(MsFlow::default()),
            last_exit: Mutex::new(None),
            update: Mutex::new(None),
        }
    }

    pub fn active_account(&self) -> Option<SavedAccount> {
        let active = self.active.lock().unwrap().clone();
        active.and_then(|name| {
            self.accounts
                .lock()
                .unwrap()
                .iter()
                .find(|a| a.username == name)
                .cloned()
        })
    }

    pub fn upsert_account(&self, acc: SavedAccount) {
        let mut list = self.accounts.lock().unwrap();
        if let Some(i) = list.iter().position(|a| a.username == acc.username) {
            list[i] = acc.clone();
        } else {
            list.push(acc.clone());
        }
        *self.active.lock().unwrap() = Some(acc.username.clone());
        crate::config::save_accounts(&list);
    }

    pub fn logout(&self) {
        let name = self.active.lock().unwrap().clone();
        if let Some(n) = name {
            let mut list = self.accounts.lock().unwrap();
            list.retain(|a| a.username != n);
            crate::config::save_accounts(&list);
        }
        *self.active.lock().unwrap() = None;
    }

    pub fn log(&self, line: impl Into<String>) {
        let line = redact_tokens(&line.into());
        let ts = current_clock();
        let full = format!("[{}] {}", ts, line);
        {
            let mut logs = self.logs.lock().unwrap();
            logs.push(full.clone());
            if logs.len() > 4000 {
                let drain = logs.len() - 4000;
                logs.drain(0..drain);
            }
        }
        // 同步落盘到 launcher.log，崩溃/失败后可直接翻看
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(crate::config::log_path())
        {
            use std::io::Write;
            let _ = writeln!(f, "{}", full);
        }
        let mut sse = self.sse.lock().unwrap();
        sse.retain(|tx| tx.send(full.clone()).is_ok());
    }

    pub fn subscribe(&self) -> (std::sync::mpsc::Receiver<String>, Vec<String>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let snap = {
            let mut sse = self.sse.lock().unwrap();
            sse.push(tx);
            let logs = self.logs.lock().unwrap();
            logs.iter().rev().take(200).rev().cloned().collect::<Vec<_>>()
        };
        (rx, snap)
    }

    pub fn stage(&self, s: impl Into<String>) {
        let mut t = self.task.lock().unwrap();
        t.stage = s.into();
    }

    /// 双语阶段文案
    pub fn stage_t(&self, zh: impl Into<String>, en: impl Into<String>) {
        let s = crate::i18n::tf(zh.into(), en.into());
        self.stage(s);
    }

    /// 双语日志
    pub fn log_t(&self, zh: impl Into<String>, en: impl Into<String>) {
        let s = crate::i18n::tf(zh.into(), en.into());
        self.log(s);
    }

    pub fn add_total(&self, n: u64) {
        let mut t = self.task.lock().unwrap();
        t.total += n;
    }

    /// 累加已下载字节并顺带估算实时速率（0.6 秒一个采样窗口，指数平滑避免数字乱跳）
    pub fn add_bytes(&self, n: u64) {
        let mut t = self.task.lock().unwrap();
        t.bytes += n;
        let now = std::time::Instant::now();
        // 第一次只记基准点，否则 last_tick 会一直是 None、速率永远算不出来
        let Some(since) = t.last_tick else {
            t.last_tick = Some(now);
            t.last_bytes = t.bytes;
            return;
        };
        let dt = now.duration_since(since).as_secs_f64();
        if dt >= 0.6 {
            let inst = (t.bytes.saturating_sub(t.last_bytes) as f64 / dt).max(0.0);
            t.speed = if t.speed > 0.0 { t.speed * 0.6 + inst * 0.4 } else { inst };
            t.last_bytes = t.bytes;
            t.last_tick = Some(now);
        }
    }

    pub fn inc(&self, n: u64) {
        let mut t = self.task.lock().unwrap();
        t.done += n;
    }

    pub fn begin(&self, kind: &str) {
        let mut t = self.task.lock().unwrap();
        *t = Task { running: true, kind: kind.to_string(), ..Default::default() };
    }

    pub fn finish(&self, ok: bool, err: Option<String>) {
        let mut t = self.task.lock().unwrap();
        t.running = false;
        t.stage = if ok {
            crate::i18n::t("完成", "Done")
        } else {
            crate::i18n::t("失败", "Failed")
        };
        t.error = err;
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }
    pub fn set_busy(&self, v: bool) {
        self.busy.store(v, Ordering::SeqCst);
    }
}

fn current_clock() -> String {
    // 仅用于日志时间戳，避免引入时间库：用 UNIX 时间换算本地时区不便，直接读取系统本地时间格式
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let secs = now % 86400;
    let tz = if cfg!(windows) { 8 * 3600 } else { 8 * 3600 };
    let local = secs + tz;
    format!(
        "{:02}:{:02}:{:02}",
        (local / 3600) % 24,
        (local / 60) % 60,
        local % 60
    )
}

/// 把日志里可能出现的登录凭据打码：启动命令行带 --accessToken，回包里有 access_token。
/// 日志是明文落盘的，不脱敏等于把账号交给任何能读到 launcher.log 的程序。
fn redact_tokens(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(i) = rest.find("--accessToken") {
        let (head, tail) = rest.split_at(i + "--accessToken".len());
        out.push_str(head);
        // 跳过等号/空格，把 token 本体换掉
        let t = tail.trim_start_matches(['=', ' ']);
        let end = t.find(char::is_whitespace).unwrap_or(t.len());
        if end > 0 {
            out.push_str("=<已隐藏>");
            rest = &t[end..];
        } else {
            rest = tail;
        }
    }
    out.push_str(rest);

    // JSON 里的 "access_token": "xxxx"
    let mut out2 = String::with_capacity(out.len());
    let mut r2 = out.as_str();
    while let Some(i) = r2.find("\"access_token\"") {
        let (head, tail) = r2.split_at(i + "\"access_token\"".len());
        out2.push_str(head);
        let t = tail.trim_start_matches([':', ' ', '"']);
        let end = t.find('"').unwrap_or(t.len());
        if end > 0 {
            out2.push_str(": \"<已隐藏>\"");
            r2 = &t[end + 1..];
        } else {
            r2 = tail;
        }
    }
    out2.push_str(r2);
    out2
}
