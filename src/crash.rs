//! 崩溃诊断：把游戏日志翻成人话——是什么坏了、为什么坏、下一步点哪里。
//! 除了归类，还会把日志里点名的模组抠出来，供「一键补全前置」直接下载。

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::Config;

/// 一条诊断规则
struct Rule {
    cat: &'static str,
    keys: &'static [&'static str],
    zh: &'static str,
    en: &'static str,
    /// 人话解释：发生了什么、为什么会这样
    zh_what: &'static str,
    en_what: &'static str,
    /// 一步步怎么解决
    zh_steps: &'static [&'static str],
    en_steps: &'static [&'static str],
    /// 一键修复动作：deps（补前置）/ java（装 Java）/ complete（补全游戏文件）/ ""（只能手动）
    fix: &'static str,
}

const RULES: &[Rule] = &[
    Rule {
        cat: "wrong_arch",
        keys: &[
            "32-bit JVM",
            "can't load this .dll",
            "Can't load AMD 64-bit",
            "does not support a 64-bit JVM",
        ],
        zh: "Java 位数不对（装的是 32 位）",
        en: "Wrong Java architecture (32-bit)",
        zh_what: "你选的 Java 是 32 位版本，而现在绝大多数 Minecraft 和模组都要 64 位。32 位 Java 最多只能分到 1GB 左右内存，模组一多就起不来。这不是模组的问题，换个 Java 就好。",
        en_what: "The Java you picked is the 32-bit build, but modern Minecraft and mods need 64-bit. A 32-bit JVM cannot allocate much memory, so it dies as soon as mods load.",
        zh_steps: &[
            "到设置页，把 Java 路径换成 64 位的那一个（安装包一般叫 jdk-21 或 x64）",
            "没装 64 位 Java 的话，点下面的「自动装 Java」，启动器会下官方 64 位版本",
            "换好后再启动一次",
        ],
        en_steps: &[
            "Open Settings and point the Java path at the 64-bit build (usually named x64)",
            "No 64-bit Java installed? Press “Install Java” below and the launcher fetches the official 64-bit build",
            "Launch again",
        ],
        fix: "java",
    },
    Rule {
        cat: "missing_dependency",
        keys: &[
            "which is missing",
            "Missing or unsupported mandatory dependencies",
            "Missing mods:",
            "Could not find required mod",
            "requires any version of",
            "Requires mod",
            "Missing dependency",
            "missing dependency",
            "NoClassDefFoundError: net/fabricmc",
        ],
        zh: "缺前置模组（缺了别人要用的“零件”）",
        en: "Missing dependency mod",
        zh_what: "你装的某个模组需要另一个模组才能运行，但那个前置不在 mods 文件夹里。模组加载器找不到它，就直接停下不启动了。游戏本身没坏，补上前置就能进。",
        en_what: "One of your mods needs another mod to work, but that dependency is not in the mods folder, so the loader stops before the game can start. Nothing is broken — install the missing piece.",
        zh_steps: &[
            "点下面的「一键补全」，启动器会去下载日志里点名缺的那个模组",
            "如果自动补全没找到（有些前置没有公开下载源），手动去模组页搜索同名的装进去",
            "装完再启动一次；如果又报别的模组缺失，继续补",
        ],
        en_steps: &[
            "Hit “Auto-fix” below — the launcher downloads the mod named in the log",
            "If it can't find it, install a mod with the same name from the mods page",
            "Start again; if another dependency is reported, repeat",
        ],
        fix: "deps",
    },
    Rule {
        cat: "mod_conflict",
        keys: &[
            "Incompatible mod set",
            "Incompatible mods found",
            "ModResolutionException",
            "duplicate mods",
            "Conflicting mods",
            "two mods provide",
        ],
        zh: "模组互相冲突",
        en: "Conflicting mods",
        zh_what: "你装的两个（或多个）模组改的是同一处游戏逻辑，或者要求对方的版本对不上，加载器判定它们不能共存。这类冲突不会自己好，必须拿掉一个。",
        en_what: "Two or more mods modify the same piece of game logic, or demand incompatible versions of each other. The loader refuses to run them together — you have to drop one.",
        zh_steps: &[
            "看下面“证据”里点名的模组，那是冲突双方",
            "进「管理版本 → 打开游戏目录 → mods」，把其中一个先移到别处（别直接删）",
            "再启动；能进就说明找对了，然后去模组页找这两个模组的兼容版本",
        ],
        en_steps: &[
            "The evidence line names the conflicting mods",
            "Open the game folder → mods and move one of them aside (don't delete)",
            "Start again — if it works, look for compatible builds of both",
        ],
        fix: "",
    },
    Rule {
        cat: "native_lib",
        keys: &[
            "UnsatisfiedLinkError",
            "Failed to locate library",
            "Failed to load a library",
            "no lwjgl in java.library.path",
            "cannot open shared object file",
        ],
        zh: "图形/原生库加载失败（Java 与游戏不配套）",
        en: "Native library failed to load",
        zh_what: "游戏要调用的那块系统级库（图形、窗口、音频）没加载起来。常见三种原因：Java 版本和这个老版本游戏不匹配、缺系统运行库、杀毒软件把库文件隔离了。",
        en_what: "One of the system libraries the game needs (graphics, window, audio) could not be loaded. Usual causes: the Java version doesn't match this older game version, a system runtime is missing, or antivirus quarantined the file.",
        zh_steps: &[
            "老版本（1.8–1.12）用 Java 8 最稳，别用 Java 21，点下面的「自动装 Java」可以自动装",
            "Windows 上补一次微软 VC++ 运行库（2015–2022 x64）",
            "把游戏目录加进杀毒软件的信任列表，再启动一次",
        ],
        en_steps: &[
            "Old versions (1.8–1.12) work best on Java 8, not 21 — “Install Java” below can install it",
            "On Windows install the Microsoft VC++ Redistributable (2015–2022 x64)",
            "Add the game folder to your antivirus exclusions, then launch again",
        ],
        fix: "java",
    },
    Rule {
        cat: "java",
        keys: &[
            "UnsupportedClassVersionError",
            "class file version",
            "has been compiled by a more recent version",
            "Unrecognized VM option",
            "Could not create the Java Virtual Machine",
            "requires Java",
        ],
        zh: "Java 版本不对（太旧或太新）",
        en: "Wrong Java version",
        zh_what: "模组或游戏本体是用更高版本的 Java 编译的，你现在选的 Java 读不懂它的代码。1.20.5 以后的版本基本都要 Java 21。",
        en_what: "The mod or the game itself was compiled with a newer Java than the one selected. Anything from 1.20.5 on basically needs Java 21.",
        zh_steps: &[
            "点下面的「自动装 Java」，启动器会下载匹配的版本并自动切换",
            "想手动也行：设置 → Java 运行环境 → 下载对应版本",
            "装好后回「设置」确认 java 路径指向新装的那个",
        ],
        en_steps: &[
            "Hit “Install Java” — the launcher fetches a matching runtime and switches to it",
            "Or do it by hand in Settings → Java runtime",
            "Afterwards check Settings shows the new java path",
        ],
        fix: "java",
    },
    Rule {
        cat: "jvm_args",
        keys: &[
            "Could not reserve enough space for object heap",
            "Invalid maximum heap size",
            "Invalid initial heap size",
            "Too small maximum heap",
            "Error occurred during initialization of VM",
            "Incompatible initial and maximum heap sizes",
        ],
        zh: "内存设置填错了（启动参数不合法）",
        en: "Invalid memory settings",
        zh_what: "设置页里自定义的内存值不是 JVM 能接受的值——填了 0、带小数、或者超过了 32 位 Java 的上限。Java 还没开始加载游戏就自己退出了，所以日志里几乎什么都没有。",
        en_what: "The custom memory value is not something the JVM accepts: 0, a decimal, or above what a 32-bit Java can provide. Java exits before loading anything, which is why the log looks empty.",
        zh_steps: &[
            "到设置页把内存改回「自动」，或手动填 2048～4096（单位是 MB，只填数字）",
            "想用 4G 以上必须换成 64 位 Java",
            "改完再启动一次",
        ],
        en_steps: &[
            "Set memory back to Auto in Settings, or enter 2048–4096 (MB, digits only)",
            "More than 4G requires a 64-bit Java",
            "Launch again",
        ],
        fix: "",
    },
    Rule {
        cat: "memory",
        keys: &[
            "java.lang.OutOfMemoryError",
            "Java heap space",
            "GC overhead limit exceeded",
            "Unable to allocate memory",
            "paging file",
            "Out of memory",
        ],
        zh: "内存不够用（Java 堆爆了）",
        en: "Out of memory",
        zh_what: "分给游戏的内存装不下它要加载的东西。整合包越大越吃内存，模组多了 2G 一定不够。",
        en_what: "The heap you gave the game can't hold what it loads. Big modpacks need far more than 2 GB.",
        zh_steps: &[
            "设置 → 内存与进程，把内存调到 4G 起步；整合包建议 6~8G",
            "别超过电脑物理内存的一半，否则系统会卡死",
            "同时关掉浏览器等吃内存的程序",
        ],
        en_steps: &[
            "Settings → Memory, raise to 4 GB or more (6–8 GB for modpacks)",
            "Don't exceed half of your physical RAM",
            "Close other heavy apps while playing",
        ],
        fix: "",
    },
    Rule {
        cat: "dup_class",
        keys: &[
            "duplicate ASM classes",
            "duplicate classes found on classpath",
            "Class-path conflict",
            "duplicate library",
        ],
        zh: "两个同名库打架（依赖重复）",
        en: "Duplicate libraries",
        zh_what: "同一个库的两个版本同时被塞进了 classpath，Java 不知道该用哪份，加载到一半就报重复类。常见于模组自带了一份库、游戏本身也有一份。",
        en_what: "Two builds of the same library ended up on the classpath at once. Usually a mod bundles its own copy of something the game also ships.",
        zh_steps: &[
            "在首页右下角点「补全文件」，让启动器把这一版的依赖重装一遍，排除下载残缺",
            "还报就进版本目录看 libraries，把旧版本那份 jar 删掉/移走",
            "如果是某个模组自带的库冲突，换掉那个模组",
        ],
        en_steps: &[
            "Run “Complete files” first to rule out a broken download",
            "If it persists, remove the older jar under libraries",
            "If a mod bundles the library, replace that mod",
        ],
        fix: "complete",
    },
    Rule {
        cat: "mixin",
        keys: &["Mixin apply failed", "MixinTransformerError", "NoSuchMethodError", "NoSuchFieldError"],
        zh: "模组和游戏版本不匹配",
        en: "Mod doesn't match this game version",
        zh_what: "模组想去改游戏的某个方法，但这个方法在你的游戏版本里已经改名或改结构了。模组是用另一个版本编译的，改不上就崩。",
        en_what: "The mod patches a method that has been renamed or reshaped in your game version. It was built for a different version and fails to apply.",
        zh_steps: &[
            "把报错里点名的模组换成对应你这个游戏版本的版本",
            "不确定是哪个就一次只留一个模组，二分排查",
            "顺带确认模组加载器版本也是配套的（Fabric 0.16.x 对应 1.21.x）",
        ],
        en_steps: &[
            "Swap the named mod for a build matching your game version",
            "Unsure which one? Keep one mod, add back in halves to bisect",
            "Also check the loader version matches (Fabric 0.16.x ↔ 1.21.x)",
        ],
        fix: "",
    },
    Rule {
        cat: "gpu",
        keys: &[
            "GLFW error",
            "Failed to create window",
            "Pixel format",
            "OpenGL error",
            "OpenGL Error",
            "OpenGL is not supported",
            "requires OpenGL",
            "unsupported OpenGL",
            "glfwCreateWindow",
            "Failed to initialize GLFW",
            "nvoglv64.dll",
            "nvoglv32.dll",
            "nvcuda.dll",
            "atio6axx.dll",
            "atiumdag.dll",
            "amdxc64.dll",
            "ig7icd64.dll",
            "igdumdim64.dll",
            "ig9icd64.dll",
            "DXGI_ERROR_DEVICE_REMOVED",
            "DXGI_ERROR_DRIVER_INTERNAL_ERROR",
            "Failed to make context current",
            "Could not initialize OpenGL",
            "does not support OpenGL",
            "Failed to initialize Vulkan",
            "vkCreateInstance",
            "VK_ERROR_DEVICE_LOST",
        ],
        zh: "显卡驱动太旧，或显卡带不动当前图形设置",
        en: "GPU driver too old",
        zh_what: "游戏要用 OpenGL 画画面，但你的显卡驱动给的 OpenGL 版本不够，或者笔记本把 Java 分配给了省电的核显。驱动不更新，开多少次都进不去。",
        en_what: "Minecraft draws with OpenGL, but your driver doesn't expose a new enough version — or the laptop is running Java on the integrated GPU.",
        zh_steps: &[
            "去显卡官网（NVIDIA / AMD / Intel）下最新驱动装上，别用 Windows 自带的老驱动",
            "笔记本：Windows 设置 → 显示 → 图形，把 java.exe 指定为「高性能」独显",
            "关掉光影和 OptiFine 再试一次，老显卡负担会小很多",
        ],
        en_steps: &[
            "Install the latest driver from NVIDIA / AMD / Intel, not the Windows generic one",
            "Laptops: Settings → Display → Graphics, set java.exe to High performance",
            "Disable shaders / OptiFine and retry — helps a lot on old GPUs",
        ],
        fix: "",
    },
    Rule {
        cat: "shader",
        keys: &[
            "Failed to compile shader",
            "Shader compilation failed",
            "Could not compile shader",
            "shader compile error",
            "Program link failed",
            "glCompileShader",
            "glLinkProgram",
        ],
        zh: "光影包不兼容（着色器编译失败）",
        en: "Shader pack failed to compile",
        zh_what: "光影包里的着色器代码在你显卡的 OpenGL 版本上编译不过。常见于光影版本太新、显卡太老，或者光影和 Iris/OptiFine 版本不配套。",
        en_what: "The shader code cannot compile on your GPU's OpenGL version — usually a shader built for newer hardware, or a mismatched Iris/OptiFine version.",
        zh_steps: &[
            "先在设置里把光影关掉，确认游戏能正常进",
            "换一个旧一点的光影版本，或找标注支持你显卡的版本",
            "更新 Iris / OptiFine 到和游戏版本配套的版本",
        ],
        en_steps: &[
            "Disable shaders in Settings and confirm the game starts",
            "Try an older shader build, or one that lists your GPU as supported",
            "Update Iris / OptiFine to a build matching your game version",
        ],
        fix: "",
    },
    Rule {
        cat: "save_corrupt",
        keys: &[
            "Region file",
            "Chunk file at",
            "Failed to load world",
            "LevelStorageException",
            "Chunk not found",
        ],
        zh: "存档损坏（区块读不出来）",
        en: "Corrupted world save",
        zh_what: "游戏读某个世界时发现区块文件不完整。多半是上次崩在保存过程中，或者硬盘、网盘同步把文件写坏了。世界还在，但进不去。",
        en_what: "A chunk file is incomplete — usually a crash during saving, or a disk/cloud-sync writing a partial file. The world is still there but won't load.",
        zh_steps: &[
            "先把整个 saves 目录复制一份备份，别在原档上操作",
            "用启动器世界页的「备份」功能再存一份快照",
            "想救这个档可以装存档修复类模组，或新建世界把旧档当结构导入",
            "实在救不回来就删掉该世界 region 目录里最新那几个文件（会丢那一小片地形）",
        ],
        en_steps: &[
            "Copy the whole saves folder first — don't work on the original",
            "Use the Backup button on the Worlds page for a snapshot",
            "To rescue it, try a world-repair mod, or import the old world as a structure",
            "If all else fails, delete the newest region files in that world (loses that patch of terrain)",
        ],
        fix: "",
    },
    Rule {
        cat: "missing_class",
        keys: &["NoClassDefFoundError", "ClassNotFoundException", "Could not find or load main class"],
        zh: "运行库没下全（游戏文件残缺）",
        en: "Missing runtime library",
        zh_what: "启动器要加载的一个库文件不在本地，可能是上次下载中断或被杀毒软件删了。",
        en_what: "A library the game needs is missing locally — an interrupted download or antivirus removal.",
        zh_steps: &[
            "在首页右下角点「补全文件」，启动器会校验并重下缺的库",
            "如果装了模组，确认模组的前置也装齐了",
            "杀毒软件报过毒的话，把 .minecraft 目录加进白名单",
        ],
        en_steps: &[
            "Hit “Complete files” to verify and re-download libraries",
            "If you have mods, make sure their dependencies are installed",
            "If antivirus flagged files, whitelist the .minecraft folder",
        ],
        fix: "complete",
    },
    Rule {
        cat: "corrupt_jar",
        keys: &["ZipException", "invalid CEN", "Failed to load mod file", "invalid entry", "corrupt"],
        zh: "有个 jar 文件坏了（下载不完整）",
        en: "A jar file is corrupt",
        zh_what: "某个体积没下完的 jar 被当成正常文件加载，解压时直接报错。多数是网络断过或被代理截断。",
        en_what: "A jar was only partially downloaded and blows up when opened. Usually a dropped connection or a proxy cutting it off.",
        zh_steps: &[
            "在首页右下角点「补全文件」，让启动器重下游戏文件",
            "还报就打开 mods 目录，把最近下的那个模组删掉重下",
            "设置页点「重新测速」换下载源再下一次",
        ],
        en_steps: &[
            "Run “Complete files” to re-download game files",
            "If it persists, delete the newest jar in mods and re-download it",
            "Re-probe the download source in Settings and try again",
        ],
        fix: "complete",
    },
    Rule {
        cat: "permission",
        keys: &["AccessDeniedException", "Permission denied", "拒绝访问", "cannot be written"],
        zh: "没有写入权限",
        en: "No write permission",
        zh_what: "启动器或游戏想往某个目录写文件，被系统挡住了。放在 Program Files、C 盘根目录，或者被杀毒软件锁住，都会这样。",
        en_what: "Something blocked writes — usually a folder like Program Files, the drive root, or antivirus locking files.",
        zh_steps: &[
            "把 .minecraft 和启动器放到 D 盘这类普通目录，别放 Program Files",
            "或者右键启动器「以管理员身份运行」",
            "杀毒软件把该目录加白名单",
        ],
        en_steps: &[
            "Move .minecraft and the launcher to a normal folder such as D:\\Games",
            "Or run the launcher as administrator",
            "Whitelist the folder in your antivirus",
        ],
        fix: "",
    },
    Rule {
        cat: "network",
        keys: &[
            "UnknownHostException",
            "Connection refused",
            "SSLHandshakeException",
            "Connection reset",
            "SocketTimeoutException",
            "Connect timed out",
            "Failed to connect to",
            "Network is unreachable",
        ],
        zh: "网络连不上（下载或登录失败）",
        en: "Network problem",
        zh_what: "请求发不出去或半路被掐。校园网、公司网、代理都可能这样；系统时间不对也会让 HTTPS 校验失败。",
        en_what: "A request failed on the way out — campus/office networks, proxies, or a wrong system clock breaking HTTPS.",
        zh_steps: &[
            "设置页点「重新测速」，让它自动选一个能连通的下载源",
            "关掉代理或换个网络试试",
            "检查系统时间是否准确（误差大会导致证书校验失败）",
        ],
        en_steps: &[
            "Re-probe the download source in Settings",
            "Turn off the proxy or switch networks",
            "Make sure the system clock is correct",
        ],
        fix: "",
    },
    Rule {
        cat: "auth",
        keys: &[
            "Invalid session",
            "Failed to verify username",
            "InvalidCredentialsException",
            "AuthenticationException",
            "Session expired",
            "Invalid token",
        ],
        zh: "登录状态失效（正版会话过期）",
        en: "Login session expired",
        zh_what: "启动器保存的正版登录令牌过期或失效了，服务器不认这个账号。不是游戏坏了，重新登录一次就好。",
        en_what: "The saved Microsoft session is expired or rejected by the server. Nothing is broken — just sign in again.",
        zh_steps: &[
            "在账号区点退出，再点登录重新走一次正版登录",
            "检查系统时间是否准确（偏差大会让令牌校验失败）",
            "开着代理或 VPN 的话先关掉再登录",
        ],
        en_steps: &[
            "Sign out in the account area and sign in again",
            "Make sure the system clock is correct — a big skew breaks token checks",
            "Turn off proxies/VPN before signing in",
        ],
        fix: "",
    },
    Rule {
        cat: "cpu",
        keys: &[
            "Illegal instruction",
            "SIGILL",
            "does not support AVX",
            "Unsupported CPU",
            "CPU does not support",
            "No such instruction",
        ],
        zh: "CPU 太老，缺少指令集（AVX/SSE4）",
        en: "CPU too old (missing instruction set)",
        zh_what: "游戏或某个模组用到了你这颗 CPU 没有的新指令集，系统直接把进程杀掉，所以看起来是“莫名其妙闪退”。典型是 2013 年前的老 CPU 跑 1.18 以后的版本或现代模组。",
        en_what: "The game or a mod used an instruction your CPU doesn't have, so Windows killed the process — which looks like a random crash. Typical for pre-2013 CPUs running 1.18+ or modern mods.",
        zh_steps: &[
            "先确认 CPU 型号（任务管理器 → 性能 → CPU）",
            "换 1.16.5 或更早的版本，或去掉要求 AVX 的模组",
            "笔记本可以在 BIOS 里关掉省电限制后再试一次",
        ],
        en_steps: &[
            "Check your CPU model (Task Manager → Performance → CPU)",
            "Use 1.16.5 or older, or drop mods that require AVX",
            "On laptops, try disabling power-saving limits in BIOS",
        ],
        fix: "",
    },
    Rule {
        cat: "disk",
        keys: &[
            "No space left on device",
            "not enough space on the disk",
            "Disk quota exceeded",
            "There is not enough space",
        ],
        zh: "磁盘空间不够",
        en: "Out of disk space",
        zh_what: "下载或解压的时候硬盘满了，文件写不进去，任务中途失败。",
        en_what: "The disk filled up while downloading or unpacking, so the task failed halfway.",
        zh_steps: &[
            "清一下 C 盘，至少留 2GB 空闲再启动",
            "设置页把游戏目录挪到大容量磁盘",
            "清掉启动器 cache 目录里的旧安装包",
        ],
        en_steps: &[
            "Free up the drive — leave at least 2GB before launching",
            "Point the game directory to a bigger drive in Settings",
            "Clear old installers from the launcher's cache folder",
        ],
        fix: "",
    },
    Rule {
        cat: "crash_report",
        keys: &["SIGSEGV", "EXCEPTION_ACCESS_VIOLATION", "hs_err_pid", "A fatal error has been detected"],
        zh: "Java 崩在原生层（不是普通报错）",
        en: "JVM crashed in native code",
        zh_what: "这不是模组报错，是整个 Java 进程被系统掐掉了。常见于模组带原生库、32 位 Java 内存超限、或驱动层冲突。",
        en_what: "The whole JVM died, not a normal mod exception. Common with native libs inside mods, 32-bit Java hitting its limit, or driver-level conflicts.",
        zh_steps: &[
            "换成 64 位 Java 21（设置页可直接下载）",
            "减少模组数量，尤其是带 .dll / .so 的（光影、优化类）",
            "内存别设超过物理内存，超了也会被系统杀掉",
        ],
        en_steps: &[
            "Switch to 64-bit Java 21 (downloadable in Settings)",
            "Trim mods that ship native binaries (shaders, optimizers)",
            "Keep the heap under physical RAM",
        ],
        fix: "java",
    },
];

