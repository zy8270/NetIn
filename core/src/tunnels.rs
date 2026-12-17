use super::*;
use std::{io, process::Stdio};
use tokio::process::{Child, Command};

struct Running {
    child: Child,
    secrets: Vec<PathBuf>,
}
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
        for path in &self.secrets {
            let _ = std::fs::remove_file(path);
        }
    }
}
fn start(s: &Server, kind: &str, t: &Tunnel) -> io::Result<Running> {
    let executable = match kind {
        "frp" => "libfrpc.so",
        "ngrok" => "libngrok.so",
        _ => "libcloudflared.so",
    };
    let dir = &s.store.dir;
    let mut cmd = Command::new(s.bin.join(executable));
    cmd.kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env("HOME", dir)
        .env("TMPDIR", dir)
        .current_dir(dir);
    #[cfg(target_os = "android")]
    unsafe {
        cmd.pre_exec(|| {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut paths = vec![];
    let token = dir.join(format!("{kind}.secret"));
    match kind {
        "frp" => {
            let ca = dir.join("frps.pem");
            // frpc accepts JSON. No user-provided command line or shell fragments.
            let proxy = if t.tcp {
                json!({"name":format!("netin-tcp-{}",t.remote_port),
                    "type":"tcp","localIP":"127.0.0.1","localPort":crate::direct::FRP,
                    "remotePort":t.remote_port,"transport":{"proxyProtocolVersion":"v1"}})
            } else {
                json!({"name":format!("netin-{}",t.domain),"type":"http","localIP":"127.0.0.1","localPort":17788,"customDomains":[t.domain]})
            };
            let mut tls = json!({"enable":true});
            if !t.ca.is_empty() {
                tls["trustedCaFile"] = json!(ca);
                tls["serverName"] = json!(t.server);
                write_atomic(&ca, t.ca.as_bytes())?;
                paths.push(ca);
            }
            let config = json!({"serverAddr":t.server,"serverPort":t.port,"auth":{"method":"token","token":t.token},
                "transport":{"tls":tls}, "proxies":[proxy]});
            let file = dir.join("frpc.json");
            write_atomic(&file, &serde_json::to_vec(&config)?)?;
            cmd.arg("-c").arg(&file);
            paths.push(file);
        }
        "ngrok" => {
            write_atomic(&token, t.token.as_bytes())?;
            cmd.arg(&token).arg(&t.domain);
            paths.push(token);
        }
        _ => {
            write_atomic(&token, t.token.as_bytes())?;
            cmd.args(["tunnel", "--no-autoupdate", "run", "--token-file"])
                .arg(&token);
            paths.push(token);
        }
    }
    match cmd.spawn() {
        Ok(child) => Ok(Running {
            child,
            secrets: paths,
        }),
        Err(e) => {
            for p in paths {
                let _ = std::fs::remove_file(p);
            }
            Err(e)
        }
    }
}
pub async fn supervise(s: App) -> io::Result<()> {
    // Remove only the private adapter files from a possible unclean shutdown.
    for file in ["frpc.json", "frps.pem", "ngrok.secret", "cloudflare.secret"] {
        let _ = std::fs::remove_file(s.store.dir.join(file));
    }
    let mut jobs = tokio::task::JoinSet::new();
    for index in 0..3 {
        jobs.spawn(manage(s.clone(), index));
    }
    jobs.join_next().await;
    Err(io::Error::other("provider supervisor stopped"))
}

async fn manage(s: App, index: usize) {
    let mut updates = s.revision.subscribe();
    loop {
        let cfg = s.config.lock().unwrap().options.tunnels.clone();
        let (kind, t) = cfg.all()[index];
        let status = |label: &str| s.tunnels.lock().unwrap()[index] = label.into();
        let changed = || s.config.lock().unwrap().options.tunnels.all()[index].1 != t;
        if !t.enabled {
            status("已停用");
            let _ = updates.changed().await;
            continue;
        }
        match start(&s, kind, t) {
            Ok(mut proc) => {
                status("进程运行中");
                loop {
                    tokio::select! {
                        _ = updates.changed() => {
                            if changed() {
                                let _=proc.child.kill().await;
                                break;
                            }
                        },
                        _ = proc.child.wait() => {
                            status("进程已退出，等待重试");
                            break;
                        }
                    }
                }
            }
            Err(_) => status("无法启动客户端，等待重试"),
        }
        if !changed() {
            tokio::select! {
                _ = updates.changed() => {},
                _ = tokio::time::sleep(Duration::from_secs(30)) => {}
            }
        }
    }
}
