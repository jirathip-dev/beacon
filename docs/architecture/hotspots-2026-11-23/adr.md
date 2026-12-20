## Summary

Decision: The app's one views file is cut into a folder of screens and a folder of parts, one view per file; the old file is deleted and frozen. Root stops listing the screens: a screen opens the next one itself, so a new screen is a new file plus one line where it is linked from.

Slices: one PR, this issue's, in two commits: (1) the cut, every view moved word for word; (2) the stack of open screens. No screen looks different.

Open questions: none.

# ADR: hotspots week of 2026-11-23: the app's views become two folders, Root lists no screen (#81)

Status: proposed (architect lane, 2026-12-01). Read `README.md` first: it has the table of the six PRs.

## Question

The report lists one file, the app's `Views.swift`. Is it a list, and what takes it off the report without the
same collisions coming back in a file with a new name?

## Where it stands

- The file is three things. Root is a list: which screens exist, as one optional state and one `if` arm per
  screen. Two views are screens. Eight are parts that the screens share.
- Two of the six PRs added a screen, and each added a state and an arm to Root and a closure passed through the
  list. The other four changed one screen or one part, and met in the file only because everything is in it.
- The parts are not all there. `HostDetail.swift` and `History.swift` hold their screen and the parts they added
  (`Header`, `WordCard`, `Plot`, the time helpers), and each uses the other's.
- The Xcode project builds every file under the app's folder, subfolders included, with no line per file. So a
  folder is collected already, and a new file needs no project edit.
- arch-check reads Swift only where a `[[ban]]` or a `[[size]]` names it. A layer rule cannot hold a Swift
  boundary: files of one target do not import each other.
- The lesson script `scripts/lessons/screen-body.sh` reads the Swift files of the top folder only.

## Options

| | Option | Verdict |
|---|---|---|
| A | Leave it: last touched 2026-11-21, so it leaves the report by itself within a week | no: all six app PRs edited it, and the next app feature brings it back |
| B | Mark it `shared` under a size limit | no: it is a list and a drawer of unrelated views, not one piece of code; the PRs stop queueing and still meet in Root |
| C | Cut it into one file per view; Root keeps one arm per screen | half: the four PRs that changed a screen or a part no longer share a file, but a new screen still edits Root |
| D | C, and a stack of open screens that a screen pushes itself onto | **chosen** |
| E | SwiftUI's own `NavigationStack` | no: it brings the system's push, its edge swipe and its bar, which is a visible change to an approved design |
| F | A script that writes the routes from the folder, as `scripts/gen.sh` does for the CLI | no: generated Swift for three screens, when D needs no list at all |

C or D is the same choice as the hub in last week's ADR, where the owner took the hub: a feature is new files only.

## Decision

1. **Two folders.** `Screens/` holds one file per screen. `Parts/` holds one file per view that screens share.
   The top folder keeps three files: the app and its model, Root, and Nav. `shapes.md` has the layout.
2. **The cut.** Each view of `Views.swift` moves word for word to its own file. `Summary` and `Field` are parts too:
   each takes values and never the model. `Views.swift` is deleted.
3. **The two other screen files** are renamed into `Screens/` with their content as it is. Their parts stay inside
   them: neither file is listed (3 and 2 PRs), and taking them apart is not this issue's.
4. **Nav.** One small type holds the screens open over the list, the last one showing. A screen takes it from the
   environment, pushes the screen it links to and calls `back`. Root shows the last, or the list.
5. **A screen is opened by name.** It gets what names its data (`name`, a `HistoryTarget`) and reads the config
   from the model each time it draws, as `HistoryScreen` does today. So a reloaded config reaches an open screen.
   A host screen whose host the config does not name goes back at once; today Root made that check.
6. **Root** keeps what is not a screen's: the start page, the cfg sheet and the refresh loop every minute.
7. **Enforcement, all by arch-check, which `drover turn done` runs.** A ban keeps views out of the top folder.
   Two bans keep the model and Nav out of `Parts/`. A size limit of 70 lines keeps Root from growing a list
   again (it is 52). `Views.swift` is frozen, as the role asks; the first ban is what stops it coming back.
