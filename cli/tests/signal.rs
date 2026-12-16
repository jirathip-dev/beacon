use beacon::config;
use beacon::route::{self, Route};
use beacon::signal::{
    Asked, CAP, Fingerprint, Fired, KEEP_S, Occurrence, Refused, RouteKind, Signal, SignalId,
    SourceId, State, Store,
};
use serde_json::{Value, json};
use std::sync::mpsc;

const T: u64 = 1_800_000_000;
const MIN: u64 = 60;

fn occ(fp: &str, at: u64) -> Occurrence {
    Occurrence {
        source: SourceId::try_from("grafana".to_string()).unwrap(),
        fingerprint: Fingerprint::try_from(fp.to_string()).unwrap(),
        title: format!("{fp} firing"),
        detail: "detail".into(),
        at,
        recovered: false,
    }
}

fn up(fp: &str, at: u64) -> Occurrence {
    Occurrence {
        recovered: true,
        ..occ(fp, at)
    }
}

fn desk(at: u64) -> Fired {
    Fired {
        route: RouteKind::Desk,
        at,
        reference: "desk t1".into(),
    }
}

fn get(st: &Store, id: &SignalId) -> Signal {
    st.get(id).unwrap().clone()
}

fn count(st: &Store) -> usize {
    let body: Value = serde_json::from_slice(&st.render("h").body).unwrap();
    body["signals"].as_array().unwrap().len()
}

fn routed(st: &mut Store, fp: &str) -> SignalId {
    let id = st.ingest(occ(fp, T)).unwrap();
    st.fired(&id, Ok(desk(T)), T);
    id
}

#[test]
fn an_unknown_key_opens_a_new_signal_that_is_due_at_once() {
    let mut st = Store::default();
    let id = st.ingest(occ("a", T)).unwrap();
    let s = get(&st, &id);
    assert_eq!(
        (s.state, s.count, s.first_seen, s.since),
        (State::New, 1, T, T)
    );
    assert_eq!(id.as_str().len(), 16);
    assert_eq!(st.due(T), vec![id]);
}

#[test]
fn an_occurrence_on_new_routed_or_muted_counts_and_never_fires_again() {
    let mut st = Store::default();
    let id = routed(&mut st, "a");
    let mut o = occ("a", T + 5);
    o.title = "newer title".into();
    st.ingest(o);
    let s = get(&st, &id);
    assert_eq!((s.state, s.count, s.last_seen), (State::Routed, 2, T + 5));
    assert_eq!(s.title, "newer title");
    st.set(&id, Asked::Mute, T + 6).unwrap();
    st.ingest(occ("a", T + 7));
    assert_eq!(
        (get(&st, &id).state, get(&st, &id).count),
        (State::Muted, 3)
    );
    let fresh = st.ingest(occ("b", T)).unwrap();
    st.ingest(occ("b", T + 1));
    assert_eq!(
        (get(&st, &fresh).state, get(&st, &fresh).count),
        (State::New, 2)
    );
    assert_eq!(st.due(T + 10), vec![fresh]);
}

#[test]
fn an_occurrence_15_min_or_more_after_resolving_reopens_as_new_and_fires() {
    let mut st = Store::default();
    let id = routed(&mut st, "a");
    st.set(&id, Asked::Resolve, T).unwrap();
    st.ingest(occ("a", T + 15 * MIN));
    let s = get(&st, &id);
    assert_eq!((s.state, s.since, s.count), (State::New, T + 15 * MIN, 2));
    assert_eq!(st.due(T + 15 * MIN), vec![id]);
}

#[test]
fn an_occurrence_within_15_min_of_resolving_is_a_flap_back_to_routed_without_firing() {
    let mut st = Store::default();
    let id = routed(&mut st, "a");
    st.set(&id, Asked::Resolve, T).unwrap();
    st.ingest(occ("a", T + 15 * MIN - 1));
    let s = get(&st, &id);
    assert_eq!((s.state, s.count), (State::Routed, 2));
    assert_eq!(st.due(T + 15 * MIN), vec![]);
}

