# Flow: a signal's states, when a route fires, who calls whom

## The signal statechart

```mermaid
stateDiagram-v2
    [*] --> New: first occurrence (fires the route)
    New --> Routed: route succeeded
    New --> New: occurrence (count+1) / route failed (retry +1, +5, +30 min)
    New --> Muted: mute
    New --> Resolved: resolve / recovery
    Routed --> Routed: occurrence (count+1, no fire)
    Routed --> Muted: mute
    Routed --> Resolved: resolve / recovery
    Muted --> Muted: occurrence (count+1) / recovery
    Muted --> Routed: unmute, fired before
    Muted --> New: unmute, never fired (fires the route)
    Muted --> Resolved: resolve
    Resolved --> New: occurrence, resolved 15 min ago or more (fires the route)
    Resolved --> Routed: occurrence within 15 min of resolving (flap: count+1, no fire)
    Resolved --> [*]: untouched 30 days, or trimmed past 500
```

| event | from | to | fires |
|---|---|---|---|
| occurrence, key unknown | — | new | yes |
| occurrence | new, routed, muted | same | no (count+1, last_seen, title, detail) |
| occurrence | resolved, `since` ≥ 15 min ago | new | yes |
| occurrence | resolved, `since` < 15 min ago | routed | no |
| recovery (`recovered: true`) | new, routed | resolved | cooee route: one `status: up` event; drover routes: nothing |
| recovery | muted, resolved | same | no |
| route ok | new | routed | — |
| route failed | new | new | retry at +1, +5, +30 min, then wait for the next occurrence |
| `mute` (POST `muted`) | new, routed | muted | no |
| `unmute` (POST `routed`) | muted | routed if `fired`, else new | only when it becomes new |
| `resolve` (POST `resolved`) | new, routed, muted | resolved | no |
| any other POST | — | — | 409, nothing changes |

Rules the table encodes:
- A route fires only on entering `new`. That is the one place `Store::due` looks, so "fire once per episode"
  is a property of the state, not of a flag that could drift.
- A route of `off` is "fired" at once with reference `off`, so its signals sit in `routed`.
- `count` counts occurrences ever, across episodes. Recoveries are not counted.
- A muted signal stays muted through recoveries: the owner said not to hear of it, and only the owner ends that
  (unmute or resolve).
- When a source's route changes in config, open signals keep their state; only a later entry into `new` uses
  the new route.
- The `(beacon, overflow)` signal (past 500 open) follows the same chart.

## Threads on the hub

```
inputs (each its own thread)          hub (serve/hub/signals.rs)         router (serve/once/signals.rs)
  own checks (notifier's Tracker) ─┐
  service tail + heartbeat ────────┼─▶ Hub::occur(o) ─▶ Store::ingest ──▶ wakes ─▶ Store::due
  grafana poll ────────────────────┤        │                                      route::fire (child / channel)
  POST /signals/in/<src> (http) ───┘        │                                      Store::fired
                                            ▼                                      save signals.json (≤ 1 / 10 s)
  POST /signals/<id> (http) ─────▶ Hub::ask(id, Asked) ─▶ Store::set ─▶ publish GET /signals
```

The store sits behind one `Mutex` in the hub; every call holds it for a pure, in-memory step. The router is the
only thread that runs a route, so a slow `drover` or cooee never holds the lock or an HTTP answerer.

## Module boundaries

| module (cli/src) | layer | does | may call |
|---|---|---|---|
| `signal.rs` | lib | `Signal`, `Occurrence`, `Store`: the statechart as pure functions, render and load | `clock`, `status::Rendered`; no I/O |
| `sources.rs` | lib | the `signals` config block and its validation | `config` types |
| `secrets.rs` | lib | the owner-only secrets file loader (`Notify::load` moves onto it) | `std::fs` |
| `service.rs` | lib | `contract.md`: `CrashRecord`, `Tail` (offsets), `Heartbeat` decode | `net`, `signal` (types only) |
| `grafana.rs` | lib | the alerts GET, its decode and fingerprints | `net`, `signal` (types only) |
| `hook.rs` | lib | signature check, body decode into an `Occurrence` | `notify::sign`, `signal` (types only) |
| `route.rs` | lib | `fire(route, signal) -> Result<Fired, String>`: the drover child and the cooee event | `run` (child timeout), `notify::Event` |
| `serve/hub/signals.rs` | serve | `Hub::occur`, `Hub::ask`, the store's mutex and publishing `/signals` | `signal` |
| `serve/once/signals.rs` | serve | the router thread and the save | `route`, `signal`, `state` |
| `serve/each/services.rs`, `serve/each/grafana.rs` | serve | one poller per source, following config reloads | `service` / `grafana`, `Hub::occur` |
| `serve/http.rs` | serve | POST dispatch to `Hub::ask` and `hook` | `hook`, `Hub` |
| `cmd/signals.rs` | cmd | `beacon signals [--json] [--all]`, `mute`, `unmute`, `resolve` | `net`, `config`, `out`; HTTP only |

Enforced: the layers (`lib` ← `serve` ← `cmd`) and the `once::`/`each::` bans already in `.drover/arch.toml`;
the two new bans in `adr.md` (no input or HTTP code names `route::`; `signal.rs` touches no file). Not enforced
by a check, and named so a review can: `cmd/signals.rs` never reads `signals.json`.

App (`app/`):

| file | does | may call |
|---|---|---|
| `BeaconKit/Signals.swift` | `SignalsBody` decode (tolerant), hub URL from the config, `fetch` with ETag, `set(id, state)` | Foundation only |
| `Screens/Signals.swift` | the screen: groups by state, swipe actions, 60 s refresh while open | the model, `BeaconKit`, `Parts/SignalRow` |
| `Parts/SignalRow.swift` | one row from values and closures | nothing (the existing `Model`/`Nav` bans hold) |
| the monitor list screen | the `signals` key with the `new` count, pushes `Signals` on `Nav` | as today |
