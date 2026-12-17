use crate::*;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    net::IpAddr,
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn secret() -> String {
    URL_SAFE_NO_PAD.encode(config::random::<32>())
}
#[derive(Default, Clone, Serialize, Deserialize)]
struct Attempts {
    failures: u32,
    last: u64,
    until: u64,
    #[serde(skip)]
    challenge: Option<(String, u64)>,
}
#[derive(Clone)]
pub struct Session {
    pub token: String,
    pub uuid: Uuid,
    pub host: String,
    pub ip: IpAddr,
    born: u64,
    active: u64,
}
impl Session {
    pub fn born(&self) -> u64 {
        self.born
    }
    fn alive(&self, p: &Policy, time: u64) -> bool {
        time >= self.born
            && time >= self.active
            && time - self.born < u64::from(p.lifetime_minutes) * 60
            && time - self.active < u64::from(p.idle_minutes) * 60
    }
}
#[derive(Default)]
pub struct Auth {
    pub sessions: HashMap<String, Session>,
    ips: HashMap<IpAddr, Attempts>,
}
impl Auth {
    pub fn open(store: &Store) -> std::io::Result<Self> {
        let path = store.dir.join("attempts.json");
        Ok(Self {
            ips: if path.try_exists()? {
                serde_json::from_slice(&std::fs::read(path)?)?
            } else {
                HashMap::new()
            },
            ..Self::default()
        })
    }
    fn persist(&self, store: &Store) -> Result<(), Error> {
        config::write_atomic(
            &store.dir.join("attempts.json"),
            &serde_json::to_vec(&self.ips).map_err(internal)?,
        )
        .map_err(internal)
    }
    pub fn check(&mut self, token: &str, host: &str, p: &Policy, touch: bool) -> Option<Session> {
        let time = now();
        self.sessions.retain(|_, s| s.alive(p, time));
        let s = self.sessions.get_mut(token).filter(|s| s.host == host)?;
        if touch {
            s.active = time
        }
        Some(s.clone())
    }
    pub fn blocked(&self, ip: IpAddr) -> bool {
        self.ips.get(&ip).is_some_and(|a| a.until > now())
    }
    fn attempts(&mut self, ip: IpAddr, p: &Policy, time: u64) -> Result<&mut Attempts, Error> {
        self.ips.retain(|_, a| {
            a.until > time
                || (a.until == 0
                    && time.saturating_sub(a.last) < u64::from(p.failure_window_minutes) * 60)
        });
        if self.ips.len() >= 4096 && !self.ips.contains_key(&ip) {
            return Err(Error(StatusCode::TOO_MANY_REQUESTS, "请求过多"));
        }
        let a = self.ips.entry(ip).or_default();
        if a.until > time {
            return Err(Error(StatusCode::TOO_MANY_REQUESTS, "此 IP 已被暂时封禁"));
        }
        Ok(a)
    }
    fn failure(&mut self, ip: IpAddr, p: &Policy, store: &Store, time: u64) -> Result<(), Error> {
        let a = self.attempts(ip, p, time)?;
        a.failures += 1;
        a.last = time;
        a.challenge = None;
        if a.failures >= p.block_after {
            a.until = time + u64::from(p.block_minutes) * 60;
        }
        let locked = a.until > time;
        self.persist(store)?;
        if locked {
            self.sessions.retain(|_, s| s.ip != ip);
            Err(Error(
                StatusCode::TOO_MANY_REQUESTS,
                "密码错误次数已达上限，此 IP 已封禁",
            ))
        } else {
            Err(Error(StatusCode::UNAUTHORIZED, "账号或密码错误"))
        }
    }
}
#[derive(Deserialize)]
pub struct Credentials {
    pub user: String,
    pub password: String,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub setup: String,
    #[serde(default)]
    pub current: String,
}
fn validate(c: &Credentials) -> Result<(), Error> {
    if c.user.trim() != c.user
        || c.user.is_empty()
        || c.user.len() > 64
        || c.user.chars().any(char::is_control)
        || c.password.chars().count() < 12
        || c.password.len() > 512
    {
        return Err(bad(
            "用户名需为 1–64 字节，密码至少 12 个字符且不超过 512 字节",
        ));
    }
    Ok(())
}
fn hash(pass: &str) -> Result<String, Error> {
    let salt = SaltString::encode_b64(&config::random::<16>()).map_err(internal)?;
    Ok(Argon2::default()
        .hash_password(pass.as_bytes(), &salt)
        .map_err(internal)?
        .to_string())
}
fn correct(pass: &str, encoded: &str) -> bool {
    PasswordHash::new(encoded).is_ok_and(|hash| {
        Argon2::default()
            .verify_password(pass.as_bytes(), &hash)
            .is_ok()
    })
}
pub async fn challenge(State(s): State<App>, Extension(peer): Extension<Peer>) -> Api {
    let db = s.config.lock().unwrap();
    let p = &db.options.policy;
    let mut auth = s.auth.lock().unwrap();
    let t = now();
    let a = auth.attempts(peer.ip, p, t)?;
    let image = if a.failures >= p.captcha_after {
        let (answer, img) = captcha();
        a.challenge = Some((answer, t + u64::from(p.captcha_seconds)));
        Some(img)
    } else {
        None
    };
    Ok(Json(
        json!({"initialized":!db.user.is_empty(),"captcha":image}),
    ))
}

