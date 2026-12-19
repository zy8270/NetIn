mod android;
mod auth;
mod browser;
mod config;
mod direct;
mod files;
mod ssh;
mod tunnels;
mod vpn;

use auth::Session;
use axum::{
    Extension, Json, Router,
    extract::{
        DefaultBodyLimit, Request, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use config::*;
use serde_json::{Value, json};
use std::{
    net::IpAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::TcpListener, sync::watch};

#[derive(Debug)]
struct Error(StatusCode, &'static str);
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1}))).into_response()
    }
}
fn bad(msg: &'static str) -> Error {
    Error(StatusCode::BAD_REQUEST, msg)
}
fn forbidden() -> Error {
    Error(StatusCode::FORBIDDEN, "请求未获授权")
}
fn internal<T>(_: T) -> Error {
    Error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "操作失败，请检查设备权限与存储空间",
    )
}
type Api = Result<Json<Value>, Error>;
fn ok() -> Api {
    Ok(Json(json!({"ok":true})))
}

type App = Arc<Server>;
pub struct Server {
    store: Store,
    config: Mutex<Config>,
    auth: Mutex<auth::Auth>,
    login: tokio::sync::Mutex<()>,
    bootstrap: String,
    device: String,
    root: cap_std::fs::Dir,
    bin: PathBuf,
    tunnels: Mutex<[String; 3]>,
    revision: watch::Sender<u64>,
    bridge: browser::Bridge,
    streams: tokio::sync::Semaphore,
    key_decodes: Arc<tokio::sync::Semaphore>,
    endpoints: Mutex<Vec<direct::Endpoint>>,
}
#[derive(Clone)]
struct Peer {
    host: String,
    ip: IpAddr,
    local: bool,
}
impl Server {
    fn live(&self, session: &Session, touch: bool) -> bool {
        let cfg = self.config.lock().unwrap();
        self.auth
            .lock()
            .unwrap()
            .check(&session.token, &session.host, &cfg.options.policy, touch)
            .is_some()
    }
    pub fn open(
        dir: PathBuf,
        root: PathBuf,
        bin: PathBuf,
        key: [u8; 32],
        bootstrap: String,
        device: String,
    ) -> std::io::Result<Arc<Self>> {
        std::fs::create_dir_all(&dir)?;
        std::fs::create_dir_all(&root)?;
        let root = cap_std::fs::Dir::open_ambient_dir(root, cap_std::ambient_authority())?;
        let store = Store { dir, key };
        let cfg = store.read()?;
        let auth = auth::Auth::open(&store)?;
        Ok(Arc::new(Self {
            store,
            config: Mutex::new(cfg),
            auth: Mutex::new(auth),
            login: Default::default(),
            bootstrap,
            device,
            root,
            bin,
            tunnels: Mutex::new(Default::default()),
            revision: watch::channel(0).0,
            bridge: browser::Bridge::new(),
            streams: tokio::sync::Semaphore::new(160),
            key_decodes: Arc::new(tokio::sync::Semaphore::new(2)),
            endpoints: Mutex::new(vec![]),
        }))
    }
}

