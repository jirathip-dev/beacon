# Signals

One `beacon serve`, on the host named by `signals.hub`, keeps one list of signals. A signal is one problem,
keyed by its source and a fingerprint, counted each time it happens again. It moves between `new`, `routed`,
`muted` and `resolved`, and its route fires once each time it enters `new`. The design is
[architecture/signals-hub](architecture/signals-hub/README.md).

Without a `signals` block, serve runs exactly as before: no list, no file, and `/signals` is a 404.

## Config

A top-level block in `monitors.json`. `beacon check` validates it, and unknown keys are errors.

```json
"signals": {
  "hub": "mini",
  "fleet": "beacon",
  "route": "desk",
  "sources": {
    "beacon":  { "kind": "checks", "route": "cooee" },
    "drover":  { "kind": "service", "log": "~/.local/state/drover/drover.log",
                 "status": "http://127.0.0.1:7979/status", "fleet": "drover" },
    "grafana": { "kind": "grafana", "url": "https://acme.grafana.net", "token": "GRAFANA_TOKEN",
                 "every_s": 60, "route": "issue" },
    "cooee":   { "kind": "hook", "secret": "HOOK_COOEE", "route": "cooee" }
  }
}
```

- `hub` must be a key of `hosts`. Only that host's serve keeps the list, fires routes and answers `/signals`.
  Every other host is unchanged.
- `fleet` is the default drover fleet. `route` is the default route: `desk` (the default), `issue`, `cooee` or
  `off`. A source may set its own `route` and `fleet`. A `desk` or `issue` route with no fleet, on the source
  or the block, is an error.
- Source ids are 1–32 of `[a-z0-9-]` and appear once. Check ids starting with `svc-` are reserved, as `job-`
  ones are.
- `kind` is one of these:
  - `checks`: beacon's own checks, rules, jobs and, with `--notify`, the watched hosts. At most one.
  - `service`: `log` (an absolute or `~/` path) and/or `status`, which must be `http://127.0.0.1:<port>/…`
    or `http://[::1]:<port>/…`. At least one of the two.
  - `grafana`: `url` (https), `token` (a secret name) and `every_s` (default 60, at least 30).
  - `hook`: `secret` (a secret name).
- A secret name is 1–64 of `[A-Z0-9_]`. It names a key in the secrets file, never the value.

So far `checks` and `grafana` feed the list. The other kinds are validated now and get their inputs in later
slices.

## The secrets file

`token` and `secret` name keys in `~/.config/beacon/secrets.json`, `{"GRAFANA_TOKEN": "…"}`; serve takes another
path with `--secrets <path>`. Serve refuses to start when the file can be read by anyone but its owner
(`chmod 600` it), as it does for `--notify`'s file. A missing file at the default path is empty; a missing
`--secrets` file is an error. A source naming a key the file lacks is logged once and stays idle while serve
runs; the rest of serve runs. The file is read once at start, and no value is ever logged.

## Grafana

On the hub, each `grafana` source polls `GET <url>/api/prometheus/grafana/api/v1/alerts` every `every_s` with
`Authorization: Bearer <token>`. It is outbound only: no contact point, no open port.

- A firing alert (`Alerting…` or `firing`) is fingerprinted `<alertname>{k=v,…}` over its other labels in
  sorted order; past 128 characters the labels become a SHA-256 prefix. Its title is `<alertname>: <summary>`
  when it has a `summary` annotation.
- Only edges count: a newly firing alert is an occurrence, and one gone or no longer firing (`Pending`,
  `Normal`, `inactive`) is a recovery. A still-firing alert counts nothing on later polls.
- The first poll after start compares with the source's open signals in the list, so a restart neither
  misses a recovery nor counts a still-firing alert again.
- A failed poll changes nothing; its error is logged once until it changes.

## Own checks

Each change serve already debounces (a check up or down on 2 polls in a row, a host down after 3 failed
polls) becomes an occurrence of the `checks` source with fingerprint `<host>/<check>` or `<host>`. `down`
counts into the signal, and `up` resolves it.

- Routed `cooee`: the `check`, `host` and `reminder` webhooks of [alerts.md](alerts.md) go out unchanged, as
  without the block.
- Routed anywhere else: those webhooks are not sent, and the signal's route fires instead.
- With a block but no `checks` source, the webhooks go out as before and own checks open no signal.

## Routes

- `off`: nothing is sent. The signal goes to `routed` at once, with reference `off`.
- `cooee`: one signed `{"kind":"signal","host":<hub>,"check":"<source>/<fingerprint>","status":"down",
  "message":<title>,"at":…}` through the `--notify` webhook, batched like every other change. A fired signal
  resolved by its source's recovery sends one more event with `"status":"up"`. Without `--notify` the route
  fails.
