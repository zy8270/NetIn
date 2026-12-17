//! Interop test against the upstream sing-vmess client. The fixture never binds or dials a LAN address.
//! A synthetic private IP is decoded, checked, then mapped to a local echo server.
use super::*;

use tokio::process::Command;

#[tokio::test]
#[ignore = "requires Go and the test client dependencies"]
async fn sing_vmess_tcp_and_udp() {
    let id = uuid::Uuid::new_v4();
    let echo = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let loopback = match echo.local_addr().unwrap() {
        std::net::SocketAddr::V4(a) => a,
        _ => unreachable!(),
    };
    let udp_echo = UdpSocket::bind(loopback).await.unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = echo.accept().await.unwrap();
        let (mut read, mut write) = stream.split();
        let _ = tokio::io::copy(&mut read, &mut write).await;
    });
    tokio::spawn(async move {
        let mut b = [0; 100];
        let (n, peer) = udp_echo.recv_from(&mut b).await.unwrap();
        udp_echo.send_to(&b[..n], peer).await.unwrap();
    });
    let gate = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = gate.local_addr().unwrap().port();
    let app = Router::new().route(
        "/api/vpn/ws",
        get(move |ws: WebSocketUpgrade, h: HeaderMap| async move {
            assert_eq!(header_str(&h, "cookie"), Some("test=session"));
            ws.on_upgrade(move |mut ws| async move {
                let (udp, destination, rest) = handshake(&mut ws, id.as_bytes()).await.unwrap();
                assert_eq!(destination.to_string(), "192.168.77.9:4444");
                let link = Link::open(loopback, udp).await.unwrap();
                bridge(&mut ws, link, rest, || true).await;
            })
        }),
    );
    tokio::spawn(async move { axum::serve(gate, app).await.unwrap() });
    let result = Command::new("go")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/peer"))
        .args([
            "run",
            "-mod=readonly",
            ".",
            &port.to_string(),
            &id.to_string(),
        ])
        .kill_on_drop(true)
        .status()
        .await
        .unwrap();
    assert!(result.success());
}
