use super::super::hub::Hub;
use crate::clock::{every, unix_now};
use crate::out;
use crate::route;
use crate::signal::Store;
use crate::state;
use std::path::Path;
use std::thread::Scope;
use std::time::{Duration, Instant};

const SAVE_EVERY_S: u64 = 10;

/// On the hub: the store loaded from `signals.json`, the router firing each due route, and the save.
pub fn start<'s>(s: &'s Scope<'s, '_>, hub: &'s Hub) {
    let dir = hub.state.as_deref();
    load(hub, dir);
    s.spawn(move || {
        let (mut saved, mut saved_at, mut save_down) = (String::new(), None::<Instant>, false);
        loop {
            load(hub, dir);
            route_due(hub);
            let unsaved = hub.body("/signals").filter(|r| r.etag != saved);
            let mut save_in = None;
            if let (Some(dir), Some(r)) = (dir, unsaved) {
                let wait = saved_at.map_or(Duration::ZERO, |t| {
                    every(SAVE_EVERY_S).saturating_sub(t.elapsed())
                });
                if wait.is_zero() {
                    saved_at = Some(Instant::now());
                    let kept = state::keep_signals(dir, &r.body);
                    if let Err(e) = &kept
                        && !save_down
                    {
                        out::err(&format!("signals.json: {e}"));
                    }
                    save_down = kept.is_err();
                    if save_down {
                        save_in = Some(every(SAVE_EVERY_S));
                    } else {
                        saved = r.etag;
                    }
                } else {
                    save_in = Some(wait);
                }
            }
            let wake_at = hub.signals(|st| st.wake_at()).flatten();
            let route_in = wake_at.map(|at| Duration::from_secs(at.saturating_sub(unix_now())));
            hub.nap(save_in.into_iter().chain(route_in).min());
        }
    });
}

fn load(hub: &Hub, dir: Option<&Path>) {
    if hub.config().signals.is_none() {
        return;
    }
    hub.adopt(|| match dir.map(|d| state::signals(d, Store::load)) {
        Some(Ok(Some(store))) => store,
        Some(Err(e)) => {
            out::err(&format!(
                "signals.json: {e}; renamed signals.json.bad, starting an empty list"
            ));
            Store::default()
        }
        Some(Ok(None)) | None => Store::default(),
    });
}

fn route_due(hub: &Hub) {
    let config = hub.config();
    let Some(signals) = &config.signals else {
        return;
    };
    let now = unix_now();
    let take = |st: &mut Store| {
        st.forget(now);
        let due = st.due(now).into_iter();
        let due = due
            .filter_map(|id| st.get(&id).cloned())
            .collect::<Vec<_>>();
        (due, st.take_recovered())
    };
    let (due, recovered) = hub.signals_in(&config, take).unwrap_or_default();
    for s in due {
        let r = route::fire(&route::of(signals, &s), &s, &hub.name, now, hub.cooee());
        hub.signals_in(&config, |st| st.fired(&s.id, r, unix_now()));
    }
    for s in recovered {
        route::recovered(&route::of(signals, &s), &s, &hub.name, hub.cooee());
    }
}
