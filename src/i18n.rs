//! 极简双语支持：全局语言标记 + `t()` 选词。
//! 语言为空或 "zh"/"zh-CN" 时输出中文，以 "en" 开头时输出英文。
//! 只用于界面可见的文案（阶段、错误、登录状态）；内部日志仍按中文输出。

use std::sync::RwLock;

static LANG: RwLock<String> = RwLock::new(String::new());

pub fn set_lang(l: &str) {
    if let Ok(mut w) = LANG.write() {
        *w = l.to_string();
    }
}

pub fn lang() -> String {
    LANG.read().map(|g| g.clone()).unwrap_or_default()
}

pub fn is_en() -> bool {
    lang().to_ascii_lowercase().starts_with("en")
}

/// 按当前语言二选一
pub fn t(zh: &str, en: &str) -> String {
    if is_en() {
        en.to_string()
    } else {
        zh.to_string()
    }
}

/// 已构造好的字符串二选一（用于 format! 结果）
pub fn tf(zh: String, en: String) -> String {
    if is_en() {
        en
    } else {
        zh
    }
}
