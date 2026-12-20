use beacon::service::unix_of;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

struct Serve {
    child: Child,
    addr: String,
}

impl Drop for Serve {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

type Answer = Arc<Mutex<(u16, String)>>;

fn stub(answer: (u16, String)) -> (u16, Answer) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let answer = Arc::new(Mutex::new(answer));
    let shared = Arc::clone(&answer);
    thread::spawn(move || {
        for s in listener.incoming().flatten() {
            let mut r = BufReader::new(s);
            let mut line = String::new();
            while r.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let (code, body) = shared.lock().unwrap().clone();
            let reply = format!(
                "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            r.get_mut().write_all(reply.as_bytes()).ok();
        }
    });
    (port, answer)
}

fn beat(started_at: &str, status: &str, message: &str) -> (u16, String) {
    let b = json!({ "beacon": 1, "service": "shed", "version": "1.8.0",
        "started_at": started_at, "status": status, "message": message, "extra": true });
    (200, b.to_string())
}

fn dead_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn start(name: &str, hub: &str, ports: &[(&str, u16)]) -> (Serve, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("services-{name}"));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let sources: serde_json::Map<_, _> = ports
        .iter()
        .map(|(id, p)| {
            let status = format!("http://127.0.0.1:{p}/status");
            (
                id.to_string(),
                json!({ "kind": "service", "status": status, "route": "off" }),
            )
        })
        .collect();
    let config = json!({ "version": 1, "monitors": [], "hosts": {
        "box": { "url": "https://box/status", "checks": [] },
        "mini": { "url": "https://mini/status", "checks": [] } },
        "signals": { "hub": hub, "sources": sources } });
    std::fs::write(dir.join("monitors.json"), config.to_string()).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_beacon"))
        .args(["serve", "--config", "monitors.json", "--host", "box"])
        .args(["--listen", "127.0.0.1:0"])
        .current_dir(&dir)
        .env("HOME", &dir)
        .env("BEACON_SPEEDUP", "60")
        .env("BEACON_LAUNCHCTL", "true")
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(dir.join("stderr")).unwrap())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    let addr = line["serve box on ".len()..]
        .split(": ")
        .next()
        .unwrap()
        .into();
    (Serve { child, addr }, dir)
}

fn get(addr: &str, path: &str) -> (u16, Value) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut raw = String::new();
    s.read_to_string(&mut raw).unwrap();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    let code = head[9..12].parse().unwrap();
    (code, serde_json::from_str(body).unwrap_or(Value::Null))
}

fn row(addr: &str, id: &str) -> Value {
    get(addr, "/status").1["checks"][id].clone()
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "never got {what}"
        );
        thread::sleep(Duration::from_millis(50));
    }
}

fn wait_row(addr: &str, id: &str, status: &str, message: &str) {
    wait_for(&format!("{id} {status} {message:?}"), || {
        let r = row(addr, id);
        r["status"] == status && r["message"].as_str().is_some_and(|m| m.contains(message))
    });
}

#[test]
fn heartbeats_are_svc_rows_up_on_ok_and_down_with_the_reason() {
    let (ok, answer) = stub(beat("2026-12-14T06:00:11Z", "ok", ""));
    let (serve, _dir) = start("rows", "box", &[("shed", ok), ("gone", dead_port())]);
    wait_row(&serve.addr, "svc-shed", "up", "shed 1.8.0");
    wait_row(&serve.addr, "svc-gone", "down", "unreachable");
    *answer.lock().unwrap() = beat("2026-12-14T06:00:11Z", "degraded", "slow disk");
    wait_row(&serve.addr, "svc-shed", "down", "degraded: slow disk");
    *answer.lock().unwrap() = beat("2026-12-14T06:00:11Z", "down", "db gone");
    wait_row(&serve.addr, "svc-shed", "down", "down: db gone");
    *answer.lock().unwrap() = (503, "{}".into());
    wait_row(&serve.addr, "svc-shed", "down", "HTTP 503");
    *answer.lock().unwrap() = (200, "<html>".into());
    wait_row(&serve.addr, "svc-shed", "down", "undecodable");
    *answer.lock().unwrap() = beat("yesterday", "ok", "");
    wait_row(&serve.addr, "svc-shed", "down", "undecodable");
    *answer.lock().unwrap() = beat("2026-12-14T06:00:11Z", "ok", "");
    wait_row(&serve.addr, "svc-shed", "up", "shed 1.8.0");
    assert_eq!(get(&serve.addr, "/signals").1["signals"], json!([]));
}

#[test]
fn a_later_started_at_is_one_restart_occurrence() {
    let (port, answer) = stub(beat("2026-12-14T06:00:11Z", "ok", ""));
    let (serve, _dir) = start("restart", "box", &[("shed", port)]);
    wait_row(&serve.addr, "svc-shed", "up", "shed");
    let signals = || get(&serve.addr, "/signals").1["signals"].clone();
    thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        signals(),
        json!([]),
        "the first start_at seen is no restart"
    );
    *answer.lock().unwrap() = beat("2026-12-14T07:30:00.250Z", "ok", "");
    wait_for("a restart signal", || signals()[0].is_object());
    thread::sleep(Duration::from_millis(2500));
    let s = signals();
    assert_eq!(s.as_array().unwrap().len(), 1, "{s}");
    assert_eq!(
        (&s[0]["source"], &s[0]["fingerprint"], &s[0]["count"]),
        (&json!("shed"), &json!("restart"), &json!(1))
    );
    assert_eq!(s[0]["title"], "restarted without a record (killed?)");
    *answer.lock().unwrap() = beat("2026-12-14T07:00:00Z", "ok", "");
    thread::sleep(Duration::from_millis(2500));
    assert_eq!(
        signals()[0]["count"],
        1,
        "an earlier started_at is no restart"
    );
    *answer.lock().unwrap() = beat("2026-12-14T08:00:00Z", "ok", "");
    wait_for("a second restart", || signals()[0]["count"] == 2);
}

#[test]
fn no_poller_off_the_hub() {
    let (port, _answer) = stub(beat("2026-12-14T06:00:11Z", "ok", ""));
    let (serve, _dir) = start("off-hub", "mini", &[("shed", port)]);
    thread::sleep(Duration::from_millis(2500));
    let (code, body) = get(&serve.addr, "/status");
    assert_eq!(code, 200);
    assert!(body["checks"]["svc-shed"].is_null(), "{body}");
    assert_eq!(get(&serve.addr, "/signals").0, 404);
}

#[test]
fn started_at_reads_as_unix_seconds() {
    assert_eq!(unix_of("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(unix_of("2026-12-14T06:00:11Z"), Some(1_797_228_011));
    assert_eq!(unix_of("2000-02-29T23:59:59.5Z"), Some(951_868_799));
    for bad in [
        "2026-12-14T06:00:11",
        "2026-13-01T00:00:00Z",
        "2026-12-14 06:00:11Z",
        "x",
    ] {
        assert_eq!(unix_of(bad), None, "{bad}");
    }
}
