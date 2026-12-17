//! Restricted VLESS v0 adapter. Only IPv4 TCP and length-prefixed UDP.
//! The WebSocket upgrade additionally requires a live panel session cookie.
use super::*;
use axum::body::Bytes;
use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpStream, UdpSocket},
    time::timeout,
};
pub async fn profile(State(s): State<App>, Extension(who): Extension<Session>) -> Api {
    let cfg = s.config.lock().unwrap();
    if !cfg.options.vpn {
        return Err(bad("请先在主机设置中启用 Windows VPN 并指定网段"));
    }
    Ok(Json(
        json!({"uuid":who.uuid.to_string(),"routes":cfg.options.networks,
 "expires":who.born()+u64::from(cfg.options.policy.lifetime_minutes)*60}),
    ))
}
pub async fn upgrade(
    ws: WebSocketUpgrade,
    State(s): State<App>,
    Extension(who): Extension<Session>,
) -> Result<Response, Error> {
    if !s.config.lock().unwrap().options.vpn {
        return Err(forbidden());
    }
    Ok(ws
        .max_message_size(512 * 1024)
        .on_upgrade(move |ws| run(ws, s, who)))
}

async fn run(mut ws: WebSocket, s: App, who: Session) {
    let Ok(_permit) = s.streams.try_acquire() else {
        return;
    };
    let hello = handshake(&mut ws, who.uuid.as_bytes());
    let Ok(Some((udp, addr, rest))) = timeout(Duration::from_secs(8), hello).await else {
        return;
    };
    let allowed = || {
        let cfg = s.config.lock().unwrap();
        cfg.options.vpn && cfg.options.allowed(*addr.ip())
    };
    if !allowed() || !s.live(&who, false) {
        return;
    }
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let relay = async {
        let Ok(Ok(socket)) = timeout(Duration::from_secs(8), Link::open(addr, udp)).await else {
            return;
        };
        bridge(&mut ws, socket, rest, || s.live(&who, true)).await;
    };
    tokio::pin!(relay);
    loop {
        tokio::select! {
            _ = &mut relay => break,
            _ = tick.tick() => if !s.live(&who, false) || !allowed() { break }
        }
    }
}

async fn bridge(ws: &mut WebSocket, mut socket: Link, rest: Vec<u8>, active: impl Fn() -> bool) {
    if ws
        .send(Message::Binary(Bytes::from_static(&[0, 0])))
        .await
        .is_err()
    {
        return;
    }
    if socket.write(&rest).await.is_err() {
        return;
    }
    let mut buf = vec![0u8; 65538];
    loop {
        tokio::select! {
            msg = ws.recv() => match msg {
                Some(Ok(Message::Binary(data))) => {
                    if !active() || socket.write(&data).await.is_err() { break }
                }
                Some(Ok(Message::Ping(_)|Message::Pong(_))) => {},
                _ => break
            },
            packet = socket.read(&mut buf) => {
                let Ok(n) = packet else { break };
                if n == 0 || !active() { break }
                if ws.send(Message::Binary(Bytes::copy_from_slice(&buf[..n]))).await.is_err() { break }
            }
        }
    }
}
fn parse(data: &[u8], uuid: &[u8; 16]) -> Option<(bool, SocketAddrV4)> {
    if data.len() < 26 || data[0] != 0 || data[1..17] != *uuid || data[17] != 0 || data[21] != 1 {
        return None;
    }
    let udp = match data[18] {
        1 => false,
        2 => true,
        _ => return None,
    };
    let port = u16::from_be_bytes([data[19], data[20]]);
    let ip = Ipv4Addr::new(data[22], data[23], data[24], data[25]);
    (port != 0 && ip.is_private()).then_some((udp, SocketAddrV4::new(ip, port)))
}
async fn handshake(ws: &mut WebSocket, uuid: &[u8; 16]) -> Option<(bool, SocketAddrV4, Vec<u8>)> {
    let mut data = vec![];
    while data.len() < 26 {
        let Message::Binary(chunk) = ws.recv().await?.ok()? else {
            return None;
        };
        data.extend_from_slice(&chunk);
    }
    let (udp, addr) = parse(&data, uuid)?;
    Some((udp, addr, data.split_off(26)))
}
enum Link {
    Tcp(TcpStream),
    Udp(UdpSocket, Vec<u8>),
}
impl Link {
    async fn open(addr: SocketAddrV4, udp: bool) -> io::Result<Self> {
        if udp {
            let sock = UdpSocket::bind("0.0.0.0:0").await?;
            sock.connect(addr).await?;
            Ok(Self::Udp(sock, vec![]))
        } else {
            Ok(Self::Tcp(TcpStream::connect(addr).await?))
        }
    }
    async fn write(&mut self, chunk: &[u8]) -> io::Result<()> {
        match self {
            Self::Tcp(s) => s.write_all(chunk).await,
            Self::Udp(s, buf) => {
                buf.extend_from_slice(chunk);
                let mut pos = 0;
                while buf.len() - pos >= 2 {
                    let n = u16::from_be_bytes([buf[pos], buf[pos + 1]]) as usize;
                    if buf.len() - pos < 2 + n {
                        break;
                    }
                    s.send(&buf[pos + 2..pos + 2 + n]).await?;
                    pos += 2 + n;
                }
                buf.drain(..pos);
                Ok(())
            }
        }
    }
    async fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(s) => s.read(buf).await,
            Self::Udp(s, _) => {
                let n = s.recv(&mut buf[2..]).await?;
                buf[..2].copy_from_slice(&(n as u16).to_be_bytes());
                Ok(n + 2)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricted_headers() {
        let id = [5; 16];
        let mut msg = vec![0];
        msg.extend(id);
        msg.extend([0, 1, 0, 80, 1, 192, 168, 0, 2]);
        assert_eq!(parse(&msg, &id).unwrap().1.to_string(), "192.168.0.2:80");
        assert!(parse(&msg, &[0; 16]).is_none());
        msg[18] = 2;
        assert!(parse(&msg, &id).unwrap().0);
        for b in [127, 0, 169, 8, 224] {
            msg[22] = b;
            assert!(parse(&msg, &id).is_none())
        }
    }
}

#[cfg(test)]
mod interop;