fn run_dir(cfg: &Config, version: &str) -> PathBuf {
    let gd = crate::mc::game_dir(cfg);
    if version.is_empty() {
        return gd;
    }
    // 启动器的游戏目录实际落在 instances/<版本>；这里先看那儿有没有日志/崩溃报告，
    // 没有才退回根目录（老的、非隔离时代的数据）。
    let inst = gd.join("instances").join(version);
    if inst.join("logs").is_dir() || inst.join("crash-reports").is_dir() {
        return inst;
    }
    if cfg.isolate {
        return inst;
    }
    gd
}

fn tail(path: &Path, max_lines: usize) -> Option<String> {
    let s = fs::read_to_string(path).ok()?;
    let lines: Vec<&str> = s.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    Some(lines[start..].join("\n"))
}

fn newest_crash_report(dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("txt") {
                continue;
            }
            let t = match e.metadata().and_then(|m| m.modified()) {
                Ok(t) => t,
                Err(_) => continue,
            };
            if best.as_ref().map(|(bt, _)| t > *bt).unwrap_or(true) {
                best = Some((t, p));
            }
        }
    }
    best.map(|(_, p)| p)
}

fn first_evidence(rule: &Rule, haystack: &str) -> Option<String> {
    for k in rule.keys {
        // 先按原样找；找不到再忽略大小写找一遍（驱动 DLL 名在日志里大小写不固定）
        if let Some(pos) = haystack.find(k) {
            let line_start = haystack[..pos].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let line_end = haystack[pos..].find('\n').map(|i| pos + i).unwrap_or(haystack.len());
            return Some(haystack[line_start..line_end].trim().chars().take(240).collect());
        }
        let low_hay = haystack.to_lowercase();
        let low_key = k.to_lowercase();
        if let Some(pos) = low_hay.find(&low_key) {
            let line_start = low_hay[..pos].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let line_end = low_hay[pos..].find('\n').map(|i| pos + i).unwrap_or(low_hay.len());
            return Some(haystack.get(line_start..line_end).unwrap_or("").trim().chars().take(240).collect());
        }
    }
    None
}

