#!/bin/sh
set -eu

base=$(git merge-base HEAD refs/heads/staging 2>/dev/null || true)
if [ -n "$base" ] && git diff --quiet "$base" HEAD -- app .swiftlint.yml .drover/pipelines/swift.toml scripts/swift-check.sh; then
  echo "no app change since staging: skipped"
  exit 0
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
dd="${DROVER_CACHE:-$tmp}/dd"

if ! command -v swiftlint >/dev/null; then
  curl -sSfL -o "$tmp/swiftlint.zip" https://github.com/realm/SwiftLint/releases/download/0.65.1/portable_swiftlint.zip
  unzip -q "$tmp/swiftlint.zip" -d "$tmp/swiftlint"
  PATH="$tmp/swiftlint:$PATH"
fi
swiftlint lint --strict

sim=$(xcrun simctl list devices available | awk -F '[()]' '/iPhone/ { print $2; exit }')
xcodebuild -project app/Beacon.xcodeproj -scheme Beacon -destination "id=$sim" -derivedDataPath "$dd" CODE_SIGNING_ALLOWED=NO build-for-testing

app="$dd/Build/Products/Debug-iphonesimulator/Beacon.app"
test "$(plutil -extract CFBundleIcons.CFBundlePrimaryIcon.CFBundleIconName raw "$app/Info.plist")" = AppIcon
xcrun assetutil --info "$app/Assets.car" | grep '"Name" : "AppIcon"'
ls -l "$app"/AppIcon*.png

cd app/BeaconKit
xcodebuild -scheme BeaconKit -destination "id=$sim" OTHER_SWIFT_FLAGS=-warnings-as-errors test
