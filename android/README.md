# Android 版（APK）构建说明

这是启动器的 Android 壳工程：Rust 后端编译成原生二进制随 APK 打包，
启动后在本机 `127.0.0.1:7410` 提供界面，系统 WebView 直接加载本地页面。

## 前置环境

- Android Studio（Hedgehog 或更新），自带 Android SDK / 构建工具
- JDK 17
- NDK 26+（SDK Manager 里装）
- Rust 工具链，添加目标：

```bash
rustup target add aarch64-linux-android
```

## 构建步骤

### 1. 编译 Rust 后端

在仓库根目录，把链接器指向 NDK 的 clang（路径按本机 NDK 版本改）：

```bash
export NDK=$HOME/Android/Sdk/ndk/26.3.11579264
export CC_aarch64_linux_android=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android26-clang
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android26-clang

cargo build --release --target aarch64-linux-android --no-default-features
```

### 2. 放进 jniLibs

```bash
mkdir -p android/app/src/main/jniLibs/arm64-v8a
cp target/aarch64-linux-android/release/mc-rust-launcher \
   android/app/src/main/jniLibs/arm64-v8a/libmcrs.so
```

### 3. 打包 APK

用 Android Studio 打开本目录（`android/`），或命令行：

```bash
cd android
./gradlew assembleDebug
```

产物：`app/build/outputs/apk/debug/app-debug.apk`，直接装到手机即可。
正式包走 `assembleRelease` 并用自己的 keystore 签名。

## 重要限制（先看这个）

- 这个 APK 只是**启动器界面 + 版本/模组管理端**。Android 上没有 Java 运行时，
  无法在手机里直接启动 Minecraft: Java 版；手机上玩 Java 版是 Pojav / Amethyst
  这类移植客户端的事，和本启动器是两层东西。
- 本仓库产出环境是无 Android SDK / NDK / JDK 编译工具的云主机，**没有在该环境
  直接产出已签名 APK**；按上面三步在装有 Android Studio 的机器上即可构建。
- 模组下载、版本清单这些联网功能在手机上可用；离线账号信息存在 APK 的 filesDir。
