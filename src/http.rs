//! 极简 HTTP/1.1 服务端（仅本机使用）：普通请求 + SSE 推送，全部由标准库实现。

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn json<T: serde::de::DeserializeOwned>(&self) -> Option<T> {
        serde_json::from_slice(&self.body).ok()
    }
}

pub struct Response {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
    pub extra_headers: Vec<(String, String)>,
}

impl Response {
    pub fn new(status: u16, ctype: &str, body: Vec<u8>) -> Self {
        Response { status, content_type: ctype.to_string(), body, extra_headers: Vec::new() }
    }
    /// 带自定义响应头（例如视频壁纸要用的 Content-Range / Accept-Ranges）
    pub fn with_headers(
        status: u16,
        ctype: &str,
        body: Vec<u8>,
        extra_headers: Vec<(String, String)>,
    ) -> Self {
        Response {
            status,
            content_type: ctype.to_string(),
            body,
            extra_headers,
        }
    }
    pub fn json(v: serde_json::Value) -> Self {
        Response::new(200, "application/json; charset=utf-8", v.to_string().into_bytes())
    }
    pub fn text(s: &str) -> Self {
        Response::new(200, "text/plain; charset=utf-8", s.as_bytes().to_vec())
    }
    pub fn html(s: &'static str) -> Self {
        Response::new(200, "text/html; charset=utf-8", s.as_bytes().to_vec())
    }
    pub fn err(msg: &str) -> Self {
        Response::new(200, "application/json; charset=utf-8",
            serde_json::json!({"ok": false, "error": msg}).to_string().into_bytes())
    }
}

pub enum Reply {
    Full(Response),
    EventStream(Receiver<String>, Vec<String>),
}

fn read_request(mut stream: &TcpStream) -> Option<Request> {
    let mut buf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 4096];
    // 读到请求头结束
    loop {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if buf.len() > 1 << 20 {
            return None;
        }
    }
    let head_end = buf.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.clone(), String::new()),
    };
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let content_len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = buf[head_end..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_len);
    Some(Request { method, path, query, headers, body })
}

fn write_full(mut s: &TcpStream, r: Response) {
    let reason = match r.status {
        200 => "OK",
        206 => "Partial Content",
        404 => "Not Found",
        413 => "Payload Too Large",
        416 => "Range Not Satisfiable",
        _ => "OK",
    };
    let mut extra = String::new();
    for (k, v) in &r.extra_headers {
        extra.push_str(k);
        extra.push_str(": ");
        extra.push_str(v);
        extra.push_str("\r\n");
    }
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{}Cache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        r.status, reason, r.content_type, r.body.len(), extra
    );
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(&r.body);
    let _ = s.flush();
}

fn write_sse(mut s: &TcpStream, rx: Receiver<String>, snapshot: Vec<String>) {
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\nAccess-Control-Allow-Origin: *\r\n\r\n";
    if s.write_all(head.as_bytes()).is_err() {
        return;
    }
    for line in snapshot {
        if s.write_all(format!("data: {}\n\n", line.replace('\n', " ")).as_bytes()).is_err() {
            return;
        }
    }
    let _ = s.flush();
    loop {
        match rx.recv_timeout(Duration::from_secs(15)) {
            Ok(line) => {
                if s.write_all(format!("data: {}\n\n", line.replace('\n', " ")).as_bytes()).is_err() {
                    return;
                }
                let _ = s.flush();
            }
            Err(RecvTimeoutError::Timeout) => {
                if s.write_all(b": ping\n\n").is_err() {
                    return;
                }
                let _ = s.flush();
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// 启动服务；handler 返回 Reply。阻塞运行。
pub fn serve<F>(port: u16, handler: F) -> std::io::Result<()>
where
    F: Fn(&Request) -> Reply + Send + Sync + 'static,
 {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    serve_on(listener, handler)
}

/// 用调用方已经绑定好的监听器跑服务。
/// 端口探测时已经 bind 过一次，若丢弃再重新 bind，中间可能被抢或撞上 TIME_WAIT，
/// 就会出现「界面地址打印了但服务起不来」的情况，所以直接把 listener 交过来。
pub fn serve_on<F>(listener: TcpListener, handler: F) -> std::io::Result<()>
where
    F: Fn(&Request) -> Reply + Send + Sync + 'static,
{
    let handler = Arc::new(handler);
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let h = handler.clone();
        thread::spawn(move || {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
            let Some(req) = read_request(&stream) else {
                let r = Response::new(400, "text/plain", b"bad request".to_vec());
                write_full(&stream, r);
                return;
            };
            match h(&req) {
                Reply::Full(r) => write_full(&stream, r),
                Reply::EventStream(rx, snap) => write_sse(&stream, rx, snap),
            }
        });
    }
    Ok(())
}
