use crate::net;
use crate::out;
use crate::target::{self, Target};
use serde::Deserialize;
use std::process::ExitCode;
use std::time::Duration;
use ureq::Body;
use ureq::http::Response;

pub const USAGE: &str =
    "beacon signals [--all] [--json] [mute|unmute|resolve <id>] [--config <path>]";

const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Deserialize)]
struct List {
    signals: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    id: String,
    state: String,
    count: u64,
    last_seen: String,
    source: String,
    title: String,
}

/// `beacon signals`: lists the hub's signals, or mutes, unmutes or resolves one, over HTTP.
pub fn run(args: &[&str]) -> Result<ExitCode, String> {
    let (Target { path, .. }, rest) = Target::take(args)?;
    let url = hub_url(&path)?;
    let done = match rest.as_slice() {
        [verb @ ("mute" | "unmute" | "resolve"), id] => set(&url, verb, id),
        flags if flags.iter().all(|f| matches!(*f, "--all" | "--json")) => {
            list(&url, flags.contains(&"--all"), flags.contains(&"--json"))
        }
        _ => return Err(format!("usage: {USAGE}")),
    };
    Ok(done.map_or_else(
        |e| {
            out::err(&e);
            ExitCode::FAILURE
        },
        |()| ExitCode::SUCCESS,
    ))
}

fn hub_url(path: &str) -> Result<String, String> {
    let mut config = target::load(path)?;
    let hub = config
        .signals
        .map(|s| s.hub)
        .ok_or(format!("{path}: no signals block"))?;
    let name = hub.as_str();
    let host = config
        .hosts
        .remove(&hub)
        .ok_or(format!("{path}: no host {name:?} in hosts"))?;
    match host.url.0.rsplit_once('/') {
        Some((head, "status")) => Ok(format!("{head}/signals")),
        _ => Err(format!("{path}: hosts.{name}.url does not end in /status")),
    }
}

fn answer(url: &str, sent: Result<Response<Body>, ureq::Error>) -> Result<String, String> {
    let mut r = sent.map_err(|e| format!("{url}: {e}"))?;
    let code = r.status().as_u16();
    let body = r
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))?;
    match code {
        200 => Ok(body),
        _ => Err(format!("{url}: {code} {}", body.trim())),
    }
}

fn get(url: &str) -> Result<String, String> {
    let sent = net::agent()
        .get(url)
        .config()
        .timeout_global(Some(TIMEOUT))
        .build()
        .call();
    answer(url, sent)
}

fn rows(url: &str) -> Result<Vec<Row>, String> {
    let body = get(url)?;
    let list: List = serde_json::from_str(&body).map_err(|e| format!("{url}: {e}"))?;
    Ok(list.signals)
}

fn list(url: &str, all: bool, json: bool) -> Result<(), String> {
    if json {
        out::out(get(url)?.trim_end());
        return Ok(());
    }
    let mut rows = rows(url)?;
    rows.retain(|r| all || r.state != "resolved");
    rows.sort_by(|a, b| b.last_seen.cmp(&a.last_seen));
    let width = rows.iter().map(|r| r.source.chars().count()).max();
    let w = width.unwrap_or(0).max("SOURCE".len());
    out::out(&format!(
        "{:8}  {:8}  {:>5}  {:16}  {:w$}  TITLE",
        "ID", "STATE", "COUNT", "LAST SEEN", "SOURCE"
    ));
    for r in &rows {
        let id = r.id.get(..8).unwrap_or(&r.id);
        let seen = r.last_seen.get(..16).unwrap_or(&r.last_seen);
        let line = format!(
            "{id:8}  {:8}  {:>5}  {:16}  {:w$}  {}",
            r.state,
            r.count,
            seen.replacen('T', " ", 1),
            r.source,
            r.title
        );
        out::out(line.trim_end());
    }
    Ok(())
}

fn set(url: &str, verb: &str, id: &str) -> Result<(), String> {
    let found: Vec<_> = rows(url)?
        .into_iter()
        .filter(|r| !id.is_empty() && r.id.starts_with(id))
        .collect();
    let full = match found.as_slice() {
        [one] => &one.id,
        [] => return Err(format!("{url}: no signal {id}")),
        _ => return Err(format!("{url}: {id} names {} signals", found.len())),
    };
    let state = match verb {
        "mute" => "muted",
        "unmute" => "routed",
        _ => "resolved",
    };
    let to = format!("{url}/{full}");
    let sent = net::agent()
        .post(&to)
        .header("Content-Type", "application/json")
        .config()
        .timeout_global(Some(TIMEOUT))
        .build()
        .send(serde_json::json!({ "state": state }).to_string());
    let body = answer(&to, sent)?;
    let row: Row = serde_json::from_str(&body).map_err(|e| format!("{to}: {e}"))?;
    out::out(&format!("{id} {}", row.state));
    Ok(())
}
