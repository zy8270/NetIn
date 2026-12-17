"""Exercise the JNI runtime, restart, port collision and browser bridge without Android."""

import asyncio
import httpx
import json
import secrets
import socket
from pathlib import Path
import subprocess
import tempfile
import websockets

host = "http://127.0.0.1:17787"
ws = host.replace("http:", "ws:")


async def mirror(secret, cookie):
    async with websockets.connect(
        ws + "/device", additional_headers={"X-Device": secret}, proxy=None
    ) as device:
        await asyncio.sleep(0.05)
        async with websockets.connect(
            ws + "/api/browser",
            origin=host,
            additional_headers={"Cookie": cookie},
            proxy=None,
        ) as viewer:
            await viewer.send(
                json.dumps({"op": "open", "url": "http://127.0.0.1:17787"})
            )
            assert "IPv4" in await viewer.recv()
            await viewer.send(json.dumps({"op": "open", "url": "http://192.168.42.8/"}))
            assert json.loads(await device.recv())["url"] == "http://192.168.42.8/"
            await device.send(b"\xff\xd8test")
            assert await viewer.recv() == b"\xff\xd8test"
            await viewer.send('{"op":"tap","x":0.25,"y":0.6}')
            assert json.loads(await device.recv())["x"] == 0.25
        assert json.loads(await device.recv())["op"] == "reset"


async def delayed(secret, cookie):
    # The client connects first. The host starts its dedicated WebView on demand.
    async with websockets.connect(
        ws + "/api/browser",
        origin=host,
        additional_headers={"Cookie": cookie},
        proxy=None,
    ) as viewer:
        await viewer.send(json.dumps({"op": "open", "url": "http://192.168.42.7/"}))
        await asyncio.sleep(0.25)
        async with websockets.connect(
            ws + "/device", additional_headers={"X-Device": secret}, proxy=None
        ) as device:
            assert json.loads(await device.recv())["url"] == "http://192.168.42.7/"
            async with websockets.connect(
                ws + "/api/browser",
                origin=host,
                additional_headers={"Cookie": cookie},
                proxy=None,
            ) as second:
                assert "已有控制端" in await second.recv()
            await device.send(b"\xff\xd8delayed")
            assert await viewer.recv() == b"\xff\xd8delayed"
            await device.send("检查地址")
            assert await viewer.recv() == "检查地址"
            await viewer.close()
            assert json.loads(await device.recv())["op"] == "reset"
    await asyncio.sleep(0.15)


def test():
    with tempfile.TemporaryDirectory() as d:
        src = "tests/jni/io/netin/host/Native.java"
        subprocess.run(["javac", "-d", d, src], check=True)
        proc = subprocess.Popen(
            ["java", "-cp", d, "io.netin.host.Native", d],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
        )

        def command(text):
            print(text, file=proc.stdin, flush=True)
            return proc.stdout.readline().strip()

        try:
            setup = secrets.token_urlsafe(32)
            secret = secrets.token_urlsafe(32)
            with socket.socket() as occupied:
                occupied.bind(("127.0.0.1", 17790))
                occupied.listen(1)
                assert command(setup + "\n" + secret + "\nstart") == "false"
            assert command("start") == "true"
            with httpx.Client(
                base_url=host, headers={"X-NetIn": "1"}, trust_env=False
            ) as c:
                assert c.get("/healthz").text == "netin-ok"
                creds = dict(
                    user="jni", password=secrets.token_urlsafe(32), setup=setup
                )
                assert c.post("/api/login", json=creds).status_code == 200
                cfg = c.get("/api/status").json()["options"]
                cfg.update(browser=True, networks=["192.168.42.0/24"])
                assert c.post("/api/settings", json=cfg).status_code == 200
                assert c.get("/api/files?tree=true").json()["items"] == []
                grant = Path(d) / "primary/.grant"
                assert c.get("/api/files?storage=true").status_code == 400
                grant.touch()
                assert (
                    c.post(
                        "/api/files", json=dict(storage=True, op="mkdir", path="DCIM")
                    ).status_code
                    == 200
                )
                assert (
                    c.post(
                        "/api/upload?storage=true&path=DCIM/vid.mp4",
                        content=b"ABCDEFGHIJ",
                    ).status_code
                    == 200
                )
                assert (
                    c.get("/api/files?storage=true&path=DCIM").json()["items"][0][
                        "name"
                    ]
                    == "vid.mp4"
                )
                assert (
                    c.get(
                        "/api/download?storage=true&path=DCIM/vid.mp4",
                        headers={"Range": "bytes=4-6"},
                    ).content
                    == b"EFG"
                )
                assert (
                    c.get("/api/files?storage=true&path=Android/data").status_code
                    == 403
                )
                assert c.get("/api/files?storage=true&path=../state").status_code == 400
                grant.unlink()
                assert (
                    c.get("/api/download?storage=true&path=DCIM/vid.mp4").status_code
                    == 400
                )
                print(
                    "PASS storage grant, list, create, video Range, protected paths and revoke"
                )
                asyncio.run(
                    asyncio.wait_for(
                        delayed(secret, "netin_local=" + c.cookies["netin_local"]), 8
                    )
                )
                print(
                    "PASS viewer before device, busy session, device errors and shutdown"
                )
                asyncio.run(
                    asyncio.wait_for(
                        mirror(secret, "netin_local=" + c.cookies["netin_local"]), 6
                    )
                )
                print("PASS JNI bridge and synthetic remote view session")
                assert command("restart") == "true"
                assert c.get("/healthz").text == "netin-ok"
                assert c.get("/api/status").status_code == 401
                assert c.post("/api/login", json=creds).status_code == 200
                assert c.get("/api/status").json()["options"]["browser"]
                assert command("stop") == "stopped"
                print(
                    "PASS occupied port refusal, health, restart, persistence and token invalidation"
                )
        finally:
            proc.stdin.close()
            proc.wait(10)


if __name__ == "__main__":
    test()
