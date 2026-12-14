use crate::config::HttpsUrl;
use crate::notify::ok;
use crate::signal::{Fingerprint, Occurrence, SourceId};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;
use ureq::Agent;

const PATH: &str = "/api/prometheus/grafana/api/v1/alerts";
const TIMEOUT_S: u64 = 10;

#[derive(Deserialize)]
struct Answer {
    data: Data,
}

#[derive(Deserialize)]
struct Data {
    #[serde(default)]
    alerts: Vec<Alert>,
}

/// One alert of Grafana's Prometheus-style alerts answer; unknown fields are ignored.
#[derive(Deserialize, Debug, Clone)]
pub struct Alert {
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    #[serde(default)]
    pub annotations: BTreeMap<String, String>,
    #[serde(default)]
    pub state: String,
}

impl Alert {
    /// Firing: Grafana's `Alerting` (with any suffix) or Prometheus's `firing`.
    pub fn firing(&self) -> bool {
        let state = self.state.to_ascii_lowercase();
        state == "firing" || state.starts_with("alerting")
    }

    /// `alertname{k=v,…}` over the other labels in sorted order; past 128 chars its labels are a sha256 prefix.
    pub fn fingerprint(&self) -> Fingerprint {
        let name = self.labels.get("alertname").map_or("", String::as_str);
        let labels = self.labels.iter().filter(|(k, _)| *k != "alertname");
        let labels: Vec<_> = labels.map(|(k, v)| format!("{k}={v}")).collect();
        let full = format!("{name}{{{}}}", labels.join(","));
        if full.chars().count() <= 128 {
            return Fingerprint::cut(&full);
        }
        let digest = Sha256::digest(&full);
        let hex: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
        let name: String = name.chars().take(100).collect();
        Fingerprint::cut(&format!("{name}{{{hex}}}"))
    }

    fn occurrence(&self, source: &SourceId, at: u64) -> Occurrence {
        let name = self.labels.get("alertname").map_or("alert", String::as_str);
        let says = |k: &str| self.annotations.get(k).filter(|s| !s.is_empty());
        let fingerprint = self.fingerprint();
        let title = says("summary").map_or_else(
            || fingerprint.as_str().to_string(),
            |s| format!("{name}: {s}"),
        );
        let labels: Vec<_> = self
            .labels
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        let detail = match says("description") {
            Some(d) => format!("{d}\n{}", labels.join(" ")),
            None => labels.join(" "),
        };
        Occurrence {
            source: source.clone(),
            fingerprint,
            title,
            detail,
            at,
            recovered: false,
        }
    }
}

/// `GET <url>/api/prometheus/grafana/api/v1/alerts` with the bearer `token`: its alerts.
pub fn fetch(agent: &Agent, url: &HttpsUrl, token: &str) -> Result<Vec<Alert>, String> {
    let url = format!("{}{PATH}", url.0.trim_end_matches('/'));
    let got = agent
        .get(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/json")
        .config()
        .timeout_global(Some(Duration::from_secs(TIMEOUT_S)))
        .build()
        .call();
    let body = ok(got)?
        .body_mut()
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    let answer: Answer = serde_json::from_slice(&body).map_err(|e| format!("decode: {e}"))?;
    Ok(answer.data.alerts)
}

/// What a Grafana source last saw firing; the first poll compares with the store's open signals.
pub struct Firing(BTreeSet<Fingerprint>);

impl Firing {
    /// Starts from the fingerprints of the source's open signals.
    pub fn from_open(open: Vec<Fingerprint>) -> Firing {
        Firing(open.into_iter().collect())
    }

    /// The edges since the last poll: each newly firing alert, then a recovery for each gone or inactive one.
    pub fn edges(&mut self, source: &SourceId, alerts: &[Alert], at: u64) -> Vec<Occurrence> {
        let firing: BTreeMap<_, _> = alerts
            .iter()
            .filter(|a| a.firing())
            .map(|a| (a.fingerprint(), a))
            .collect();
        let fresh = firing.iter().filter(|(f, _)| !self.0.contains(*f));
        let mut edges: Vec<_> = fresh.map(|(_, a)| a.occurrence(source, at)).collect();
        let gone = self.0.iter().filter(|f| !firing.contains_key(*f));
        edges.extend(gone.map(|f| Occurrence {
            source: source.clone(),
            fingerprint: f.clone(),
            title: f.as_str().into(),
            detail: String::new(),
            at,
            recovered: true,
        }));
        self.0 = firing.into_keys().collect();
        edges
    }
}
