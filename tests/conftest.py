import json, os, socket, subprocess, threading, time, urllib.error, urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent.parent
BIN = os.environ.get("CONSTRUCTION_BIN", str(ROOT / "target" / "release" / "construction"))
KEY = "a-test-key-of-enough-length"


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


class Fake:
    """Stands in for Authelia and for the notes app."""

    def __init__(self):
        self.auth_status, self.user = 200, "alex"
        self.notes = {1: "Tile ideas", 2: "Pipe route"}
        self.seen = []
        outer = self

        class Handler(BaseHTTPRequestHandler):
            def answer(self, status, body=b"", headers=()):
                self.send_response(status)
                for name, value in headers:
                    self.send_header(name, value)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                outer.seen.append((self.path, self.headers.get("X-Construction-Key")))
                if self.path.startswith("/api/authz"):
                    return self.answer(outer.auth_status, headers=[("Remote-User", outer.user)] if outer.auth_status == 200 else [])
                query = self.path.partition("?")[2]
                wanted = [int(x) for x in query[4:].split(",")] if query.startswith("ids=") else list(outer.notes)
                found = [{"id": i, "title": outer.notes[i]} for i in wanted if i in outer.notes]
                self.answer(200, json.dumps({"notes": found}).encode())

            def do_POST(self):
                title = json.loads(self.rfile.read(int(self.headers["Content-Length"])))["title"]
                number = max(outer.notes) + 1
                outer.notes[number] = title
                self.answer(201, json.dumps({"id": number, "title": title}).encode())

            def log_message(self, *args):
                pass

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.server.server_port}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()


class Site:
    def __init__(self, base):
        self.base = base

    def call(self, method, path, body=None, headers=None):
        send = {"Cookie": "authelia_session=x", **(headers or {})}
        data = None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(self.base + path, data=data, method=method, headers=send)
        try:
            with urllib.request.urlopen(request, timeout=10) as reply:
                status, raw, head = reply.status, reply.read(), reply.headers
        except urllib.error.HTTPError as error:
            status, raw, head = error.code, error.read(), error.headers
        if head.get("Content-Type", "").startswith("application/json"):
            return status, json.loads(raw)
        return status, raw.decode()

    def ok(self, method, path, body=None, headers=None):
        status, data = self.call(method, path, body, headers)
        assert status == 200, (status, data)
        return data


def start(tmp_path, **extra):
    port = free_port()
    env = {**os.environ, "CONSTRUCTION_DATA": str(tmp_path), "CONSTRUCTION_STATIC": str(ROOT / "static"), **extra}
    process = subprocess.Popen([BIN, "serve", "--host", "127.0.0.1", "--port", str(port)], env=env)
    for _ in range(100):
        try:
            urllib.request.urlopen(f"http://127.0.0.1:{port}/api/health", timeout=1)
            break
        except OSError:
            time.sleep(0.05)
    return process, Site(f"http://127.0.0.1:{port}")


@pytest.fixture
def fake():
    stand_in = Fake()
    yield stand_in
    stand_in.server.shutdown()


@pytest.fixture
def site(tmp_path, fake):
    process, server = start(tmp_path, CONSTRUCTION_AUTHELIA_URL=fake.url, CONSTRUCTION_NOTES_URL=fake.url,
                            CONSTRUCTION_KEY=KEY, CONSTRUCTION_ALLOWED_USERS="alex", CONSTRUCTION_AUTH_CACHE_SECONDS="0")
    yield server
    process.terminate()
    process.wait()
