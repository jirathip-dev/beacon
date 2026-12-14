use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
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

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("signals-{name}"));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn state(dir: &Path) -> PathBuf {
    dir.join(".local/state/beacon")
}

fn falls(dir: &Path) -> Value {
    let f = dir.join("n").display().to_string();
    let command = format!(
        "n=$(cat {f} 2>/dev/null || echo 0); echo $((n+1)) > {f}; [ $n -lt 1 ] || {{ echo broke; false; }}"
    );
    json!({ "id": "fall", "command": command, "every_s": 10, "timeout_s": 5 })
}

fn config(dir: &Path, signals: Option<Value>) -> String {
    let mut v = json!({ "version": 1, "monitors": [], "hosts": {
        "box": { "url": "https://box/status", "checks": [falls(dir)], "rules": [] },
        "mini": { "url": "https://mini/status", "checks": [] } } });
    if let Some(s) = signals {
        v["signals"] = s;
    }
    v.to_string()
}

fn checks_routed(route: &str) -> Value {
    json!({ "hub": "box", "sources": { "beacon": { "kind": "checks", "route": route } } })
}

fn start(dir: &Path, config: &str) -> Serve {
    std::fs::write(dir.join("monitors.json"), config).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_beacon"))
        .args(["serve", "--config", "monitors.json", "--host", "box"])
        .args(["--listen", "127.0.0.1:0"])
        .current_dir(dir)
        .env("HOME", dir)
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
    Serve { child, addr }
}

fn req(addr: &str, method: &str, path: &str, extra: &str, body: &str) -> (u16, String, String) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: x\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut raw = String::new();
    s.read_to_string(&mut raw).unwrap();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    (head[9..12].parse().unwrap(), head.into(), body.into())
}

fn post(addr: &str, path: &str, body: &str) -> (u16, Value) {
    let (code, _, body) = req(addr, "POST", path, "", body);
    (code, serde_json::from_str(&body).unwrap_or(Value::Null))
}

fn signals(addr: &str) -> Value {
    let (code, _, body) = req(addr, "GET", "/signals", "", "");
    assert_eq!(code, 200, "{body}");
    serde_json::from_str(&body).unwrap()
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

fn first_signal(addr: &str) -> Value {
    wait_for("a signal", || signals(addr)["signals"][0].is_object());
    signals(addr)["signals"][0].clone()
}

#[test]
fn signals_answer_on_the_hub_only_and_no_block_serves_as_today() {
    let dir = scratch("where");
    for block in [None, Some(json!({ "hub": "mini" }))] {
        let serve = start(&dir, &config(&dir, block));
        assert_eq!(req(&serve.addr, "GET", "/status", "", "").0, 200);
        assert_eq!(req(&serve.addr, "GET", "/signals", "", "").0, 404);
        assert_eq!(
            post(
                &serve.addr,
                "/signals/0000000000000000",
                "{\"state\":\"muted\"}"
            )
            .0,
            404
        );
        assert_eq!(post(&serve.addr, "/status", "{}").0, 405);
    }
    assert!(!state(&dir).join("signals.json").exists());
    let serve = start(&dir, &config(&dir, Some(json!({ "hub": "box" }))));
    let (code, head, body) = req(&serve.addr, "GET", "/signals", "", "");
    assert_eq!(code, 200);
    assert!(head.contains("Cache-Control: no-cache"), "{head}");
    assert!(head.contains("Content-Type: application/json"), "{head}");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({ "version": 1, "hub": "box", "signals": [] })
    );
    let etag = head.lines().find_map(|l| l.strip_prefix("ETag: ")).unwrap();
    let inm = format!("If-None-Match: {etag}\r\n");
    assert_eq!(req(&serve.addr, "GET", "/signals", &inm, "").0, 304);
}

#[test]
fn own_checks_open_a_signal_that_posts_mute_unmute_and_resolve_with_200_404_409_and_400() {
    let dir = scratch("post");
    let serve = start(&dir, &config(&dir, Some(checks_routed("off"))));
    let s = first_signal(&serve.addr);
    assert_eq!(
        (&s["source"], &s["fingerprint"], &s["count"]),
        (&json!("beacon"), &json!("box/fall"), &json!(1))
    );
    assert_eq!(s["title"], "box/fall: broke");
    wait_for("routed", || {
        signals(&serve.addr)["signals"][0]["state"] == "routed"
    });
    let s = signals(&serve.addr)["signals"][0].clone();
    assert_eq!(
        (&s["fired"]["route"], &s["fired"]["reference"]),
        (&json!("off"), &json!("off"))
    );
    let path = format!("/signals/{}", s["id"].as_str().unwrap());
    let (code, record) = post(&serve.addr, &path, "{\"state\":\"muted\"}");
    assert_eq!(
        (code, &record["state"], &record["id"]),
        (200, &json!("muted"), &s["id"])
    );
    assert_eq!(signals(&serve.addr)["signals"][0]["state"], "muted");
    let (code, refused) = post(&serve.addr, &path, "{\"state\":\"muted\"}");
    assert_eq!(
        (code, refused["error"].as_str().unwrap()),
        (409, "cannot mute a muted signal")
    );
    assert_eq!(
        post(&serve.addr, &path, "{\"state\":\"routed\"}").1["state"],
        "routed"
    );
    assert_eq!(post(&serve.addr, &path, "{\"state\":\"new\"}").0, 400);
    assert_eq!(
        post(&serve.addr, &path, "{\"state\":\"muted\",\"x\":1}").0,
        400
    );
    assert_eq!(post(&serve.addr, &path, "muted").0, 400);
    let big = format!("{{\"state\":\"muted\",\"pad\":\"{}\"}}", "x".repeat(1024));
    assert_eq!(post(&serve.addr, &path, &big).0, 400);
    assert_eq!(
        post(
            &serve.addr,
            "/signals/0000000000000000",
            "{\"state\":\"muted\"}"
        )
        .0,
        404
    );
    assert_eq!(
        post(&serve.addr, "/signals/nope", "{\"state\":\"muted\"}").0,
        404
    );
    assert_eq!(post(&serve.addr, "/signals/in/beacon", "{}").0, 404);
    assert_eq!(
        post(&serve.addr, &path, "{\"state\":\"resolved\"}").1["state"],
        "resolved"
    );
    assert_eq!(post(&serve.addr, &path, "{\"state\":\"routed\"}").0, 409);
}

