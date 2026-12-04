## Summary

Decision: The one hot file is the rules file drover's architecture check reads. It is hot because every earlier clean-up of a hot file had to write its rules there; no feature ever edited it and no two PRs ever collided on it. It stays one file, marked as shared under a limit of 120 lines (80 after this change), which takes it off the list.

Slices: one small PR that changes one line of that file and adds a four-line block. No product code moves.

Open questions: (1) Should drover leave this file out of every repo's hot list by itself? Four of your other repos already carry the same exemption by hand. Not needed for this issue.

# ADR: hotspots week of 2026-11-30: arch.toml stays one file, shared under a limit (#201)

Status: proposed (architect lane, 2026-12-04). Read `README.md` first: it has the five PRs and who edits the file.

## Question

The report lists one file, `.drover/arch.toml`: the file every hot-file conversion writes its result to. Is it
a list that PRs collide on and that needs a new layout, or is it hot only because converting was the work of
these two weeks?

## Options

| | Option | Verdict |
|---|---|---|
| A | Leave it: the count falls to 2 on 2026-12-05 | no: three more structure PRs inside two weeks put it back on the list, and each listing files an issue and an architect round that finds the same thing |
| B | Mark it `shared` under a `[[size]]` limit | **chosen** |
| C | Fragments in a folder, one per area, joined by `sh scripts/gen.sh`; the file listed `generated` | not now: the right layout once PRs do collide on it. It needs a script that merges the top-level arrays of every fragment, and the check would read a file that its own `generate` command writes. Today that is machinery for a 76-line file with no collision |
| D | Freeze it | no: a frozen file refuses added lines, and the next conversion must add its lines here |
| E | Several config files, one per kind of rule | not ours: the check reads one `--config` file and has no include |

## Decision

1. **Shared.** `.drover/arch.toml` joins the `shared` list. It is not a list features append to: only
   structure PRs edit it, one ADR at a time.
2. **The limit is 120 lines.** The file is 76 lines, 80 after this PR. The two conversions that added rules
   added 16 and 25 lines, so 40 lines is room for about two more.
3. **At the limit an ADR decides.** The ADR whose lines do not fit either raises the number or moves the file
   to option C. A feature PR never raises it.
4. **Not done.** No fragments folder and no change to `scripts/gen.sh`. No line in `.drover/rules.md` about who
   edits the file: nothing would enforce it. `.drover/rules.md` itself is not listed (2 PRs in the window) and
   is left alone.

## Consequences

- The file leaves the list when the PR merges, and structure PRs stop filing this issue.
- Two PRs that both edit the file may now run side by side. If they collide, the later one takes an update
  round and merges two TOML entries by hand. None has collided so far.
- Once it is `shared`, the hot list no longer watches the file. The limit is the only tripwire a tool enforces;
  it is set low so that the question comes back as an ADR, not as a surprise.
- The check now walks the `.drover` folder too, because a size rule names a path in it: 269 files, up from 259.
  It finds nothing there today.
- The limit counts lines, so an entry removed (as #70 did) gives room back.

Run here, on staging 6c3fe24 with the installed `drover arch-check --config <copy>`, the copy being today's
file plus the two hunks below (80 lines):

- `arch-check: 269 files, 0 violations`, exit 0, and the same with `--base HEAD~1`.
- Without the `[[size]]` block: exit 1, ``shared `.drover/arch.toml` falls under no `[[size]]` rule: a shared
  file must be kept from growing``. So both hunks go in together.
- With the limit at 50: exit 1, ``.drover/arch.toml:1: `.drover/arch.toml` is 76 lines, over 50 (baseline
  None)``. So the limit is enforced on a file in a dot folder.

Not run here: `drover hotspots` reads the file from the integration head, so the file leaving the list shows
only after the merge. drover's own doc says a `shared` file is left out, and three other fleets that list
theirs `shared` do not have it on their hot lists today.

## Open questions for the owner

1. **A default in drover.** Every repo that converts hot files makes this file hot by doing so. Three of your
   other repos list it `shared` and one generates it, each after its own architect round. drover could treat
   the file as decided in every repo. That is a drover issue, not part of this PR.

## The `.drover/arch.toml` lines

The data shape of this ADR is these lines. The `shared` line gains one entry:

```toml
shared = ["cli/Cargo.toml", "cli/src/install.rs", "cli/src/status.rs", ".drover/arch.toml"]
```

One block is added after the `[[size]]` block for `cli/src/serve/**` and before `[docs]`:

```toml
[[size]]
paths = [".drover/arch.toml"]
max_file_lines = 120
```
