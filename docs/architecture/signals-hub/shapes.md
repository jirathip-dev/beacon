# Shapes

## The signal record (in `signal.rs`)

```rust
/// 16 hex chars of sha256(source + "\n" + fingerprint): the dedup key as a URL-safe id.
pub struct SignalId(String);
/// A config key under `signals.sources`: 1–32 of [a-z0-9-].
pub struct SourceId(Id);
/// At most 128 chars; what makes two occurrences one problem within a source.
pub struct Fingerprint(String);

pub enum State { New, Routed, Muted, Resolved }

/// What an input hands the hub: one edge, never a "still bad" poll.
pub struct Occurrence {
    pub source: SourceId,
    pub fingerprint: Fingerprint,
    pub title: String,   // ≤ 200 chars
    pub detail: String,  // ≤ 2000 chars
    pub at: u64,         // Unix s
    pub recovered: bool, // the source says it is fine again (check up, Grafana resolved)
}

pub struct Signal {
    pub id: SignalId,
    pub source: SourceId,
    pub fingerprint: Fingerprint,
    pub title: String,         // from the latest occurrence
    pub detail: String,        // from the latest occurrence
    pub count: u64,            // occurrences ever, recoveries not counted
    pub first_seen: u64,
    pub last_seen: u64,
    pub state: State,
    pub since: u64,            // when `state` was entered
    pub fired: Option<Fired>,  // the last successful route
    pub failing: Option<Failing>,
}

pub struct Fired { pub route: RouteKind, pub at: u64, pub reference: String } // e.g. "drover desk t475"
pub struct Failing { pub tries: u8, pub next_at: u64, pub error: String }
pub enum RouteKind { Desk, Issue, Cooee, Off }

/// All signals; the only writer is the hub. `ingest` and `set` are pure; `due` lists what to fire now.
pub struct Store { signals: BTreeMap<SignalId, Signal> }
impl Store {
    pub fn ingest(&mut self, o: Occurrence) -> Option<SignalId>;             // the id when it changed
    pub fn set(&mut self, id: &SignalId, to: Asked, now: u64) -> Result<&Signal, Refused>;
    pub fn due(&self, now: u64) -> Vec<SignalId>;                             // new, not waiting on a retry
    pub fn fired(&mut self, id: &SignalId, r: Result<Fired, String>, now: u64);
    pub fn render(&self, hub: &str) -> Rendered;
    pub fn load(bytes: &[u8]) -> Result<Store, String>;
}
/// What a caller may ask: only these three moves (flow.md).
pub enum Asked { Mute, Unmute, Resolve }
```

## Storage

- `~/.local/state/beacon/signals.json` holds the `GET /signals` body (below). The hub loads it at start and
  rewrites it (a temporary file, then rename) at most once every 10 s, and only when the ETag changed.
  `state::tidy`'s trim spares it as it spares `jobs/`. A file that does not load is logged and renamed to
  `signals.json.bad`, and serve starts with an empty list.
- Bounds: at most 500 signals. Past that the oldest resolved ones go first, then the oldest muted ones.
  When 500 are all new or routed, further fresh keys count into the one signal
  `(beacon, overflow)`. A resolved signal untouched for 30 days is dropped. 500 signals of at most 2.4 KB
  each make at most about 1.2 MB, and about 100 KB in practice.
- `~/.local/state/beacon/tail/<source>.json`: `{"inode": u64, "offset": u64}` per service log (contract.md).

## `GET /signals` (hub only; other hosts 404), with ETag and `Cache-Control: no-cache` like `/status`

```json
{
  "version": 1,
  "hub": "mini",
  "signals": [
    {
      "id": "b71e22d4c09a5f11",
      "source": "drover",
      "fingerprint": "src/drive.rs:212",
      "title": "panic at src/drive.rs:212: index out of bounds",
      "detail": "…",
      "count": 4,
      "first_seen": "2026-12-13T22:01:40Z",
      "last_seen": "2026-12-14T08:57:02Z",
      "state": "routed",
      "since": "2026-12-13T22:01:41Z",
      "fired": { "route": "desk", "at": "2026-12-13T22:01:41Z", "reference": "drover desk" },
      "failing": null
    }
  ]
}
```