fn header_str<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    h.get(name)?.to_str().ok()
}
fn identity(port: u16, h: &HeaderMap, cfg: &Config) -> Option<Peer> {
    let host = header_str(h, "host")?.to_ascii_lowercase();
    let local = port == 17787;
    let ip = if local {
        if host != "127.0.0.1:17787" && host != "localhost:17787" {
            return None;
        }
        "127.0.0.1".parse().ok()?
    } else {
        let (kind, t) = cfg
            .options
            .tunnels
            .all()
            .get(usize::from(port.checked_sub(17788)?))
            .copied()?;
        // frps rewrites the standard X-Forwarded-* headers. Its TLS front end
        // supplies two dedicated headers, overwriting any values from clients.
        let last = |name: &str| {
            h.get_all(name)
                .iter()
                .next_back()?
                .to_str()
                .ok()?
                .rsplit(',')
                .next()
                .map(str::trim)
        };
        let proto = if kind == "frp" {
            "x-netin-proto"
        } else {
            "x-forwarded-proto"
        };
        if t.tcp || !t.enabled || host != t.domain || last(proto)? != "https" {
            return None;
        }
        let raw = match kind {
            "cloudflare" => last("cf-connecting-ip")?,
            "frp" => last("x-netin-client-ip")?,
            _ => last("x-forwarded-for")?,
        };
        let addr: IpAddr = raw.trim().parse().ok()?;
        addr.to_canonical()
    };
    let origin = format!("{}://{}", if local { "http" } else { "https" }, host);
    if h.contains_key("origin") && header_str(h, "origin") != Some(&origin) {
        return None;
    }
    Some(Peer { ip, host, local })
}
async fn guard(
    State((s, port)): State<(App, u16)>,
    mut req: Request,
    next: Next,
) -> Result<Response, Error> {
    let path = req.uri().path().to_owned();
    let h = req.headers();
    if path == "/healthz" && port == 17787 {
        return Ok("netin-ok".into_response());
    }
    // Do not treat the Cloudflare origin as a second local API. Only redirect
    // an unproxied browser visit to the real loopback login.
    if port == 17790
        && path == "/"
        && req.method() == Method::GET
        && matches!(
            header_str(h, "host"),
            Some("127.0.0.1:17790" | "localhost:17790")
        )
        && ![
            "forwarded",
            "x-forwarded-for",
            "x-forwarded-proto",
            "cf-connecting-ip",
            "cf-ray",
            "origin",
        ]
        .iter()
        .any(|n| h.contains_key(*n))
    {
        return Ok(axum::response::Redirect::temporary("http://127.0.0.1:17787/").into_response());
    }
    let peer = if matches!(port, direct::LAN | direct::FRP) {
        req.extensions()
            .get::<direct::Source>()
            .and_then(|d| d.peer(h))
    } else {
        identity(port, h, &s.config.lock().unwrap())
    }
    .ok_or_else(forbidden)?;
    if s.auth.lock().unwrap().blocked(peer.ip) {
        return Err(Error(StatusCode::TOO_MANY_REQUESTS, "此 IP 已被暂时封禁"));
    }
    if req.method() != Method::GET
        && req.method() != Method::HEAD
        && header_str(h, "x-netin") != Some("1")
    {
        return Err(forbidden());
    }
    if path == "/device" {
        if !peer.local || s.device.is_empty() || header_str(h, "x-device") != Some(&s.device) {
            return Err(forbidden());
        }
    } else if path.starts_with("/api/") && !matches!(path.as_str(), "/api/login" | "/api/challenge")
    {
        let key = auth::cookie_name(peer.local);
        let token = header_str(h, "cookie")
            .unwrap_or("")
            .split(';')
            .filter_map(|c| c.trim().split_once('='))
            .find(|(name, _)| *name == key)
            .map(|(_, v)| v)
            .unwrap_or("");
        let cfg = s.config.lock().unwrap();
        let session = s
            .auth
            .lock()
            .unwrap()
            .check(
                token,
                &peer.host,
                &cfg.options.policy,
                path != "/api/status",
            )
            .ok_or(Error(StatusCode::UNAUTHORIZED, "请重新登录"))?;
        if matches!(path.as_str(), "/api/ssh" | "/api/browser") && !h.contains_key("origin") {
            return Err(forbidden());
        }
        req.extensions_mut().insert(session);
    }
    // Early Android WebView versions do not include WebSockets under 'self'.
    // The authority has already been matched against this listener above.
    let ws_origin = format!("{}://{}", if peer.local { "ws" } else { "wss" }, peer.host);
    req.extensions_mut().insert(peer);
    let mut response = next.run(req).await;
    let h = response.headers_mut();
    for (key, val) in [
        ("cache-control", "no-store"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("x-frame-options", "DENY"),
    ] {
        h.insert(key, HeaderValue::from_static(val));
    }
    let policy = format!(
        "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self' {ws_origin}; img-src 'self' data: blob:; media-src 'self' blob:; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"
    );
    h.insert(
        "content-security-policy",
        HeaderValue::from_str(&policy).map_err(internal)?,
    );
    Ok(response)
}

async fn status(
    State(s): State<App>,
    Extension(who): Extension<Session>,
    Extension(peer): Extension<Peer>,
) -> Api {
    let device = android::document(json!({"op":"status"}))
        .await
        .unwrap_or_else(|_| json!({}));
    let c = s.config.lock().unwrap();
    let mut options = c.options.clone();
    let mut secrets = serde_json::Map::new();
    for (kind, t) in options.tunnels.all() {
        secrets.insert(kind.into(), json!(!t.token.is_empty()));
    }
    for t in [
        &mut options.tunnels.frp,
        &mut options.tunnels.ngrok,
        &mut options.tunnels.cloudflare,
    ] {
        t.token.clear()
    }
    Ok(Json(
        json!({"user":c.user,"options":options,"saved":secrets,"agents":*s.tunnels.lock().unwrap(),"local":peer.local,
 "endpoints":*s.endpoints.lock().unwrap(),"device":device,"browserOnline":s.bridge.online(),"serverTime":auth::now(),"expires":who.born()+u64::from(c.options.policy.lifetime_minutes)*60,"version":env!("CARGO_PKG_VERSION")}),
    ))
}
async fn save(
    State(s): State<App>,
    Extension(who): Extension<Session>,
    Extension(peer): Extension<Peer>,
    Json(mut opt): Json<Options>,
) -> Api {
    let _guard = s.login.lock().await;
    if !s.live(&who, true) {
        return Err(forbidden());
    }
    let mut cfg = s.config.lock().unwrap();
    if cfg.options.lan != opt.lan && !peer.local {
        return Err(bad("请在安卓主机上修改局域网监听设置"));
    }
    opt.tunnels.merge_secrets(&cfg.options.tunnels);
    opt.check()?;
    let restart = opt.lan != cfg.options.lan
        || serde_json::to_vec(&cfg.options.tunnels).map_err(internal)?
            != serde_json::to_vec(&opt.tunnels).map_err(internal)?;
    let mut new = cfg.clone();
    new.options = opt;
    s.store.save(&new).map_err(internal)?;
    *cfg = new;
    if restart {
        s.revision.send_modify(|r| *r += 1);
    }
    ok()
}
fn routes(s: App, port: u16) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async { axum::response::Html(include_str!("../../web/index.html")) }),
        )
        .route(
            "/netin.svg",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/svg+xml")],
                    include_str!("../../brand/netin.svg"),
                )
            }),
        )
        .route(
            "/main.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../../web/dist/main.js"),
                )
            }),
        )
        .route(
            "/main.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("../../web/dist/main.css"),
                )
            }),
        )
        .route("/healthz", get(|| async { StatusCode::NOT_FOUND }))
        .route("/api/challenge", get(auth::challenge))
        .route("/api/login", post(auth::login))
        .route("/api/logout", post(auth::logout))
        .route("/api/status", get(status))
        .route("/api/settings", post(save))
        .route("/api/account", post(auth::account))
        .route("/api/ssh", get(ssh::upgrade))
        .route("/api/browser", get(browser::client))
        .route("/device", get(browser::device))
        .route("/api/vpn", post(vpn::profile))
        .route("/api/vpn/ws", get(vpn::upgrade))
        .route("/api/files", get(files::list).post(files::change))
        .route("/api/download", get(files::download))
        .route("/api/upload", post(files::upload))
        .layer(DefaultBodyLimit::max(256 * 1024))
        .layer(middleware::from_fn_with_state((s.clone(), port), guard))
        .with_state(s)
}
async fn start_listeners(
    s: Arc<Server>,
) -> std::io::Result<tokio::task::JoinSet<std::io::Result<()>>> {
    let mut sockets = Vec::new();
    for port in 17787..=17790 {
        sockets.push((port, TcpListener::bind(("127.0.0.1", port)).await?));
    }
    let mut tasks = tokio::task::JoinSet::new();
    for (port, listener) in sockets {
        let router = routes(s.clone(), port);
        tasks.spawn(async move { axum::serve(listener, router).await });
    }
    tasks.spawn(direct::supervise(s.clone()));
    tasks.spawn(tunnels::supervise(s));
    Ok(tasks)
}
async fn supervise(mut tasks: tokio::task::JoinSet<std::io::Result<()>>) -> std::io::Result<()> {
    match tasks.join_next().await {
        Some(Ok(r)) => r,
        _ => Err(std::io::Error::other("listener stopped")),
    }
}

