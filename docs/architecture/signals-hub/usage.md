# How the callers read

## The owner's config (`monitors.json`, one new top-level block)

```json
"signals": {
  "hub": "mini",
  "fleet": "beacon",
  "sources": {
    "beacon":  { "kind": "checks", "route": "cooee" },
    "drover":  { "kind": "service", "log": "~/.local/state/drover/drover.log",
                 "status": "http://127.0.0.1:7979/status", "fleet": "drover" },
    "shed":    { "kind": "service", "log": "~/.local/state/shed/shed.log",
                 "status": "http://127.0.0.1:7870/status", "fleet": "shed" },
    "grafana": { "kind": "grafana", "url": "https://acme.grafana.net",
                 "token": "GRAFANA_TOKEN", "route": "issue" },
    "cooee":   { "kind": "hook", "secret": "HOOK_COOEE", "route": "cooee" }
  }
}
```

- `hub` names a host in `hosts`. Only that host's serve runs the inputs and the routes and answers `/signals`.
- `route` is `desk` (the default), `issue`, `cooee` or `off`. `fleet` is the drover fleet for `desk` and
  `issue`: the source's own `fleet`, else the block's `fleet`. A `desk` or `issue` source with neither is a
  config error.
- `token` and `secret` name keys in the secrets file (`~/.config/beacon/secrets.json`, mode 600). The value
  itself is never in the config, which may live at a URL (D2).
- `beacon check` validates all of it. Unknown keys are errors (D1, strict CLI).

## `beacon signals`, the CLI

```
$ beacon signals
ID        STATE     COUNT  LAST SEEN         SOURCE   TITLE
3f9a1c0e  new           1  2026-12-14 09:12  grafana  HighLatency api-gw: p95 1.8s
b71e22d4  routed        4  2026-12-14 08:57  drover   panic at src/drive.rs:212: index out of range
0c55e9aa  muted        31  2026-12-14 09:10  beacon   boat-2/runner down
$ beacon signals mute 0c55e9aa
0c55e9aa muted
$ beacon signals resolve b71e22d4
b71e22d4 resolved
$ beacon signals --json      # the GET /signals body as is
```

- It finds the hub as the app does: `hosts.<hub>.url` with its last path segment `status` swapped for
  `signals`. It sends one plain `GET` and keeps no cache.
- `mute|unmute|resolve <id>` sends `POST /signals/<id>` with `{"state":"muted"|"routed"|"resolved"}`, then
  prints the returned record's state. Exit 1 on an unknown id (404) or an unreachable hub.
- By default it hides resolved signals; `--all` shows them. Newest `last_seen` comes first.
- It reads the same `--config`/`$BEACON_CONFIG` as every other command and needs no secret.

## The app's Signals screen

- The monitor list's top bar gains a `signals` key that shows the count of `new` signals. It is hidden when the
  config has no `signals.hub`. Tapping it pushes `Signals` on `Nav`.
- `Signals` fetches `GET /signals` from the hub (the URL derived as above, with an ETag) on open and with every
  60 s refresh while it is open, never in the background. Rows are grouped by state: new, routed, muted;
  resolved ones are folded at the bottom. Each row shows the title, source, count and "last seen …".
- Swiping a row offers Mute or Resolve, and Unmute on a muted row. That is a `POST /signals/<id>`; the
  screen then refetches. A failed POST shows an inline error and nothing changes.
- The app is tolerant of the body (D1): unknown fields are ignored and an unknown `state` shows as new.

## A local tool pushing a signal (the webhook)

```sh
body='{"fingerprint":"deploy-failed:web","title":"deploy of web failed","detail":"exit 1 at step migrate","at":"2026-12-14T09:20:00Z"}'
sig="sha256=$(printf %s "$body" | openssl dgst -sha256 -hmac "$HOOK_COOEE" -hex | cut -d' ' -f2)"
curl -fsS https://<host>.<tailnet>.ts.net/signals/in/cooee \
  -H 'Content-Type: application/json' -H "X-Signature-256: $sig" -d "$body"
# 202 {"id":"7d10aa3b"}
```

A cooee agent does the same from a routine. The scheme is the one beacon already sends to cooee, so cooee
signs and verifies with one code path.

## A service adopting the contract

It writes one JSON line to its own log when it panics (see `contract.md`) and answers `GET /status` on
loopback. Nothing else: it never calls beacon, and beacon never needs its code.
