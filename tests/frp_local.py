"""Run with two upstream binary paths. No public listener or real credentials."""

import httpx
import hashlib
import ssl
import pathlib
import secrets
import shutil
import subprocess
import sys
import tempfile
import time


def test(directory):
    d = pathlib.Path(directory)
    (d / "providers").mkdir()
    shutil.copy2(sys.argv[1], d / "providers" / "libfrpc.so")
    shutil.copy2("target/debug/netin", d / "netin")
    key = secrets.token_hex(18)
    subprocess.run(
        [
            "openssl",
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "1",
            "-keyout",
            "key.pem",
            "-out",
            "cert.pem",
            "-subj",
            "/CN=localhost",
            "-addext",
            "subjectAltName=IP:127.0.0.1",
        ],
        cwd=d,
        check=True,
        stderr=subprocess.DEVNULL,
    )
    conf = d / "frps.toml"
    conf.write_text(f"""bindAddr = "127.0.0.1"
proxyBindAddr = "127.0.0.1"
bindPort = 18841
vhostHTTPPort = 18842
auth.token = "{key}"
transport.tls.force = true
transport.tls.certFile = "cert.pem"
transport.tls.keyFile = "key.pem"
""")
    frps = subprocess.Popen(
        [str(pathlib.Path(sys.argv[2]).resolve()), "-c", str(conf)],
        cwd=d,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    host = subprocess.Popen(
        [d / "netin"],
        cwd=d,
        env={"NETIN_HOME": str(d / "state")},
        stdout=subprocess.PIPE,
        text=True,
    )
    try:
        boot = host.stdout.readline().strip().split("#setup=")[1]
        time.sleep(0.3)
        creds = dict(user="local", password=secrets.token_hex(16))
        local = "http://127.0.0.1:17787/api/"
        front = "http://127.0.0.1:18842/api/"
        with httpx.Client(trust_env=False, headers={"X-NetIn": "1"}, timeout=4) as c:
            assert (
                c.post(local + "login", json={**creds, "setup": boot}).status_code
                == 200
            )
            cfg = c.get(local + "status").json()["options"]
            cfg["tunnels"]["frp"] = dict(
                domain="netin.test",
                enabled=True,
                server="127.0.0.1",
                port=18841,
                token=key,
                ca=(d / "cert.pem").read_text(),
            )
            cfg["policy"].update(captcha_after=1, block_after=2)
            r = c.post(local + "settings", json=cfg)
            assert r.status_code == 200, r.text
            a = {
                "Host": "netin.test",
                "X-NetIn-Proto": "https",
                "X-NetIn-Client-IP": "192.0.2.1",
            }
            b = {**a, "X-NetIn-Client-IP": "192.0.2.2"}
            for _ in range(40):
                time.sleep(0.25)
                r = c.get(front + "challenge", headers=a)
                if r.status_code == 200:
                    break
            assert r.status_code == 200, (
                r.status_code,
                c.get(local + "status").json()["agents"],
            )
            assert (
                c.get(front + "challenge", headers={"Host": "netin.test"}).status_code
                == 403
            )
            assert (
                c.post(
                    front + "login",
                    headers=a,
                    json={"user": "local", "password": "wrong"},
                ).status_code
                == 401
            )
            assert c.get(front + "challenge", headers=a).json()["captcha"]
            assert not c.get(front + "challenge", headers=b).json()["captcha"]
            r = c.post(front + "login", headers=b, json=creds)
            assert r.status_code == 200 and "__Host-netin=" in r.headers["set-cookie"]
            # Synthetic front end uses HTTP. Replay the cookie manually for this loopback test.
            h = {**b, "Cookie": r.headers["set-cookie"].split(";")[0]}
            assert c.get(front + "status", headers=h).status_code == 200
            print(
                "PASS frpc/frps TLS, proxy header guard, two clients, challenge isolation, remote login"
            )
            cfg["tunnels"]["frp"]["enabled"] = False
            assert c.post(local + "settings", json=cfg).status_code == 200
            time.sleep(0.5)
            assert c.get(front + "status", headers=h).status_code != 200
            print("PASS disabling the route stops access")
            target = cfg["tunnels"]["frp"]
            target.update(enabled=True, tcp=True, remote_port=18841, domain="")
            assert c.post(local + "settings", json=cfg).status_code == 400
            target.update(remote_port=18843)
            assert c.post(local + "settings", json=cfg).status_code == 200
            tcp = "https://127.0.0.1:18843"
            # Trust only the new panel certificate fetched from the local test fixture.
            for attempt in range(50):
                time.sleep(0.2)
                try:
                    pem = ssl.get_server_certificate(("127.0.0.1", 18843), timeout=3)
                    break
                except OSError:
                    pass
            else:
                raise AssertionError(c.get(local + "status").json()["agents"])
            leaf = ssl.PEM_cert_to_DER_cert(pem)
            status = c.get(local + "status").json()
            assert len(status["endpoints"]) == 1
            ep = status["endpoints"][0]
            assert ep["url"] == tcp, ep
            assert (
                ep["fingerprint"].replace(":", "").lower()
                == hashlib.sha256(leaf).hexdigest()
            )
            context = ssl.create_default_context(cadata=pem)
            with httpx.Client(
                base_url=tcp, verify=context, trust_env=False, headers={"X-NetIn": "1"}
            ) as remote:
                assert remote.get("/").status_code == 200
                assert remote.get("/api/status").status_code == 401
                assert (
                    remote.get(
                        "/api/challenge", headers={"Host": "mismatch.invalid"}
                    ).status_code
                    == 403
                )
                assert (
                    remote.get(
                        "/api/challenge", headers={"Origin": "https://mismatch.invalid"}
                    ).status_code
                    == 403
                )
                assert (
                    remote.post(
                        "/api/login", json=creds, headers={"Origin": tcp}
                    ).status_code
                    == 200
                )
                assert not remote.get("/api/status").json()["local"]
                assert (
                    remote.post("/api/settings", json={**cfg, "lan": True}).status_code
                    == 400
                )
            print(
                "PASS real frp TCP, PROXY v1, no domain, HTTPS fingerprint, signed-in status, Host/Origin and local-only control"
            )
            target.update(enabled=False)
            assert c.post(local + "settings", json=cfg).status_code == 200
    finally:
        host.terminate()
        frps.terminate()
        host.wait(5)
        frps.wait(5)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        test(directory)
