<p align="center">
  <img src="brand/netin.svg" width="96" height="96" alt="NetIn">
</p>

<h1 align="center">NetIn</h1>

<p align="center"><strong>把一台留在现场的 Android 设备变成内网访问入口。</strong></p>

<p align="center">
  <a href="docs/Usage.md">使用说明</a> ·
  <a href="docs/Tunnels.md">公网接入</a> ·
  <a href="docs/Windows.md">Windows 客户端</a> ·
  <a href="docs/Build.md">源码构建</a> ·
  <a href="SECURITY.md">安全说明</a>
</p>

现场有一台安卓工控机，能打开网关的管理页。你在外地时，用浏览器登录 NetIn，就能让工控机打开这个页面、连接设备 SSH，或取回现场日志。需要用 Windows 上的调试软件时，可以让客户端把指定网段的流量送到安卓主机。

NetIn 负责应用层的连接和权限管理，复用 frp、ngrok 和 Cloudflare Tunnel。三种入口可以同时启用，也可以只在局域网内使用。

> **0.1.1-dev · 开发验证版**　支持 Android 7.0（API 24）及以上和 Windows x64。当前版本只有一个管理员账号，请先在隔离测试网验证。[已测范围与限制](docs/Verification.md)

![NetIn 本机面板的访问地址、常用工具与隧道状态](docs/images/overview.png)

## 第一次使用

1. **安装并建号**　在现场安卓设备安装对应架构的 APK。工控机架构不明时选 `universal` 通用包。打开 App，在“设置管理员账号”中输入账号和至少 8 个字符的独立密码，点击“创建并进入”。
2. **确认能访问目标**　假设目标网页是 `http://192.168.50.10:8080/`。先用安卓设备自己的浏览器打开它，确认网络和端口可用。
3. **只授权这台设备**　进入“设置 → 内网访问”，在“允许的 IPv4 网段”填 `192.168.50.10/32`，开启“远端浏览器”，下滑点“保存设置”。
4. **打开网页**　回到“浏览器”，输入 `192.168.50.10:8080`，点击“打开”。看到设备管理页后，再按下表选择其他设备访问面板的方式。

以上 IP 和端口均为示例。实际操作请换成你有权管理的设备地址。只传文件时，建号后直接看[文件授权与播放](docs/Usage.md#files)。

## 从哪里登录

| 使用位置 | 在浏览器中打开 | 先做什么 |
| --- | --- | --- |
| 安卓主机本身 | `http://127.0.0.1:17787/` | 首次建号在 App 内完成 |
| 同一局域网的另一台设备 | `https://192.168.50.23:17791/` | 主机开启“局域网 HTTPS 访问”，以“概览 → 面板访问地址”显示的实际 IP 为准 |
| 外网，有服务器但没有域名 | `https://203.0.113.10:8443/` | 选 frp TCP，`7000` 是控制端口，`8443` 是示例远端访问端口 |
| 外网，有 HTTPS 域名 | `https://panel.example.com/` | 配置 frp 域名转发、ngrok 或 Cloudflare Tunnel |

**先核对证书，再输入密码。** 局域网直连和 frp TCP 使用主机生成的自签名证书。请与本机“概览”里的 SHA-256 指纹逐字核对。`17790` 是 Cloudflare 的回环源站端口，本机浏览器直接打开它的根页面会跳到 `17787`。请勿对外映射本机管理端口。

## 按任务查找

| 想做的事 | 操作入口 | 说明 |
| --- | --- | --- |
| 开机自动运行、查看 IP、重启面板 | 安卓顶栏“主机”“重启 Web” | [工控机部署与停机](docs/Usage.md#host) |
| 从外网登录面板 | 隧道 | [选择入口与配置示例](docs/Tunnels.md) |
| 通过手机打开内网页面 | 浏览器 | [打开、输入与结束共享](docs/Usage.md#browser) |
| 连接服务器或操作本机 Termux | 终端 | [SSH 密码、私钥、指纹与常用连接](docs/Usage.md#ssh) |
| 取回日志、上传文件、播放视频 | 文件 | [三种文件来源和授权范围](docs/Usage.md#files) |
| 让 Windows 软件直连内网 IP | 设置 → Windows VPN | [客户端安装与验证](docs/Windows.md) |
| 修改密码、验证码、封禁和超时 | 设置 → 登录保护、管理员账号 | [默认值与退出规则](docs/Usage.md#auth) |
| 登录失败、连接中断或播放卡住 | 故障排查 | [按现象定位问题](docs/Usage.md#troubleshooting) |

## 参与开发

`core/` 是 Rust 内核，负责 Web 服务、认证、SSH、文件传输、浏览器桥接、VPN 和隧道管理。`android/` 使用 Kotlin、Jetpack Compose 和 WebView，`windows/` 使用 Compose Desktop。`web/` 是本地打包的响应式面板。

在已安装 Node.js 和 Rust 的开发机上，可以先运行本机面板。

```bash
npm --prefix web ci
npm --prefix web run build
cargo run --locked -p netin
```

首次启动请在开发机本地打开控制台输出的初始化链接，并妥善保管其中的一次性信息。本机开发服务不含 Android 系统文件选择器及远端 WebView。完整工具链、各架构 APK 和便携版构建见[构建说明](docs/Build.md)。

项目自有代码采用 [MIT 许可](LICENSE)。随包分发的独立程序及依赖遵循各自的[第三方许可](THIRD_PARTY.md)。提交问题时请移除凭据、会话、真实终端输出和敏感地址。
