# Anvil Launcher（铁砧启动器）

一个用 **Rust 从零写出来的** Minecraft: Java 版第三方启动器。后台起一个只监听本机的微型 Web 服务，前台是 **wry/tao 内嵌的独立应用窗口**（不弹外部浏览器），成品就是一个 EXE。

> 名字里的 “Anvil / 铁砧” 取自游戏里的铁砧方块，暗示「用 Rust 锻造」。本项目与 Mojang、Microsoft 没有任何隶属关系，也不内置任何第三方的客户端 ID。

> **当前是公开测试版（Beta）**：功能可用，但仍可能有 Bug。遇到问题请[提交 Issue](https://github.com/y20140623/anvil-launcher/issues)，最好附上启动器里「设置 → 关于与反馈 → 打包诊断文件」生成的 zip。

## 长什么样

首次启动会先弹一个语言选择框（简体中文 / English，按系统语言预选），之后也能在设置里随时切。左侧竖向导航（启动 / 下载 / 世界 / 设置 / 日志），首页是整屏游戏壁纸 + 左下配置玻璃卡 + 右下大号「启动游戏」按钮；深色像素风主题，壁纸可换本地图片或动态壁纸。

![首页](docs/screenshots/home.png)

<details>
<summary>设置页 / 崩溃诊断弹窗</summary>

![设置页](docs/screenshots/settings.png)

![崩溃诊断](docs/screenshots/crash-dialog.png)

</details>

> 上面几张图用的是示例数据（玩家名 Steve、游戏目录在临时路径），不含任何真实账号信息。

---

## 它做了什么

| 能力 | 说明 |
| --- | --- |
| 版本清单 | 在线拉取 Mojang 官方 `version_manifest_v2.json`（当前 900+ 个版本），失败自动切 BMCLAPI 国内镜像 |
| 完整安装 | libraries 逐个 SHA1 校验、natives 解压、client jar、资源索引、音效/贴图/语言文件全量补全 |
| 断点续传 | 已存在且 SHA1 匹配的文件直接跳过，中断后重新点“安装”即可继续 |
| 多线程下载 | 全局连接池 + 16 线程并发，实测比逐文件新建连接快 10 倍以上 |
| 参数拼装 | 兼容 1.13+ 的 `arguments` 新格式与 1.6 时代的 `minecraftArguments` 老格式，按 os.name / os.arch / features 规则过滤 |
| 离线登录 | `OfflinePlayer:<名字>` 生成 UUID v3，单机、局域网联机都可用 |
| 微软正版链路 | 设备码 OAuth → Xbox Live → XSTS → Minecraft 服务 → 玩家档案；令牌可续期，账号存档到 `accounts.json` |
| 启动控制 | 内存自动/自定义分配、进程优先级、JVM 参数、分辨率、全屏，java 路径自动探测（PATH + Program Files 常见 JDK 目录） |
| 智能内存 | 默认按「启动那一刻的可用内存」动态算堆上限；另有内存优化，把闲置进程工作集刷进虚拟内存后再启动 |
| 实时日志 | Java 进程的 stdout/stderr 逐行抓取，通过 SSE 推到网页，错误行红色高亮 |
| 进程管理 | 一键结束游戏进程；关掉启动器不会带走游戏 |
| 模组下载 | 从 Modrinth 搜索模组 / 资源包 / 光影 / 数据包 / 整合包，下载时自动拉必需依赖，校验 SHA1 后放进对应目录 |
| 背景壁纸 | 内置三张实拍存档光影壁纸，也可选本地图片或动态壁纸（gif/mp4/webm 循环播放），设置立即生效并持久化 |
| 无痕运行 | 游戏进程优先用 `javaw.exe`，并额外兜底隐藏控制台窗口，启动全程不闪 CMD 黑窗；进入游戏 2.5 秒后自动关闭输入法 |
| 世界管理 | 扫描游戏目录 `saves` 下所有存档，自己解析 `level.dat` 里的世界名、游戏版本、游戏模式、极限模式标记、最后游玩时间，配上存档 `icon.png` 显示；支持导入 `.zip` 世界包、一键备份成 zip、重命名、打开文件夹、删除（删除要连点两次确认） |
| 中英双语 | 首次启动弹一次语言选择（简体中文 / English），选完写进配置；设置页可随时切换，界面、阶段进度、报错、登录提示全部即时双语，不用重启 |
| 单文件发行 | 独立 SFX 自解压引导器内嵌主程序 + `WebView2Loader.dll`，解压到 `%LOCALAPPDATA%\AnvilLauncher\` 后启动，一个 exe 就能跑 |

界面五个页签：**启动 / 下载 / 世界 / 设置 / 日志**；下载页分「游戏版本」和「资源下载」两块，世界页是本地存档管理器。

## 怎么用（Windows）

**最省事**：直接双击 `Anvil Launcher.exe`（单文件版），它会自动解压到 `%LOCALAPPDATA%\AnvilLauncher\` 再拉起界面。

想自己摆文件夹就用 `dist/windows/` 里那一份：`mc-rust-launcher.exe` 和 `WebView2Loader.dll` 必须同目录。

1. 双击启动，弹出启动器自己的独立窗口（不打开浏览器）。
2. 进「下载 → 游戏版本」，搜 `1.21.4` 之类的版本号 → 点「安装」等进度条走完。
3. 回「启动」，选版本、填玩家名（离线名，随便取）→ 点「开始游戏」。
4. Java 需要自己准备：**1.17 及以上要 Java 17/21，1.12 及以下要 Java 8**。在「设置 → Java 运行时」点「自动检测」，或手动填 `java.exe` 的完整路径。
5. 内存不用管：默认「自动分配」，启动时按当时剩余内存算堆上限。想手动控制就切「自定义」，填预留给其他程序的 GB；再想更顺滑可以开「启动游戏时自动内存优化」。

配置保存在 exe 同目录的 `launcher.json`（目录不可写时退到 `%APPDATA%\mc-rust-launcher\`）；已登录账号保存在同目录 `accounts.json`。这两个文件和 `wallpapers/`、`webview-data/` 都不进版本库。

### 账号：离线 / 微软正版

首页账号卡片默认是「离线模式」。点「微软账号登录」会走和 PCL / HMCL 一样的设备码流程：启动器给出设备码与链接 → 浏览器里输入代码并允许访问 → 回启动器显示「✓ 大功告成」→ 账号挂上，之后启动就是正版身份。

> **关于客户端 ID 的硬性限制**：微软 / Mojang 要求第三方启动器在 Entra 注册的客户端 ID 单独审批。本启动器**不内置、也不借用**任何别人的已审批 ID；在「设置 → 高级 → Microsoft 客户端 ID」填入未获批的 ID 时，官方服务会在最后一步返回 `403 Invalid app registration`。这是平台政策限制，不是启动器故障。整条 OAuth → XBL → XSTS → MC 链路代码已完整实现，ID 可用即可登录。

## 国内玩家下载不了 GitHub 怎么办

GitHub 的页面多数时候能开，但 Releases 的下载常常很慢或者直接断。三种办法，按省事程度排：

1. **转发一份到国内**：把 exe 传一份到 Gitee 的 Release、蓝奏云或你自己的服务器，在 GitHub 的 Release 说明和 README 最前面写上国内下载地址。玩家只是下载包，更新检查仍然走下面第 2 条。
2. **用自定义清单代替 GitHub**（推荐）：在任意国内能访问的地址放一个 JSON，例如 `https://你的域名/anvil.json`：

   ```json
   {
     "version": "0.3.0",
     "url": "https://你的域名/AnvilLauncher.exe",
     "sha256": "c99bf54e02cd…（这个 exe 的校验值，可省略）",
     "notes": "这一版修了什么"
   }
   ```

   启动器设置里「自动更新地址」填这个 URL，就不用再碰 GitHub：检查更新只读这个文件，点「去下载」启动器自己把包拉下来、算一遍 sha256 对上才认，然后放进 `update/` 目录。**关掉启动器再打开，它会在启动的第一秒把新包换上去**（单文件版直接覆盖你双击的那个 exe；独立版走「旧文件改名 → 写入新文件」）。

   算校验值的方法：Windows 上 `certutil -hashfile "Anvil Launcher.exe" SHA256`；Linux/macOS 上 `sha256sum` / `shasum -a 256`。
3. **反向代理**：有域名的话可以用 Cloudflare 之类把 `api.github.com` 与 `objects.githubusercontent.com` 包一层自己的子域，再把这个子域地址填进设置。需要动手配置，且国内到 Cloudflare 的连通性也不保证。

### 具体怎么做（Gitee 一条龙，全免费、不用备案）

1. 注册 [gitee.com](https://gitee.com)（手机号验证即可，免费）。
2. **把代码弄上去**，两条路选一条：
   - 省事：先在 GitHub 建仓库并 `git push`，然后 Gitee 点「新建仓库 → 导入 GitHub 仓库」，一键同步，以后也能一键拉更新。
   - 直接：Gitee 新建空仓库，本地 `git remote add gitee https://gitee.com/你的用户名/anvil-launcher.git` 再 `git push gitee master`。
   - 网页拖文件夹也能传，但务必**先排除 `target/`、`dist/`**（编译产物有几百 MB，GitHub 和 Gitee 都会拒收大文件）。
3. **发一个 Release**：仓库页 →「发行版 / Releases」→「新建发行版」→ 标签填 `v0.2.0` → 把 `Anvil Launcher.exe` 拖进附件框 → 发布。附件单文件限 100 MB，你这个 5 MB 完全够。
4. **复制附件直链**：在发行版页面右键那个 exe 的下载链接 → 复制链接地址，形如
   `https://gitee.com/你的用户名/anvil-launcher/releases/download/v0.2.0/AnvilLauncher.exe`
   Gitee 的附件是**真直链**，浏览器点开就直接开始下载，没有中转页。
5. **写清单**：仓库根目录的 `anvil.json` 把 `version` 和 `url` 改成你自己的，然后提交。清单的地址就是
   `https://gitee.com/你的用户名/anvil-launcher/raw/master/anvil.json`
   （`raw/分支名/文件名` 这种写法就是文件原文直链）。
6. **填进启动器**：设置 → 自动更新地址 → 粘上面那个 raw 地址 → 保存 → 点「检查更新」。

一个小提醒：Gitee 对公开仓库有「开源审核」，新仓库可能先显示为审核中，通过后才对外可见。审核看的是有没有 README、许可证、真实代码，你这些都有，正常能过。

### 连仓库都不想建：jsDelivr 直链

jsDelivr 能直接把 GitHub 仓库里的文件当 CDN 发，国内基本能开、免费。做法是把 exe 放进仓库（比如 `dist/AnvilLauncher.exe`，4.4 MB，没超它 20 MB 的单文件限制），然后：

```
https://cdn.jsdelivr.net/gh/你的用户名/anvil-launcher@main/dist/AnvilLauncher.exe
```

这个地址可以直接写进 `anvil.json` 的 `url`。缺点是 exe 进了 git 历史，以后每发一版仓库都会变大，所以只适合偶尔更新。

### 蓝奏云能不能用

能，但**不适合当自动更新的直链**：蓝奏云的分享页要人在浏览器里点「普通下载」，中间还有广告页和限速，链接也不是稳定的直链，第三方解析接口经常失效。它适合你在 QQ 群、贴吧里贴一句「下不了 GitHub 的去这儿下」，让人手动点一下；写进 `anvil.json` 就会时好时坏。

仓库自带的行为：填 `owner/repo` 时先试 GitHub API，不通就退到 `releases/latest` 的跳转地址解析 tag；填 `http(s)://…` 时只拉那个 JSON，两者都不依赖对方。

## 遇到 Bug 怎么反馈

不用会编程，也不用自己翻日志：

1. 打开 **设置 → 关于与反馈**。
2. 点 **打包诊断文件**，会在启动器目录的 `diagnostics/` 下生成一个 zip（诊断报告 + 启动器日志 + 最近的游戏崩溃报告 + 游戏 latest.log），并自动打开所在文件夹。
3. 点 **提交问题（GitHub Issue）**，浏览器会打开一个已填好模板的 Issue，你补两句「发生了什么、怎么触发的」，再把刚才的 zip 拖进去即可。

也可以只点 **复制诊断信息**，直接粘贴到 Issue 或群里。诊断内容包含版本号、系统与内存、Java 版本与路径、游戏目录、当前版本、已装版本、脱敏后的设置和最近 40 条日志；**不含密码与访问令牌**，令牌类字段会写成 `***`。

## 自己编译

```bash
# 需要 Rust 1.80+
cargo build --release            # Linux / macOS
# 产物：target/release/AnvilLauncher

# Windows 上直接
cargo build --release
# 产物：target\release\AnvilLauncher.exe

# 在 Linux 上交叉编译 Windows 版（需要 mingw-w64）
rustup target add x86_64-pc-windows-gnu
sudo apt install gcc-mingw-w64-x86-64
CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc \
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
cargo build --release --target x86_64-pc-windows-gnu --features windows-webview
# 产物：target/x86_64-pc-windows-gnu/release/AnvilLauncher.exe
# build.rs 用 windres 把 assets/anvil.ico 与版本信息嵌进 exe；资源编译失败只警告、不中断构建
# 运行时把 webview2-com-sys 里的 x64/WebView2Loader.dll 放在 exe 同目录
```

核心依赖：`serde` / `serde_json` / `sha1` / `md5` / `ureq` / `zip`；Windows 独立窗口可选引入 `wry` / `tao`。HTTP 服务、SSE、静态资源全部用标准库手写，界面用 `include_str!` 编译进二进制。

## 代码结构

```
src/main.rs          入口：读配置、找空闲端口、拉起服务、开窗口
src/http.rs          手写 HTTP/1.1 服务 + EventSource 推送（标准库 TcpListener）
src/api.rs           路由：/api/state、/api/versions、/api/install、/api/launch、/api/walls、/api/mem/optimize …
src/mc.rs            核心：清单解析、规则判定、多线程下载、natives 解压、参数拼装、堆大小计算、spawn Java
src/msauth.rs        微软登录：设备码 OAuth、XBL/XSTS/MC 交换、档案拉取、令牌刷新
src/config.rs        配置结构、读写、默认值（旧配置缺字段自动补默认）
src/state.rs         共享状态：任务进度、日志环形缓冲、SSE 订阅者、账号存档
src/win.rs           Windows 辅助：隐藏控制台窗口、设置进程优先级、总/可用内存、内存优化、另存为对话框
src/ime.rs           进入游戏后关闭输入法，避免中文输入卡住 WASD
src/modpack.rs       Modrinth 搜索与文件下载
web/index.html       界面骨架
web/style.css        像素风深色主题
web/app.js           交互逻辑（无框架、无打包）
sfx-bootstrap/       单文件自解压引导器（独立 crate，内嵌主程序和 DLL）
```

## 实测情况

- **最新快照 26.4-pre-2 + Fabric**：清单/依赖校验/参数拼装/启动全链路通过，正版账号设备码登录也在这套环境里跑通。
- **1.21.4 + Java 21**：全量安装（113 个依赖库 + 1 个客户端 jar + 4041 个资源对象，约 500 MB，全部按 SHA1 校验）→ 启动 → 进入主菜单，正常。
- **1.12.2 + Java 8**：老格式安装（依赖库 + natives 解压到 `versions/1.12.2/natives`）→ 用 `minecraftArguments` 老参数格式启动 → 进入主菜单，正常。
- **Windows 真机（Win11 + JDK 25）**：单文件版、切换壁纸、内存自动分配（16G 机器给出 4.9G→优化后 6.2G）、内存优化（一次处理 245 个进程腾出 1.3G）、进程优先级、无黑窗启动，均实测通过。

## 系统要求

- **Windows 10 / 11（64 位）**：完整功能，内嵌窗口。
- **Windows 7 / 8 / 8.1**：**能启动，但界面会改用系统浏览器打开**。因为微软 2023 年起不再为这些系统提供 WebView2，启动器检测不到就自动降级，功能与界面和 Win10 版完全一致，只是窗口交给浏览器。这也是为什么没有去重写一套原生 UI——重写会丢外观，降级不会。
- **Linux**：源码可编译，浏览器界面模式，未做正式打包验证。
- **macOS / ARM 架构**：暂不支持。

注意：Win7 上跑 Minecraft 1.21 本身受限于 Java 21（官方 JDK 不支持 Win7），能顺畅玩的主要是 1.8–1.12 这些老版本。

## 已知限制

- **正版登录要你自己提供一个已获批的客户端 ID**：完整微软登录链路（设备码 → XBL → XSTS → MC）已写好并真机跑通过，但 Mojang 现在对新应用的 API 接入是人工白名单审核。本启动器**不内置、也不借用**任何人的 ID：设置页有一个「客户端 ID」输入框，填你自己的、已获 Mojang 批准的 Entra Application (client) ID 才能登录；留空时正版按钮不可用，只能离线玩。
- **模组加载器安装**：Fabric / Quilt / Forge 现在可以在版本库里直接装（会自动拉 loader 的 profile json 并合并到版本）；NeoForge 只做了识别，没做安装流程。
- 1.6 以前版本的 `virtual/legacy` 资源映射没实现，那会儿的老版本可能缺音效。
- 资源下载受网络影响较大，国内建议保持「使用 BMCLAPI 镜像」勾选。
- 只在 Windows x64 / Linux x64 上验证过，ARM 设备和 32 位系统没测。
- Windows 独立窗口依赖 WebView2 运行时：Win11 自带，较新的 Win10 一般已有；过旧的系统需要先装一次 Microsoft Edge WebView2 Runtime。

## 安全说明

- 服务只绑定 `127.0.0.1`，不对外开放端口，也没有任何上传行为。
- 所有下载都按版本 JSON 里给出的 URL + SHA1 校验，校验不过的文件会被删掉重下。
- 游戏进程是独立进程，启动器退出不影响游戏运行。
- 仓库里不含 `launcher.json`、`accounts.json`、`launcher.log`、`webview-data/`、`screenshots/`：这些是纯本机数据，可能含客户端 ID、访问令牌与玩家名，已列入 `.gitignore`。
- 登录令牌只存在本机 `accounts.json`，不随任何请求发往外部的第三方服务。

## 素材与版权

**本项目不是 Minecraft 官方产品，与 Mojang Studios、Microsoft 没有隶属关系，也未获其认可。**

> Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.

界面里用到少量 Minecraft 相关美术资源，作为界面示意：

| 文件 | 用途 | 说明 |
| --- | --- | --- |
| `assets/grass-block.png`、`cmd-block.png`、`cobble-block.png`、`gold-block.png` | 版本卡 / 世界卡的方块图标 | 取自 Minecraft Java 版原版材质 |
| `assets/steve-head.png` | 离线模式默认头像 | 由原版默认皮肤裁出 8×8 正面后最近邻放大 |
| `assets/anvil-icon.png`、`assets/anvil.ico` | 应用图标 | 按原版铁砧造型重绘 |

这些都是**界面装饰图标**，不是游戏资源的分发：仓库里不含 `assets` 资源目录、模型、音效、语言文件或任何游戏本体内容，启动器运行时也不会复制这些资源去做别的事。这些素材的版权归 Mojang Studios。

如果你是该素材的权利人并希望移除，**删掉上述文件、以 `--no-default-features` 重新构建**即可：程序会自动改用 `assets/fallback/` 里同尺寸的自绘图标（风格相近、像素不同），功能完全不受影响。这条回退路径是刻意留的，就是为了不需要改代码就能下掉素材。

## 许可证

MIT，见 [LICENSE](LICENSE)。第三方素材（壁纸来自作者本人存档截图）版权归各自所有者；Minecraft 及相关名称、贴图是 Mojang Studios 的商标与版权。

