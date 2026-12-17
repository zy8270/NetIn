use super::*;
use russh::{
    ChannelMsg, client,
    keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate, decode_secret_key},
};
use serde::Deserialize;
use std::net::Ipv4Addr;
use tokio::time::timeout;

#[derive(Deserialize)]
struct Connect {
    host: Ipv4Addr,
    port: u16,
    user: String,
    fingerprint: String,
    cols: u32,
    rows: u32,
    #[serde(default)]
    key_auth: bool,
}
#[derive(Deserialize)]
struct KeyInput {
    private_key: String,
    #[serde(default)]
    passphrase: String,
}
impl Drop for KeyInput {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.private_key.zeroize();
        self.passphrase.zeroize();
    }
}
struct Verify {
    expected: String,
    actual: Arc<Mutex<String>>,
}
impl client::Handler for Verify {
    type Error = russh::Error;
    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let fingerprint = key.public_key().fingerprint(HashAlg::Sha256).to_string();
        let valid = fingerprint == self.expected;
        *self.actual.lock().unwrap() = fingerprint;
        Ok(valid)
    }
}
pub async fn upgrade(
    ws: WebSocketUpgrade,
    State(s): State<App>,
    Extension(who): Extension<Session>,
) -> Response {
    ws.max_message_size(65536)
        .max_frame_size(65536)
        .on_upgrade(move |mut socket| async move {
            let Ok(_permit) = s.streams.try_acquire() else {
                return;
            };
            if let Err(err) = connect(&s, &who, &mut socket).await {
                let _ = socket
                    .send(Message::Text(json!({"error":err.1}).to_string().into()))
                    .await;
            }
            let _ = socket.send(Message::Close(None)).await;
        })
}
fn allowed(s: &Server, c: &Connect) -> bool {
    (c.host == Ipv4Addr::LOCALHOST && c.port == 8022)
        || s.config.lock().unwrap().options.allowed(c.host)
}
async fn read(ws: &mut WebSocket) -> Result<String, Error> {
    if let Ok(Some(Ok(Message::Text(t)))) = timeout(Duration::from_secs(60), ws.recv()).await {
        Ok(t.to_string())
    } else {
        Err(bad("连接超时或格式无效"))
    }
}
async fn connect(s: &App, who: &Session, ws: &mut WebSocket) -> Result<(), Error> {
    let c: Connect = serde_json::from_str(&read(ws).await?).map_err(|_| bad("连接信息不完整"))?;
    if !s.live(who, true) || !allowed(s, &c) || c.port == 0 || c.user.len() > 128 {
        return Err(bad("请先在设置中授权目标私有网段"));
    }
    let actual = Arc::new(Mutex::new(String::new()));
    let verifier = Verify {
        expected: c.fingerprint.clone(),
        actual: actual.clone(),
    };
    let cfg = client::Config {
        inactivity_timeout: Some(Duration::from_secs(7200)),
        ..Default::default()
    };
    let dial = timeout(
        Duration::from_secs(12),
        client::connect(Arc::new(cfg), (c.host, c.port), verifier),
    )
    .await
    .map_err(|_| bad("SSH 连接超时"))?;
    let mut ssh = match dial {
        Ok(connected) => connected,
        Err(_) => {
            let fp = actual.lock().unwrap().clone();
            if fp.is_empty() {
                return Err(bad("无法完成 SSH 握手，请确认地址和端口"));
            }
            if !c.fingerprint.is_empty() {
                return Err(bad(
                    "主机指纹已改变，连接已阻止。请在目标端核实后再重新收藏",
                ));
            }
            ws.send(Message::Text(json!({"fingerprint":fp}).to_string().into()))
                .await
                .map_err(internal)?;
            return Ok(());
        }
    };
    let ask = if c.key_auth {
        json!({"key":true})
    } else {
        json!({"password":true})
    };
    ws.send(Message::Text(ask.to_string().into()))
        .await
        .map_err(internal)?;
    let pass = zeroize::Zeroizing::new(read(ws).await?);
    if !s.live(who, true) || !allowed(s, &c) {
        return Err(forbidden());
    }
    let key = if c.key_auth {
        let input: KeyInput = serde_json::from_str(&pass).map_err(|_| bad("请提供 SSH 私钥"))?;
        let permit = s
            .key_decodes
            .clone()
            .try_acquire_owned()
            .map_err(|_| bad("正在解析私钥，请稍后再试"))?;
        let key = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let phrase = (!input.passphrase.is_empty()).then_some(input.passphrase.as_str());
            decode_secret_key(input.private_key.trim(), phrase)
        })
        .await
        .map_err(internal)?
        .map_err(|_| bad("无法读取 SSH 私钥，请检查格式和私钥口令"))?;
        if !s.live(who, true) || !allowed(s, &c) {
            return Err(forbidden());
        }
        Some(key)
    } else {
        None
    };
    let success = timeout(Duration::from_secs(18), async {
        if let Some(key) = key {
            let hash = ssh.best_supported_rsa_hash().await?.flatten();
            ssh.authenticate_publickey(
                c.user.clone(),
                PrivateKeyWithHashAlg::new(Arc::new(key), hash),
            )
            .await
        } else {
            ssh.authenticate_password(c.user.clone(), pass.to_string())
                .await
        }
    })
    .await
    .map_err(|_| bad("SSH 登录超时"))?
    .map_err(|_| bad("SSH 登录失败"))?
    .success();
    drop(pass);
    if !success {
        return Err(bad(if c.key_auth {
            "SSH 服务器未接受此密钥，请核对用户名及公钥授权"
        } else {
            "SSH 账号或密码错误"
        }));
    }
    let mut channel = ssh.channel_open_session().await.map_err(internal)?;
    channel
        .request_pty(
            false,
            "xterm-256color",
            c.cols.clamp(16, 400),
            c.rows.clamp(4, 180),
            0,
            0,
            &[],
        )
        .await
        .map_err(internal)?;
    channel.request_shell(false).await.map_err(internal)?;
    ws.send(Message::Text(json!({"ready":true}).to_string().into()))
        .await
        .map_err(internal)?;
    let mut life = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            _ = life.tick() => if !s.live(who, false) || !allowed(s, &c) { break },
            msg = ws.recv() => match msg {
                Some(Ok(Message::Binary(b))) if s.live(who, true) => {
                    channel.data_bytes(b).await.map_err(internal)?
                }
                Some(Ok(Message::Text(text))) => {
                    let [cols, rows]: [u32; 2] = serde_json::from_str(&text).map_err(internal)?;
                    channel.window_change(cols.clamp(16,400), rows.clamp(4,180),0,0)
                        .await.map_err(internal)?;
                }
                Some(Ok(Message::Ping(_)|Message::Pong(_))) => {},
                _ => break
            },
            out = channel.wait() => match out {
                Some(ChannelMsg::Data{data}|ChannelMsg::ExtendedData{data,..}) => {
                    ws.send(Message::Binary(data.to_vec().into())).await.map_err(internal)?
                }
                Some(ChannelMsg::Eof|ChannelMsg::ExitStatus{..}|ChannelMsg::Close)|None => break,
                _ => {}
            }
        }
    }
    let _ = channel.close().await;
    Ok(())
}