#[test]
fn signals_json_is_saved_on_change_only_reloaded_at_start_and_a_bad_one_set_aside() {
    let dir = scratch("save");
    let file = state(&dir).join("signals.json");
    let serve = start(&dir, &config(&dir, Some(checks_routed("off"))));
    let id = first_signal(&serve.addr)["id"].clone();
    wait_for("the routed save", || {
        std::fs::read_to_string(&file).is_ok_and(|b| b.contains("\"routed\""))
    });
    let modified = || std::fs::metadata(&file).unwrap().modified().unwrap();
    let (saved, body) = (modified(), std::fs::read(&file).unwrap());
    thread::sleep(Duration::from_millis(1500));
    assert_eq!(modified(), saved, "an unchanged store is not written again");
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        signals(&serve.addr)
    );
    drop(serve);
    let serve = start(&dir, &config(&dir, Some(json!({ "hub": "box" }))));
    assert_eq!(
        signals(&serve.addr)["signals"][0]["id"],
        id,
        "reloaded at start"
    );
    drop(serve);
    std::fs::write(&file, "not json").unwrap();
    let serve = start(&dir, &config(&dir, Some(json!({ "hub": "box" }))));
    assert_eq!(signals(&serve.addr)["signals"], json!([]));
    let bad = state(&dir).join("signals.json.bad");
    assert_eq!(std::fs::read_to_string(bad).unwrap(), "not json");
    let stderr = std::fs::read_to_string(dir.join("stderr")).unwrap();
    assert!(
        stderr.contains("signals.json: ") && stderr.contains("renamed signals.json.bad"),
        "{stderr}"
    );
}

#[test]
fn a_route_that_fails_shows_failing_with_its_error_and_the_retry_a_minute_on() {
    let dir = scratch("failing");
    let serve = start(&dir, &config(&dir, Some(checks_routed("cooee"))));
    wait_for("failing", || {
        signals(&serve.addr)["signals"][0]["failing"].is_object()
    });
    let s = signals(&serve.addr)["signals"][0].clone();
    assert_eq!(
        (&s["state"], &s["failing"]["tries"]),
        (&json!("new"), &json!(1))
    );
    assert_eq!(
        s["failing"]["error"],
        "the cooee route needs serve --notify"
    );
    assert!(
        s["failing"]["next_at"].as_str().unwrap() > s["since"].as_str().unwrap(),
        "{s}"
    );
}

#[test]
fn a_crash_record_appended_to_a_service_log_opens_its_signal_on_the_hub() {
    let dir = scratch("service-tail");
    let log = dir.join("svc.log");
    std::fs::write(&log, "{\"beacon\":1,\"kind\":\"panic\",\"service\":\"svc\",\"at\":\"2026-12-14T09:00:00Z\",\"message\":\"old\"}\n").unwrap();
    let source = json!({ "kind": "service", "log": "~/svc.log", "route": "off" });
    let block = json!({ "hub": "box", "sources": { "svc": source } });
    let serve = start(&dir, &config(&dir, Some(block)));
    wait_for("the first offset", || {
        state(&dir).join("tail/svc.json").exists()
    });
    let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
    f.write_all(b"booting\n{\"beacon\":1,\"kind\":\"crash\",\"service\":\"svc\",\"at\":\"2026-12-14T09:12:03Z\",\"fingerprint\":\"main.rs:9\",\"message\":\"gone\"}\n").unwrap();
    let s = first_signal(&serve.addr);
    assert_eq!(
        (&s["source"], &s["fingerprint"], &s["title"], &s["count"]),
        (
            &json!("svc"),
            &json!("main.rs:9"),
            &json!("crash at main.rs:9: gone"),
            &json!(1)
        )
    );
    assert_eq!(signals(&serve.addr)["signals"].as_array().unwrap().len(), 1);
}
