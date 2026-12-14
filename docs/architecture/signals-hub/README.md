## Summary

Decision: One `beacon serve`, the host named as the hub in the config (the Mini), keeps a single list of signals. Each signal is one problem, counted each time it happens again, and moves between new, routed, muted and resolved. Four inputs feed the list: beacon's own checks, the logs and `/status` of local services, a Grafana pull and a signed webhook. Any input never sends anything itself. The hub fires a signal's route once, when the signal is new or reopened. The route is `drover signal` into the repo's desk thread (the default), the same command with drover's flag that files an issue, or beacon's existing signed cooee webhook. Nothing listens outside the tailnet, and no new crate is added.

Slices: (1) the store, `/signals`, own checks and the cooee route; (2) the drover routes; (3) service heartbeats; (4) service crash lines; (5) the Grafana pull and the secrets file; (6) the signed webhook; (7) `beacon signals`; (8) the app's Signals screen.

Open questions: (1) The app has no tab bar, so I made Signals a screen opened from the monitor list, not a tab. Is a real tab bar wanted? That would go to design. (2) Muting or resolving from the app or CLI needs no secret, only the tailnet, as `/status` does today. Is that acceptable?

# Signals hub (issue #213)

Read in this order:

1. [`usage.md`](usage.md): how the callers read: `beacon signals`, the app's screen, the config an owner writes,
   and how a local tool pushes to the webhook.
2. [`adr.md`](adr.md): the question, decisions S1–S9, the options turned down, the consequences and the
   `.drover/arch.toml` lines.
3. [`shapes.md`](shapes.md): the signal record, its store, `GET /signals`, the config keys, the Rust types.
4. [`contract.md`](contract.md): the local-service contract (crash JSON lines, the `/status` heartbeat).
   drover, shed and cooee-server adopt it as written. It is a standalone page so they can link to it.
5. [`flow.md`](flow.md): the signal statechart, when a route fires, and the module boundaries.

This folder amends D3 (serve accepts POSTs on two paths) and the notifier of `../beacon/adr.md`. It does not
change the other decisions.

## Slices: the follow-up issues to file, in order

Each slice is one issue. Slice 1 comes first. Slices 2 to 6 depend only on slice 1. Slice 6 also needs
slice 5's secrets file. Slice 8 needs slice 7's endpoint, which slice 1 already serves, and a design.

1. **Store, `/signals`, own checks, cooee route.** `sources.rs` holds every source kind and route, all
   validated in this slice, so later slices never touch `config.rs`. Also: `signal.rs` (the record, the
   store, the state machine), `state::signals`/`keep_signals` and the trim that spares `signals.json`,
   `serve/hub/signals.rs`, `serve/once/signals.rs`, the POST dispatch in `serve/http.rs` (all of
   `POST /signals/<id>` and a 404 stub for `/signals/in/`), `route.rs` with the cooee route, and the
   notifier rewired so that Tracker events go through the store. A config with no `signals` block
   behaves exactly as today (S8). Also `signals.md` in `docs` and the budget test.
2. **Routes `desk` and `issue`.** `route.rs` runs `drover signal`. This one is blocked on drover#3016:
   queue it `block --on drover#3016`.
3. **Service heartbeats** (`service.rs`'s `Heartbeat`, `serve/each/services.rs`): `svc-<id>` rows in
   `/status`, with restart detection.
4. **Service crash lines** (`service.rs`'s `Tail` and `CrashRecord`): the tail state under
   `~/.local/state/beacon/tail/`.
5. **Grafana pull** (`grafana.rs`, `serve/each/grafana.rs`) and the secrets file (`secrets.rs`, with
   `Notify::load` moved onto the same loader).
6. **Signed webhook** (`hook.rs`, `POST /signals/in/<source>`) and the listen-address guard.
7. **`beacon signals`** (`cmd/signals.rs`): the list, plus `mute`, `unmute` and `resolve`.
8. **App Signals screen**, queued `--design`: `BeaconKit/Signals.swift`, `Screens/Signals.swift`,
   `Parts/SignalRow.swift`, and a key on the monitor list.

To file in other repos when slice 4 merges, so they adopt `contract.md`: shed (crash lines plus `/status`)
and cooee-server (the same). drover#3016 already plans the drover side.