- `desk`: runs `drover signal <fleet> --source <source> --key <signal id> --text <title and detail>` with the
  `drover` on serve's `PATH`. The fleet is the source's `fleet`, else the block's. Exit 0 within 30 s fires the
  signal, and the first output line (`desk t475`) is kept as its reference. A non-zero exit, a timeout or no
  `drover` on the path fails the route with the error.
- `issue`: the same command with `--issue`, so drover files an issue straight away.

A route that fails is retried 1, 5 and 30 minutes later. After that it waits for the signal's next occurrence.
While it fails, the signal carries `failing` with the try count, the next retry and the error.

## Rules of the list

- An occurrence of a known signal counts (`count`, `last_seen`, the latest `title` and `detail`). It fires
  nothing unless the signal was `resolved` 15 minutes ago or more, which reopens it as `new`. A signal back
  within 15 minutes goes to `routed` silently, so a flapping source fires once.
- A recovery resolves a `new` or `routed` signal. A `muted` one stays muted until it is unmuted or resolved.
- At most 500 signals. Past that the oldest resolved ones go first, then the oldest muted ones. When all 500
  are `new` or `routed`, fresh keys count into the one signal `beacon`/`overflow`.
- A resolved signal untouched for 30 days is dropped.
- `~/.local/state/beacon/signals.json` holds the `GET /signals` body. It is written atomically at most once
  every 10 s, and only when it changed. It is read at start. A file that does not load is logged, renamed to
  `signals.json.bad`, and serve starts with an empty list. The state folder's 20 MB trim never removes it.

## Endpoints (hub only; other hosts 404)

`GET /signals` returns the list with an `ETag` and `Cache-Control: no-cache`, like `/status`. A matching
`If-None-Match` gets a `304`.

```json
{"version": 1, "hub": "mini", "signals": [
  {"id": "b71e22d4c09a5f11", "source": "beacon", "fingerprint": "boat-2/runner",
   "title": "boat-2/runner: exit 1", "detail": "exit 1", "count": 4,
   "first_seen": "2026-12-13T22:01:40Z", "last_seen": "2026-12-14T08:57:02Z",
   "state": "routed", "since": "2026-12-13T22:01:41Z",
   "fired": {"route": "cooee", "at": "2026-12-13T22:01:41Z", "reference": "cooee"},
   "failing": null}]}
```

Signals are sorted newest `last_seen` first. `id` is 16 hex characters of SHA-256 over the source and
fingerprint. `failing` is `{"tries", "next_at", "error"}` while the route keeps failing.

`POST /signals/<id>` with `{"state": "muted" | "routed" | "resolved"}` mutes, unmutes or resolves a signal.
Unmuting a signal whose route never fired makes it `new`, which fires the route. The body is at most 1 KiB.
The answers:

- `200` with the record.
- `404` for an unknown id, or on a host that is not the hub.
- `409` with `{"error"}` for a move the statechart does not have, such as muting a resolved signal.
- `400` for any other body.

Like `/status`, these need no secret: the tailnet is the access control. Never `tailscale funnel` serve's
port.

## The signed webhook

`POST /signals/in/<source>` opens or counts a signal of a `hook` source. The body is at most 16 KiB:

```json
{"fingerprint": "deploy-failed:web", "title": "deploy of web failed", "detail": "exit 1 at step migrate",
 "at": "2026-12-14T09:20:00Z", "recovered": false}
```

`fingerprint` (1–128 characters), `title` and `at` (RFC 3339 UTC) are required; `detail` and `recovered`
are optional, and any other key is refused. `at` must be within 300 s of the hub's clock, so a captured
request cannot be replayed later; inside those 5 minutes a replay only adds to the count. The request carries
`X-Signature-256: sha256=<hex HMAC-SHA256 of the body>` under the source's `secret` from the secrets file,
the same scheme beacon signs its own webhooks with ([alerts.md](alerts.md)):

```sh
body='{"fingerprint":"deploy-failed:web","title":"deploy of web failed","at":"2026-12-14T09:20:00Z"}'
sig="sha256=$(printf %s "$body" | openssl dgst -sha256 -hmac "$HOOK_COOEE" -hex | cut -d' ' -f2)"
curl -fsS https://<host>.<tailnet>.ts.net/signals/in/cooee -H "X-Signature-256: $sig" -d "$body"
```

The answers:

- `202` with `{"id"}`, the signal's id.
- `401` for a missing or bad signature.
- `400` with `{"error"}` for a bad body or an `at` more than 300 s off.
- `404` for an unknown source, a source that is not `hook`, a source whose secret the file lacks, or a host
  that is not the hub.
- `413` for a body over 16 KiB.

Any other POST is a 405.

Serve refuses to start with a `hook` source unless `--listen` is loopback or a tailnet address
(`100.64.0.0/10`, `fd7a:115c:a1e0::/48`). Never `tailscale funnel` that port: the webhook is for the tailnet
only.
