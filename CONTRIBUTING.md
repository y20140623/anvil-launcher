# 参与开发

## 提 Issue

- 崩溃 / 启动失败：请附上「日志」页里的内容，或 `launcher.log` 末尾 200 行，并用 `---` 分隔贴出 `latest.log` 的报错段。
- 请说明：MC 版本、模组加载器、Java 版本、Windows 版本。
- 不要贴 `accounts.json` 或任何包含令牌、客户端 ID 的内容。

## 提 PR

1. `cargo build` 能在 Linux 或 Windows 上通过。
2. 前端改动在 `web/` 里，注意这些文件是通过 `include_str!` 编进二进制的，改完必须重新 `cargo build` 才生效。
3. 文案要中英双语：`web/i18n.js` 的 `zh` 与 `en` 两个对象都要加，不能只加一边。
4. 新增诊断规则请写在 `src/crash.rs` 的 `RULES`，并且必须给「人话解释 + 分步操作」，不要只写日志关键词。
5. 不要提交 `target/`、`dist/`、`launcher.json`、`accounts.json`、`launcher.log`。

## 构建

```bash
# Linux / Windows 本机
cargo build --release

# Linux 上交叉编译 Windows
rustup target add x86_64-pc-windows-gnu
sudo apt-get install -y mingw-w64
cargo build --release --target x86_64-pc-windows-gnu --features windows-webview
```

不带 Mojang 素材构建（会自动用 `assets/fallback/` 里的自绘图标）：

```bash
cargo build --release --no-default-features
```
