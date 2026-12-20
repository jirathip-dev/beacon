use super::super::hub::{Hub, Loaded, Of};
use crate::clock::{every, unix_now};
use crate::net::agent;
use crate::out;
use crate::service::{self, EVERY_S, RESTART, Restarts, Tail};
use crate::sources::{Signals, SourceKind};
use crate::status::Status;
use std::path::PathBuf;
use std::thread::{self, Scope};

const HEARTBEAT_S: u64 = 60;

/// On the hub: the log tails and the `/status` pollers of `service` sources, each ending with its generation.
pub fn start<'s>(s: &'s Scope<'s, '_>, hub: &'s Hub, config: &Loaded) {
    tails(s, hub, config);
    heartbeats(s, hub, config);
}

fn heartbeats<'s>(s: &'s Scope<'s, '_>, hub: &'s Hub, config: &Loaded) {
    let generation = config.generation;
    for (source, url, id) in config.signals.iter().flat_map(Signals::heartbeats) {
        s.spawn(move || {
            let (agent, mut restarts) = (agent(), Restarts::default());
            loop {
                let (status, message) = match service::poll(&agent, &url.0) {
                    Ok(beat) => {
                        hub.signals(|store| {
                            let since = |last| store.seen_since(&source, RESTART, last);
                            let o = restarts.seen(&source, &beat, unix_now(), since);
                            o.map(|o| store.ingest(o))
                        });
                        beat.verdict()
                    }
                    Err(why) => (Status::Down, why),
                };
                if !hub.report(generation, Of::Check(&id), status, message) {
                    return;
                }
                thread::sleep(every(HEARTBEAT_S));
            }
        });
    }
}

fn tails<'s>(s: &'s Scope<'s, '_>, hub: &'s Hub, config: &Loaded) {
    let (Some(signals), Some(state)) = (&config.signals, &hub.state) else {
        return;
    };
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let generation = config.generation;
    for (id, source) in &signals.sources {
        let SourceKind::Service { log: Some(log), .. } = &source.kind else {
            continue;
        };
        let log = log
            .0
            .strip_prefix("~/")
            .map_or(PathBuf::from(&log.0), |l| home.join(l));
        let (id, state) = (id.clone(), state.clone());
        s.spawn(move || {
            let mut tail = None;
            loop {
                thread::sleep(every(EVERY_S));
                let config = hub.config();
                if config.generation != generation {
                    return;
                }
                let tail = tail.get_or_insert_with(|| Tail::open(&state, id.clone(), log.clone()));
                let polled = tail.poll(unix_now());
                if let Some(w) = polled.warning {
                    out::err(&w);
                }
                for o in polled.occurrences {
                    hub.signals_in(&config, |st| st.ingest(o));
                }
            }
        });
    }
}
