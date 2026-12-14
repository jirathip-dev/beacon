# The local-service contract, version 1

Any long-running local service (drover, shed, cooee-server) adopts these two parts. Both are optional and
independent. Neither needs a library or a new dependency, and neither ever calls beacon.

## 1. Records: JSON lines in the service's own log

**Where.** The service appends to the log file it already writes. By convention that is
`~/.local/state/<service>/<service>.log`, but any path works, because beacon's config names it (`log`). Other
lines of any format may sit between records. The service rotates however it likes (rename and reopen, or
truncate).

**Format.** A record is one line of UTF-8 JSON, at most 8 KiB, ending in `\n` and written with a single
`write` call, so it never interleaves with another line. It is an object whose first key is `"beacon": 1`:

```json
{"beacon":1,"kind":"panic","service":"drover","at":"2026-12-14T09:12:03Z","fingerprint":"src/drive.rs:212","message":"index out of bounds: the len is 3 but the index is 7","detail":"   0: drover::drive::pass\n   1: ...","pid":4121,"version":"0.41.2"}
```

| field | type | required | meaning |
|---|---|---|---|
| `beacon` | `1` | yes | the contract version; any other value is skipped |
| `kind` | `"panic"`, `"crash"`, `"error"` or `"timing"` | yes | `panic`: a panic hook fired; `crash`: the service caught its own fatal exit; `error`: a failure worth an owner's look that the service survived; `timing`: a measurement (below) |
| `service` | string, 1–64 of `[a-z0-9-]` | yes | the service's name |
| `at` | RFC 3339 UTC | yes | when it happened |
| `message` | string, at most 500 chars | yes for panic, crash and error | one line: what went wrong |
| `fingerprint` | string, at most 128 chars | no | stable across occurrences of the same fault: the panic location `file:line`, or an error code. Never include a time, pid or counter. When it is absent beacon uses `kind` plus `message` with every digit run replaced by `#` |
| `detail` | string, at most 4000 chars | no | a backtrace head or context |
| `pid`, `version` | integer, string | no | shown with the signal |

`timing` records carry `name` (string), `ms` (integer) and an optional `steps` (`{name: ms}`). In v1 beacon
reads and skips them. They exist so that drover's per-pass timing (drover#3016) has one agreed shape. A
later issue may chart them.

**The panic hook (Rust).** Install the hook once in `main`. It writes the line with the location as the
fingerprint and the first 4000 bytes of the backtrace, then defers to the default hook. With
`panic = "abort"` the line is still written, because the hook runs before the abort. A service killed by a
signal writes nothing; the heartbeat's `started_at` catches that (part 2).

**How beacon reads it.** On the hub, beacon checks the file's size and inode every 10 s, and reads only when
they change. It reads from its saved offset to the end and keeps only whole lines that start with
`{"beacon":`. If the inode changed or the file got shorter, it reads the new file from 0. The offset is saved
per source in `~/.local/state/beacon/tail/<source>.json` as `{"inode":…,"offset":…}`. So a beacon restart
reads the crashes it missed, while the first start ever begins at the end of the file and replays no
history. A malformed record is logged once per source per hour and skipped. Each `panic`, `crash` or
`error` record is one occurrence of the signal `(<source>, fingerprint)`.

## 2. Heartbeat: `GET /status` on loopback

```json
{"beacon":1,"service":"shed","version":"1.8.0","started_at":"2026-12-14T06:00:11Z","status":"ok","message":""}
```

| field | type | meaning |
|---|---|---|
| `beacon` | `1` | contract version |
| `service` | string | as in records |
| `version` | string | the running build |
| `started_at` | RFC 3339 UTC | when this process started; it changes only on a restart |
| `status` | `"ok"`, `"degraded"` or `"down"` | the service's own verdict |
| `message` | string, at most 200 chars | why, when not `ok` |

The service answers on `127.0.0.1` (any port, named in beacon's config as `status`) within 2 s and computes
nothing heavy per request. Unknown fields are allowed, so the shape can grow.

**How beacon reads it.** On the hub, every 60 s, with a 5 s timeout. The result is a check row `svc-<source>`
in the hub's own `/status`, so the app, the history and the notifier get it like any check (`ok` → up;
`degraded`, `down`, unreachable, non-2xx or a body that does not decode → down with the reason). A
`started_at` later than the one last seen, with no `panic` or `crash` record in between, is one occurrence
with fingerprint `restart` and message "restarted without a record (killed?)".
