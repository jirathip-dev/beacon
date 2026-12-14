use beacon::hook::tailnet;
use beacon::notify::sign;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime};

const SECRET: &str = "s3cret-hook";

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
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("hook-{name}"));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("secrets.json");
    std::fs::write(&path, json!({ "HOOK_COOEE": SECRET }).to_string()).unwrap();
    std::fs::set_permissions(&path, PermissionsExt::from_mode(0o600)).unwrap();
    dir
}

fn config(sources: &Value) -> String {
    json!({ "version": 1, "monitors": [],
        "hosts": { "box": { "url": "https://box/status", "checks": [], "rules": [] } },
        "signals": { "hub": "box", "sources": sources } })
    .to_string()
}

fn hooks() -> Value {
    json!({
        "cooee": { "kind": "hook", "secret": "HOOK_COOEE", "route": "off" },
        "nokey": { "kind": "hook", "secret": "HOOK_NONE", "route": "off" },
        "beacon": { "kind": "checks", "route": "off" } })
}

fn beacon(dir: &Path, config: &str, listen: &str) -> Command {
    std::fs::write(dir.join("monitors.json"), config).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_beacon"));
    c.args(["serve", "--config", "monitors.json", "--host", "box"])
        .args(["--listen", listen, "--secrets", "secrets.json"])
        .current_dir(dir)
        .env("HOME", dir)
        .env("BEACON_LAUNCHCTL", "true");
    c
}

