# The fixture server: the files in its folder, plus /history, /history/<id> and /signals (POST moves one) around now.
import json, math, sys, time
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer

D = 86400


def history(now):
    gap = [now - 6 * D, now - 6 * D + 4 * 3600 + 1800]
    backup = {"since": now - 40 * D, "down": [
        {"down_at": now - 9 * D, "up_at": now - 9 * D + 2160, "message": "exit 1: rsync: connection reset"},
        {"down_at": now - 6 * 3600 - 1140, "up_at": None, "message": "backup.ok is 31h old"}]}
    blog = {"id": "0123456789abcdef", "group": "Web", "name": "Status page", "since": now - 40 * D, "down": [
        {"down_at": now - 12 * D, "up_at": now - 12 * D + 420, "message": "timeout after 5s"},
        {"down_at": now - 2 * D, "up_at": now - 2 * D + 1080, "message": "HTTP 502"},
        {"down_at": now - 5 * 3600, "up_at": now - 5 * 3600 + 180, "message": "timeout after 5s"}]}
    return {"version": 1, "host": "macmini", "gaps": [gap], "checks": {"backup": backup, "disk": {"since": now - 40 * D, "down": []}},
            "monitors": [blog]}


def times(now):
    last = now // 60 * 60
    t = [last - 60 * k for k in range(1439, -1, -1)]
    ms = [None if k % 487 == 300 else round(200 + 25 * math.sin(k / 90) + (60 if k % 97 == 0 else 0)) for k in range(1440)]
    h = [last // 3600 * 3600 - 3600 * k for k in range(719, -1, -1)]
    avg = [round(205 + 20 * math.sin(k / 30)) for k in range(720)]
    return {"version": 1, "id": "0123456789abcdef", "every_s": 60, "recent": {"t": t, "ms": ms},
            "hourly": {"t": h, "avg_ms": avg, "max_ms": [a + 120 + (k % 7) * 20 for k, a in enumerate(avg)]}}


SIGNALS = [
    ("7d10aa3b52e04c19", "cooee", "deploy of web failed", 2, 11, "new"),
    ("3f9a1c0e88b2d071", "grafana", "HighLatency api-gw: p95 1.8s", 1, 19, "new"),
    ("0c55e9aa41f7b3d2", "beacon", "boat-2/runner down", 31, 21, "muted"),
    ("b71e22d4c09a5f11", "drover", "panic at src/drive.rs:212: index out of bounds", 4, 34, "routed"),
    ("e2a4c6d81f03b957", "shed", "shed: /status timeout after 5s, 3 times in a row", 1, 111, "routed"),
    ("91c3f8b0a2d46e75", "grafana", "CertExpiry mail.example.com: 9 days left on the certificate", 1, 242, "snoozed"),
    ("5a7e02c94db1f836", "beacon", "macmini/backup down", 3, 379, "routed"),
    ("c8d1e7f2039a4b60", "grafana", "DiskPressure nas: 91% used", 12, 902, "muted"),
    ("2b9f4e1a7c05d38e", "drover", "panic at src/merge.rs:88: called unwrap on None", 2, 1020, "resolved"),
    ("f40c7a93e1b2d856", "beacon", "boat-1/disk down", 1, 1200, "resolved"),
]
STATES = {s[0]: s[5] for s in SIGNALS}
FAILING = {
    "7d10aa3b52e04c19": lambda now, iso: {"tries": 2, "next_at": iso(now + 4 * 60), "error": "cooee: POST /push answered 502 Bad Gateway"},
    "91c3f8b0a2d46e75": lambda now, iso: {"tries": 4, "next_at": iso(now - 2 * 60), "error": "desk: drover exited 3: REFUSED LOGIN_NEEDED: the lane's shed account is signed out; new lanes wait until the owner signs in"},
    "3f9a1c0e88b2d071": lambda now, iso: {"tries": "2", "error": "x"},
}


def signals(now):
    iso = lambda t: time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(t))
    return {"version": 1, "hub": "macmini", "signals": [
        {"id": i, "source": src, "fingerprint": title[:40], "title": title, "detail": "", "count": n,
         "first_seen": iso(now - m * 60 - 9 * 3600), "last_seen": iso(now - m * 60), "state": STATES[i],
         "since": iso(now - m * 60), "fired": None, "failing": FAILING[i](now, iso) if i in FAILING else None, "labels": {"fixture": True}}
        for i, src, title, n, m, _ in SIGNALS]}


class Handler(SimpleHTTPRequestHandler):
    def reply(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        sid = self.path.removeprefix("/signals/")
        state = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}").get("state")
        if sid not in STATES:
            return self.reply(404, {"error": "unknown signal"})
        if sid == SIGNALS[0][0] and state == "muted":
            return self.reply(409, {"error": "refused by the fixture"})
        STATES[sid] = state
        return self.reply(200, {"id": sid, "state": state})

    def do_GET(self):
        body = history if self.path == "/history" else times if self.path.startswith("/history/") else \
            signals if self.path == "/signals" else None
        if body is None:
            return super().do_GET()
        data = json.dumps(body(int(time.time()))).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), partial(Handler, directory=sys.argv[2])).serve_forever()
