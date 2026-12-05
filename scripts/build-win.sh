#!/usr/bin/env bash
# 沙箱内一键构建 Windows 版：编译 → SFX 打包 → 便携包 zip → sha256
# 用法: bash scripts/build-win.sh [输出目录]
set -euo pipefail

[ -f /home/user/toolchain/env.sh ] && . /home/user/toolchain/env.sh
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER:-x86_64-w64-mingw32-gcc}

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

VER=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
OUT=${1:-/tmp/anvil-build/$VER}
rm -rf "$OUT"; mkdir -p "$OUT/portable"

echo "==> 版本 $VER，输出 $OUT"
echo "==> [1/4] 编译主程序"
touch build.rs
# 必须带 windows-webview：不带的话主程序会退回「拿系统浏览器打开界面」，
# 用户看到的就是每次双击都弹 Edge，而不是内嵌窗口。
cargo build --release --features windows-webview --target x86_64-pc-windows-gnu

echo "==> [2/4] 打包自解压单文件（SFX）"
cp target/x86_64-pc-windows-gnu/release/AnvilLauncher.exe sfx-bootstrap/res/launcher.exe
( cd sfx-bootstrap && touch build.rs && cargo build --release --target x86_64-pc-windows-gnu )
cp sfx-bootstrap/target/x86_64-pc-windows-gnu/release/AnvilLauncher.exe "$OUT/AnvilLauncher-Single.exe"

echo "==> [3/4] 生成便携包"
cp target/x86_64-pc-windows-gnu/release/AnvilLauncher.exe "$OUT/portable/"
cp sfx-bootstrap/res/WebView2Loader.dll "$OUT/portable/"
( cd "$OUT/portable" && zip -q -r ../AnvilLauncher-Portable.zip . )

echo "==> [4/4] 校验"
cd "$OUT"
ls -l AnvilLauncher-Single.exe AnvilLauncher-Portable.zip portable/AnvilLauncher.exe | awk '{print $5, $9}'
sha256sum AnvilLauncher-Single.exe AnvilLauncher-Portable.zip portable/AnvilLauncher.exe > SHA256SUMS.txt
cat SHA256SUMS.txt
echo "==> 完成：$OUT"
