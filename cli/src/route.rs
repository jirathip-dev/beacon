use crate::clock::every;
use crate::notify::Event;
use crate::probe;
use crate::signal::{Fired, RouteKind, Signal};
use crate::sources::{FleetName, Signals, SourceKind};
use crate::status::Status;
use std::sync::mpsc::Sender;

const DROVER_S: u64 = 30;

/// Where a signal goes: its route, its drover fleet, and whether its source's events reach cooee on their own (own checks).
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub kind: RouteKind,
    pub passthrough: bool,
    pub fleet: Option<FleetName>,
}

/// The route of `s`'s source in `config`; the block's route for a source no longer configured or the overflow signal.
pub fn of(config: &Signals, s: &Signal) -> Route {
    let source = config.sources.get(&s.source).filter(|_| !s.is_overflow());
    let kind = source.map_or(config.route, |src| config.route_of(src));
    let own = source.is_some_and(|src| matches!(src.kind, SourceKind::Checks));
    let fleet = source
        .and_then(|src| src.fleet.as_ref())
        .or(config.fleet.as_ref());
    Route {
        kind,
        passthrough: own && kind == RouteKind::Cooee,
        fleet: fleet.cloned(),
    }
}

/// Fires `route` for `s` from `host` at `now`; `cooee` is the notifier's channel, `None` without `--notify`.
pub fn fire(
    route: &Route,
    s: &Signal,
    host: &str,
    now: u64,
    cooee: Option<&Sender<Event>>,
) -> Result<Fired, String> {
    let fired = |reference: &str| {
        let (route, reference) = (route.kind, reference.into());
        Ok(Fired {
            route,
            at: now,
            reference,
        })
    };
    match route.kind {
        RouteKind::Off => fired("off"),
        RouteKind::Cooee => {
            let tx = cooee.ok_or("the cooee route needs serve --notify")?;
            if !route.passthrough {
                tx.send(event(s, host, Status::Down))
                    .map_err(|e| e.to_string())?;
            }
            fired("cooee")
        }
        RouteKind::Desk | RouteKind::Issue => {
            let fleet = route
                .fleet
                .as_ref()
                .ok_or("a desk or issue route needs a fleet")?;
            fired(&drover(route.kind, fleet, s)?)
        }
    }
}

fn drover(kind: RouteKind, fleet: &FleetName, s: &Signal) -> Result<String, String> {
    let text = match s.detail.as_str() {
        "" => s.title.clone(),
        detail => format!("{}\n\n{detail}", s.title),
    };
    let mut args = vec!["signal", fleet.0.as_str(), "--source", s.source.as_str()];
    args.extend(["--key", s.id.as_str(), "--text", &text]);
    if kind == RouteKind::Issue {
        args.push("--issue");
    }
    probe::first_line("drover", &args, every(DROVER_S))
}

/// A fired signal resolved by a recovery: one `status: up` event on the cooee route, nothing on the others.
pub fn recovered(route: &Route, s: &Signal, host: &str, cooee: Option<&Sender<Event>>) {
    if route.kind == RouteKind::Cooee
        && !route.passthrough
        && let Some(tx) = cooee
    {
        tx.send(event(s, host, Status::Up)).ok();
    }
}

fn event(s: &Signal, host: &str, status: Status) -> Event {
    let check = format!("{}/{}", s.source.as_str(), s.fingerprint.as_str());
    Event::signal(host, &check, status, &s.title)
}