fn start(dir: &Path, config: &str) -> Serve {
    let mut child = beacon(dir, config, "127.0.0.1:0")
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(dir.join("stderr")).unwrap())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert!(line.starts_with("serve box on"), "{line}");
    let addr = line["serve box on ".len()..]
        .split(": ")
        .next()
        .unwrap()
        .into();
    Serve { child, addr }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn rfc3339(t: u64) -> String {
    let (days, secs) = (i64::try_from(t / 86_400).unwrap() + 719_468, t % 86_400);
    let (era, doe) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let (h, mi, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

fn body(at: u64) -> String {
    json!({ "fingerprint": "deploy-failed:web", "title": "deploy of web failed",
        "detail": "exit 1 at step migrate", "at": rfc3339(at) })
    .to_string()
}

fn post(addr: &str, path: &str, signature: Option<&str>, body: &str) -> (u16, Value) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let sig = signature.map_or(String::new(), |v| format!("X-Signature-256: {v}\r\n"));
    write!(
        s,
        "POST {path} HTTP/1.1\r\nHost: x\r\n{sig}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).ok();
    let raw = String::from_utf8_lossy(&raw);
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    let body = serde_json::from_str(body).unwrap_or(Value::Null);
    (head[9..12].parse().unwrap(), body)
}

fn signed(addr: &str, source: &str, body: &str) -> (u16, Value) {
    let sig = sign(SECRET.as_bytes(), body.as_bytes());
    post(addr, &format!("/signals/in/{source}"), Some(&sig), body)
}

fn signals(addr: &str) -> Value {
    let mut s = TcpStream::connect(addr).unwrap();
    write!(
        s,
        "GET /signals HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut raw = String::new();
    s.read_to_string(&mut raw).unwrap();
    serde_json::from_str(raw.split_once("\r\n\r\n").unwrap().1).unwrap()
}

#[test]
fn a_signed_post_is_202_with_its_id_and_a_replay_counts() {
    let dir = scratch("202");
    let serve = start(&dir, &config(&hooks()));
    let b = body(now());
    let (code, answer) = signed(&serve.addr, "cooee", &b);
    assert_eq!(code, 202, "{answer}");
    let id = answer["id"].as_str().unwrap().to_string();
    assert_eq!(id.len(), 16, "{answer}");
    assert_eq!(signed(&serve.addr, "cooee", &b), (202, json!({ "id": id })));
    let list = signals(&serve.addr);
    let s = &list["signals"][0];
    assert_eq!(s["id"], json!(id), "{list}");
    assert_eq!(s["source"], "cooee");
    assert_eq!(s["fingerprint"], "deploy-failed:web");
    assert_eq!(s["title"], "deploy of web failed");
    assert_eq!(s["count"], 2);
}

#[test]
fn a_missing_or_bad_signature_is_401_and_opens_nothing() {
    let dir = scratch("401");
    let serve = start(&dir, &config(&hooks()));
    let b = body(now());
    let path = "/signals/in/cooee";
    assert_eq!(post(&serve.addr, path, None, &b).0, 401);
    let wrong = sign(b"other secret", b.as_bytes());
    assert_eq!(post(&serve.addr, path, Some(&wrong), &b).0, 401);
    let other_body = sign(SECRET.as_bytes(), body(now() + 1).as_bytes());
    assert_eq!(post(&serve.addr, path, Some(&other_body), &b).0, 401);
    let bare = sign(SECRET.as_bytes(), b.as_bytes()).replace("sha256=", "");
    assert_eq!(post(&serve.addr, path, Some(&bare), &b).0, 401);
    assert_eq!(signals(&serve.addr)["signals"], json!([]));
}

#[test]
fn a_bad_body_or_a_stale_at_is_400() {
    let dir = scratch("400");
    let serve = start(&dir, &config(&hooks()));
    let t = rfc3339(now());
    let bad = [
        body(now() - 400),
        body(now() + 400),
        "not json".into(),
        json!({ "title": "no fingerprint", "at": t }).to_string(),
        json!({ "fingerprint": "f", "at": t }).to_string(),
        json!({ "fingerprint": "f", "title": "t" }).to_string(),
        json!({ "fingerprint": "f", "title": "t", "at": "yesterday" }).to_string(),
        json!({ "fingerprint": "f", "title": "t", "at": t, "extra": 1 }).to_string(),
        json!({ "fingerprint": "f".repeat(129), "title": "t", "at": t }).to_string(),
    ];
    for b in bad {
        let (code, answer) = signed(&serve.addr, "cooee", &b);
        assert_eq!(code, 400, "{b}");
        assert!(answer["error"].is_string(), "{b}: {answer}");
    }
    assert_eq!(signals(&serve.addr)["signals"], json!([]));
    assert_eq!(signed(&serve.addr, "cooee", &body(now() - 200)).0, 202);
}

#[test]
fn an_unknown_non_hook_or_keyless_source_is_404_and_no_block_is_404() {
    let dir = scratch("404");
    let b = body(now());
    let serve = start(&dir, &config(&hooks()));
    for source in ["nope", "beacon", "nokey", "Bad_Id"] {
        assert_eq!(signed(&serve.addr, source, &b).0, 404, "{source}");
    }
    drop(serve);
    let plain = json!({ "version": 1, "monitors": [],
        "hosts": { "box": { "url": "https://box/status", "checks": [], "rules": [] } } });
    let serve = start(&dir, &plain.to_string());
    assert_eq!(signed(&serve.addr, "cooee", &b).0, 404);
}

#[test]
fn a_body_over_16_kib_is_413() {
    let dir = scratch("413");
    let serve = start(&dir, &config(&hooks()));
    let at = rfc3339(now());
    let pad = |n: usize| {
        let b = json!({ "fingerprint": "f", "title": "t", "at": at, "detail": "" }).to_string();
        let fill = "x".repeat(n - b.len());
        json!({ "fingerprint": "f", "title": "t", "at": at, "detail": fill }).to_string()
    };
    let over = pad(16 * 1024 + 1);
    assert_eq!(signed(&serve.addr, "cooee", &over).0, 413);
    let full = pad(16 * 1024);
    assert_eq!(full.len(), 16 * 1024);
    assert_eq!(signed(&serve.addr, "cooee", &full).0, 202);
}

#[test]
fn serve_refuses_a_hook_source_off_loopback_and_the_tailnet() {
    let dir = scratch("guard");
    let out = beacon(&dir, &config(&hooks()), "0.0.0.0:0")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("a hook source needs a loopback or tailnet address"),
        "{err}"
    );
    let checks = json!({ "beacon": { "kind": "checks", "route": "off" } });
    let mut other = beacon(&dir, &config(&checks), "0.0.0.0:0")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(other.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    other.kill().ok();
    other.wait().ok();
    assert!(line.starts_with("serve box on 0.0.0.0:"), "{line}");
}

#[test]
fn the_tailnet_is_100_64_slash_10_and_fd7a_115c_a1e0_slash_48() {
    let ip = |s: &str| s.parse::<IpAddr>().unwrap();
    for ok in [
        "127.0.0.1",
        "::1",
        "100.64.0.1",
        "100.127.255.254",
        "fd7a:115c:a1e0::1",
        "fd7a:115c:a1e0:ffff::9",
    ] {
        assert!(tailnet(ip(ok)), "{ok}");
    }
    for no in [
        "0.0.0.0",
        "::",
        "100.63.255.255",
        "100.128.0.0",
        "192.168.1.2",
        "fd7a:115c:a1e1::1",
        "2001:db8::1",
    ] {
        assert!(!tailnet(ip(no)), "{no}");
    }
}
