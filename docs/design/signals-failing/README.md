## Summary

Decision: A signal whose route keeps failing gets two lines under its usual one. The first is amber: `! route failing · 2 tries · next try 09:35`. The next try follows T.stamp's rule, and reads `retries used up` once the hub has stopped retrying. The second line is the route's error in grey, two lines at most. The `new` card header adds `· 2 failing` in amber. A row with no failing route, or with a broken `failing` value, looks exactly as in #225.
Screens: Signals (the list with two failing rows), and the failing states (every case row by row).
Open questions: (1) Once the retries are used up, does the hub leave `next_at` in the past? I read a past `next_at` as `retries used up`; if the hub uses another marker, impl follows that. (2) Should the monitor list's `[signals N]` key also flag a failing route? I left it as #225 has it.

## Images (`png/`, 390 wide at 3×, each `-dark` and `-light`; the `-1440` sheets show both side by side)

| image | decision it shows |
|---|---|
| `signals-dark.png`, `signals-light.png`, `signals-1440.png` | **The list.** `deploy of web failed` is between retries: the amber `! route failing · 2 tries · next try 09:35` line, then `cooee: POST /push answered 502 Bad Gateway` in grey. The `panic at src/tick.rs:57` row has used up its retries (`4 tries · retries used up`), and its long error is cut to two lines with `…`. `HighLatency` has `failing: null` and looks as in #225 (`not yet sent on`). `CertExpiry` carries a malformed `failing` and also looks as in #225. The `new` header reads `not yet sent on · 2 failing`. The red dot and the red left rule stay, because the row is still new. Routed, muted and resolved are unchanged. |
| `states-dark.png`, `states-light.png`, `states-1440.png` | **Each case alone:** (1) `failing: null`, as in #225. (2) Between retries, next try today as `HH:mm`. (3) Next try after midnight: T.stamp gives `Dec 15 00:20`. (4) Retries used up, with a long error cut to two lines. (5) A move in flight: the failing lines stay, and the meta line reads `↻ muting…`. (6) A failed move: the red `✕ mute failed · …` line comes below the failing lines. (7) Swiped: `mute` and `resolve` as in #225, and the failing lines slide with the row. (8) Malformed `failing` (`tries` is a string, no `next_at`): treated as null. (9) `failing` without `next_at`: treated as null. The whole object counts, or none of it. |

Tolerant decode: `failing` counts only as an object with a whole-number `tries` of 1 or more, a `next_at` that parses as a time and a string `error`. Anything else, or a missing `failing`, is null. A row in any state that has a valid `failing` shows the lines, though the hub sets `failing` only on new rows. The routed destination (`fired.reference`) stays out, as decided for #225. Amber marks "retrying, not settled", the same as the unreachable line in #225. Red stays for the swipe-move failure and for the `new` state. No new colour is added.

## Files

| file | what |
|---|---|
| `signals.html`, `states.html` | The pages. Add `?m=light` for light mode, `?f=wide` for the 1440 sheet. |
| `beacon.css` | The tokens of `app/Shared/Theme.swift`, unchanged from #225. |
| `signals.css` | #225's layout plus `.fail` (amber marker line) and `.ferr` (error, two lines at most). |
| `fixture.js` | #225's `GET /signals` body plus two `failing` records and one malformed one. |
| `view.js` | #225's drawing plus `failingOf` (the tolerant decode) and `failingLines`. Preview only, with no fetching. |
| `shoot.mjs` | Renders every PNG with the Playwright WebKit already on the host: `node docs/design/signals-failing/shoot.mjs <playwright/index.mjs> <ms-playwright/webkit-*/pw_run.sh>` from the repo root. It fails if a page scrolls sideways. |

## Renders

`232-signals-failing/` at 2c246a2
