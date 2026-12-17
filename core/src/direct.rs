//! Separate HTTPS listeners for LAN connections and frpc TCP forwarding.
//! Never trust an HTTP header for these peers. Only frpc speaks PROXY before TLS.
use super::*;
use hyper_util::{rt::TokioIo, service::TowerToHyperService};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io,
    net::{Ipv4Addr, SocketAddr},
};
use tokio::{io::AsyncReadExt, net::TcpStream, task::JoinSet, time::timeout};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer},
};

pub const LAN: u16 = 17791;
pub const FRP: u16 = 17792;

#[derive(Clone, Serialize)]
pub struct Endpoint {
    pub url: String,
    pub fingerprint: String,
    pub error: String,
}
#[derive(Clone)]
pub struct Source {
    authority: String,
    ip: IpAddr,
}
impl Source {
    pub fn peer(&self, h: &HeaderMap) -> Option<Peer> {
        let host = header_str(h, "host")?.to_ascii_lowercase();
        if host != self.authority
            || (h.contains_key("origin")
                && header_str(h, "origin") != Some(&format!("https://{host}")))
        {
            return None;
        }
        Some(Peer {
            host,
            ip: self.ip,
            local: false,
        })
    }
}
#[derive(Clone, PartialEq, Eq)]
struct Bind {
    socket: SocketAddr,
    host: String,
    authority: String,
}
#[derive(Serialize, Deserialize)]
struct Certificate {
    host: String,
    cert: Vec<u8>,
    key: Vec<u8>,
}
impl Drop for Certificate {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.key.zeroize()
    }
}
fn tls(s: &Server, b: &Bind) -> io::Result<(TlsAcceptor, String)> {
    let name = format!("tls-{}-{}.bin", b.socket.ip(), b.socket.port());
    let path = s.store.dir.join(name);
    let previous = if path.try_exists()? {
        Some(serde_json::from_slice::<Certificate>(
            &s.store.decrypt(&path)?,
        )?)
    } else {
        None
    };
    let saved = match previous {
        Some(c) if c.host == b.host => c,
        _ => {
            let pair = rcgen::generate_simple_self_signed(vec![b.host.clone()])
                .map_err(io::Error::other)?;
            let data = Certificate {
                host: b.host.clone(),
                cert: pair.cert.der().to_vec(),
                key: pair.signing_key.serialize_der(),
            };
            s.store.encrypt(&path, &serde_json::to_vec(&data)?)?;
            data
        }
    };
    let fingerprint = Sha256::digest(&saved.cert)
        .iter()
        .map(|v| format!("{v:02X}"))
        .collect::<Vec<_>>()
        .join(":");
    #[expect(
        deprecated,
        reason = "Use the established ring TLS provider on API 24 ARMv7. No post-quantum support."
    )]
    let config = ServerConfig::builder_with_provider(Arc::new(
        tokio_rustls::rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(io::Error::other)?
    .with_no_client_auth()
    .with_single_cert(
        vec![saved.cert.clone().into()],
        PrivatePkcs8KeyDer::from(saved.key.clone()).into(),
    )
    .map_err(io::Error::other)?;
    Ok((TlsAcceptor::from(Arc::new(config)), fingerprint))
}

fn proxy_ip(line: &str) -> Option<IpAddr> {
    let fields: Vec<_> = line.strip_suffix("\r\n")?.split(' ').collect();
    if fields.len() != 6 || fields[0] != "PROXY" {
        return None;
    }
    let ip: IpAddr = fields[2].parse().ok()?;
    let dest: IpAddr = fields[3].parse().ok()?;
    if ip.is_ipv4() != dest.is_ipv4() || fields[1] != if ip.is_ipv4() { "TCP4" } else { "TCP6" } {
        return None;
    }
    fields[4].parse::<u16>().ok()?;
    fields[5].parse::<u16>().ok()?;
    Some(ip.to_canonical())
}
async fn source(socket: &mut TcpStream, peer: SocketAddr, port: u16) -> Option<IpAddr> {
    if port == LAN {
        return match peer.ip() {
            IpAddr::V4(ip) if ip.is_private() => Some(ip.into()),
            _ => None,
        };
    }
    if port != FRP || !peer.ip().is_loopback() {
        return None;
    }
    let mut buf = [0; 108];
    for i in 0..buf.len() {
        buf[i] = socket.read_u8().await.ok()?;
        if buf[i] == b'\n' {
            return proxy_ip(std::str::from_utf8(&buf[..=i]).ok()?);
        }
    }
    None
}
async fn listen(s: App, bind: Bind, listener: TcpListener, acceptor: TlsAcceptor) {
    let port = bind.socket.port();
    let mut jobs = JoinSet::new();
    let router = routes(s, port);
    loop {
        tokio::select! {
            Some(_) = jobs.join_next()=>{},
            result=listener.accept()=>{
                let Ok((mut raw,remote))=result else {break};
                if jobs.len()>=96 {continue}
                let acceptor=acceptor.clone();
                let router=router.clone();
                let authority=bind.authority.clone();
                jobs.spawn(async move{
                    let Ok(Some((tls,ip)))=timeout(Duration::from_secs(10),async{
                        let ip=source(&mut raw,remote,port).await?;
                        Some((acceptor.accept(raw).await.ok()?,ip))
                    }).await else {return};
                    let service=router.layer(Extension(Source{ip,authority}));
                    let _=hyper::server::conn::http1::Builder::new()
                        .timer(hyper_util::rt::TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(15))
                        .serve_connection(TokioIo::new(tls),TowerToHyperService::new(service))
                        .with_upgrades().await;
                });
            }
        }
    }
}

async fn hosts(s: &Server) -> Vec<Bind> {
    let (lan, frp) = {
        let c = s.config.lock().unwrap();
        (c.options.lan, c.options.tunnels.frp.clone())
    };
    let mut binds = Vec::new();
    if frp.enabled && frp.tcp {
        binds.push(Bind {
            socket: (Ipv4Addr::LOCALHOST, FRP).into(),
            authority: frp.authority(),
            host: if frp.domain.is_empty() {
                frp.server
            } else {
                frp.domain
            },
        });
    }
    if lan
        && let Ok(response) = android::document(json!({"op":"addresses"})).await
        && let Some(addresses) = response["addresses"].as_array()
    {
        for ip in addresses
            .iter()
            .filter_map(|a| a.as_str()?.parse::<Ipv4Addr>().ok())
            .filter(Ipv4Addr::is_private)
            .take(8)
        {
            let b = Bind {
                socket: (ip, LAN).into(),
                host: ip.to_string(),
                authority: format!("{ip}:{LAN}"),
            };
            if !binds.contains(&b) {
                binds.push(b)
            }
        }
    }
    binds
}
pub async fn supervise(s: App) -> io::Result<()> {
    let mut changes = s.revision.subscribe();
    let mut listeners: Vec<(Bind, Endpoint, tokio::task::JoinHandle<()>)> = vec![];
    loop {
        let desired = hosts(&s).await;
        let mut keep = vec![];
        for (b, ep, task) in listeners.drain(..) {
            if desired.contains(&b) && !task.is_finished() {
                keep.push((b, ep, task))
            } else {
                task.abort();
                let _ = task.await;
            }
        }
        listeners = keep;
        let mut endpoints = vec![];
        for b in desired {
            if let Some((_, ep, _)) = listeners.iter().find(|(old, _, _)| *old == b) {
                endpoints.push(ep.clone());
                continue;
            }
            let mut ep = Endpoint {
                url: format!("https://{}", b.authority),
                fingerprint: String::new(),
                error: String::new(),
            };
            match (TcpListener::bind(b.socket).await, tls(&s, &b)) {
                (Ok(listener), Ok((acceptor, fp))) => {
                    ep.fingerprint = fp;
                    let task = tokio::spawn(listen(s.clone(), b.clone(), listener, acceptor));
                    listeners.push((b, ep.clone(), task));
                }
                (Err(_), _) => ep.error = "监听失败，请检查地址或端口占用".into(),
                _ => ep.error = "生成 HTTPS 证书失败".into(),
            }
            endpoints.push(ep);
        }
        *s.endpoints.lock().unwrap() = endpoints;
        tokio::select! {_ = changes.changed()=>{}, _=tokio::time::sleep(Duration::from_secs(5))=>{}}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forwarded_identity_requires_a_complete_header() {
        assert_eq!(
            proxy_ip("PROXY TCP4 192.0.2.30 127.0.0.1 50122 8090\r\n")
                .unwrap()
                .to_string(),
            "192.0.2.30"
        );
        for line in [
            "PROXY UNKNOWN\r\n",
            "PROXY TCP6 127.0.0.1 127.0.0.1 4 5\r\n",
            "GET / HTTP/1.1\r\n",
            "PROXY TCP4 127.0.0.1 127.0.0.1 4 5\n",
        ] {
            assert!(proxy_ip(line).is_none())
        }
    }
}
