## Summary

Decision: The monitor list's top bar gets a `[signals N]` key next to `[cfg]`. N is the count of new signals. The key shows no number when nothing is new and is gone when the config has no hub. It opens a Signals screen in Beacon's terminal look, with cards for new, routed and muted, and resolved folded behind `[show]` at the bottom. Each row shows the title (two lines at most), then `source · N× · last seen HH:mm`. Swiping a row left offers mute and resolve, or unmute and resolve on a muted row. While the request is in flight the row reads `↻ muting…`. A failed request leaves a red line under the row and nothing changes.
Screens: Signals (the list), signal actions (swiped rows, the request in flight, a failed request, resolved unfolded), and the states page (the key on the list, loading, empty, not served, unreachable).
Open questions: (1) Should a routed row also say where it went (`→ drover desk`, from `fired.reference`)? I left it out to keep to the issue's four fields. (2) Should a new row whose route keeps failing (`failing`) say so? I left that out too.

## Images (`png/`, 390 wide at 3×, each `-dark` and `-light`; the `-1440` sheets show both side by side)

| image | decision it shows |
|---|---|
| `signals-*.png`, `signals-1440.png` | **Signals.** The top bar has `[‹ monitors]` and `signals` with `from mini` (the hub) under it. One card per state, in this order: **new** (red top rule, red dot, red left rule on each row, `not yet sent on`), **routed** (amber dot, `sent on`), **muted** (mute dot and title, `not sent while muted`). Each card header shows its count, and a state with no signals has no card. Rows keep the hub's order, newest `last_seen` first. Each row shows the title, wrapped to two lines at most, then `source · N× · last seen` using T.stamp's rule (today `HH:mm`, else `Dec 13 18:29`). **resolved 4** is folded into one line with `[show]`. The footer reads `updated 09:31 · every 60s while open`. The `CertExpiry` row comes back with the unknown state `snoozed` and shows as new (tolerant decode). The grafana row with an unknown `labels` field draws as normal. |
| `actions-*.png`, `actions-1440.png` | **Swipe left** on a new or routed row: `mute` (mute colour) and `resolve` (green). On a muted row: `unmute` (accent) and `resolve`. **In flight**: the row's last-seen part reads `↻ resolving…` until the request answers, then the screen fetches again and the row moves to its new card. **Failed** (any non-200, or the hub unreachable): a red `✕ mute failed · <why>` line under that row, and the row stays where it was. The line goes away on the next good fetch or action. **Resolved unfolded** with `[hide]`: rows in green or mute, with no swipe actions. |
| `states-*.png`, `states-1440.png` | **Entry**: `[signals 3]` with the count in red when anything is new; `[signals]` with no number when nothing is new; no key at all without `signals.hub`. **Loading** (the first fetch): `↻ reading the signals`. **Empty**: `calm sea · no signals` with the footer. **Not served** (404, a hub running an older serve): the lighthouse art over `dark lamp · mini serves no signals`. **Unreachable**: an amber `● signals from 09:12 · timeout after 5s` over the last list, dimmed, with swiping turned off. |

Fetching follows `docs/architecture/signals-hub/usage.md`. `GET /signals` (If-None-Match) runs when the screen opens and every 60 s while it is open. A 304 keeps what is drawn. Closing the screen stops fetching, and nothing fetches in the background. The key's count comes from the monitor list's own foreground refresh. Until that has fetched once, or while the hub is unreachable, the key shows `[signals]` with no number.

## Files

| file | what |
|---|---|
| `signals.html`, `actions.html`, `states.html` | The pages. Add `?m=light` for light mode, `?f=wide` for the 1440 sheet. |
| `beacon.css` | The tokens of `app/Shared/Theme.swift`, copied from `../host-detail/beacon.css`, with no new colour. |
| `signals.css` | Layout only: rows, swipe actions, the fold. |
| `fixture.js` | One `GET /signals` body (shapes.md) from `mini` with 12 signals in all four states, an unknown state and an unknown field. Impl can dump it as a JSON preview fixture. |
| `view.js` | The rows, cards and tolerant state mapping. Preview only, with no fetching. |
| `shoot.mjs` | Renders every PNG with the Playwright WebKit already on the host: `node docs/design/signals/shoot.mjs <playwright/index.mjs> <ms-playwright/webkit-*/pw_run.sh>` from the repo root. It fails if a page scrolls sideways. |

## Renders

`225-signals/` at 818cc41
