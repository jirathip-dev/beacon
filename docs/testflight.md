# TestFlight: Beacon on your phone (#8)

No laptop needs Xcode. The fleet's Mac host archives, signs and uploads the iPhone app (app + widget); TestFlight
puts it on the phone. The recipe is Cooee's (jirathip-dev/cooee `docs/testflight.md`, cooee#144/#180).

## How a build reaches the phone

1. A merge to `main` queues a run of the `testflight` pipeline (`.drover/pipelines/testflight.toml`). Its one step,
   `upload`, is an `approve` step: it waits for the owner's run card and uploads nothing until it is approved. An
   orchestrator or the owner can also queue a run by hand with `drover pipeline start`.
2. Once approved, the step runs `scripts/testflight.sh` on a macOS host with the fleet secrets `ASC_KEY_ID`,
   `ASC_ISSUER_ID` and `ASC_KEY_P8`. drover hands secrets only to a run of a sha on the integration branch, staging
   or main, never to a pull request's head, and masks them in the log.
3. It registers the bundle ids `dev.jirathip.beacon` (app) and `dev.jirathip.beacon.widget` (widget) if they are
   missing and turns on App Groups for both, finds the app and the latest TestFlight build, and sets the build number
   to that build + 1. Nobody bumps it by hand.
4. `xcodebuild archive` and `-exportArchive` sign with `-allowProvisioningUpdates` and the API key. Apple manages
   the distribution certificate and profiles (cloud signing), so there is no `.p12`, no password and no fastlane.
5. The step's last line names the version, the build number and a TestFlight link (`drover pipeline show`). Apple
   processes the build for a few minutes, then the TestFlight app on the phone offers it. If the step fails, its log
   holds the raw xcodebuild output and a line on the usual signing failures.

## The owner's one-time steps

- The fleet secrets `ASC_KEY_ID`, `ASC_ISSUER_ID` and `ASC_KEY_P8` (the base64 of the `.p8`:
  `base64 -i AuthKey_XXXX.p8 | pbcopy`), each entered on its masked `drover secret request` card. The key needs the
  **Admin** role so it may use cloud-managed distribution certificates. If it can't, the run fails and says so.
- The App Store Connect app record exists (created once by hand: Apps → + → New App): platform **iOS**, name
  **Beacon**, primary language **English (U.S.)**, bundle id **dev.jirathip.beacon**, SKU **beacon-ios**, user access
  **Full Access**. If it is ever missing, the run fails and names these fields.
- In the app's TestFlight tab, create an internal testing group, add yourself to it, then install the TestFlight app on
  the phone.
- Only if a run says the App Group can't be set up: the API can turn App Groups on for an id but can't create the
  group itself. Create it once at developer.apple.com → Certificates, Identifiers & Profiles → Identifiers → App
  Groups → + → `group.dev.jirathip.beacon`, then on both `dev.jirathip.beacon` and `dev.jirathip.beacon.widget` tick
  App Groups and assign that group. Rerun the pipeline.

The build declares that it uses no non-exempt encryption (only HTTPS), so TestFlight doesn't ask about export
compliance for each build.

## Running on GitHub

`.github/workflows/testflight.yml` runs the same `scripts/testflight.sh` on a GitHub `macos-latest` runner of the
public mirror `jirathip-dev/beacon`. It starts only by hand or by dispatch (`workflow_dispatch`) and takes two inputs:
`ref`, the commit sha to build (default the dispatched ref), and `upload` (default `false`). With `upload` off the
script archives and exports the signed build without sending it to TestFlight; with it on, it uploads as the local
pipeline does. On the runner the script signs in a throwaway keychain of its own, deleted when it ends.

The owner sets `ASC_KEY_ID`, `ASC_ISSUER_ID` and `ASC_KEY_P8` (the same values as the fleet secrets) once as Actions
secrets on `jirathip-dev/beacon`. Where TestFlight runs is picked in fleet.toml alone:
`[fleet.beacon.pipeline.testflight] on = "local"` keeps the step above on the fleet's Mac host, `on = "mirror:github"`
dispatches this workflow at the run's sha instead. The owner's approve tap stays on drover's side either way.

## Checking the token script without a key

`scripts/asc-token.swift` signs the App Store Connect token. With a throwaway key it prints a three-part JWT:

```sh
openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out /tmp/AuthKey.p8
ASC_KEY_PATH=/tmp/AuthKey.p8 ASC_KEY_ID=TEST ASC_ISSUER_ID=test swift scripts/asc-token.swift
```