#[test]
fn a_recovery_resolves_new_or_routed_and_only_a_fired_one_is_announced() {
    let mut st = Store::default();
    let fired = routed(&mut st, "a");
    let unfired = st.ingest(occ("b", T)).unwrap();
    assert_eq!(st.ingest(up("a", T + 1)), Some(fired.clone()));
    assert_eq!(st.ingest(up("b", T + 1)), Some(unfired.clone()));
    assert_eq!(get(&st, &fired).state, State::Resolved);
    assert_eq!(get(&st, &unfired).state, State::Resolved);
    assert_eq!(get(&st, &fired).count, 1, "a recovery is not counted");
    let announced: Vec<_> = st.take_recovered().into_iter().map(|s| s.id).collect();
    assert_eq!(announced, vec![fired]);
    assert_eq!(st.take_recovered(), vec![]);
}

#[test]
fn a_recovery_leaves_muted_and_resolved_as_they_are_and_an_unknown_key_unopened() {
    let mut st = Store::default();
    let muted = routed(&mut st, "a");
    st.set(&muted, Asked::Mute, T).unwrap();
    let resolved = routed(&mut st, "b");
    st.set(&resolved, Asked::Resolve, T).unwrap();
    assert_eq!(st.ingest(up("a", T + 1)), None);
    assert_eq!(st.ingest(up("b", T + 1)), None);
    assert_eq!(st.ingest(up("never", T + 1)), None);
    assert_eq!(get(&st, &muted).state, State::Muted);
    assert_eq!(get(&st, &resolved).since, T);
    assert_eq!(count(&st), 2);
}

#[test]
fn a_route_that_works_moves_new_to_routed() {
    let mut st = Store::default();
    let id = st.ingest(occ("a", T)).unwrap();
    st.fired(&id, Ok(desk(T + 1)), T + 1);
    let s = get(&st, &id);
    assert_eq!((s.state, s.since), (State::Routed, T + 1));
    assert_eq!(s.fired.unwrap().reference, "desk t1");
    assert_eq!(st.due(T + 99), vec![]);
}

#[test]
fn a_failing_route_retries_at_1_5_and_30_min_then_waits_for_the_next_occurrence() {
    let mut st = Store::default();
    let id = st.ingest(occ("a", T)).unwrap();
    let mut now = T;
    for wait in [MIN, 5 * MIN, 30 * MIN] {
        st.fired(&id, Err("drover: exit 1".into()), now);
        let f = get(&st, &id).failing.unwrap();
        assert_eq!(
            (f.next_at, f.error.as_str()),
            (now + wait, "drover: exit 1")
        );
        assert_eq!(st.due(now + wait - 1), vec![]);
        assert_eq!(st.wake_at(), Some(now + wait));
        now += wait;
        assert_eq!(st.due(now), vec![id.clone()]);
    }
    st.fired(&id, Err("drover: exit 1".into()), now);
    let s = get(&st, &id);
    assert_eq!((s.state, s.failing.unwrap().tries), (State::New, 4));
    assert_eq!(st.due(now + 86_400), vec![], "waits after 3 retries");
    assert_eq!(st.wake_at(), None);
    st.ingest(occ("a", now + 100));
    assert_eq!(st.due(now + 100), vec![id.clone()]);
    st.fired(&id, Ok(desk(now + 101)), now + 101);
    assert_eq!(get(&st, &id).failing, None);
}

#[test]
fn mute_unmute_and_resolve_follow_the_chart() {
    let mut st = Store::default();
    let id = routed(&mut st, "a");
    assert_eq!(st.set(&id, Asked::Mute, T + 1).unwrap().state, State::Muted);
    assert_eq!(
        st.set(&id, Asked::Unmute, T + 2).unwrap().state,
        State::Routed
    );
    assert_eq!(st.set(&id, Asked::Resolve, T + 3).unwrap().since, T + 3);
    let never = st.ingest(occ("b", T)).unwrap();
    st.set(&never, Asked::Mute, T).unwrap();
    assert_eq!(
        st.set(&never, Asked::Unmute, T + 4).unwrap().state,
        State::New
    );
    assert_eq!(
        st.due(T + 4),
        vec![never.clone()],
        "an unmute that makes it new fires"
    );
    st.set(&never, Asked::Mute, T + 5).unwrap();
    assert_eq!(
        st.set(&never, Asked::Resolve, T + 6).unwrap().state,
        State::Resolved
    );
}

