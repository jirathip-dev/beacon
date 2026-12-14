use crate::status::{Rendered, rfc3339};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;

pub const CAP: usize = 500;
pub const FLAP_S: u64 = 15 * 60;
pub const KEEP_S: u64 = 30 * 86_400;
pub const RETRY_S: [u64; 3] = [60, 300, 1800];
const RETRIES: u8 = 3;

/// 16 hex chars of sha256(source + "\n" + fingerprint): the dedup key as a URL-safe id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct SignalId(String);

impl SignalId {
    pub fn of(source: &SourceId, fingerprint: &Fingerprint) -> SignalId {
        let digest = Sha256::digest(format!("{}\n{}", source.0, fingerprint.0));
        SignalId(digest.iter().take(8).map(|b| format!("{b:02x}")).collect())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SignalId {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let hex = |c: u8| c.is_ascii_digit() || (b'a'..=b'f').contains(&c);
        (s.len() == 16 && s.bytes().all(hex))
            .then(|| SignalId(s.clone()))
            .ok_or_else(|| format!("invalid signal id {s:?}"))
    }
}

/// A config key under `signals.sources`: 1–32 of [a-z0-9-].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct SourceId(String);

impl SourceId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SourceId {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let ok = (1..=32).contains(&s.len())
            && s.bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-');
        ok.then(|| SourceId(s.clone()))
            .ok_or_else(|| format!("invalid source id {s:?} (want 1-32 of [a-z0-9-])"))
    }
}

/// At most 128 chars; what makes two occurrences one problem within a source.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Fingerprint(String);

