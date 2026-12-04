use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/anvil.ico");

    let target = env::var("TARGET").unwrap_or_default();
    if !target.contains("windows") {
        return;
    }
    // 交叉编译到 windows-gnu 时用 mingw 的 windres；本机 MSVC 环境用 rc.exe
    let tool = if target.contains("gnu") {
        "x86_64-w64-mingw32-windres"
    } else {
        "windres"
    };
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("app_res.o");
    let status = Command::new(tool)
        .args(["app.rc", "-O", "coff", "-o"])
        .arg(&out)
        .status();
    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg-bins={}", out.display());
        }
        _ => {
            println!("cargo:warning=资源编译失败（图标/版本信息未嵌入），继续构建");
        }
    }
}
