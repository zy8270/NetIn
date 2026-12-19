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

先退出占用测试端口的开发主机。测试使用临时文件和本机合成凭据。SSH 测试使用 8022，frp 可选测试使用 18841、18842 和 18843。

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

可选的真实 Chromium 窄屏测试需要已构建的桌面 Debug 库、JDK 和 Playwright 浏览器。以下命令从仓库根目录执行。测试会在本机创建临时主机，模拟的 WebView 端仅负责核对导航和点击消息、发送一张测试图。

```bash
npm install --prefix .netin/ui-test --no-save playwright-core@1.56.1 ws@8.18.3
.netin/ui-test/node_modules/.bin/playwright-core install chromium
NODE_PATH="$PWD/.netin/ui-test/node_modules" node tests/chromium.cjs
```

## Android 7.0 及以上

准备 Android SDK 平台 36、Build Tools 36.0.0、NDK 27.2.12479018。设置 `ANDROID_HOME` 和 `JAVA_HOME`，然后在项目根目录执行以下命令。

```bash
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/27.2.12479018"
rustup target add aarch64-linux-android
bash scripts/providers.sh arm64-v8a
bash scripts/native.sh arm64-v8a
./gradlew :android:assembleDebug
"$ANDROID_HOME/build-tools/36.0.0/apksigner" verify --verbose android/build/outputs/apk/debug/android-debug.apk
python3 scripts/check_apk.py android/build/outputs/apk/debug/android-debug.apk
```

上游适配器作为 Android PIE 程序打包，Rust 内核为 JNI 动态库。Gradle 清理会删除 `android/build/native`，请重新执行两个构建脚本。默认包名为 `io.netin.host`。指定 `-PnetinPreview` 时生成包名为 `io.netin.host.preview` 的测试包，两者共享相同端口，一次只能运行一套服务。更新时需要相同包名和签名，调试签名不可用于生产。

| Android ABI | Rust target | 对应硬件 |
| --- | --- | --- |
| armeabi-v7a | armv7-linux-androideabi | 32 位 ARM |
| arm64-v8a | aarch64-linux-android | 64 位 ARM |
| x86 | i686-linux-android | 32 位 Intel |
| x86_64 | x86_64-linux-android | 64 位 Intel / AMD |

编译其他架构时，将 `rustup target add` 的目标和两个脚本的 ABI 参数同时换成表中对应项。Gradle 也需加上 `-PnetinAbi=对应的ABI`。所有原生客户端和内核都使用 NDK API 24。查看设备 ABI 可执行 `adb shell getprop ro.product.cpu.abilist`。

如果工控机的系统架构不确定，可以制作一个通用 APK。先为表中所有架构安装 Rust target，并分别运行两个原生构建脚本，再执行 `./gradlew -PnetinAbi=universal :android:assembleDebug`。此包包含四套完整原生库，安装时由 Android 系统选择，下载体积较大。

## Windows 便携版

构建启动器时会把 `brand/netin.ico` 写入 `NetIn.exe`。请提供 `llvm-windres` 或 `x86_64-w64-mingw32-windres`。如果已按上文设置 `ANDROID_NDK_HOME`，脚本也会在 NDK 中查找该工具。

```bash
./gradlew :windows:portableClasspath
bash scripts/windows.sh
```

输出 `windows/build/NetIn-Windows-x64.zip`。构建脚本校验并打包 Temurin Windows x64 JRE、独立 sing-box 以及 Compose 桌面程序，另生成用于启动 Java 程序的 Windows 引导器。请在 Windows 上按 [Windows.md](Windows.md) 验证。
