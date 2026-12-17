use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::{Semaphore, mpsc};

pub struct Bridge {
    online: AtomicBool,
    viewer: Semaphore,
    frames: watch::Sender<Option<Message>>,
    commands: Mutex<Option<mpsc::Sender<Message>>>,
}
impl Bridge {
    pub fn new() -> Self {
        Self {
            online: AtomicBool::new(false),
            viewer: Semaphore::new(1),
            frames: watch::channel(None).0,
            commands: Mutex::new(None),
        }
    }
    pub fn online(&self) -> bool {
        self.online.load(Ordering::Acquire)
    }
}
pub async fn device(ws: WebSocketUpgrade, State(s): State<App>) -> Response {
    ws.max_message_size(2_000_000)
        .on_upgrade(move |mut ws| async move {
            if s.bridge.online.swap(true, Ordering::AcqRel) {
                return;
            }
            let (tx, mut rx) = mpsc::channel(24);
            *s.bridge.commands.lock().unwrap() = Some(tx);
            loop {
                tokio::select! {
                    frame = ws.recv() => match frame {
                        Some(Ok(Message::Binary(b))) if b.starts_with(&[255,216]) => {
                            s.bridge.frames.send_replace(Some(Message::Binary(b)));
                        }
                        Some(Ok(Message::Text(t))) if t.len() < 1024 => {
                            s.bridge.frames.send_replace(Some(Message::Text(t)));
                        }
                        Some(Ok(Message::Pong(_)|Message::Ping(_))) => {},
                        _ => break,
                    },
                    Some(cmd) = rx.recv() => if ws.send(cmd).await.is_err() { break }
                }
            }
            s.bridge.commands.lock().unwrap().take();
            s.bridge.frames.send_replace(None);
            s.bridge.online.store(false, Ordering::Release)
        })
}
fn command(s: &Server, text: &str) -> Option<String> {
    let mut obj: Value = serde_json::from_str(text).ok()?;
    match obj["op"].as_str()? {
        "open" => {
            let url = url::Url::parse(obj["url"].as_str()?).ok()?;
            let Some(url::Host::Ipv4(ip)) = url.host() else {
                return None;
            };
            let cfg = s.config.lock().unwrap();
            if !cfg.options.allowed(ip)
                || !matches!(url.scheme(), "https" | "http")
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return None;
            }
            obj["url"] = json!(url.to_string());
            obj["networks"] = json!(cfg.options.networks);
        }
        "tap" => {
            for k in ["x", "y"] {
                if !(0.0..=1.0).contains(&obj[k].as_f64()?) {
                    return None;
                }
            }
        }
        "scroll" => {
            if !(-3000..=3000).contains(&obj["dy"].as_i64()?) {
                return None;
            }
        }
        "text" => {
            if obj["value"].as_str()?.len() > 4000 {
                return None;
            }
        }
        "back" | "reload" | "enter" | "erase" => {}
        _ => return None,
    }
    Some(obj.to_string())
}
async fn attach(s: &App) -> Option<mpsc::Sender<Message>> {
    if let Some(tx) = s.bridge.commands.lock().unwrap().clone() {
        return Some(tx);
    }
    android::document(json!({"op":"browser_start"}))
        .await
        .ok()?;
    for _ in 0..160 {
        if let Some(tx) = s.bridge.commands.lock().unwrap().clone() {
            return Some(tx);
        }
        tokio::time::sleep(Duration::from_millis(75)).await;
    }
    None
}

pub async fn client(
    ws: WebSocketUpgrade,
    State(s): State<App>,
    Extension(who): Extension<Session>,
) -> Response {
    ws.max_message_size(8192).on_upgrade(move |mut ws| async move {
        let initial=s.config.lock().unwrap().options.clone();
        let why=if !initial.browser {Some("请在设置中启用远端浏览器")}
            else if initial.networks.is_empty(){Some("请在设置中添加目标设备的私有 IPv4 网段")}
            else {None};
        if let Some(text)=why {let _=ws.send(Message::Text(text.into())).await;return}
        let Ok(_viewer)=s.bridge.viewer.try_acquire() else {
            let _=ws.send(Message::Text("已有控制端正在使用浏览器，请先结束那一端的共享".into())).await;
            return
        };
        let Some(tx)=attach(&s).await else {
            let _=ws.send(Message::Text("安卓浏览器启动失败，请检查主机的系统 WebView 组件再重试".into())).await;
            let _=android::document(json!({"op":"browser_stop"})).await;
            return
        };
        let mut frames=s.bridge.frames.subscribe();
        let mut life=tokio::time::interval(Duration::from_secs(1));
        let mut opened=false;
        let reason=loop {
            tokio::select! {
                _ = life.tick() => {
                    if !s.live(&who,false) {break "登录已过期，请重新登录"}
                    if tx.is_closed() {break "安卓端的浏览器服务已停止，请重新打开网址"}
                    let cfg=s.config.lock().unwrap();
                    if !cfg.options.browser || cfg.options.networks!=initial.networks {break "网段或浏览器设置已改变，请重新打开网址"}
                },
                _ = frames.changed() => {
                    let frame=frames.borrow_and_update().clone();
                    let Some(b)=frame else {break "安卓浏览器连接中断，请重新打开网址"};
                    if (opened || matches!(b,Message::Text(_))) && ws.send(b).await.is_err(){break ""}
                },
                msg = ws.recv() => match msg {
                    Some(Ok(Message::Text(t))) if s.live(&who,true) => {
                        if let Some(cmd)=command(&s,&t) {
                            if !opened {
                                if serde_json::from_str::<Value>(&cmd).unwrap_or_default()["op"]!="open"{continue}
                                opened=true;
                            }
                            if tx.send(Message::Text(cmd.into())).await.is_err(){break "安卓浏览器不可用，请重试"}
                        } else if ws.send(Message::Text("仅允许已授权网段内的 IPv4 网页，请在设置中核对地址与网段".into())).await.is_err() {
                            break ""
                        }
                    },
                    Some(Ok(Message::Ping(_)|Message::Pong(_))) => {},
                    _ => break ""
                }
            }
        };
        if !reason.is_empty(){let _=ws.send(Message::Text(reason.into())).await;}
        let _=tx.try_send(Message::Text(r#"{"op":"reset"}"#.into()));
        // Keep the viewer permit until the previous device stream has gone.
        let _=android::document(json!({"op":"browser_stop"})).await;
        let _=tokio::time::timeout(Duration::from_secs(2),tx.closed()).await;
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allowed_navigation_and_coordinates() {
        let d = tempfile::tempdir().unwrap();
        let s = Server::open(
            d.path().join("settings"),
            d.path().join("files"),
            d.path().into(),
            [1; 32],
            String::new(),
            String::new(),
        )
        .unwrap();
        s.config.lock().unwrap().options.networks = vec!["192.168.55.0/24".parse().unwrap()];
        let open = |u: &str| command(&s, &json!({"op":"open","url":u}).to_string());
        assert!(open("http://192.168.55.9:8080/a").is_some());
        for u in [
            "file:///a",
            "javascript:alert(1)",
            "http://192.168.56.2",
            "http://192.168.55.1@127.0.0.1",
            "https://example.net/",
            "http://127.0.0.1:17787/",
        ] {
            assert!(open(u).is_none());
        }
        assert!(command(&s, r#"{"op":"tap","x":1.1,"y":0.4}"#).is_none());
        assert!(command(&s, r#"{"op":"tap","x":0.1,"y":0.4}"#).is_some());
    }
}
