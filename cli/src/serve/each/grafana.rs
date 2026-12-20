use super::super::hub::{Hub, Loaded};
use crate::clock::{every, unix_now};
use crate::config::HttpsUrl;
use crate::grafana::{self, Firing};
use crate::net::agent;
use crate::out;
use crate::sources::SourceKind;
use std::thread::{self, Scope};

/// On the hub: one poller per grafana source of `config` whose token is known, each ending with its generation.
pub fn start<'s>(s: &'s Scope<'s, '_>, hub: &'s Hub, config: &Loaded) {
    let Some(signals) = &config.signals else {
        return;
    };
    let generation = config.generation;
    for (id, source) in &signals.sources {
        let SourceKind::Grafana {
            url,
            token,
            every_s,
        } = &source.kind
        else {
            continue;
        };
        let Some(token) = hub.secrets.get(id.as_str(), token) else {
            continue;
        };
        let (id, url, token) = (id.clone(), HttpsUrl(url.0.clone()), token.to_string());
        let every_s = u64::from(*every_s);
        s.spawn(move || {
            let (agent, mut firing, mut failed) = (agent(), None::<Firing>, None::<String>);
            loop {
                let live = hub.config();
                if live.generation != generation {
                    return;
                }
                if firing.is_none() {
                    firing = hub.signals_in(&live, |st| Firing::from_open(st.open(&id)));
                }
                if let Some(f) = firing.as_mut() {
                    match grafana::fetch(&agent, &url, &token) {
                        Ok(alerts) => {
                            failed = None;
                            for o in f.edges(&id, &alerts, unix_now()) {
                                hub.signals_in(&live, |st| st.ingest(o));
                            }
                        }
                        Err(e) if failed.as_ref() != Some(&e) => {
                            out::err(&format!("source {}: grafana: {e}", id.as_str()));
                            failed = Some(e);
                        }
                        Err(_) => {}
                    }
                }
                thread::sleep(every(every_s));
            }
        });
    }
}
