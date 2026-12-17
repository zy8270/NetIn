# 从源码构建

下列脚本在 Linux x86_64 上执行。使用 JDK 17、Node.js 22 或 24、npm、Rust 1.90、Go 1.25.x、Python 3.12、OpenSSL、zip、unzip、curl 和标准 GNU 工具。Gradle Wrapper 固定为 8.13。外部依赖需要可用的官方仓库连接。

## 先运行本机开发主机

```bash
npm --prefix web ci
npm --prefix web run build
cargo run --locked -p netin
```

首次启动从控制台打开带有初始化片段的本机链接。控制台进程占用 17787 至 17790，只绑定 127.0.0.1。`NETIN_HOME` 可以改写开发数据目录，默认为工作目录下的 `.netin/`。Rust 构建时会嵌入 Web 产物，修改 Web 后需要重新构建。开发主机本身不具备 Android 文件夹选择器和 WebView，如需运行隧道还要提供适用于主机平台的客户端。

## 检查与回归

先退出占用测试端口的开发主机。测试使用临时文件和本机合成凭据。SSH 测试使用 8022，frp 可选测试使用 18841、18842。

```bash
python3 -m venv .venv
source .venv/bin/activate
python3 -m pip install -r tests/requirements.txt
rustup component add rustfmt clippy
bash scripts/verify.sh
```

脚本运行 Web 构建、Rust 格式与静态检查、单元和互操作测试、模拟终端及文件回归、Web DOM 测试和桌面 JVM 的 JNI 试验。可额外提供 Linux 版 frpc、frps 0.69.1 绝对路径，或单独运行以下命令。

```bash
python3 tests/frp_local.py /path/to/frpc /path/to/frps
```

## Android ARM64

准备 Android SDK 平台 36、Build Tools 36.0.0、NDK 27.2.12479018。设置 `ANDROID_HOME` 和 `JAVA_HOME`，然后在项目根目录执行以下命令。

```bash
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/27.2.12479018"
rustup target add aarch64-linux-android
bash scripts/providers.sh arm64-v8a
bash scripts/native.sh arm64-v8a
./gradlew :android:assembleDebug
"$ANDROID_HOME/build-tools/36.0.0/apksigner" verify --verbose android/build/outputs/apk/debug/android-debug.apk
```

上游适配器作为 Android PIE 程序打包，Rust 内核为 JNI 动态库。Gradle 清理会删除 `android/build/native`，请重新执行两个构建脚本。测试 x86_64 时将目标换成 `x86_64-linux-android`，两个脚本参数改为 `x86_64`，Gradle 增加 `-PnetinAbi=x86_64`。本轮实际验证 ARM64。

## Windows 便携版

```bash
./gradlew :windows:portableClasspath
bash scripts/windows.sh
```

输出 `windows/build/NetIn-Windows-x64.zip`。构建脚本校验并打包 Temurin Windows x64 JRE、独立 sing-box 以及 Compose 桌面程序，另生成用于启动 Java 程序的 Windows 引导器。请在 Windows 上按 [Windows.md](Windows.md) 验证。