fn classify(haystack: &str) -> Option<(&'static Rule, String)> {
    for r in RULES {
        if let Some(ev) = first_evidence(r, haystack) {
            return Some((r, ev));
        }
    }
    None
}

/// 判断一个词像不像模组 id（小写、数字、- 和 _）
fn looks_like_mod_id(s: &str) -> bool {
    let t = s.trim().trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '_');
    if t.len() < 2 || t.len() > 48 {
        return false;
    }
    !t.contains(' ') && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn push_mod(out: &mut Vec<String>, raw: &str) {
    let t = raw
        .trim()
        .trim_matches(|c: char| {
            c == '\'' || c == '"' || c == '`' || c == ',' || c == '.' || c == ';' || c == '(' || c == ')'
        })
        .trim();
    if looks_like_mod_id(t) {
        let low = t.to_ascii_lowercase();
        // 这些不是模组名，排掉免得去下载无关的东西
        const NOT_MODS: &[&str] = &[
            "minecraft", "java", "version", "fabric", "forge", "neoforge", "quilt", "loader", "mod",
            "null", "none",
        ];
        if !NOT_MODS.contains(&low.as_str()) && !out.contains(&low) {
            out.push(low);
        }
    }
}

/// 从日志里抠出「缺了谁」。覆盖 Fabric / Quilt / Forge 三种常见文案。
pub fn missing_mods(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in body.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        // Fabric/Quilt 新版：... requires version ... of 'fabric-api' (fabric-api), which is missing!
        if l.contains("which is missing") || l.contains("is missing!") {
            if let Some(i) = l.find("of '") {
                let rest = &l[i + 4..];
                if let Some(j) = rest.find('\'') {
                    push_mod(&mut out, &rest[..j]);
                }
            }
            if out.is_empty() {
                // 老格式：Mod X requires Y
                if let Some(i) = l.find("requires ") {
                    let rest = &l[i + 9..];
                    let tok: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
                    push_mod(&mut out, &tok);
                }
            }
            continue;
        }
        // Forge：Missing mods: a, b
        if let Some(i) = l.to_ascii_lowercase().find("missing mods:") {
            let rest = &l[i + "missing mods:".len()..];
            for part in rest.split(&[',', ';'][..]) {
                push_mod(&mut out, part);
            }
            continue;
        }
        // Forge 新版依赖报告：Mod ID: 'xxx'  Requested by: 'yyy'
        if let Some(i) = l.find("Mod ID:") {
            let rest = &l[i + 7..];
            if let Some(q1) = rest.find('\'') {
                if let Some(q2) = rest[q1 + 1..].find('\'') {
                    push_mod(&mut out, &rest[q1 + 1..q1 + 1 + q2]);
                }
            }
            continue;
        }
        // Fabric 老格式：Could not find required mod: xxx requires {yyy}
        if let Some(i) = l.find("Could not find required mod:") {
            let rest = &l[i + "Could not find required mod:".len()..];
            if let Some(b1) = rest.find('{') {
                if let Some(b2) = rest[b1 + 1..].find('}') {
                    for part in rest[b1 + 1..b1 + 1 + b2].split(&['@', ','][..]) {
                        push_mod(&mut out, part);
                    }
                }
            }
        }
    }
    out
}

