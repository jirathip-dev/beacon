use beacon::grafana::Alert;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const TLS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tls");
const TOKEN: &str = "tok-never-logged";
const ALERTS: &str = "/api/prometheus/grafana/api/v1/alerts";

struct Grafana {
    port: u16,
    alerts: Arc<Mutex<Value>>,
    heads: Arc<Mutex<Vec<String>>>,
}

impl Grafana {
    fn start() -> Grafana {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let alerts = Arc::new(Mutex::new(json!([])));
        let heads: Arc<Mutex<Vec<String>>> = Arc::default();
        let (a, h, tls) = (Arc::clone(&alerts), Arc::clone(&heads), tls());
        thread::spawn(move || {
            for tcp in listener.incoming().flatten() {
                let (a, h, tls) = (a.clone(), h.clone(), tls.clone());
                thread::spawn(move || answer(tcp, &tls, &a, &h));
            }
        });
        Grafana {
            port,
            alerts,
            heads,
        }
    }

    fn set(&self, alerts: Value) {
        *self.alerts.lock().unwrap() = alerts;
    }

    fn polls(&self) -> usize {
        self.heads.lock().unwrap().len()
    }

    fn wait_polls(&self, more: usize) {
        let n = self.polls() + more;
        wait(&format!("{more} more polls"), || self.polls() >= n);
    }
}

fn tls() -> Arc<ServerConfig> {
    let certs = CertificateDer::pem_file_iter(format!("{TLS}/cert.pem"))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let key = PrivateKeyDer::from_pem_file(format!("{TLS}/key.pem")).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .unwrap();
    Arc::new(config)
}

fn answer(
    tcp: TcpStream,
    tls: &Arc<ServerConfig>,
    alerts: &Mutex<Value>,
    heads: &Mutex<Vec<String>>,
) {
    let mut s = StreamOwned::new(ServerConnection::new(tls.clone()).unwrap(), tcp);
    let mut r = BufReader::new(&mut s);
    let mut head = String::new();
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        if line == "\r\n" {
            break;
        }
        head.push_str(&line);
    }
    let body = json!({ "status": "success", "data": { "alerts": alerts.lock().unwrap().clone() } });
    let body = body.to_string();
    heads.lock().unwrap().push(head);
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(reply.as_bytes()).ok();
    s.conn.send_close_notify();
    s.flush().ok();
}

fn alert(state: &str) -> Value {
    json!({
        "labels": { "severity": "page", "alertname": "HighLatency", "instance": "api-gw" },
        "annotations": { "summary": "p95 1.8s" },
        "state": state,
        "activeAt": "2026-12-14T09:00:00Z",
        "value": "1.8"
    })
}

struct Serve {
    child: Child,
    dir: PathBuf,
    addr: String,
}

impl Drop for Serve {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

impl Serve {
    fn stderr(&self) -> String {
        std::fs::read_to_string(self.dir.join("stderr")).unwrap_or_default()
    }

