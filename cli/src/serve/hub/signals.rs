use super::{Hub, Loaded, lock};
use crate::clock::unix_now;
use crate::notify::Event;
use crate::signal::{Asked, Fingerprint, Occurrence, Refused, RouteKind, SignalId, State, Store};
use crate::status::Rendered;
use serde::Deserialize;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

/// The hub's signals: the store once loaded on the hub, and the router's wake-up.
pub struct Held {
    store: Mutex<Option<Store>>,
    nudge: Sender<()>,
    nudged: Mutex<Receiver<()>>,
}

impl Held {
    pub fn new() -> Held {
        let (nudge, nudged) = mpsc::channel();
        let (store, nudged) = (Mutex::default(), Mutex::new(nudged));
        Held {
            store,
            nudge,
            nudged,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    state: State,
}

impl Hub {
    /// Runs `f` on the store while `config` makes this host the hub; publishes `/signals` and wakes the router on a change.
    pub fn signals_in<T>(&self, config: &Loaded, f: impl FnOnce(&mut Store) -> T) -> Option<T> {
        config.signals.as_ref()?;
        let mut held = lock(&self.signals.store);
        let store = held.as_mut()?;
        let t = f(store);
        let now = store.render(&self.name);
        if self.body("/signals").is_none_or(|r| r.etag != now.etag) {
            self.publish("/signals", now);
            self.signals.nudge.send(()).ok();
        }
        Some(t)
    }

    /// `signals_in` with the live config.
    pub fn signals<T>(&self, f: impl FnOnce(&mut Store) -> T) -> Option<T> {
        self.signals_in(&self.config(), f)
    }

    /// Holds the store `load` gives unless one is held; the router calls it once this host is the hub.
    pub fn adopt(&self, load: impl FnOnce() -> Store) {
        lock(&self.signals.store).get_or_insert_with(load);
        self.signals(|_| ());
    }

    /// Wakes the router.
    pub fn nudge(&self) {
        self.signals.nudge.send(()).ok();
    }

    /// The router's sleep: until `wait` passes or a change wakes it; forever with `None`.
    pub fn nap(&self, wait: Option<Duration>) {
        let rx = lock(&self.signals.nudged);
        match wait {
            Some(w) => rx.recv_timeout(w).ok(),
            None => rx.recv().ok(),
        };
        while rx.try_recv().is_ok() {}
    }

    /// The notifier's channel for the cooee route; `None` without `--notify`.
    pub fn cooee(&self) -> Option<&Sender<Event>> {
        self.notifier.as_ref().map(|n| &n.events)
    }

    /// A tracked check or host change: an occurrence of the `checks` source, sent on as today unless it routes elsewhere.
    pub fn change(&self, config: &Loaded, e: Event) {
        let checks = config.signals.as_ref().and_then(|s| s.checks());
        let (Some((source, route)), Some((fingerprint, recovered, message))) = (checks, e.change())
        else {
            return self.send(e);
        };
        let o = Occurrence {
            source: source.clone(),
            fingerprint: Fingerprint::cut(&fingerprint),
            title: format!("{fingerprint}: {message}"),
            detail: message.into(),
            at: unix_now(),
            recovered,
        };
        let ingested = self.signals_in(config, |s| s.ingest(o));
        if route == RouteKind::Cooee || ingested.is_none() {
            self.send(e);
        }
    }

    /// The answer to `POST /signals/<id>` with `body`, `None` when unreadable or over 1 KiB.
    pub fn ask(&self, id: &str, body: Option<&[u8]>) -> (u16, Option<Rendered>) {
        let config = self.config();
        if config.signals.is_none() {
            return (404, None);
        }
        let asked = body.and_then(|b| serde_json::from_slice::<Ask>(b).ok());
        let asked = match asked.map(|a| a.state) {
            Some(State::Muted) => Asked::Mute,
            Some(State::Routed) => Asked::Unmute,
            Some(State::Resolved) => Asked::Resolve,
            Some(State::New) | None => {
                let want = "want {\"state\": \"muted\" | \"routed\" | \"resolved\"}";
                return (400, Some(error(want)));
            }
        };
        let id = SignalId::try_from(id.to_string());
        let set = |s: &mut Store| {
            let id = id.map_err(|_| Refused::Unknown)?;
            s.set(&id, asked, unix_now()).map(Rendered::json)
        };
        match self.signals_in(&config, set) {
            Some(Ok(r)) => (200, Some(r)),
            None | Some(Err(Refused::Unknown)) => (404, None),
            Some(Err(e)) => (409, Some(error(&e.to_string()))),
        }
    }
}

pub(super) fn error(why: &str) -> Rendered {
    Rendered::json(&serde_json::json!({ "error": why }))
}
