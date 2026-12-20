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
        .env(
            "PATH",
            format!("{}:/usr/bin:/bin", dir.join("bin").display()),
        )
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

fn drover_routed(dir: &Path, route: &str, stub: Option<&str>) -> Serve {
    if let Some(body) = stub {
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let script = format!(
            "#!/bin/sh\nprintf '%s\\0' \"$@\" > {}/args\n{body}\n",
            dir.display()
        );
        std::fs::write(bin.join("drover"), script).unwrap();
        Command::new("chmod")
            .args(["+x", "bin/drover"])
            .current_dir(dir)
            .status()
            .unwrap();
    }
    let source = json!({ "kind": "checks", "route": route, "fleet": "ops" });
    let signals = json!({ "hub": "box", "fleet": "home", "sources": { "beacon": source } });
    start(dir, &config(dir, Some(signals)))
}

#[test]
fn the_desk_and_issue_routes_run_drover_signal_and_keep_its_first_line() {
    for route in ["desk", "issue"] {
        let dir = scratch(&format!("drover-{route}"));
        let serve = drover_routed(&dir, route, Some("echo \"desk t475\"; echo second"));
        wait_for("fired", || {
            signals(&serve.addr)["signals"][0]["fired"].is_object()
        });
        let s = signals(&serve.addr)["signals"][0].clone();
        assert_eq!(
            (&s["state"], &s["fired"]["route"]),
            (&json!("routed"), &json!(route))
        );
        assert_eq!(s["fired"]["reference"], "desk t475");
        let raw = std::fs::read_to_string(dir.join("args")).unwrap();
        let args: Vec<&str> = raw.trim_end_matches('\0').split('\0').collect();
        let text = format!(
            "{}\n\n{}",
            s["title"].as_str().unwrap(),
            s["detail"].as_str().unwrap()
        );
        let mut want = vec![
            "signal",
            "ops",
            "--source",
            "beacon",
            "--key",
            s["id"].as_str().unwrap(),
            "--text",
            &text,
        ];
        if route == "issue" {
            want.push("--issue");
        }
        assert_eq!(args, want);
    }
}

#[test]
fn the_block_fleet_stands_in_for_a_source_without_one() {
    let dir = scratch("drover-block-fleet");
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::write(
        dir.join("bin/drover"),
        format!(
            "#!/bin/sh\necho \"$2\" > {}/fleet\necho ok\n",
            dir.display()
        ),
    )
    .unwrap();
    Command::new("chmod")
        .args(["+x", "bin/drover"])
        .current_dir(&dir)
        .status()
        .unwrap();
    let signals_block = json!({ "hub": "box", "fleet": "home", "sources": { "beacon": { "kind": "checks", "route": "desk" } } });
    let serve = start(&dir, &config(&dir, Some(signals_block)));
    wait_for("fired", || {
        signals(&serve.addr)["signals"][0]["fired"].is_object()
    });
    assert_eq!(
        std::fs::read_to_string(dir.join("fleet")).unwrap(),
        "home\n"
    );
}

#[test]
fn a_drover_that_fails_times_out_or_is_missing_leaves_the_signal_failing_with_why() {
    let cases = [
        (
            "exit",
            Some("echo \"REFUSED X: nope\" >&2; exit 3"),
            "drover failed: REFUSED X: nope",
        ),
        ("timeout", Some("exec sleep 30"), "drover: timeout after 0s"),
        (
            "missing",
            None,
            "drover: No such file or directory (os error 2)",
        ),
    ];
    for (name, stub, error) in cases {
        let dir = scratch(&format!("drover-{name}"));
        let serve = drover_routed(&dir, "desk", stub);
        wait_for(name, || {
            signals(&serve.addr)["signals"][0]["failing"].is_object()
        });
        let s = signals(&serve.addr)["signals"][0].clone();
        assert_eq!(
            (&s["state"], &s["fired"]),
            (&json!("new"), &Value::Null),
            "{name}"
        );
        assert_eq!(
            (&s["failing"]["tries"], &s["failing"]["error"]),
            (&json!(1), &json!(error)),
            "{name}"
        );
        assert!(
            s["failing"]["next_at"].as_str().unwrap() > s["since"].as_str().unwrap(),
            "{s}"
        );
    }
}
