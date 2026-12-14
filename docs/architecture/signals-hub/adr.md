## Summary

Decision: One `beacon serve`, the host named as the hub in the config (the Mini), keeps a single list of signals. Each signal is one problem, counted each time it happens again, and moves between new, routed, muted and resolved. Four inputs feed the list: beacon's own checks, the logs and `/status` of local services, a Grafana pull and a signed webhook. Inputs never send anything themselves. The hub fires a signal's route once, when the signal is new or reopened. The route is `drover signal` into the repo's desk thread (the default), the same command with drover's flag that files an issue, or beacon's existing signed cooee webhook. Nothing listens outside the tailnet, and no new crate is added.

Slices: (1) the store, `/signals`, own checks and the cooee route; (2) the drover routes; (3) service heartbeats; (4) service crash lines; (5) the Grafana pull and the secrets file; (6) the signed webhook; (7) `beacon signals`; (8) the app's Signals screen.

Open questions: (1) The app has no tab bar, so I made Signals a screen opened from the monitor list, not a tab. Is a real tab bar wanted? That would go to design. (2) Muting or resolving from the app or CLI needs no secret, only the tailnet, as `/status` does today. Is that acceptable?

# ADR S: beacon as the thin signals hub (#213)

Status: proposed. It continues D1–D12 (`../beacon/adr.md`, `../jobs/adr.md`) in its own folder, so the shared
ADR is not edited. It amends D3 (serve answers POSTs on two paths) and D11 (the notifier's events pass through
the store). Read `usage.md` first, then this, then `shapes.md`, `contract.md` and `flow.md`.

## Question

Signals (alerts from internet services, local services' crashes and health, beacon's own checks) have no single
place to land. The owner decided (2026-12-14) that beacon is the thin hub, with no public edge in v1, and that
drover only ever receives issues: through its desk thread, or a cooee agent using drover. Left to decide: where
the list lives and who writes it; what one signal is; how each input reaches the hub without a public port; when
a route fires and how often; how a local service reports without linking beacon; and how the CLI and the app
read and change the list.

## Decisions

### S1 One hub, one writer: the host named by `signals.hub`

Only the serve whose host is `signals.hub` runs the inputs, keeps the store, fires routes and answers
`/signals`. Every other serve is unchanged and 404s those paths. One writer means no lock file, no merge and
no duplicate routing. The Mini is already the only notifier (D11), so the hub sits where the notifier sits.
Turned down:
- Every serve keeps its own list and the app merges them. Each host would route its own signals, so one
  Grafana alert pulled by two hosts would fire twice, and the app would merge N lists.
- A separate `beacon hub` process. A second launchd job, a second port and a second config path for what is
  one more thread in serve.

### S2 A signal is `(source, fingerprint)`; inputs hand the hub occurrences, never "still bad"