pub async fn login(
    State(s): State<App>,
    Extension(peer): Extension<Peer>,
    Json(c): Json<Credentials>,
) -> Result<Response, Error> {
    let _guard = s.login.try_lock().map_err(|_| {
        Error(
            StatusCode::SERVICE_UNAVAILABLE,
            "有登录请求正在处理，请稍后重试",
        )
    })?;
    let db = s.config.lock().unwrap().clone();
    let p = &db.options.policy;
    let setup = db.user.is_empty();
    if setup {
        if !peer.local || c.setup.is_empty() || c.setup != s.bootstrap {
            return Err(forbidden());
        }
        validate(&c)?;
    } else {
        let mut auth = s.auth.lock().unwrap();
        let a = auth.attempts(peer.ip, p, now())?;
        if a.failures >= p.captcha_after
            && !a
                .challenge
                .take()
                .is_some_and(|(answer, expiry)| expiry > now() && answer == c.code)
        {
            return Err(bad("验证码无效或已过期"));
        }
    }
    let username = c.user;
    let pass = zeroize::Zeroizing::new(c.password);
    let phc = db.password_hash;
    let result = tokio::task::spawn_blocking(move || {
        if setup {
            hash(&pass).map(Some)
        } else {
            Ok(correct(&pass, &phc).then(String::new))
        }
    })
    .await
    .map_err(internal)??;
    let mut cfg = s.config.lock().unwrap();
    let mut auth = s.auth.lock().unwrap();
    if setup {
        let mut next = cfg.clone();
        next.user = username.clone();
        next.password_hash = result.clone().ok_or_else(forbidden)?;
        s.store.save(&next).map_err(internal)?;
        *cfg = next;
    } else if result.is_none() || username != cfg.user {
        auth.failure(peer.ip, p, &s.store, now())?;
        return Err(forbidden());
    }
    auth.ips.remove(&peer.ip);
    auth.persist(&s.store)?;
    let t = now();
    auth.sessions.retain(|_, x| x.alive(p, t));
    if auth.sessions.len() >= 64 {
        return Err(bad("会话过多，请先退出其他设备"));
    }
    let token = secret();
    auth.sessions.insert(
        token.clone(),
        Session {
            token: token.clone(),
            uuid: Uuid::new_v4(),
            host: peer.host,
            ip: peer.ip,
            born: t,
            active: t,
        },
    );
    let mut response = Json(json!({"ok":true})).into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        cookie(&token, peer.local, p.lifetime_minutes * 60),
    );
    Ok(response)
}
pub fn cookie_name(local: bool) -> &'static str {
    if local { "netin_local" } else { "__Host-netin" }
}
fn cookie(token: &str, local: bool, seconds: u32) -> HeaderValue {
    format!(
        "{}={}; Path=/; HttpOnly; SameSite=Strict; Max-Age={}{}",
        cookie_name(local),
        token,
        seconds,
        if local { "" } else { "; Secure" }
    )
    .parse()
    .unwrap()
}
pub async fn logout(
    State(s): State<App>,
    Extension(who): Extension<Session>,
    Extension(peer): Extension<Peer>,
) -> Response {
    s.auth.lock().unwrap().sessions.remove(&who.token);
    let mut r = StatusCode::NO_CONTENT.into_response();
    r.headers_mut()
        .insert(header::SET_COOKIE, cookie("", peer.local, 0));
    r
}
pub async fn account(
    State(s): State<App>,
    Extension(who): Extension<Session>,
    Json(c): Json<Credentials>,
) -> Api {
    let _guard = s.login.lock().await;
    validate(&c)?;
    let old = s.config.lock().unwrap().password_hash.clone();
    let user = c.user;
    let new = tokio::task::spawn_blocking(move || {
        if !correct(&c.current, &old) {
            return Err(bad("原密码错误"));
        }
        hash(&c.password)
    })
    .await
    .map_err(internal)??;
    if !s.live(&who, false) {
        return Err(forbidden());
    }
    let mut cfg = s.config.lock().unwrap();
    let mut next = cfg.clone();
    next.user = user;
    next.password_hash = new;
    s.store.save(&next).map_err(internal)?;
    *cfg = next;
    s.auth.lock().unwrap().sessions.clear();
    ok()
}

