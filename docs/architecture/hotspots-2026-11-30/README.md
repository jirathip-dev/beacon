## Summary

Decision: The one hot file is the rules file drover's architecture check reads. It is hot because every earlier clean-up of a hot file had to write its rules there; no feature ever edited it and no two PRs ever collided on it. It stays one file, marked as shared under a limit of 120 lines (80 after this change), which takes it off the list.

Slices: one small PR that changes one line of that file and adds a four-line block. No product code moves.

Open questions: (1) Should drover leave this file out of every repo's hot list by itself? Four of your other repos already carry the same exemption by hand. Not needed for this issue.

# hotspots: beacon week of 2026-11-30 (#201)

Read this file, then `adr.md` (options, decision, consequences, the run, the `.drover/arch.toml` lines).

## Where it stands (staging 6c3fe24)

`.drover/arch.toml` is 76 lines and has five commits, all inside the 14-day window:

| PR | merged | what it was | lines in the file |
|---|---|---|---|
| #63 (issue #59) | 11-21 | hotspots slice 0; created the file | +33 |
| #64 (issue #61) | 11-21 | hotspots slice 1: one file per command | +17 −1 |
| #65 (issue #62) | 11-21 | hotspots slice 2: serve as a folder | +26 −1 |
| #70 (issue #68) | 11-28 | removed the line cap, so its two entries | −5 |
| #83 (issue #79) | 12-01 | turned on the docs and comments checks | +7 |

- All five are PRs about the repo's structure. Three are the slices of one ADR and ran in order.
- No feature PR has touched the file. It has no predicted conflict and no update round.
- The architect role says each conversion adds its lines to this file in the converting PR. So the count
  measures how much converting was done, not how many features meet there.
- From 2026-12-05 the three PRs of 11-21 are out of the window and the count is 2. It comes back with the
  next burst of structure work, and each time costs an architect round.

It is none of the three classes: features do not append to it, no command writes it, and it is neither docs
nor CI. It is touched by nature when the structure changes, which is what `shared` is for.

## How the callers read, after

The callers are the PRs that need the file changed. Nothing changes for them but the last case.

A hot-file conversion adds the lines its ADR ends with, in the converting PR, as today (an invented one):

```toml
frozen = ["cli/src/config.rs"]         # appended

[[collect]]
dir = "cli/src/config"
glob = "*.rs"
```

A feature PR does not open the file. When it fills a shared file's limit it takes code out of that file first
(decision 8 of `../hotspots-2026-11-16/adr.md`); `cli/src/install.rs` is at 109 of 110 today.

A PR that would grow the file past its own limit is refused at `drover turn done`, before review:

```text
.drover/arch.toml:1: `.drover/arch.toml` is 121 lines, over 120 (baseline None)
```

The ADR whose lines need the room then decides: raise the number, or cut the file into fragments that
`sh scripts/gen.sh` joins (option C in `adr.md`).

## Who edits the file

| who | what |
|---|---|
| the impl PR of an approved ADR | the lines the ADR ends with: any entry |
| the lesson lane | a `[[layer]]` or `[[ban]]` for a crossing or call that keeps coming back |
| a PR that deletes or renames a listed path | that path's entries, as #70 did |
| a feature PR | nothing; a raise of a size limit is an ADR's line |

Rev checks an impl PR's diff against its ADR, and the limit bounds the growth. No tool checks who the editor
is. The code's own boundaries (the three layers and two bans) do not change.

## State

There is no statechart: the file has no runtime state. It has one threshold, 120 lines, and what happens
there is above.

## Slice

One PR, this issue's: the two hunks at the end of `adr.md`, in `.drover/arch.toml` only. `src/` net +0. Its
proof is `drover arch-check` exiting 0; after the merge `drover hotspots beacon` no longer lists the file.
