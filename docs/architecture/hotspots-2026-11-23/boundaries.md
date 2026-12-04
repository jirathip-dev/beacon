# Boundaries and state (#81)

## Who may name whom

An arrow means "may name". Swift files of one target see each other without an import, so the compiler holds none
of this; `drover arch-check` holds every line marked with its rule.

```text
BeaconApp ──▶ Root ──▶ Nav, MonitorList, SourceForm, TopBar
                       never another screen                               [[size]] Root.swift, 70 lines

Screens/<screen> ──▶ the model, Nav, Parts, Shared (T, Dot), BeaconKit
                     another screen only to push it

Parts/<part> ──▶ other parts, Shared, BeaconKit's values
                 never the model, never Nav, never a screen               [[ban]] Model, Nav

Nav ──▶ SwiftUI only

the top folder: BeaconApp.swift, Root.swift, Nav.swift and no other       [[ban]] import
the widget ──▶ Shared, BeaconKit; it sees no screen and no part           (its own target, as today)
```

A view belongs in `Parts/` when it takes no model and a second screen uses it, or when it is one of the eight that
`Views.swift` held. A view only one screen uses may stay in that screen's file.

One crossing exists today and stays: `HistoryScreen` names `HostDetail.Note`, and the two files share `Header`,
`WordCard`, `Plot` and the time helpers. Neither file is listed, so neither is taken apart here.

## What shows

```text
 launch
   ├─ no source and no saved snapshot ─▶ Start: the source form, full screen
   │                                       └─ [connect] ok ─▶ Shell
   └─ else ─▶ Shell

 Shell: Root shows nav.open's last screen, or the monitor list when it is empty
   while the scene is active: the model refreshes every 60 s, whatever shows

   []               the monitor list
     ├─ tap a row that has a host ────────────────▶ [host]
     └─ tap a row with a history and no host ─────▶ [history]
   [host]           the host's detail
     ├─ tap one of its checks ────────────────────▶ [host, history]
     ├─ its back key ─────────────────────────────▶ []
     └─ the config does not name the host ────────▶ []
   [history]        ── its back key ──────────────▶ []
   [host, history]  ── its back key ──────────────▶ [host]

 Over the Shell, not in nav:
   [cfg] on the list ─▶ cfg sheet: the source form and the source's card
        └─ [done], a swipe down or [connect] ok ─▶ closed
   a saved snapshot but no source (an older build's source was dropped)
        ─▶ the start form as a sheet that cannot be dismissed ── [connect] ok ─▶ closed
   a metric's row on the host's detail ─▶ its chart sheet, the host screen's own
```

`push` adds one screen and `back` drops the last, so the stack only ever changes at its end. A row of the list
has a chevron exactly when `opens` gives it an action, as today.

The cfg sheet opens only from the list, where the stack is empty, so a new source never finds a screen of the old
one open.