The dedup key is the configured source id plus a fingerprint the input derives (`shapes.md`). Its id is 16 hex
of SHA-256 over the two, so it is URL-safe and stable across restarts. Every input reports edges only: an
`Occurrence` is "this happened (again)" or "this recovered". A poller (heartbeat, Grafana) remembers its last
poll in memory and reports only changes, so `count` counts problems, not polls. Turned down: inputs write the
store directly (four writers, and a slow input would hold the lock others need), and a free-form key from the
input (a webhook could then collide with a check's signal).

### S3 Storage: one JSON file that is the `GET /signals` body

`~/.local/state/beacon/signals.json`, written atomically at most every 10 s and only when the ETag changed. It
is the response body, so saving is one write of bytes serve already has, and loading is one decode. Bounded at
500 signals (`shapes.md`). Turned down: an append-only event log (needs compaction, and nothing reads the
history of a signal), and SQLite (a new crate, against beacon's bar).

### S4 Routes fire on entering `new`, once; the store, not the route, deduplicates

A route fires when a signal enters `new`: first seen, or reopened after `resolved` (`flow.md`). Further
occurrences only count. A muted signal never fires. A reopen within 15 min of its resolve goes back to
`routed` silently, so a flapping source fires once, not every flap. A failed route retries at +1, +5 and
+30 min, then waits for the next occurrence; its error shows on the signal (`failing`). Because the store fires
each key once per episode, the routes need no state of their own. `drover issue` also passes the key, so
drover can refuse a second issue for it even after beacon's file is lost. Turned down: re-firing every N hours
while routed (that is what D11's reminders do for the cooee route already, and a desk thread should get one
message per problem), and leaving dedup to each route (three implementations of one rule).

### S5 Three routes, one per source, switchable in config

| route | what it runs | what it is for |
|---|---|---|
| `desk` (default) | `drover signal <fleet> --key <id> --title <t> --body-file <f>` | the repo's desk thread decides |
| `issue` | the same with `--issue` | file an issue straight away, deduplicated by `--key` |
| `cooee` | the notifier's channel: one `"kind":"signal"` event | a cooee routine reacts |
| `off` | nothing | listed only |

The drover routes run the `drover` on serve's `PATH` as a child process with a 30 s timeout; exit 0 is fired,
and the first stdout line (`desk t475`, `beacon#231`) is kept as `fired.reference`. drover#3016 owns the
command; its exact flags are slice 2's to match, and only `route.rs` changes if they differ. The cooee route
reuses D11's channel, so it gets the batching, signing and retries that exist. Turned down: calling drover's
HTTP API (drover's CLI is its contract for agents and tools, and `drover serve` may not run), and a route list
per source (one route keeps "who acts on this" a single answer; a cooee agent can call drover itself, which is
the stated end goal).

### S6 Inputs: own checks, a log and heartbeat contract, a Grafana pull, a signed webhook

- **Own checks.** D11's `Tracker` already debounces each check, host and rule into `up`/`down` changes. The
  notifier hands each change to the store as an occurrence (`<host>/<check>`, `down` an occurrence, `up` a
  recovery). Nothing new is probed.
- **Local services.** `contract.md`: crash/panic/error JSON lines in the service's own log, which the hub
  tails, and a loopback `GET /status` heartbeat it polls. The service never calls beacon and links nothing, so
  drover, shed and cooee-server adopt it with a panic hook and one route. Turned down: services POST to the
  webhook (a dying process cannot be trusted to send, and every service would need the secret), and syslog or
  the unified log (different per OS, and `log stream` is a long-lived child that costs CPU).
- **Grafana pull.** `GET <url>/api/prometheus/grafana/api/v1/alerts` every `every_s` (default 60) with
  `Authorization: Bearer <token>`, the token from the secrets file. Each firing alert is fingerprinted by its
  `alertname` plus its sorted labels; newly firing is an occurrence, gone or `inactive` is a recovery. The
  first poll after start compares with the store's open signals for the source, so a restart neither misses
  nor double-counts. It is outbound only: no public port, no Grafana contact point. Turned down: a Grafana
  webhook contact point (Grafana Cloud would need a public URL), and Alertmanager's API (not every stack runs
  one; Grafana-managed alerts are the common case).
- **Signed webhook.** `POST /signals/in/<source>` on serve's own listener, so it is exactly as reachable as
  `/status` today: `127.0.0.1:7878` behind `tailscale serve` (D3). The signature is D11's
  (`X-Signature-256`, HMAC-SHA256 over the body) with one secret per `hook` source, and the body's `at` must be
  within 300 s, which bounds replay (`shapes.md`). Serve refuses to start a `hook` source when `--listen` is
  neither loopback nor a tailnet address (`100.64.0.0/10`, `fd7a:115c:a1e0::/48`), and `signals.md` in `docs` says
  never to `tailscale funnel` that port. Turned down: a second listener for hooks (a second port to supervise
  for the same tailnet audience), and bearer tokens (a leaked log line would be a replayable credential; HMAC
  is already in the tree).

### S7 Callers read one endpoint; changes are three moves over POST

`GET /signals` serves the store's body with an ETag like `/status`. `POST /signals/<id>` with
`{"state": "muted"|"routed"|"resolved"}` is the only way to change a signal, and the store refuses any move the
statechart does not have (409). `beacon signals` and the app both find the hub from `hosts.<hub>.url` and need
no secret, as `/status` needs none (open question 2). The app shows a screen pushed from the monitor list,
because there is no tab bar to add a tab to (open question 1). Turned down: the CLI reading `signals.json`
directly (it would work only on the hub, and a second reader of the format), and a token for POSTs (the
tailnet is the access control everywhere else in beacon; a token on one path is a secret to manage on phone
and CLI for a mute button).

### S8 No `signals` block, no change

A config without `signals` runs exactly as today: no store, no file, 404 on `/signals`, D11 events sent as they
are. With the block, the `checks` source routed `cooee` sends today's `check`/`host`/`reminder` events
unchanged, so a cooee routine written for D11 keeps working. Other routes for own checks replace those events
with the route's message.

### S9 No new dependency

HTTP in and out is `tiny_http` and `ureq`; signing is `hmac` and `sha2`; JSON is `serde_json`; the log tail is
`std::fs` with `metadata().ino()` (unix only, as serve already is); child processes are `std::process` with
D3's timeout code. Nothing is added to `cli/Cargo.toml`.

## Consequences

- D3: serve answers `POST` on `/signals/<id>` and `/signals/in/<source>`, hub only, bodies at most 1 KiB and
  16 KiB. Every other POST is a 405. D4's disk writes gain `signals.json` (at most one per 10 s, on change) and
  the tail offsets (on a new record).
- D11: the notifier's events go through the store first. Reminders stay the notifier's and apply to the cooee
  route only.
- A hub that is down loses webhook POSTs (the sender gets no 202 and retries or drops) and misses nothing it
  pulls: the log offsets and Grafana's state are read again at start.
- A second hub is impossible by config (`hub` is one id). Moving the hub means copying `signals.json`; without
  it the new hub starts empty and refires what is still open.
- drover's side is drover#3016; slice 2 is queued `block --on drover#3016`. Until then a `desk` or `issue`
  source shows its signals as `failing` with the route's error, so a config written early loses nothing: the
  signals fire once the route works, at their next retry or occurrence.
- About 1100 non-test lines across the slices (Rust about 950, Swift about 150).
- Follow-up issues in other repos once slice 4 merges: shed and cooee-server adopt `contract.md`.

## Hot files and `.drover/arch.toml`

`drover hotspots beacon` lists no hot file today, so no file is converted. The design keeps PRs apart anyway:
every source kind is validated in the new `sources.rs` (slice 1), so `config.rs` gains one field once; new
commands, serve parts and app screens are new files in folders that are already collected or generated
(`cmd/`, `serve/each/`, `serve/once/`, `Screens/`, `Parts/`); the docs are a new `signals.md` in `docs`. This
ADR's PR adds these two bans (`arch.toml` stays under its 120 lines at 119), which hold the module boundaries in `flow.md`:

```toml
[[ban]]
pattern = "route::"
paths = ["cli/src/signal.rs", "cli/src/service.rs", "cli/src/grafana.rs", "cli/src/hook.rs", "cli/src/serve/each/*.rs", "cli/src/serve/http.rs"]
reason = "inputs hand the hub occurrences; only serve/once/signals.rs fires a route"

[[ban]]
pattern = "std::fs"
paths = ["cli/src/signal.rs"]
reason = "the store is pure; serve/once/signals.rs loads and saves it"
```