fn steps_of(rule: &Rule) -> Value {
    let zh = rule.zh_steps;
    let en = rule.en_steps;
    let pick: Vec<String> = (0..zh.len().min(en.len()))
        .map(|i| crate::i18n::tf(zh[i].to_string(), en[i].to_string()))
        .collect();
    json!(pick)
}

/// 分析最近一次运行：优先 crash-report，其次 latest.log
pub fn analyze(cfg: &Config, version: &str, exit_code: Option<i64>) -> Value {
    let dir = run_dir(cfg, version);
    let report = newest_crash_report(&dir.join("crash-reports"));
    let log = dir.join("logs").join("latest.log");

    let mut source = "none";
    let mut path = PathBuf::new();
    let mut body = String::new();
    if let Some(p) = report.clone() {
        source = "crash-report";
        path = p.clone();
        body = tail(&p, 400).unwrap_or_default();
    } else if log.exists() {
        source = "latest.log";
        path = log.clone();
        body = tail(&log, 300).unwrap_or_default();
    }
    // 游戏在写日志之前就挂了（例如 classpath 校验失败）：退回启动器自己的日志
    // exit_code 缺失时（例如前端只带版本号来查）也读一遍启动器自己的日志，
    // 否则游戏还没写 latest.log 就崩掉的情况会一律显示“未知”。
    if body.is_empty() && exit_code.map(|c| c != 0).unwrap_or(true) {
        let ll = crate::config::log_path();
        if ll.exists() {
            let mut t = tail(&ll, 260).unwrap_or_default();
            if let Some(i) = t.rfind("命令行：") {
                t = t[i..].to_string();
            } else if let Some(i) = t.rfind("Command line") {
                t = t[i..].to_string();
            }
            source = "launcher.log";
            path = ll.clone();
            body = t;
        }
    }

    let mods = missing_mods(&body);
    match classify(&body) {
        Some((r, ev)) => {
            // 缺前置时把名字写进标题，一眼知道补什么
            let title = if r.cat == "missing_dependency" && !mods.is_empty() {
                crate::i18n::tf(
                    format!("缺少前置模组：{}", mods.join("、")),
                    format!("Missing dependency: {}", mods.join(", ")),
                )
            } else {
                crate::i18n::tf(r.zh.to_string(), r.en.to_string())
            };
            json!({
                "ok": true,
                "found": true,
                "source": source,
                "file": path.to_string_lossy(),
                "category": r.cat,
                "title": title,
                "what": crate::i18n::tf(r.zh_what.to_string(), r.en_what.to_string()),
                "steps": steps_of(r),
                "advice": crate::i18n::tf(r.zh_what.to_string(), r.en_what.to_string()),
                "evidence": ev,
                "mods": mods,
                "fix": r.fix,
                "exitCode": exit_code,
            })
        }
        None => {
            let exit = exit_code.unwrap_or(-1);
            let (zh, en, zh2, en2) = if exit == 0 {
                (
                    "上次运行正常结束，没抓到报错",
                    "Last run exited cleanly — no error captured",
                    "如果游戏闪退却没日志，多半是显卡驱动或模组原生库的问题。",
                    "If it crashed silently with no log, suspect GPU drivers or native libs in mods.",
                )
            } else {
                (
                    "没匹配到已知的崩溃类型",
                    "No known crash pattern matched",
                    "把日志页最后 20 行发我，或者先试试：换 64 位 Java 21、关掉最近新加的模组、把内存调大。",
                    "Send me the last 20 log lines, or try: 64-bit Java 21, remove the newest mod, raise heap.",
                )
            };
            json!({
                "ok": true,
                "found": false,
                "source": source,
                "file": path.to_string_lossy(),
                "category": "unknown",
                "title": crate::i18n::tf(zh.to_string(), en.to_string()),
                "what": crate::i18n::tf(zh2.to_string(), en2.to_string()),
                "steps": json!([]),
                "advice": crate::i18n::tf(zh2.to_string(), en2.to_string()),
                "evidence": String::new(),
                "mods": mods,
                "fix": "",
                "exitCode": exit_code,
            })
        }
    }
}

pub fn has_report(cfg: &Config, version: &str) -> bool {
    newest_crash_report(&run_dir(cfg, version).join("crash-reports")).is_some()
}
