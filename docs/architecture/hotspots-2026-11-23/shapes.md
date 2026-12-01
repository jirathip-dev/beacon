# Shapes and layout (#81)

## The layout, after

```text
app/Beacon/
  BeaconApp.swift          as today: the app, the model, the background refresh
  Root.swift               Root: the start page, the cfg sheet, the refresh loop; shows nav's last screen or the list
  Nav.swift                Nav: the screens open over the list
  Screens/                 one screen a file; reads the model, opens screens through Nav
    MonitorList.swift        MonitorList, and what a row's tap opens
    Source.swift             SourceForm: the start page's and the cfg sheet's form
    HostDetail.swift         renamed from the top folder; its own parts stay in it
    History.swift            renamed from the top folder; its own parts stay in it
  Parts/                   one shared view a file; values and closures in, never the model or Nav
    Key.swift  TopBar.swift  Card.swift  StateCard.swift
    MonitorRow.swift  GroupCard.swift  Summary.swift  Field.swift
  Views.swift              deleted, frozen
app/Shared/Theme.swift     as today: T, Dot, screenBody; the widget uses it too
scripts/lessons/screen-body.sh   its default files: the top folder and its subfolders
.drover/arch.toml          the lines of adr.md's last section
```

Not touched: `app/Beacon.xcodeproj` (it builds the folder as it finds it), the widget, BeaconKit, `app/design`,
`VerifyUITests.swift`, `.swiftlint.yml` (it lints all of `app`), the workflows.

## Where each view of `Views.swift` goes (commit 1), word for word

| lines today | view | to |
|---|---|---|
| 4 to 57 | `Root` | `Root.swift` |
| 59 to 77 | `Key` | `Parts/Key.swift` |
| 79 to 93 | `TopBar` | `Parts/TopBar.swift` |
| 95 to 107 | `Card` | `Parts/Card.swift` |
| 109 to 141 | `MonitorRow` | `Parts/MonitorRow.swift` |
| 143 to 179 | `GroupCard` | `Parts/GroupCard.swift` |
| 181 to 202 | `StateCard` | `Parts/StateCard.swift` |
| 204 to 239 | `MonitorList` | `Screens/MonitorList.swift` |
| 241 to 274 | `Summary` | `Parts/Summary.swift` |
| 276 to 296 | `Field` | `Parts/Field.swift` |
| 298 to 374 | `SourceForm` | `Screens/Source.swift` |

Each new file starts with the imports it needs: `SwiftUI`, and `BeaconKit` where it names a BeaconKit type.

## The one new type (commit 2)

```swift
/// The screens open over the monitor list; the last one shows.
@MainActor @Observable final class Nav {
    private(set) var open: [AnyView] = []

    func push(_ screen: some View) { open.append(AnyView(screen)) }

    func back() { _ = open.popLast() }
}
```

Root owns the one `Nav` as `@State` and puts it in the environment of whatever shows. `back` on an empty stack
does nothing. Nothing else writes `open`.

## What changes in the views (commit 2)

| view | before | after |
|---|---|---|
| `Root` | `@State host: String?`, `@State history: (HistoryTarget, Monitor?)?`, an arm for each | `@State nav = Nav()`; shows `nav.open.last` or the list |
| `MonitorList` | `init(model:openSettings:open:)` | `init(model:openSettings:)`; `opens(_:)` decides a row's tap |
| `HostDetail` | `init(model:name:host:close:open:)` | `init(model:name:)`; `host` read from `model.config` by `name`; goes back when it is nil |
| `HistoryScreen` | `init(model:target:monitor:close:)` | `init(model:target:monitor:)` |
| every part, `SourceForm`, `Header` | | no change |

A screen that needs to go back or to open another declares `@Environment(Nav.self) private var nav`. What a screen
keeps in `@State` (the fetched body, the chart's range) is dropped when another screen covers it and read again
when it shows, as today.

No file format, no saved value and no endpoint changes: the app's snapshot, its saved source and what it reads
from `beacon serve` are as they are.
