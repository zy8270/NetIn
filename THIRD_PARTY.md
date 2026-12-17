# 第三方组件

NetIn 自有代码按 MIT 授权。各上游项目保留自己的版权和许可，打包脚本下载固定版本，第三方服务各有独立的账号、域名和计费条件。

| 用途 | 上游与版本 | 许可 / 源码 |
| --- | --- | --- |
| Android 和桌面界面 | [JetBrains Compose](https://github.com/JetBrains/compose-multiplatform)、[AndroidX](https://developer.android.com/jetpack/androidx) | Apache-2.0，具体组件见 Gradle 依赖树 |
| HTTP 和 SSH | [axum](https://github.com/tokio-rs/axum)、[russh](https://github.com/Eugeny/russh) | MIT / MIT，精确版本见 Cargo.lock |
| 旧版 WebView 布局适配 | [resize-observer-polyfill 1.5.1](https://github.com/que-etc/resize-observer-polyfill) | MIT，许可文本见 notices |
| Web 终端 | [xterm.js 6.0.0](https://github.com/xtermjs/xterm.js) 与 addon-fit | MIT，许可文本见 notices |
| 界面图标 | [Lucide 0.544.0](https://github.com/lucide-icons/lucide) | ISC 和 MIT，许可文本见 notices |
| frpc | [fatedier/frp v0.69.1](https://github.com/fatedier/frp/tree/v0.69.1) | Apache-2.0，独立进程 |
| Cloudflare Tunnel | [cloudflared 2025.11.1](https://github.com/cloudflare/cloudflared/tree/2025.11.1) | Apache-2.0，独立进程 |
| ngrok | [ngrok-go v1.13.0](https://github.com/ngrok/ngrok-go/tree/v1.13.0) | SDK 许可见 notices，单独构建适配程序 |
| Windows JRE | [Eclipse Temurin 17.0.21.1+2](https://github.com/adoptium/temurin17-binaries/releases/tag/jdk-17.0.21.1%2B2) | OpenJDK GPL-2.0 with Classpath Exception 等，详见运行时 legal 目录和 [JDK 17 源码](https://github.com/adoptium/jdk17u) |
| Windows 虚拟网卡和客户端传输 | [sing-box 1.12.12](https://github.com/SagerNet/sing-box/releases/tag/v1.12.12) | GPL-3.0-or-later，独立上游程序。[对应版本源码](https://github.com/SagerNet/sing-box/tree/v1.12.12) 和 [源码归档](https://github.com/SagerNet/sing-box/archive/refs/tags/v1.12.12.tar.gz) |

Windows 便携包保留上游原始可执行文件及其许可，通过进程标准输入传递临时配置。发布者在重新分发前应审核第三方组件、许可证和源码提供要求。依赖清单由 Cargo.lock、go.sum、package-lock.json 和 Gradle 文件提供。
