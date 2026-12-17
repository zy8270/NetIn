"""Exercise the JNI runtime, restart, port collision and browser bridge without Android."""

import asyncio
import httpx
import json
import secrets
import socket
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
