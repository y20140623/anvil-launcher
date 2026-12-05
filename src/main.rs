// Windows 下按 GUI 子系统链接，启动时不再弹出黑色控制台窗口
#![windows_subsystem = "windows"]

mod api;
mod config;
mod crash;
mod diag;
mod fastdl;
mod http;
mod i18n;
mod ime;
mod java;
mod loader;
mod mc;
mod mirror;
mod modpack;
mod msauth;
mod saves;
mod state;
mod update;
mod win;

use std::sync::Arc;
use std::thread;
use std::time::Duration;


/// 用系统默认浏览器打开界面（旧系统 / 没有 WebView2 时的降级方案）
fn open_browser(url: &str) {
    let url2 = url.to_string();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(500));
        let _ = if cfg!(windows) {
            let mut c = std::process::Command::new("cmd");
            c.args(["/C", "start", "", &url2]);
            crate::win::hide_window(&mut c);
            c.spawn()
        } else if cfg!(target_os = "macos") {
            std::process::Command::new("open").arg(&url2).spawn()
        } else {
            std::process::Command::new("xdg-open").arg(&url2).spawn()
        };
    });
}

fn main() {
    // 启动最早一步：把上次下载好的新版本替换上来（Windows 下运行中的 exe 不能直接覆盖，
    // 靠“改名旧文件 → 写入新文件”这个办法实现；单文件版则直接覆盖用户双击的那个外壳）。
    let applied = api::apply_pending_update();
    api::set_update_applied(applied.clone());

    let cfg = config::load();
    i18n::set_lang(&cfg.lang);
    #[allow(unused_variables)]
    let mute = std::env::args().any(|a| a == "--no-browser");
    println!("==============================================");
    println!("  Anvil Launcher  v{}", env!("CARGO_PKG_VERSION"));
    println!("  {}", i18n::t(
        "用 Rust 原生的轻量启动器 · 非官方版本",
        "A lightweight Minecraft launcher written in Rust · unofficial"
    ));
    println!("==============================================");

    let accounts = config::load_accounts();
    let app = Arc::new(state::App::new(cfg.clone(), accounts));
    {
        let installed = mc::scan_installed(&cfg);
        *app.installed.lock().unwrap() = installed;
    }
    {
        let app2 = app.clone();
        let java = cfg.java_path.clone();
        thread::spawn(move || {
            if let Some(v) = config::java_version(&java) {
                println!("[java] {}", v);
                *app2.java_ver.lock().unwrap() = Some(v);
            }
        });
    }
    // 下载节点自动测速：启动时异步跑一次，选官方还是国内镜像（界面不再让用户手选）
    {
        let app2 = app.clone();
        thread::spawn(move || {
            let _ = mirror::apply(&app2);
        });
    }

    // 找一个可用端口
    let mut port = cfg.port.max(1024);
    let listener = loop {
        match std::net::TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => break Some(l),
            Err(_) => {
                port += 1;
                if port > cfg.port.max(1024) + 30 {
                    break None;
                }
            }
        }
    };
    let Some(listener) = listener else {
        eprintln!("无法监听本机端口，请检查防火墙或改 launcher.json 里的 port");
        std::process::exit(1);
    };
    let url = format!("http://127.0.0.1:{}", port);
    println!();
    println!("界面地址：{}", url);
    println!("（关闭本窗口即退出启动器；游戏不会随之关闭）");
    println!();

    // 新手不会自己点「检查更新」：启动 12 秒后自动查一次，有新版就在界面挂提示条
    {
        let app2 = app.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(12));
            update::auto_check(&app2);
        });
    }

    // HTTP 服务放到后台线程
    let app2 = app.clone();
    thread::spawn(move || {
        if let Err(e) = http::serve_on(listener, move |req| api::handle(&app2, req)) {
            eprintln!("服务启动失败: {}", e);
        }
    });

    #[cfg(feature = "windows-webview")]
    {
        use tao::event::{Event, WindowEvent};
        use tao::event_loop::{ControlFlow, EventLoop};
        use tao::window::WindowBuilder;
        use wry::{WebContext, WebViewBuilder};

        // 旧系统（Win7/8/8.1）拿不到 WebView2：别硬撑，直接降级成浏览器界面，
        // 功能与界面完全一样，只是窗口交给浏览器。检测到 WebView2 就照常用内嵌窗口。
        if !crate::win::webview2_available() {
            println!("{}", i18n::t(
                "未检测到 WebView2 运行时，改用浏览器界面启动（功能不受影响）",
                "WebView2 runtime not found; opening the UI in your browser instead"
            ));
            open_browser(&url);
            loop {
                thread::park();
            }
        }

        // 上次没正常退出两次以上：界面缓存可能已损坏，自动重建（修「双击没反应」）
        crate::diag::boot_guard();

        // WebView2 的缓存/配置收进一个固定子目录，别在 exe 旁边堆一堆文件
        let data_dir = config::exe_dir().join("webview-data");
        let _ = std::fs::create_dir_all(&data_dir);
        let mut web_ctx = WebContext::new(Some(data_dir));

        thread::sleep(Duration::from_millis(250));
        let event_loop = EventLoop::new();
        // 窗口标题栏图标：从嵌入的 64x64 RGBA 数据构造
        let win_icon = tao::window::Icon::from_rgba(
            include_bytes!("../assets/icon64.rgba").to_vec(),
            64,
            64,
        )
        .ok();
        let window = WindowBuilder::new()
            .with_title("Anvil Launcher")
            .with_window_icon(win_icon)
            .with_inner_size(tao::dpi::LogicalSize::new(1024.0, 680.0))
            .with_min_inner_size(tao::dpi::LogicalSize::new(720.0, 500.0))
            .build(&event_loop)
            .expect("创建窗口失败");
        // WebView2 缺失时不要让用户看到白屏/闪退，弹提示并给出安装地址（BUG-17）
        let webview = WebViewBuilder::new_with_web_context(&mut web_ctx)
            .with_url(&url)
            .build(&window);
        let _webview = match webview {
            Ok(v) => v,
            Err(e) => {
                // 内嵌窗口起不来（缺运行时 / 被系统策略拦），退回浏览器界面继续跑
                println!("WebView2 初始化失败：{}，改用浏览器界面", e);
                drop(window);
                open_browser(&url);
                loop {
                    thread::park();
                }
            }
        };
        let app3 = app.clone();
        event_loop.run(move |event, _, control_flow| {
            *control_flow = ControlFlow::Wait;
            if let Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } = event
            {
                // 有任务在跑（下载/安装/游戏运行）时二次确认，避免半截文件（BUG-13）
                let busy = app3.task.lock().map(|t| t.running).unwrap_or(false)
                    || app3.child.lock().map(|c| c.is_some()).unwrap_or(false);
                if busy
                    && !crate::win::confirm_close(
                        "Anvil Launcher",
                        "还有任务正在进行（下载 / 安装 / 游戏运行）。\n现在退出会中断它，未完成的下载下次需要重新校验。\n确定要退出吗？",
                    )
                {
                    return;
                }
                crate::diag::clean_exit();
                *control_flow = ControlFlow::Exit;
            }
        });
    }

    #[cfg(not(feature = "windows-webview"))]
    {
        if !mute {
            let url2 = url.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(500));
                let _ = if cfg!(windows) {
                    let mut c = std::process::Command::new("cmd");
                    c.args(["/C", "start", "", &url2]);
                    crate::win::hide_window(&mut c);
                    c.spawn()
                } else if cfg!(target_os = "macos") {
                    std::process::Command::new("open").arg(&url2).spawn()
                } else {
                    std::process::Command::new("xdg-open").arg(&url2).spawn()
                };
            });
        }
        loop {
            thread::park();
        }
    }
}