8. **The lesson script** reads the top folder and its subfolders. Without that it would pass by reading nothing.
9. **Not done.** No split of `HostDetail.swift` or `History.swift`. No move of the model out of `BeaconApp.swift`.
   No size limit on screens or parts. No change to the widget, the design project, BeaconKit or any test.

## Consequences

- `Views.swift` leaves the report when the PR merges: a file that no longer exists is never listed.
- A new screen is a new file and one line in the view that links to it. A screen opened from a row of the list
  still edits the list's `opens` function, because that is where a row's tap is decided.
- A change to one screen or one part is a change to its own file. Two PRs now share a file only when they change
  the same view.
- New files start at zero in next week's report. One that gets hot was cut along the wrong line.
- `HostDetail` and `HistoryScreen` lose their `close` and `open` parameters, and `MonitorList` its `open`.
- One behaviour differs, in a corner. Today a tap on a job row in the seconds before the first config has loaded
  shows nothing, and the host screen then appears by itself when the config arrives. After, the tap shows nothing
  and nothing appears later.
- The stack holds views with their type erased, so the compiler does not know which screens exist. Nothing asks.
- `git blame` on a moved view shows the cut's commit unless run with `-C`.
- arch-check does not judge Swift comments, so the moved `///` lines pass under #79's strict policy too.
- #79 turns on the docs check, which fails a doc that names a path that no longer exists. `docs/architecture/jobs/adr.md`
  line 171 names the deleted file by its path; the PR rewords it if #79 has merged by then. This folder names
  paths that move only inside fenced blocks, which that check skips.
- #79 also edits `.drover/arch.toml`. Whichever lands second adds its lines to the other's file.
- A frozen file that has been deleted can be created again in one PR without arch-check failing; only a line
  added later fails. That holds today for the `ci.yml` that last week's ADR froze. It is drover's, not beacon's,
  to fix; here the ban on the top folder closes it.

## Run here

On a throwaway copy of de8c5cf, with all of the above done and drover's own `arch-check`:

- With the lines below: `arch-check: 269 files, 0 violations`, with and without `--base`.
- Each rule failed when broken: `Views.swift` created again; a new view file in the top folder; a part that takes
  the model; a part that takes Nav; Root at 71 lines. A new file in `Screens/` passed.
- Without the ban, `Views.swift` created again passed, and so did a new `ci.yml`.
- The lesson script passed on the two folders, and passed on the top folder alone by reading no screen.
- With #79's `[docs]` and `[comments]` lines added: no finding in the app's Swift, one in the jobs ADR as above.
- CI's build step (`build-for-testing`, Swift 6, warnings as errors) on that copy: `** TEST BUILD SUCCEEDED **`,
  the app, the widget and the UI tests, from the folders with no project edit. `Nav`, Root and `opens` were built as
  `shapes.md` and the README show them.

Not run here: `VerifyUITests` was built and not driven, so the shots are the verify stage's to compare. SwiftLint
is not on this host; CI runs it.

## The `.drover/arch.toml` lines

The old list is the app's `Views.swift`, deleted and frozen. The collected folders are its `Screens` and `Parts`.
All of it goes in with commit 1, but the `Nav` ban, which commit 2 can add with the type.

```toml
frozen = ["app/Beacon/Views.swift"]    # appended

[[collect]]
dir = "app/Beacon/Screens"
glob = "*.swift"

[[collect]]
dir = "app/Beacon/Parts"
glob = "*.swift"

[[ban]]
pattern = "import "
paths = ["app/Beacon/*.swift"]
except = ["app/Beacon/BeaconApp.swift", "app/Beacon/Root.swift", "app/Beacon/Nav.swift"]
reason = "a view is one file in Screens/ or Parts/; the top folder holds the app, Root and Nav only"

[[ban]]
pattern = "Model"
paths = ["app/Beacon/Parts/*.swift"]
reason = "a part takes values and closures; only a screen reads the model"

[[ban]]
pattern = "Nav"
paths = ["app/Beacon/Parts/*.swift"]
reason = "a part takes values and closures; only a screen opens a screen"

[[size]]
paths = ["app/Beacon/Root.swift"]
max_file_lines = 70
```
