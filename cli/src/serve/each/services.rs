use super::super::hub::{Hub, Loaded};
use crate::clock::{every, unix_now};
use crate::out;
use crate::service::{EVERY_S, Tail};
use crate::sources::SourceKind;
use std::path::PathBuf;
use std::thread::{self, Scope};

/// On the hub: one thread per `service` source with a `log`, tailing it until the config changes.
pub fn start<'s>(s: &'s Scope<'s, '_>, hub: &'s Hub, config: &Loaded) {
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
