use crate::config::{Host, HttpsUrl, Id};
use crate::signal::{RouteKind, SourceId};
use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;
use std::fmt;

/// The top-level `signals` block: the hub host, the default fleet and route, and the sources.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signals {
    pub hub: Id,
    pub fleet: Option<FleetName>,
    #[serde(default)]
    pub route: RouteKind,
    #[serde(default, deserialize_with = "unique")]
    pub sources: BTreeMap<SourceId, Source>,
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "RawSource")]
pub struct Source {
    pub kind: SourceKind,
    pub route: Option<RouteKind>,
    pub fleet: Option<FleetName>,
}

#[derive(Debug)]
pub enum SourceKind {
    Checks,
    Service {
        log: Option<LogPath>,
        status: Option<LoopbackUrl>,
    },
    Grafana {
        url: HttpsUrl,
        token: SecretName,
        every_s: u16,
    },
    Hook {
        secret: SecretName,
    },
}

impl Signals {
    /// Checks what serde cannot: the hub, the reserved ids, one `checks` source and each drover route's fleet.
    pub fn validate(&self, hosts: &BTreeMap<Id, Host>) -> Result<(), String> {
        if !hosts.contains_key(&self.hub) {
            return Err(format!("hub {:?} is not a key of hosts", self.hub.as_str()));
        }
        for (host, h) in hosts {
            if let Some(c) = h.checks.iter().find(|c| c.id.as_str().starts_with("svc-")) {
                return Err(format!(
                    "host {:?}: check {:?}: ids starting with svc- are reserved for services",
                    host.as_str(),
                    c.id.as_str()
                ));
            }
        }
        let checks = self.sources.values();
        if checks
            .filter(|s| matches!(s.kind, SourceKind::Checks))
            .count()
            > 1
        {
            return Err("at most one source of kind checks".into());
        }
        for (id, s) in &self.sources {
            let drover = matches!(self.route_of(s), RouteKind::Desk | RouteKind::Issue);
            if drover && s.fleet.as_ref().or(self.fleet.as_ref()).is_none() {
                return Err(format!(
                    "source {:?}: a desk or issue route needs a fleet",
                    id.as_str()
                ));
            }
        }
        Ok(())
    }

    /// `s`'s own route, else the block's.
    pub fn route_of(&self, s: &Source) -> RouteKind {
        s.route.unwrap_or(self.route)
    }

    /// Each `service` source with a `status` URL, with its `svc-<source>` check id.
    pub fn heartbeats(&self) -> Vec<(SourceId, LoopbackUrl, Id)> {
        let status = |(id, s): (&SourceId, &Source)| match &s.kind {
            SourceKind::Service {
                status: Some(url), ..
            } => {
                let row = Id::try_from(format!("svc-{}", id.as_str())).ok()?;
                Some((id.clone(), url.clone(), row))
            }
            _ => None,
        };
        self.sources.iter().filter_map(status).collect()
    }