// Draw locally so no challenge or client address is shared with a third party.
fn captcha() -> (String, String) {
    const DIGITS: [[u8; 5]; 10] = [
        [7, 5, 5, 5, 7],
        [2, 6, 2, 2, 7],
        [7, 1, 7, 4, 7],
        [7, 1, 7, 1, 7],
        [5, 5, 7, 1, 1],
        [7, 4, 7, 1, 7],
        [7, 4, 7, 5, 7],
        [7, 1, 2, 2, 2],
        [7, 5, 7, 5, 7],
        [7, 5, 7, 1, 7],
    ];
    let noise = config::random::<32>();
    let mut pixels = vec![247; 160 * 48];
    let mut code = String::new();
    for i in 0..5 {
        let d = usize::from(noise[i] % 10);
        code.push((b'0' + d as u8) as char);
        let x0 = i * 30 + 6 + usize::from(noise[i + 5] % 6);
        let y0 = 5 + usize::from(noise[i + 10] % 8);
        for y in 0..30 {
            for x in 0..18 {
                if DIGITS[d][y / 6] & (4 >> (x / 6)) != 0 {
                    let dx = (y * (noise[i + 15] % 4) as usize) / 14;
                    pixels[(y0 + y) * 160 + x0 + x + dx] = 32;
                }
            }
        }
    }
    for x in 0..160 {
        let y = (14.0 + 8.0 * (x as f32 / 14.0 + noise[28] as f32).sin()) as usize;
        pixels[y * 160 + x] = 130;
        pixels[(y + 14) * 160 + x] = 138;
    }
    let mut out = vec![];
    {
        let mut enc = png::Encoder::new(&mut out, 160, 48);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
    }
    (code, STANDARD.encode(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absolute_and_idle() {
        let s = Session {
            token: String::new(),
            uuid: Uuid::new_v4(),
            host: String::new(),
            ip: "127.0.0.1".parse().unwrap(),
            born: 1,
            active: 1000,
        };
        let mut p = Policy::default();
        assert!(s.alive(&p, 1800));
        assert!(!s.alive(&p, 1801));
        p.lifetime_minutes = 180;
        assert!(s.alive(&p, 2799));
        assert!(!s.alive(&p, 2800));
    }
    #[test]
    fn lock_and_restore() {
        let d = tempfile::tempdir().unwrap();
        let st = Store {
            dir: d.path().into(),
            key: [4; 32],
        };
        let ip = "10.0.0.3".parse().unwrap();
        let p = Policy::default();
        let mut a = Auth::open(&st).unwrap();
        for i in 1..=10 {
            let err = a.failure(ip, &p, &st, 20).unwrap_err();
            assert_eq!(err.0.as_u16(), if i == 10 { 429 } else { 401 });
            assert_eq!(a.ips[&ip].failures >= p.captcha_after, i >= 3)
        }
        let mut a = Auth::open(&st).unwrap();
        assert!(a.attempts(ip, &p, 10819).is_err());
        assert_eq!(a.attempts(ip, &p, 10820).unwrap().failures, 0);
    }

    #[tokio::test]
    async fn captcha_is_single_use_and_only_correct_password_resets_failures() {
        let d = tempfile::tempdir().unwrap();
        let s = Server::open(
            d.path().join("cfg"),
            d.path().join("data"),
            d.path().into(),
            [4; 32],
            secret(),
            secret(),
        )
        .unwrap();
        let peer = Peer {
            ip: "192.0.2.4".parse().unwrap(),
            host: "127.0.0.1:17787".into(),
            local: true,
        };
        let fixture = secret();
        {
            let mut cfg = s.config.lock().unwrap();
            cfg.user = "local".into();
            cfg.password_hash = hash(&fixture).unwrap();
            cfg.options.policy.captcha_after = 1;
        }
        let submit = |pass: String, code: String| {
            login(
                State(s.clone()),
                Extension(peer.clone()),
                Json(Credentials {
                    user: "local".into(),
                    password: pass,
                    code,
                    current: String::new(),
                    setup: String::new(),
                }),
            )
        };
        assert_eq!(
            submit("wrong".into(), String::new()).await.unwrap_err().0,
            401
        );
        let challenge_code = || {
            s.auth.lock().unwrap().ips[&peer.ip]
                .challenge
                .as_ref()
                .unwrap()
                .0
                .clone()
        };
        let _ = challenge(State(s.clone()), Extension(peer.clone()))
            .await
            .unwrap();
        let code = challenge_code();
        assert_eq!(
            submit("wrong".into(), code.clone()).await.unwrap_err().0,
            401
        );
        assert_eq!(submit(fixture.clone(), code).await.unwrap_err().0, 400);
        let _ = challenge(State(s.clone()), Extension(peer.clone()))
            .await
            .unwrap();
        assert_eq!(
            submit(fixture, challenge_code()).await.unwrap().status(),
            200
        );
        assert!(!s.auth.lock().unwrap().ips.contains_key(&peer.ip));
    }
}