#[test]
fn any_other_move_is_refused_and_changes_nothing() {
    let mut st = Store::default();
    let id = routed(&mut st, "a");
    let before = get(&st, &id);
    let refused = st.set(&id, Asked::Unmute, T + 1).unwrap_err();
    assert_eq!(refused, Refused::Move(State::Routed, Asked::Unmute));
    assert_eq!(refused.to_string(), "cannot unmute a routed signal");
    st.set(&id, Asked::Resolve, T + 2).unwrap();
    for asked in [Asked::Mute, Asked::Unmute, Asked::Resolve] {
        assert!(st.set(&id, asked, T + 3).is_err());
    }
    assert_eq!(get(&st, &id).since, T + 2);
    assert_ne!(get(&st, &id), before);
    let unknown = SignalId::try_from("0000000000000000".to_string()).unwrap();
    assert_eq!(st.set(&unknown, Asked::Mute, T), Err(Refused::Unknown));
}

#[test]
fn past_500_the_oldest_resolved_go_first_then_the_oldest_muted() {
    let mut st = Store::default();
    let resolved = routed(&mut st, "old-resolved");
    st.set(&resolved, Asked::Resolve, T).unwrap();
    let muted = routed(&mut st, "old-muted");
    st.set(&muted, Asked::Mute, T).unwrap();
    for i in 2..CAP {
        st.ingest(occ(&format!("k{i}"), T + 10));
    }
    assert_eq!(count(&st), CAP);
    let first = st.ingest(occ("fresh-1", T + 20)).unwrap();
    assert_eq!(count(&st), CAP);
    assert!(st.get(&resolved).is_none() && st.get(&muted).is_some());
    let second = st.ingest(occ("fresh-2", T + 20)).unwrap();
    assert!(st.get(&muted).is_none());
    assert_eq!(get(&st, &first).state, State::New);
    assert_eq!(get(&st, &second).state, State::New);
}

#[test]
fn when_500_are_open_fresh_keys_count_into_the_one_overflow_signal() {
    let mut st = Store::default();
    for i in 0..CAP {
        st.ingest(occ(&format!("k{i}"), T));
    }
    let a = st.ingest(occ("fresh-1", T + 1)).unwrap();
    let b = st.ingest(occ("fresh-2", T + 2)).unwrap();
    assert_eq!(a, b);
    let s = get(&st, &a);
    assert!(s.is_overflow());
    assert_eq!(
        (s.source.as_str(), s.fingerprint.as_str()),
        ("beacon", "overflow")
    );
    assert_eq!((s.state, s.count), (State::New, 2));
    assert!(s.title.contains("fresh-2"), "{}", s.title);
    assert_eq!(count(&st), CAP + 1);
}

#[test]
fn a_resolved_signal_untouched_30_days_is_dropped() {
    let mut st = Store::default();
    let id = routed(&mut st, "a");
    let open = routed(&mut st, "b");
    st.set(&id, Asked::Resolve, T).unwrap();
    assert_eq!(st.wake_at(), Some(T + KEEP_S));
    assert!(!st.forget(T + KEEP_S - 1));
    assert!(st.forget(T + KEEP_S));
    assert!(st.get(&id).is_none() && st.get(&open).is_some());
}