    /// The `checks` source, beacon's own checks and hosts, with its route.
    pub fn checks(&self) -> Option<(&SourceId, RouteKind)> {
        let mut checks = self.sources.iter();
        let (id, s) = checks.find(|(_, s)| matches!(s.kind, SourceKind::Checks))?;
        Some((id, self.route_of(s)))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Checks,
    Service,
    Grafana,
    Hook,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSource {
    kind: Kind,
    route: Option<RouteKind>,
    fleet: Option<FleetName>,
    log: Option<LogPath>,
    status: Option<LoopbackUrl>,
    url: Option<HttpsUrl>,
    token: Option<SecretName>,
    every_s: Option<u16>,
    secret: Option<SecretName>,
}

impl TryFrom<RawSource> for Source {
    type Error = String;
    fn try_from(r: RawSource) -> Result<Source, String> {
        let given = [
            ("log", r.log.is_some()),
            ("status", r.status.is_some()),
            ("url", r.url.is_some()),
            ("token", r.token.is_some()),
            ("every_s", r.every_s.is_some()),
            ("secret", r.secret.is_some()),
        ];
        let (name, allowed): (_, &[&str]) = match r.kind {
            Kind::Checks => ("checks", &[]),
            Kind::Service => ("service", &["log", "status"]),
            Kind::Grafana => ("grafana", &["url", "token", "every_s"]),
            Kind::Hook => ("hook", &["secret"]),
        };
        if let Some((field, _)) = given.iter().find(|(f, set)| *set && !allowed.contains(f)) {
            return Err(format!("unknown field `{field}` for kind {name}"));
        }
        let need = |field: &str| format!("a {name} source needs `{field}`");
        let kind = match r.kind {
            Kind::Checks => SourceKind::Checks,
            Kind::Service if r.log.is_none() && r.status.is_none() => {
                return Err("a service source needs `log` or `status`".into());
            }
            Kind::Service => SourceKind::Service {
                log: r.log,
                status: r.status,
            },
            Kind::Grafana => {
                let every_s = r.every_s.unwrap_or(60);
                if every_s < 30 {
                    return Err(format!("every_s {every_s} out of 30..=65535"));
                }
                SourceKind::Grafana {
                    url: r.url.ok_or_else(|| need("url"))?,
                    token: r.token.ok_or_else(|| need("token"))?,
                    every_s,
                }
            }
            Kind::Hook => SourceKind::Hook {
                secret: r.secret.ok_or_else(|| need("secret"))?,
            },
        };
        let (route, fleet) = (r.route, r.fleet);
        Ok(Source { kind, route, fleet })
    }
}

/// A drover fleet name, as drover's commands take it.
#[derive(Debug, Deserialize, Clone, PartialEq)]
#[serde(transparent)]
pub struct FleetName(pub Id);

/// A key in the secrets file: 1–64 of [A-Z0-9_].
#[derive(Debug, Deserialize, Clone, PartialEq)]
#[serde(try_from = "String")]
pub struct SecretName(pub String);

impl TryFrom<String> for SecretName {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let ok = (1..=64).contains(&s.len())
            && s.bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_');
        ok.then(|| SecretName(s.clone()))
            .ok_or_else(|| format!("invalid secret name {s:?} (want 1-64 of [A-Z0-9_])"))
    }
}

/// `http://127.0.0.1:<port>/…` or `http://[::1]:<port>/…`: a service's heartbeat, loopback only.
#[derive(Debug, Deserialize, Clone, PartialEq)]
#[serde(try_from = "String")]
pub struct LoopbackUrl(pub String);

impl TryFrom<String> for LoopbackUrl {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let rest = s.strip_prefix("http://127.0.0.1:");
        let rest = rest.or_else(|| s.strip_prefix("http://[::1]:"));
        let port = rest
            .and_then(|r| r.split_once('/'))
            .map(|(p, _)| p.parse::<u16>());
        let ok = matches!(port, Some(Ok(p)) if p > 0) && !s.contains(char::is_whitespace);
        ok.then(|| LoopbackUrl(s.clone())).ok_or_else(|| {
            format!(
                "invalid status {s:?} (want http://127.0.0.1:<port>/… or http://[::1]:<port>/…)"
            )
        })
    }
}

/// A service's log file: absolute or under `~/`.
#[derive(Debug, Deserialize, Clone, PartialEq)]
#[serde(try_from = "String")]
pub struct LogPath(pub String);

impl TryFrom<String> for LogPath {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let ok = (s.starts_with('/') || s.starts_with("~/"))
            && s.len() <= 255
            && !s.contains(char::is_control);
        ok.then(|| LogPath(s.clone()))
            .ok_or_else(|| format!("invalid log {s:?} (want an absolute or ~/ path)"))
    }
}

fn unique<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<SourceId, Source>, D::Error> {
    struct Unique;
    impl<'de> Visitor<'de> for Unique {
        type Value = BTreeMap<SourceId, Source>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("a map of sources")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();
            while let Some((id, source)) = m.next_entry::<SourceId, Source>()? {
                let name = id.as_str().to_string();
                if out.insert(id, source).is_some() {
                    return Err(A::Error::custom(format!("duplicate source {name:?}")));
                }
            }
            Ok(out)
        }
    }
    d.deserialize_map(Unique)
}
