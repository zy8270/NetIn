"""Black-box tests using a temporary host, an in-memory SSH server and loopback only."""

import asyncio
import json
import os
import pathlib
import secrets
import subprocess
import tempfile
import time
import uuid

import asyncssh
import httpx
import websockets

BASE = "http://127.0.0.1:17787"
WS = BASE.replace("http:", "ws:")
HEADERS = {"X-NetIn": "1"}


client_key = asyncssh.generate_private_key("ssh-ed25519")


class SSH(asyncssh.SSHServer):
    def public_key_auth_supported(self):
        return True

    def validate_public_key(self, user, key):
        return user == "local" and key == client_key.convert_to_public()

    def begin_auth(self, user):
        return True

    def password_auth_supported(self):
        return True

    def validate_password(self, user, password):
        return user == "local" and password == "test-only"


async def shell(proc):
    proc.stdout.write("PTY-READY\n")
    while True:
        try:
            line = await proc.stdin.readline()
            break
        except asyncssh.TerminalSizeChanged:
            continue
    proc.stdout.write("REPLY-" + line)
    proc.exit(0)


async def exercise_ssh(cookie):
    hostkey = asyncssh.generate_private_key("ssh-ed25519")
    opts = dict(
        host="127.0.0.1", user="local", port=8022, cols=90, rows=25, fingerprint=""
    )
    async with await asyncssh.create_server(
        SSH, "127.0.0.1", 8022, server_host_keys=[hostkey], process_factory=shell
    ):

        def connect():
            return websockets.connect(
                WS + "/api/ssh",
                origin=BASE,
                proxy=None,
                additional_headers={"Cookie": cookie},
            )

        async with connect() as conn:
            await conn.send(json.dumps(opts))
            fingerprint = json.loads(await conn.recv())["fingerprint"]
            assert fingerprint == hostkey.get_fingerprint("sha256")
        async with connect() as conn:
            opts["fingerprint"] = "SHA256:mismatch"
            await conn.send(json.dumps(opts))
            assert "指纹" in json.loads(await conn.recv())["error"]
        async with connect() as conn:
            opts["fingerprint"] = fingerprint
            await conn.send(json.dumps(opts))
            assert json.loads(await conn.recv())["password"]
            await conn.send("test-only")
            assert json.loads(await conn.recv())["ready"]
            assert b"PTY-READY" in await conn.recv()
            await conn.send("[100,36]")
            await conn.send(b"netin\r")
            data = b""
            try:
                async for packet in conn:
                    data += packet
                    if b"REPLY-netin" in data:
                        break
            except websockets.ConnectionClosed:
                pass
            assert b"REPLY-netin" in data, data

        opts["key_auth"] = True
        for phrase, entered in [(None, ""), ("phrase", "bad"), ("phrase", "phrase")]:
            async with connect() as conn:
                await conn.send(json.dumps(opts))
                assert json.loads(await conn.recv()) == {"key": True}
                pem = client_key.export_private_key(
                    "openssh", passphrase=phrase, rounds=4
                ).decode()
                await conn.send(json.dumps({"private_key": pem, "passphrase": entered}))
                result = json.loads(await conn.recv())
                if entered == "bad":
                    assert "私钥" in result["error"]
                else:
                    assert result["ready"], result
                    assert b"PTY-READY" in await conn.recv()
        print("PASS real SSH Ed25519 keys, encrypted key, wrong passphrase denied")


async def exercise_vpn(cookie, profile):
    async with websockets.connect(
        WS + "/api/vpn/ws", proxy=None, additional_headers={"Cookie": cookie}
    ) as w:
        # Deliberately denied target: no outbound socket should be opened.
        request = (
            b"\x00"
            + uuid.UUID(profile["uuid"]).bytes
            + b"\x00\x01\x00\x50\x01\x7f\x00\x00\x01"
        )
        await w.send(request[:12])
        await w.send(request[12:])
        try:
            await asyncio.wait_for(w.recv(), 3)
            raise AssertionError("local target accepted")
        except websockets.ConnectionClosed:
            pass