    fn get(&self, path: &str) -> (u16, String) {
        let mut s = TcpStream::connect(&self.addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(
            s,
            "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut raw = String::new();
        s.read_to_string(&mut raw).unwrap();
        let (head, body) = raw.split_once("\r\n\r\n").unwrap();
        (head[9..12].parse().unwrap(), body.into())
    }

    fn signals(&self) -> Vec<Value> {
        let (code, body) = self.get("/signals");
        assert_eq!(code, 200, "{body}");
        let body: Value = serde_json::from_str(&body).unwrap();
        body["signals"].as_array().unwrap().clone()
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("grafana-{name}"));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn config(grafana: &Grafana, token: &str) -> String {
    json!({ "version": 1, "monitors": [],
        "hosts": { "box": { "url": "https://box/status", "checks": [], "rules": [] } },
        "signals": { "hub": "box", "sources": { "graf": { "kind": "grafana",
            "url": format!("https://127.0.0.1:{}/", grafana.port), "token": token, "every_s": 30,
            "route": "off" } } } })
    .to_string()
}

fn secrets(dir: &Path, mode: u32) {
    let path = dir.join("secrets.json");
    std::fs::write(&path, json!({ "GRAFANA_TOKEN": TOKEN }).to_string()).unwrap();
    std::fs::set_permissions(&path, PermissionsExt::from_mode(mode)).unwrap();
}

fn beacon(dir: &Path, config: &str) -> Command {
    std::fs::write(dir.join("monitors.json"), config).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_beacon"));
    c.args(["serve", "--config", "monitors.json", "--host", "box"])
        .args(["--listen", "127.0.0.1:0", "--secrets", "secrets.json"])
        .current_dir(dir)
        .env("HOME", dir)
        .env("BEACON_SPEEDUP", "60")
        .env("SSL_CERT_FILE", format!("{TLS}/ca.pem"));
    c
}

fn start(dir: &Path, config: &str) -> Serve {
    let mut child = beacon(dir, config)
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
    let dir = dir.into();
    Serve { child, dir, addr }
}

fn wait(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "never got {what}"
        );
        thread::sleep(Duration::from_millis(50));
    }
}

fn saved(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(".local/state/beacon/signals.json")).unwrap_or_default()
}

#[test]
fn a_firing_alert_is_one_signal_through_repeats_resolves_and_restarts() {
    let dir = scratch("cycle");
    secrets(&dir, 0o600);
    let grafana = Grafana::start();
    let pending = json!({ "labels": { "alertname": "DiskFilling" }, "state": "Pending" });
    grafana.set(json!([alert("Alerting"), pending]));
    let serve = start(&dir, &config(&grafana, "GRAFANA_TOKEN"));
    wait("the fired signal", || serve.signals().len() == 1);
    let head = grafana.heads.lock().unwrap()[0].clone();
    assert!(
        head.starts_with(&format!("GET {ALERTS} HTTP/1.1")),
        "{head}"
    );
    assert!(
        head.to_ascii_lowercase()
            .contains(&format!("authorization: bearer {TOKEN}")),
        "{head}"
    );
    let s = &serve.signals()[0];
    assert_eq!(s["source"], "graf");
    assert_eq!(
        s["fingerprint"],
        "HighLatency{instance=api-gw,severity=page}"
    );
    assert_eq!(s["title"], "HighLatency: p95 1.8s");
    assert_eq!(s["count"], 1);

    grafana.wait_polls(3);
    let signals = serve.signals();
    assert_eq!(signals.len(), 1, "{signals:?}");
    assert_eq!(signals[0]["count"], 1, "a repeat poll counts nothing");

    grafana.set(json!([alert("Normal")]));
    wait("the resolve", || serve.signals()[0]["state"] == "resolved");
    grafana.set(json!([alert("firing")]));
    wait("the reopen", || serve.signals()[0]["count"] == 2);
    assert_eq!(serve.signals()[0]["state"], "routed");
    wait("the save", || {
        saved(&dir).contains("\"count\":2") && saved(&dir).contains("\"routed\"")
    });
    assert!(!serve.stderr().contains(TOKEN), "{}", serve.stderr());
    drop(serve);

    let serve = start(&dir, &config(&grafana, "GRAFANA_TOKEN"));
    grafana.wait_polls(3);
    let signals = serve.signals();
    assert_eq!(signals.len(), 1, "{signals:?}");
    assert_eq!(
        signals[0]["count"], 2,
        "still firing across a restart counts nothing"
    );
    assert_eq!(signals[0]["state"], "routed");
    drop(serve);

    grafana.set(json!([]));
    let serve = start(&dir, &config(&grafana, "GRAFANA_TOKEN"));
    wait("the resolve after a restart", || {
        serve.signals()[0]["state"] == "resolved"
    });
    assert_eq!(serve.signals()[0]["count"], 2);
    assert!(!serve.stderr().contains(TOKEN), "{}", serve.stderr());
}

#[test]
fn a_missing_key_is_logged_once_and_the_source_stays_idle() {
    let dir = scratch("missing");
    secrets(&dir, 0o600);
    let grafana = Grafana::start();
    grafana.set(json!([alert("Alerting")]));
    let serve = start(&dir, &config(&grafana, "OTHER_TOKEN"));
    std::fs::write(
        dir.join("monitors.json"),
        config(&grafana, "OTHER_TOKEN") + " ",
    )
    .unwrap();
    wait("the reload", || serve.stderr().contains("reload "));
    thread::sleep(Duration::from_secs(2));
    let stderr = serve.stderr();
    assert_eq!(
        stderr
            .matches("the secrets file has no OTHER_TOKEN")
            .count(),
        1,
        "{stderr}"
    );
    assert!(stderr.contains("source graf"), "{stderr}");
    assert!(!stderr.contains(TOKEN), "{stderr}");
    assert_eq!(grafana.polls(), 0);
    assert_eq!(serve.get("/status").0, 200);
    assert_eq!(serve.signals(), Vec::<Value>::new());
}

#[test]
fn a_secrets_file_others_can_read_is_refused() {
    let dir = scratch("mode");
    secrets(&dir, 0o644);
    let grafana = Grafana::start();
    let out = beacon(&dir, &config(&grafana, "GRAFANA_TOKEN"))
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("secrets.json: mode 644; chmod 600 it"),
        "{stderr}"
    );
    assert!(!stderr.contains(TOKEN), "{stderr}");
    assert_eq!(grafana.polls(), 0);
}

#[test]
fn a_fingerprint_is_the_alertname_and_its_sorted_labels() {
    let a: Alert = serde_json::from_value(alert("Alerting (Error)")).unwrap();
    assert!(a.firing());
    assert_eq!(
        a.fingerprint().as_str(),
        "HighLatency{instance=api-gw,severity=page}"
    );
    for state in ["Pending", "Normal", "inactive", "NoData"] {
        let a: Alert = serde_json::from_value(alert(state)).unwrap();
        assert!(!a.firing(), "{state}");
    }
    let long = |instance: &str| {
        let labels = json!({ "alertname": "Up", "instance": instance, "pad": "x".repeat(200) });
        let a: Alert =
            serde_json::from_value(json!({ "labels": labels, "state": "firing" })).unwrap();
        a.fingerprint()
    };
    assert!(long("a").as_str().len() <= 128);
    assert!(long("a").as_str().starts_with("Up{"));
    assert_ne!(long("a"), long("b"), "a cut never merges two alerts");
}
