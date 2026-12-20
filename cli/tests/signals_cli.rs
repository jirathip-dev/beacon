use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

const TLS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tls");

type Answer = dyn Fn(&str, &str) -> (u16, String) + Send + Sync;

struct Hub {
    port: u16,
    got: Arc<Mutex<Vec<(String, String)>>>,
}

impl Hub {
    fn start(answer: impl Fn(&str, &str) -> (u16, String) + Send + Sync + 'static) -> Hub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let got = Arc::new(Mutex::new(Vec::new()));
        let (seen, answer): (_, Arc<Answer>) = (got.clone(), Arc::new(answer));
        let tls = tls();
        thread::spawn(move || {
            for tcp in listener.incoming().flatten() {
                let (seen, answer, tls) = (seen.clone(), answer.clone(), tls.clone());
                thread::spawn(move || one(tcp, &tls, &seen, &*answer));
            }
        });
        Hub { port, got }
    }

    fn got(&self) -> Vec<(String, String)> {
        self.got.lock().unwrap().clone()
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

fn one(
    tcp: TcpStream,
    tls: &Arc<ServerConfig>,
    seen: &Mutex<Vec<(String, String)>>,
    answer: &Answer,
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
        head.push_str(&line.to_ascii_lowercase());
    }
    let len = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length: "))
        .map_or(0, |n| n.trim().parse().unwrap());
    let mut body = vec![0; len];
    r.read_exact(&mut body).unwrap();
    let line = head.lines().next().unwrap_or_default();
    let line = line.trim_end_matches(" http/1.1").to_string();
    let body = String::from_utf8(body).unwrap();
    seen.lock().unwrap().push((line.clone(), body.clone()));
    let (code, reply) = answer(&line, &body);
    let reply = format!(
        "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
        reply.len()
    );
    s.write_all(reply.as_bytes()).ok();
    s.conn.send_close_notify();
    s.flush().ok();
}

fn signal(id: &str, state: &str, count: u64, last_seen: &str, source: &str, title: &str) -> Value {
    json!({ "id": id, "source": source, "fingerprint": "f", "title": title, "detail": "", "count": count,
        "first_seen": "2026-12-13T00:00:00Z", "last_seen": last_seen, "state": state,
        "since": last_seen, "fired": null, "failing": null })
}

fn body() -> String {
    json!({ "version": 1, "hub": "box", "signals": [
        signal("0c55e9aa00000000", "muted", 31, "2026-12-14T09:10:00Z", "beacon", "boat-2/runner down"),
        signal("b71e22d400000000", "routed", 4, "2026-12-14T08:57:02Z", "drover", "panic at src/drive.rs:212"),
        signal("dead000000000000", "resolved", 2, "2026-12-14T09:30:00Z", "shed", "gone"),
        signal("3f9a1c0e00000000", "new", 1, "2026-12-14T09:12:40Z", "grafana", "HighLatency api-gw: p95 1.8s"),
    ] })
    .to_string()
}

fn hub() -> Hub {
    Hub::start(|line, sent| match line {
        "get /signals" => (200, body()),
        "post /signals/0c55e9aa00000000" => {
            let state = serde_json::from_str::<Value>(sent).unwrap()["state"].clone();
            let mut s = signal(
                "0c55e9aa00000000",
                "",
                31,
                "2026-12-14T09:10:00Z",
                "beacon",
                "t",
            );
            s["state"] = state;
            (200, s.to_string())
        }
        _ => (404, String::new()),
    })
}

fn scratch(name: &str, port: u16, signals: bool) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("signals-cli-{name}"));
    std::fs::remove_dir_all(&dir).ok();
    let state = dir.join(".local/state/beacon");
    std::fs::create_dir_all(&state).unwrap();
    let local = json!({ "version": 1, "hub": "box", "signals": [
        signal("1111111111111111", "new", 9, "2026-12-15T00:00:00Z", "local", "from signals.json") ] });
    std::fs::write(state.join("signals.json"), local.to_string()).unwrap();
    let mut config = json!({ "version": 1, "monitors": [], "hosts": {
        "box": { "url": format!("https://127.0.0.1:{port}/status"), "checks": [] } } });
    if signals {
        config["signals"] =
            json!({ "hub": "box", "sources": { "beacon": { "kind": "checks", "route": "off" } } });
    }
    std::fs::write(dir.join("monitors.json"), config.to_string()).unwrap();
    dir
}

