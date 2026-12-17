use crate::*;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::Aead};
use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};
use std::{fs, io, net::Ipv4Addr, path::Path};

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub captcha_after: u32,
    pub block_after: u32,
    pub block_minutes: u32,
    pub lifetime_minutes: u32,
    pub idle_minutes: u32,
    pub captcha_seconds: u32,
    pub failure_window_minutes: u32,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            captcha_after: 3,
            block_after: 10,
            block_minutes: 180,
            lifetime_minutes: 30,
            idle_minutes: 30,
            captcha_seconds: 120,
            failure_window_minutes: 30,
        }
    }
}
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tunnel {
    pub enabled: bool,
    pub domain: String,
    pub token: String,
    pub server: String,
    pub port: u16,
    pub ca: String,
    // Older profiles use HTTP virtual hosts on frps.
    pub tcp: bool,
    pub remote_port: u16,
}
impl Tunnel {
    pub fn authority(&self) -> String {
        if self.tcp {
            let host = if self.domain.is_empty() {
                &self.server
            } else {
                &self.domain
            };
            if self.remote_port == 443 {
                host.clone()
            } else {
                format!("{host}:{}", self.remote_port)
            }
        } else {
            self.domain.clone()
        }
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tunnels {
    pub frp: Tunnel,
    pub ngrok: Tunnel,
    pub cloudflare: Tunnel,
}
impl Tunnels {
    pub fn all(&self) -> [(&'static str, &Tunnel); 3] {
        [
            ("frp", &self.frp),
            ("ngrok", &self.ngrok),
            ("cloudflare", &self.cloudflare),
        ]
    }
    pub fn merge_secrets(&mut self, old: &Self) {
        for (new, (_, prev)) in [&mut self.frp, &mut self.ngrok, &mut self.cloudflare]
            .into_iter()
            .zip(old.all())
        {
            if new.token.is_empty()
                && new.domain == prev.domain
                && new.server == prev.server
                && new.port == prev.port
                && new.ca == prev.ca
            {
                new.token = prev.token.clone()
            }
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Favorite {
    pub name: String,
    pub host: Ipv4Addr,
    pub port: u16,
    pub user: String,
    pub fingerprint: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub policy: Policy,
    pub tunnels: Tunnels,
    pub favorites: Vec<Favorite>,
    pub networks: Vec<Ipv4Net>,
    pub vpn: bool,
    pub browser: bool,
    pub lan: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Config {
    pub user: String,
    pub password_hash: String,
    pub options: Options,
}
fn domain(s: &str) -> bool {
    s.len() <= 253
        && s.contains('.')
        && s.split('.').all(|v| {
            !v.is_empty()
                && v.len() <= 63
                && !v.starts_with('-')
                && !v.ends_with('-')
                && v.bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
}
impl Options {
    pub fn check(&self) -> Result<(), Error> {
        let p = &self.policy;
        if p.captcha_after == 0
            || p.block_after <= p.captcha_after
            || p.block_after > 100
            || ![
                p.idle_minutes,
                p.lifetime_minutes,
                p.block_minutes,
                p.failure_window_minutes,
            ]
            .iter()
            .all(|v| (1..=43200).contains(v))
            || !(15..=900).contains(&p.captcha_seconds)
        {
            return Err(bad("请检查次数和时间，封禁阈值必须高于验证码阈值"));
        }
        if self.networks.len() > 16
            || self.networks.iter().any(|n| {
                !n.network().is_private() || !n.broadcast().is_private() || n.addr() != n.network()
            })
            || self.vpn && self.networks.is_empty()
        {
            return Err(bad(
                "只允许规范的 RFC 1918 私有网段，启用 VPN 前请先添加网段",
            ));
        }
        if self.favorites.len() > 100
            || self.favorites.iter().any(|f| {
                f.name.len() > 128 || f.user.len() > 128 || f.port == 0 || f.fingerprint.len() > 128
            })
        {
            return Err(bad("常用连接无效"));
        }
        let mut seen = std::collections::HashSet::new();
        for (kind, t) in self.tunnels.all() {
            if !t.enabled {
                continue;
            }
            if (t.tcp && kind != "frp")
                || !(domain(&t.domain) || kind == "frp" && t.tcp && t.domain.is_empty())
                || !seen.insert(t.authority())
                || t.token.is_empty()
                || t.token.len() > 8192
                || t.token.chars().any(char::is_control)
            {
                return Err(bad(
                    "请填写不同的公网域名与有效令牌，目的地址变化时需要重填令牌",
                ));
            }
            if kind == "frp" && t.tcp && (t.remote_port == 0 || t.remote_port == t.port) {
                return Err(bad("远端访问端口必须在 1–65535 之间，且与控制端口不同"));
            }
            if kind == "frp"
                && ((!domain(&t.server) && t.server.parse::<Ipv4Addr>().is_err())
                    || t.port == 0
                    || ((!t.tcp || !t.ca.is_empty())
                        && !t.ca.contains("-----BEGIN CERTIFICATE-----"))
                    || t.ca.contains("PRIVATE KEY")
                    || t.ca.contains("{{")
                    || t.token.contains("{{"))
            {
                return Err(bad(
                    "请检查 frps 地址、控制端口和 PEM CA 公钥证书（域名模式必填）",
                ));
            }
        }
        Ok(())
    }
    pub fn allowed(&self, ip: Ipv4Addr) -> bool {
        ip.is_private() && self.networks.iter().any(|n| n.contains(&ip))
    }
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut buf = [0; N];
    getrandom::fill(&mut buf).expect("OS random");
    buf
}
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("pending");
    let mut opts = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.create(true).truncate(true).write(true).open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    fs::rename(tmp, path)
}
pub struct Store {
    pub dir: PathBuf,
    pub key: [u8; 32],
}
impl Store {
    pub fn save(&self, c: &Config) -> io::Result<()> {
        self.encrypt(&self.dir.join("netin.bin"), &serde_json::to_vec(c)?)
    }
    pub fn encrypt(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        let nonce = random::<12>();
        let cipher = Aes256Gcm::new((&self.key).into());
        let data = cipher
            .encrypt(Nonce::from_slice(&nonce), data)
            .map_err(|_| io::Error::other("encrypt"))?;
        write_atomic(path, &[&nonce[..], &data].concat())
    }
    pub fn read(&self) -> io::Result<Config> {
        let f = self.dir.join("netin.bin");
        if !f.try_exists()? {
            return Ok(Config::default());
        }
        let data = self.decrypt(&f)?;
        let cfg: Config = serde_json::from_slice(&data)?;
        cfg.options
            .check()
            .map_err(|_| io::Error::other("invalid configuration"))?;
        Ok(cfg)
    }
    pub fn decrypt(&self, f: &Path) -> io::Result<Vec<u8>> {
        let bytes = fs::read(f)?;
        if bytes.len() < 28 {
            return Err(io::Error::other("truncated configuration"));
        }
        let cipher = Aes256Gcm::new((&self.key).into());
        let data = cipher
            .decrypt(Nonce::from_slice(&bytes[..12]), &bytes[12..])
            .map_err(|_| io::Error::other("invalid key or damaged configuration"))?;
        Ok(data)
    }
}
