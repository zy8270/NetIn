# 配置公网入口

各隧道的本机入口均绑定安卓回环地址。局域网直连是可单独启用的 HTTPS 监听器，端口 17791。每条隧道只接入自己的入口，禁止将本机管理端口 17787 暴露给外网。独立入口用于识别请求来自哪一家服务，并应用对应的 HTTPS、Host 和来源 IP 校验。HTTP 域名入口使用有效证书和专用域名，默认端口 443。

| 服务 | 到达安卓主机的服务地址 | 面板中填写 |
| --- | --- | --- |
| frp TCP | `127.0.0.1:17792`（PROXY v1 + TLS） | 服务器 IP 或域名、控制端口、远端访问端口、令牌、可选 CA |
| frp 域名 | `http://127.0.0.1:17788` | frps 主机、控制端口、认证令牌、验证服务证书的 CA 公钥证书和对外域名 |
| ngrok | `http://127.0.0.1:17789` | 已分配的域名与 Authtoken |
| Cloudflare Tunnel | `http://127.0.0.1:17790` | 远程管理隧道的令牌及其公开主机名 |

域名字段仅填写主机名。启用多个入口时使用不同域名。保存后已存在的令牌以空白字段表示，变更目标后须重新输入。不要上传私钥。入口需要保留原始 Host、Cookie、Range 和 WebSocket 升级请求。不要缓存面板响应。

## frp TCP 端口映射

适用于没有域名或没有反向代理的自建 frps。选择“TCP 端口映射”，填写服务器 IP 或主机名、控制端口、访问端口和令牌，公网域名可留空。

| 端口示例 | 用途 |
| --- | --- |
| 7000 | frpc 发起连接的 frps 控制端口，对应 `bindPort` |
| 8443 | 访客访问的远端 TCP 端口，对应 `remotePort`。服务器需允许映射到这个端口并放行防火墙 |
| 17792 | 仅供手机内的 frpc 向 Rust 服务发送 PROXY v1 来源信息和 TLS 流量，不对局域网开放 |

示例 frps 配置如下。使用独立的随机令牌，并在 frps 和面板内填写相同的值。

```toml
bindPort = 7000
auth.method = "token"
auth.token = "REPLACE_WITH_YOUR_OWN_RANDOM_TOKEN"
allowPorts = [{ single = 8443 }]
transport.tls.force = true
```

在面板点击“应用隧道配置”。假设 frps 地址为 `203.0.113.10`，访问 `https://203.0.113.10:8443/`。该 IP 是文档示例，使用时换成自己的服务器地址。指定了公网域名时，证书和 Host 以所填域名为准。

连接中有两段 TLS。面板证书由安卓主机生成，在本机概览核对 SHA-256 指纹。frps 控制连接可使用下节所示的 frps 证书与 CA 配置启用身份验证。TCP 模式下留空 CA 会使用 frp 默认 TLS，无法核实 frps 的身份，公网部署建议配置 CA。隧道草稿只在当前页面内存中保留，切换面板功能时自动恢复，应用、丢弃或退出后清除。

## frp HTTP 域名转发

在自己的服务器上运行 frps，要求控制连接使用 TLS。示例配置中的证书必须包含控制域名，私钥仅留在服务器。HTTP 虚拟主机端口只能由受信任的 HTTPS 反向代理访问。

```toml
bindPort = 7000
proxyBindAddr = "127.0.0.1"
vhostHTTPPort = 8080
auth.method = "token"
auth.token = "REPLACE_WITH_YOUR_OWN_RANDOM_TOKEN"
transport.tls.force = true
transport.tls.certFile = "/etc/frp/server.crt"
transport.tls.keyFile = "/etc/frp/server.key"
```

frps 会改写标准转发头。让直接面向访客的 HTTPS 代理覆盖下面两个专用头，避免把代理地址当成所有访客的地址。示例为 Nginx 已配好 SSL 证书的专用虚拟主机。不要把未经验证的客户端请求头当成真实 IP。

```nginx
# http 区块
map $http_upgrade $netin_connection {
    default upgrade;
    '' close;
}
# 放在上述 HTTPS server 区块内
location / {
    proxy_pass http://127.0.0.1:8080;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-NetIn-Proto $scheme;
    proxy_set_header X-NetIn-Client-IP $remote_addr;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection $netin_connection;
    proxy_read_timeout 3600s;
    proxy_buffering off;
    proxy_request_buffering off;
}
```

按实际文件大小设置 Nginx 的 `client_max_body_size`。如果 HTTPS 代理之前还有负载均衡器，先在代理层验证并恢复真实 IP。将 frps 的认证令牌、控制域名和对应的 PEM CA 公钥证书填入面板。详见 [frp TLS 配置](https://gofrp.org/en/docs/features/common/network/network-tls/)。

## ngrok

在自己的 ngrok 账号下选择固定域名。将域名与独立 Authtoken 填入“隧道”，启用并应用。内置程序使用 ngrok Go SDK 转发至本机。来源取自 ngrok 追加的最后一项转发头。账号配额、域名授权、浏览器提示页及访问策略可能影响连接。参考 [HTTP Agent Endpoints](https://ngrok.com/docs/gateway/endpoints/http)。

## Cloudflare Tunnel

在 Cloudflare 创建远程管理隧道，把公开域名路由到 `http://127.0.0.1:17790`。保留公开 Host，启用 HTTPS，避免使用 Worker 修改来访者 IP。将该隧道的运行令牌填入面板。程序通过私有文件向 cloudflared 传参。请仅使用自己控制的专用隧道，因为控制台配置还能决定该进程可访问的其他服务。参考 [Tunnel 参数](https://developers.cloudflare.com/tunnel/reference/run-parameters/) 和 [来源请求头](https://developers.cloudflare.com/fundamentals/reference/http-headers/)。

## 如何判断是否可用

1. 面板显示“进程运行中”后，从外网打开公开域名。能显示登录页并成功登录，表示 HTTP 通路可用。
2. 在测试主机上建立 SSH，验证 WebSocket 双向数据。另选视频拖动播放进度，验证 Range。
3. 在本机关闭对应入口，再从外网刷新，确认该入口已失效。其他入口应保留连接。
4. 403 通常需要先检查 Host、HTTPS 和来源头。若所有访客共用同一封禁记录，请停用入口并检查受信任的代理链。