fn beacon(dir: &PathBuf, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_beacon"))
        .arg("signals")
        .args(args)
        .args(["--config", "monitors.json", "--host", "box"])
        .current_dir(dir)
        .env("HOME", dir)
        .env("SSL_CERT_FILE", format!("{TLS}/ca.pem"))
        .output()
        .unwrap();
    let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
    (
        out.status.code().unwrap(),
        text(out.stdout),
        text(out.stderr),
    )
}

#[test]
fn the_list_is_newest_first_hides_resolved_unless_all_and_json_is_the_body_as_is() {
    let hub = hub();
    let dir = scratch("list", hub.port, true);
    let (code, out, err) = beacon(&dir, &[]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        out,
        "\
ID        STATE     COUNT  LAST SEEN         SOURCE   TITLE
3f9a1c0e  new           1  2026-12-14 09:12  grafana  HighLatency api-gw: p95 1.8s
0c55e9aa  muted        31  2026-12-14 09:10  beacon   boat-2/runner down
b71e22d4  routed        4  2026-12-14 08:57  drover   panic at src/drive.rs:212
"
    );
    let (code, out, _) = beacon(&dir, &["--all"]);
    assert_eq!(code, 0);
    let second = out.lines().nth(1).unwrap();
    assert_eq!(
        second,
        "dead0000  resolved      2  2026-12-14 09:30  shed     gone"
    );
    let (code, out, _) = beacon(&dir, &["--json"]);
    assert_eq!((code, out), (0, format!("{}\n", body())));
    let got = hub.got();
    assert!(
        got.iter().all(|(l, b)| l == "get /signals" && b.is_empty()),
        "{got:?}"
    );
    assert_eq!(got.len(), 3);
}

#[test]
fn mute_unmute_resolve_post_the_state_and_print_the_returned_one() {
    let hub = hub();
    let dir = scratch("set", hub.port, true);
    for (verb, state) in [
        ("mute", "muted"),
        ("unmute", "routed"),
        ("resolve", "resolved"),
    ] {
        let (code, out, err) = beacon(&dir, &[verb, "0c55e9aa"]);
        assert_eq!((code, out), (0, format!("0c55e9aa {state}\n")), "{err}");
        let got = hub.got();
        let (line, sent) = got.last().unwrap();
        assert_eq!(line, "post /signals/0c55e9aa00000000");
        assert_eq!(
            serde_json::from_str::<Value>(sent).unwrap(),
            json!({ "state": state })
        );
    }
}

#[test]
fn an_unknown_id_a_404_or_an_unreachable_hub_exit_1() {
    let hub = hub();
    let dir = scratch("fail", hub.port, true);
    let (code, _, err) = beacon(&dir, &["mute", "ffff"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("no signal ffff"), "{err}");
    let (code, _, err) = beacon(&dir, &["resolve", "b71e22d4"]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("/signals/b71e22d400000000: 404"), "{err}");
    let down = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = down.local_addr().unwrap().port();
    drop(down);
    let dir = scratch("down", port, true);
    for args in [&[][..], &["--json"], &["mute", "0c55e9aa"]] {
        let (code, out, err) = beacon(&dir, args);
        assert_eq!((code, out.as_str()), (1, ""), "{err}");
    }
}

#[test]
fn a_config_with_no_signals_block_is_refused_and_sends_nothing() {
    let hub = hub();
    let dir = scratch("none", hub.port, false);
    let (code, out, err) = beacon(&dir, &[]);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(err.contains("no signals block"), "{err}");
    assert_eq!(hub.got().len(), 0);
}
