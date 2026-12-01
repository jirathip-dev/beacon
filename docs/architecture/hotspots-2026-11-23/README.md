## Summary

Decision: The app's one views file is cut into a folder of screens and a folder of parts, one view per file; the old file is deleted and frozen. Root stops listing the screens: a screen opens the next one itself, so a new screen is a new file plus one line where it is linked from.

Slices: one PR, this issue's, in two commits: (1) the cut, every view moved word for word; (2) the stack of open screens. No screen looks different.

Open questions: none.

# hotspots: beacon week of 2026-11-23 (#81)

Read this file, then `adr.md` (options, decision, consequences, what was run, the `.drover/arch.toml` lines),
`shapes.md` (the layout, the one new type, where each view goes) and `boundaries.md` (who may name whom, and the
statechart of what shows).

## Where it stands (staging de8c5cf)

One file is listed: `Views.swift` in the app's folder, 374 lines. It holds eleven views of three kinds: Root, which
decides what shows; two screens (the monitor list, the config form); and eight parts (a key, a card, a row).

Every app PR since the file was created has edited it. What each changed, and where those lines live after:

| PR | changed in the file | after |
|---|---|---|
| #21 stale line says why | `Summary`, `SourceForm` | `Parts/Summary.swift`, `Screens/Source.swift` |
| #22 "checked HH:MM" | `Summary` | `Parts/Summary.swift` |
| #23 host detail | `Root` (a new screen), `MonitorRow`, `GroupCard`, `MonitorList` | `Screens/MonitorList.swift` and two parts; Root not touched |
| #34 cfg and start page | `Root` (the start page, the cfg sheet), `Key`, `Field`, `SourceForm` | `Root.swift`, two parts, `Screens/Source.swift` |
| #54 history | `Root` (a new screen), `MonitorList` | `Screens/MonitorList.swift`; Root not touched |
| #60 lessons | `MonitorList` (its padding) | `Screens/MonitorList.swift` |

The report counts five; #54 changed 61 files, so it is one of the two sweeps. No conflict was predicted and no
update round was needed: the PRs ran one after another. Nothing has touched the file since 2026-11-21. No app PR is
open; the queue holds #78 and #79, neither in the app.

## How the callers read, after

A new screen is one new file and one line in the view that links to it. Root, Nav, the Xcode project and CI are
not edited: the project already builds every file under the app's folder.

```swift
// app/Beacon/Screens/Jobs.swift (an example, not part of this issue)
struct JobsScreen: View {
    let model: Model
    let host: String
    @Environment(Nav.self) private var nav

    var body: some View {
        VStack(spacing: 0) {
            Header(title: "jobs", sub: host, back: host, close: nav.back)
            ScrollView { rows.screenBody() }
        }
        .background(T.bg)
    }
}
```

```swift
// in the screen that links to it
Key(title: "jobs") { nav.push(JobsScreen(model: model, host: name)) }
```

The monitor list decides what a row's tap opens, in one function. It is the only place that names both screens:

```swift
// app/Beacon/Screens/MonitorList.swift
func opens(_ row: MonitorResult) -> (() -> Void)? {
    if let name = model.host(of: row) { return { nav.push(HostDetail(model: model, name: name)) } }
    return model.history(of: row).map { t in
        { nav.push(HistoryScreen(model: model, target: t, monitor: model.monitor(of: row))) }
    }
}
```

Root shows the last open screen, or the list. It names no screen it does not start with:

```swift
// app/Beacon/Root.swift
Group {
    if let top = nav.open.last {
        top.id(nav.open.count)
    } else {
        MonitorList(model: model) { settings = true }
    }
}
.environment(nav)
```

A new part is one new file in `Parts/`. It takes values and closures, never the model; the screen hands it both:

```swift
GroupCard(name: $0.0, rows: $0.1, open: opens)
```

A view put back in the top folder, or a part that reads the model, fails `drover turn done`:

```text
app/Beacon/Views.swift:1: `import ` is banned here: a view is one file in Screens/ or Parts/; the top folder holds the app, Root and Nav only
app/Beacon/Parts/Key.swift:23: `Model` is banned here: a part takes values and closures; only a screen reads the model
```

## Slices

One PR, this issue's. Two commits, so the review reads the move apart from the change:

| | commit | what | proof it changed nothing |
|---|---|---|---|
| 1 | the cut | `Views.swift` becomes 11 files, each view moved word for word; `HostDetail.swift` and `History.swift` are renamed into `Screens/`; the lesson script reads the two folders; the `.drover/arch.toml` lines | the app builds; no line of a view differs |
| 2 | the stack | `Nav`; Root loses its two screen states; the three screens take `nav` from the environment in place of their `close` and `open` closures | `VerifyUITests` passes untouched and its shots match the last run's |

No test file changes, so the issue can run under the refactor playbook. The app grows by about 30 lines, all of
them `import` lines of the new files and the 10 lines of `Nav`.