#[test]
fn the_body_is_shapes_md_newest_first_and_loads_back() {
    let mut st = Store::default();
    let old = routed(&mut st, "old");
    st.ingest(occ("new", T + 60));
    let body: Value = serde_json::from_slice(&st.render("mini").body).unwrap();
    assert_eq!(
        (body["version"].clone(), body["hub"].clone()),
        (json!(1), json!("mini"))
    );
    let s = &body["signals"][1];
    assert_eq!(s["id"], old.as_str());
    assert_eq!(s["first_seen"], "2027-01-15T08:00:00Z");
    assert_eq!(s["state"], "routed");
    assert_eq!(
        s["fired"],
        json!({ "route": "desk", "at": "2027-01-15T08:00:00Z", "reference": "desk t1" })
    );
    assert_eq!(s["failing"], Value::Null);
    assert_eq!(body["signals"][0]["fingerprint"], "new");
    let again = Store::load(&st.render("mini").body).unwrap();
    assert_eq!(again.render("mini").etag, st.render("mini").etag);
    let mut forged = body.clone();
    forged["signals"][0]["id"] = json!("0000000000000000");
    assert!(Store::load(forged.to_string().as_bytes()).is_err());
    assert!(Store::load(b"{").is_err());
}

#[test]
fn the_cooee_route_sends_one_signal_event_and_off_fires_at_once() {
    let mut st = Store::default();
    let id = st.ingest(occ("HighLatency", T)).unwrap();
    let s = get(&st, &id);
    let (tx, rx) = mpsc::channel();
    let cooee = Route {
        kind: RouteKind::Cooee,
        passthrough: false,
        fleet: None,
    };
    let fired = route::fire(&cooee, &s, "mini", T, Some(&tx)).unwrap();
    assert_eq!(
        (fired.route, fired.reference.as_str()),
        (RouteKind::Cooee, "cooee")
    );
    let e = serde_json::to_value(rx.try_recv().unwrap()).unwrap();
    assert_eq!(
        (
            &e["kind"],
            &e["host"],
            &e["check"],
            &e["status"],
            &e["message"]
        ),
        (
            &json!("signal"),
            &json!("mini"),
            &json!("grafana/HighLatency"),
            &json!("down"),
            &json!("HighLatency firing")
        )
    );
    route::recovered(&cooee, &s, "mini", Some(&tx));
    assert_eq!(
        serde_json::to_value(rx.try_recv().unwrap()).unwrap()["status"],
        "up"
    );
    let own = Route {
        kind: RouteKind::Cooee,
        passthrough: true,
        fleet: None,
    };
    route::fire(&own, &s, "mini", T, Some(&tx)).unwrap();
    route::recovered(&own, &s, "mini", Some(&tx));
    assert!(
        rx.try_recv().is_err(),
        "own checks' events already went out"
    );
    let err = route::fire(&cooee, &s, "mini", T, None).unwrap_err();
    assert!(err.contains("--notify"), "{err}");
    let off = Route {
        kind: RouteKind::Off,
        passthrough: false,
        fleet: None,
    };
    assert_eq!(
        route::fire(&off, &s, "mini", T, None).unwrap().reference,
        "off"
    );
}

#[test]
fn a_source_routes_by_its_own_route_else_the_blocks_and_own_checks_routed_cooee_pass_through() {
    let config = config::parse(
        &json!({ "version": 1, "monitors": [], "hosts": { "mini": { "url": "https://m/status", "checks": [] } },
            "signals": { "hub": "mini", "route": "off", "sources": {
                "beacon": { "kind": "checks", "route": "cooee" },
                "grafana": { "kind": "grafana", "url": "https://g", "token": "T" } } } })
        .to_string(),
    )
    .unwrap();
    let signals = config.signals.unwrap();
    let mut st = Store::default();
    let g = st.ingest(occ("x", T)).unwrap();
    let mut own = occ("box/disk", T);
    own.source = SourceId::try_from("beacon".to_string()).unwrap();
    let own = st.ingest(own).unwrap();
    assert_eq!(
        route::of(&signals, &get(&st, &g)),
        Route {
            kind: RouteKind::Off,
            passthrough: false,
            fleet: None,
        }
    );
    assert_eq!(
        route::of(&signals, &get(&st, &own)),
        Route {
            kind: RouteKind::Cooee,
            passthrough: true,
            fleet: None,
        }
    );
}