pub async fn serve(s: Arc<Server>) -> std::io::Result<()> {
    supervise(start_listeners(s).await?).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_correct_ingress_can_report_the_client() {
        let mut cfg = Config::default();
        let mut h = HeaderMap::new();
        h.insert("host", "test.example".parse().unwrap());
        h.insert("x-forwarded-for", "203.0.113.5".parse().unwrap());
        h.append("x-forwarded-for", "198.51.100.2".parse().unwrap());
        h.insert("x-forwarded-proto", "http, https".parse().unwrap());
        assert!(identity(17789, &h, &cfg).is_none());
        let t = Tunnel {
            domain: "test.example".into(),
            enabled: true,
            ..Default::default()
        };
        cfg.options.tunnels.ngrok = t.clone();
        assert_eq!(
            identity(17789, &h, &cfg).unwrap().ip.to_string(),
            "198.51.100.2"
        );
        cfg.options.tunnels.frp = t.clone();
        assert!(identity(17788, &h, &cfg).is_none());
        h.insert("x-netin-proto", "https".parse().unwrap());
        h.insert("x-netin-client-ip", "192.0.2.2".parse().unwrap());
        assert_eq!(
            identity(17788, &h, &cfg).unwrap().ip.to_string(),
            "192.0.2.2"
        );
        cfg.options.tunnels.cloudflare = t;
        assert!(identity(17790, &h, &cfg).is_none());
        h.insert("cf-connecting-ip", "::ffff:192.0.2.3".parse().unwrap());
        assert_eq!(
            identity(17790, &h, &cfg).unwrap().ip.to_string(),
            "192.0.2.3"
        );
        h.insert("host", "127.0.0.1:17787".parse().unwrap());
        assert!(identity(17787, &h, &cfg).unwrap().ip.is_loopback());
    }
}