Sorted by `last_seen`, newest first. `failing` is `{"tries", "next_at", "error"}` while a route keeps failing.

## `POST /signals/<id>` (hub only)

The request is `{"state": "muted" | "routed" | "resolved"}`, where `routed` means unmute. The answer is 200
with the record, 404 for an unknown id, 409 with `{"error"}` for a move the statechart refuses, or 400 for
anything else. The body is at most 1 KiB.

## `POST /signals/in/<source>` (hub only; a source of kind `hook`)

The request carries `X-Signature-256: sha256=<hex HMAC-SHA256(body, secret)>`, which is beacon's outgoing
scheme (`notify::sign`), with a body of at most 16 KiB:

```json
{"fingerprint": "deploy-failed:web", "title": "deploy of web failed", "detail": "…",
 "at": "2026-12-14T09:20:00Z", "recovered": false}
```

`fingerprint`, `title` and `at` are required, and `at` must be within 300 s of the hub's clock. The signature
covers `at`, so a captured request cannot be replayed after 5 min. Inside those 5 min a replay only adds
to the count. Answers: 202 `{"id"}`; 401 for a missing or bad signature; 400 for a bad body or a stale
`at`; 404 for an unknown source or a source that is not `hook`; 413 for a body over the limit.

## Config (`sources.rs`; `config.rs` gains one field `pub signals: Option<Signals>`)

```rust
#[serde(deny_unknown_fields)]
pub struct Signals {
    pub hub: Id,                                // must name a host in `hosts`
    pub fleet: Option<FleetName>,               // the default drover fleet
    #[serde(default = "desk")] pub route: RouteKind, // the default route
    pub sources: BTreeMap<SourceId, Source>,
}

#[serde(deny_unknown_fields)]
pub struct Source {
    #[serde(flatten)] pub kind: SourceKind,
    pub route: Option<RouteKind>,
    pub fleet: Option<FleetName>,
}

#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum SourceKind {
    Checks,                                                        // at most one; beacon's own checks and hosts
    Service { log: Option<LogPath>, status: Option<LoopbackUrl> }, // at least one of the two
    Grafana { url: HttpsUrl, token: SecretName, #[serde(default = "sixty")] every_s: u16 },
    Hook { secret: SecretName },
}
```

These are the validation rules. `hub` is a key of `hosts`. Source ids must not collide with each other, and
the `svc-` check-id prefix is reserved (as `job-` is). A `desk` or `issue` route needs a fleet. A
`LoopbackUrl` is `http://127.0.0.1:<port>/…` or `http://[::1]:<port>/…`. `every_s` must be at least 30. A
`SecretName` is `[A-Z0-9_]{1,64}`.
Because serde cannot both flatten an internally tagged enum and deny unknown fields, impl writes a manual
`Deserialize` for `Source` or splits it. That is an impl detail, and the JSON above is the contract.

The secrets file is `~/.config/beacon/secrets.json`, mode 600, `{"GRAFANA_TOKEN": "…", "HOOK_COOEE": "…"}`,
and serve takes it with `--secrets <path>` (that default when absent). It is read with the same
owner-only loader as `--notify`'s file. A source that names a key the file lacks is logged once and stays
idle, while the rest of serve runs.

## The cooee route's payload

This is the existing `Event` with a new `kind`. It goes through the notifier's channel, so it gets the
existing batching, signing and retries:

```json
{"kind":"signal","host":"mini","check":"grafana/HighLatency…","status":"down","message":"<title>","at":"…"}
```

`status` is `up` when a routed signal resolved from a recovery. `check` is `<source>/<fingerprint>`, cut to
200 chars. The own-checks source keeps today's `check` and `host` events, so a cooee routine sees what it
sees today.