def main():
    with tempfile.TemporaryDirectory() as home:
        host = subprocess.Popen(
            ["target/debug/netin"],
            env={**os.environ, "NETIN_HOME": home},
            stdout=subprocess.PIPE,
            text=True,
        )
        try:
            initial = host.stdout.readline().strip()
            with httpx.Client(base_url=BASE, trust_env=False, timeout=15) as c:
                for _ in range(50):
                    try:
                        if c.get("/healthz").text == "netin-ok":
                            break
                    except httpx.ConnectError:
                        pass
                    time.sleep(0.05)

                def post(path, data):
                    return c.post("/api/" + path, headers=HEADERS, json=data)

                assert c.get("/api/status").status_code == 401
                assert c.get("/api/download?path=x").status_code == 401
                assert (
                    c.get(
                        "/api/challenge", headers={"Host": "wrong.example"}
                    ).status_code
                    == 403
                )
                alias = "http://127.0.0.1:17790/"
                assert c.get(alias).headers["location"] == BASE + "/"
                assert (
                    c.get(alias, headers={"cf-connecting-ip": "192.0.2.1"}).status_code
                    == 403
                )
                assert c.get(alias + "api/status").status_code == 403
                assert c.get(alias, headers={"Host": "example.org"}).status_code == 403
                print("PASS local 17790 redirect only, denied forwarded traffic")
                creds = {"user": "smoke", "password": secrets.token_hex(4)}
                assert post("login", creds).status_code == 403
                assert c.post("/api/login", json=creds).status_code == 403
                setup = initial.split("#setup=")[1]
                assert (
                    post(
                        "login", {**creds, "setup": setup, "password": "1234567"}
                    ).status_code
                    == 400
                )
                assert post("login", {**creds, "setup": setup}).status_code == 200
                print("PASS 7-character password rejected and 8 accepted")
                assert (
                    c.get(
                        "/api/status", headers={"Origin": "https://wrong.example"}
                    ).status_code
                    == 403
                )
                print("PASS bootstrap, session, host and origin checks")
                opt = c.get("/api/status").json()["options"]
                assert (
                    post("settings", {**opt, "networks": ["0.0.0.0/0"]}).status_code
                    == 400
                )
                assert (
                    post(
                        "settings", {**opt, "networks": ["192.168.0.2/24"]}
                    ).status_code
                    == 400
                )
                opt.update(networks=["192.168.111.0/24"], vpn=True)
                opt["tunnels"]["ngrok"]["domain"] = "test.invalid"
                opt["tunnels"]["ngrok"]["token"] = secrets.token_urlsafe(16)
                assert post("settings", opt).status_code == 200
                status = c.get("/api/status").json()
                assert (
                    status["saved"]["ngrok"]
                    and not status["options"]["tunnels"]["ngrok"]["token"]
                )
                assert (
                    opt["tunnels"]["ngrok"]["token"].encode()
                    not in (pathlib.Path(home) / "private/netin.bin").read_bytes()
                )
                print("PASS network validation, encrypted config, secret redaction")
                assert post("files", dict(op="mkdir", path="media")).status_code == 200
                url = "/api/upload?path=media/clip.mp4"
                assert (
                    c.post(url, content=b"0123456789", headers=HEADERS).status_code
                    == 200
                )
                assert c.post(url, content=b"bad", headers=HEADERS).status_code == 400
                url = url.replace("upload", "download")
                r = c.get(url, headers={"Range": "bytes=3-6"})
                assert (
                    r.status_code == 206
                    and r.content == b"3456"
                    and r.headers["content-range"] == "bytes 3-6/10"
                )
                assert c.get(url, headers={"Range": "bytes=20-"}).status_code == 416
                assert (
                    c.get("/api/download?path=%2e%2e%2fprivate%2fdev-key").status_code
                    == 400
                )
                (pathlib.Path(home) / "shared/link").symlink_to(
                    pathlib.Path(home) / "private/dev-key"
                )
                assert c.get("/api/download?path=link").status_code == 400
                assert (
                    post(
                        "files",
                        dict(op="rename", path="media/clip.mp4", to="media/v.mp4"),
                    ).status_code
                    == 200
                )
                assert post("files", dict(op="delete", path="media")).status_code != 200
                assert (
                    post("files", dict(op="delete", path="media/v.mp4")).status_code
                    == 200
                )
                print("PASS CRUD, byte ranges, traversal and symlink isolation")
                cookie = "netin_local=" + c.cookies["netin_local"]
                asyncio.run(asyncio.wait_for(exercise_ssh(cookie), 60))
                print(
                    "PASS real SSH host key verification, mismatch rejection, password, PTY and resize"
                )
                profile = post("vpn", {}).json()
                asyncio.run(exercise_vpn(cookie, profile))
                print("PASS VPN profile, fragmented WS header and loopback denial")
                assert (
                    post(
                        "account",
                        dict(
                            user="changed",
                            current=creds["password"],
                            password=secrets.token_hex(4),
                        ),
                    ).status_code
                    == 200
                )
                assert c.get("/api/status").status_code == 401
                for i in range(3):
                    assert post("login", creds).status_code == 401
                assert c.get("/api/challenge").json()["captcha"].startswith("iVBOR")
                assert post("login", creds).status_code == 400
                print(
                    "PASS password revocation and CAPTCHA after three failed passwords"
                )
        finally:
            host.terminate()
            host.wait(8)


if __name__ == "__main__":
    main()