impl Fingerprint {
    /// `s` cut to 128 chars.
    pub fn cut(s: &str) -> Fingerprint {
        Fingerprint(cut(s, 128))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Fingerprint {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        (1..=128)
            .contains(&s.chars().count())
            .then(|| Fingerprint(s.clone()))
            .ok_or_else(|| format!("invalid fingerprint {s:?} (want 1-128 chars)"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    New,
    Routed,
    Muted,
    Resolved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RouteKind {
    #[default]
    Desk,
    Issue,
    Cooee,
    Off,
}

impl Signal {
    /// True for `(beacon, overflow)`, the signal fresh keys count into while the store is full.
    pub fn is_overflow(&self) -> bool {
        self.source.0 == OVERFLOW.0 && self.fingerprint.0 == OVERFLOW.1
    }
}

const OVERFLOW: (&str, &str) = ("beacon", "overflow");

/// What an input hands the hub: one edge, never a "still bad" poll.
#[derive(Debug, Clone)]
pub struct Occurrence {
    pub source: SourceId,
    pub fingerprint: Fingerprint,
    pub title: String,
    pub detail: String,
    pub at: u64,
    pub recovered: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signal {
    pub id: SignalId,
    pub source: SourceId,
    pub fingerprint: Fingerprint,
    pub title: String,
    pub detail: String,
    pub count: u64,
    #[serde(with = "at")]
    pub first_seen: u64,
    #[serde(with = "at")]
    pub last_seen: u64,
    pub state: State,
    #[serde(with = "at")]
    pub since: u64,
    pub fired: Option<Fired>,
    pub failing: Option<Failing>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fired {
    pub route: RouteKind,
    #[serde(with = "at")]
    pub at: u64,
    pub reference: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Failing {
    pub tries: u8,
    #[serde(with = "at")]
    pub next_at: u64,
    pub error: String,
}

/// What a caller may ask: only these three moves (flow.md).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Asked {
    Mute,
    Unmute,
    Resolve,
}

/// Why `Store::set` changed nothing: no such signal, or a move the statechart lacks.
#[derive(Debug, PartialEq)]
pub enum Refused {
    Unknown,
    Move(State, Asked),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Refused::Unknown => f.write_str("no such signal"),
            Refused::Move(from, to) => {
                let (to, from) = (format!("{to:?}"), format!("{from:?}"));
                write!(
                    f,
                    "cannot {} a {} signal",
                    to.to_lowercase(),
                    from.to_lowercase()
                )
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body<S> {
    version: u8,
    hub: String,
    signals: Vec<S>,
}

/// All signals; the only writer is the hub. `ingest` and `set` are pure; `due` lists what to fire now.
#[derive(Default)]
pub struct Store {
    signals: BTreeMap<SignalId, Signal>,
    recovered: Vec<SignalId>,
}

impl Store {
    /// Counts `o` into its signal, opening it when new; the id when it changed.
    pub fn ingest(&mut self, o: Occurrence) -> Option<SignalId> {
        let known = self
            .signals
            .contains_key(&SignalId::of(&o.source, &o.fingerprint));
        if !known && o.recovered {
            return None;
        }
        let o = if !known && self.signals.len() >= CAP && !self.evict() {
            overflow(o)
        } else {
            o
        };
        let id = SignalId::of(&o.source, &o.fingerprint);
        let (title, detail) = (cut(&o.title, 200), cut(&o.detail, 2000));
        let Some(s) = self.signals.get_mut(&id) else {
            let s = Signal {
                id: id.clone(),
                source: o.source,
                fingerprint: o.fingerprint,
                title,
                detail,
                count: 1,
                first_seen: o.at,
                last_seen: o.at,
                state: State::New,
                since: o.at,
                fired: None,
                failing: None,
            };
            self.signals.insert(id.clone(), s);
            return Some(id);
        };
        if o.recovered {
            if !matches!(s.state, State::New | State::Routed) {
                return None;
            }
            if s.fired.is_some() {
                self.recovered.push(id.clone());
            }
            (s.state, s.since, s.failing) = (State::Resolved, o.at, None);
            return Some(id);
        }
        (s.count, s.last_seen, s.title, s.detail) = (s.count + 1, o.at, title, detail);
        match s.state {
            State::Resolved if o.at < s.since + FLAP_S && s.fired.is_some() => {
                (s.state, s.since) = (State::Routed, o.at);
            }
            State::Resolved => (s.state, s.since, s.failing) = (State::New, o.at, None),
            State::New => {
                if let Some(f) = s.failing.as_mut().filter(|f| f.tries > RETRIES) {
                    (f.tries, f.next_at) = (RETRIES, o.at);
                }
            }
            State::Routed | State::Muted => {}
        }
        Some(id)
    }

    /// Makes one of the three moves on signal `id` at `now`.
    pub fn set(&mut self, id: &SignalId, to: Asked, now: u64) -> Result<&Signal, Refused> {
        let s = self.signals.get_mut(id).ok_or(Refused::Unknown)?;
        let next = match (to, s.state) {
            (Asked::Mute, State::New | State::Routed) => State::Muted,
            (Asked::Unmute, State::Muted) if s.fired.is_some() => State::Routed,
            (Asked::Unmute, State::Muted) => State::New,
            (Asked::Resolve, State::New | State::Routed | State::Muted) => State::Resolved,
            (_, from) => return Err(Refused::Move(from, to)),
        };
        (s.state, s.since) = (next, now);
        if next == State::New {
            s.failing = None;
        }
        Ok(s)
    }

    /// The new signals whose route is due at `now`: never tried, or a retry that fell due.
    pub fn due(&self, now: u64) -> Vec<SignalId> {
        let due = |s: &&Signal| s.state == State::New && retry_at(s).is_some_and(|at| at <= now);
        self.signals
            .values()
            .filter(due)
            .map(|s| s.id.clone())
            .collect()
    }

    /// Records a route's result: a new signal becomes routed, or fails with its next retry.
    pub fn fired(&mut self, id: &SignalId, r: Result<Fired, String>, now: u64) {
        let Some(s) = self.signals.get_mut(id) else {
            return;
        };
        match r {
            Ok(f) => {
                (s.fired, s.failing) = (Some(f), None);
                if s.state == State::New {
                    (s.state, s.since) = (State::Routed, now);
                }
            }
            Err(error) if s.state == State::New => {
                let tries = s.failing.as_ref().map_or(0, |f| f.tries).saturating_add(1);
                let wait = RETRY_S.get(usize::from(tries - 1)).copied().unwrap_or(0);
                let error = cut(&error, 200);
                s.failing = Some(Failing {
                    tries,
                    next_at: now + wait,
                    error,
                });
            }
            Err(_) => {}
        }
    }

    /// Drops resolved signals untouched for 30 days at `now`; true when any went.
    pub fn forget(&mut self, now: u64) -> bool {
        let before = self.signals.len();
        let old = |s: &Signal| s.state == State::Resolved && s.since + KEEP_S <= now;
        self.signals.retain(|_, s| !old(s));
        self.signals.len() != before
    }

    /// When `due` or `forget` next has work: the soonest retry or 30-day drop.
    pub fn wake_at(&self) -> Option<u64> {
        let at = |s: &Signal| match s.state {
            State::New => retry_at(s),
            State::Resolved => Some(s.since + KEEP_S),
            State::Routed | State::Muted => None,
        };
        self.signals.values().filter_map(at).min()
    }

    /// The fired signals that recovered since the last call, for the cooee route's `up` event.
    pub fn take_recovered(&mut self) -> Vec<Signal> {
        let ids = std::mem::take(&mut self.recovered);
        ids.iter()
            .filter_map(|id| self.signals.get(id).cloned())
            .collect()
    }

    /// The fingerprints of `source`'s signals that are not resolved.
    pub fn open(&self, source: &SourceId) -> Vec<Fingerprint> {
        let open = |s: &&Signal| &s.source == source && s.state != State::Resolved;
        let open = self.signals.values().filter(open);
        open.map(|s| s.fingerprint.clone()).collect()
    }

    pub fn get(&self, id: &SignalId) -> Option<&Signal> {
        self.signals.get(id)
    }

    /// True when a signal of `source` other than fingerprint `except` was seen at `since` or later.
    pub fn seen_since(&self, source: &SourceId, except: &str, since: u64) -> bool {
        let other = |s: &&Signal| s.source == *source && s.fingerprint.0 != except;
        self.signals
            .values()
            .filter(other)
            .any(|s| s.last_seen >= since)
    }

    /// The `GET /signals` body: every signal, newest `last_seen` first.
    pub fn render(&self, hub: &str) -> Rendered {
        let mut signals: Vec<_> = self.signals.values().collect();
        signals.sort_by(|a, b| b.last_seen.cmp(&a.last_seen).then(a.id.cmp(&b.id)));
        let version = 1;
        Rendered::json(&Body {
            version,
            hub: hub.into(),
            signals,
        })
    }

    /// A store from a `GET /signals` body; refuses another version or an id that is not its key's.
    pub fn load(bytes: &[u8]) -> Result<Store, String> {
        let body: Body<Signal> = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if body.version != 1 {
            return Err(format!("unsupported version {}", body.version));
        }
        let mut store = Store::default();
        for s in body.signals {
            if s.id != SignalId::of(&s.source, &s.fingerprint) {
                return Err(format!("signal {}: id is not its key's", s.id.0));
            }
            store.signals.insert(s.id.clone(), s);
        }
        Ok(store)
    }

    fn evict(&mut self) -> bool {
        let oldest = |state| {
            let of = self.signals.values().filter(|s| s.state == state);
            of.min_by_key(|s| s.last_seen).map(|s| s.id.clone())
        };
        let id = oldest(State::Resolved).or_else(|| oldest(State::Muted));
        id.is_some_and(|id| self.signals.remove(&id).is_some())
    }
}

fn retry_at(s: &Signal) -> Option<u64> {
    match &s.failing {
        None => Some(s.since),
        Some(f) if f.tries <= RETRIES => Some(f.next_at),
        Some(_) => None,
    }
}

fn overflow(o: Occurrence) -> Occurrence {
    Occurrence {
        source: SourceId(OVERFLOW.0.into()),
        fingerprint: Fingerprint(OVERFLOW.1.into()),
        title: format!("over {CAP} open signals; the latest: {}", o.title),
        ..o
    }
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

mod at {
    use crate::status::rfc3339;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's `with` passes the field by reference"
    )]
    pub fn serialize<S: Serializer>(t: &u64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&rfc3339(*t))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
        let s = String::deserialize(d)?;
        super::unix(&s).ok_or_else(|| D::Error::custom(format!("invalid time {s:?}")))
    }
}

pub(crate) fn unix(s: &str) -> Option<u64> {
    let n = |from: usize, to: usize| s.get(from..to)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (h, mi, sec) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    let t = u64::try_from(days * 86_400 + h * 3600 + mi * 60 + sec).ok()?;
    (rfc3339(t) == s).then_some(t)
}
