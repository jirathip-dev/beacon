#!/usr/bin/env bash
set -euo pipefail

: "${ASC_KEY_ID:?}" "${ASC_ISSUER_ID:?}" "${ASC_KEY_P8:?}"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
upload=${TESTFLIGHT_UPLOAD:-true}
if [ -n "${GITHUB_ACTIONS:-}" ]; then
  kc="$tmp/build.keychain-db"
  kcpw=$(openssl rand -hex 16)
  trap 'security delete-keychain "$kc" 2>/dev/null; rm -rf "$tmp"' EXIT
  security create-keychain -p "$kcpw" "$kc"
  security set-keychain-settings "$kc"
  security unlock-keychain -p "$kcpw" "$kc"
  security list-keychains -d user -s "$kc"
  security default-keychain -d user -s "$kc"
fi
export ASC_KEY_PATH="$tmp/AuthKey.p8"
LOG="$tmp/xcodebuild.log"
touch "$LOG"

explain() {
  if grep -qiE 'cloud signing permission|no signing certificate|not have permission' "$LOG"; then
    echo "error: The App Store Connect API key can't cloud-sign. Give the key the Admin role (App Store Connect → Users and Access → Integrations → Team Keys), or ask for another signing route; this pipeline adds no fallback secret." >&2
  fi
  if grep -qiE 'error:.*(app ?group|application-groups)' "$LOG"; then
    echo "error: Signing couldn't use the App Group group.dev.jirathip.beacon. Once, by hand: developer.apple.com → Certificates, Identifiers & Profiles → Identifiers → App Groups → + → group.dev.jirathip.beacon; then under Identifiers tick App Groups on dev.jirathip.beacon and dev.jirathip.beacon.widget and assign the group to both. Then rerun this pipeline." >&2
  fi
}
trap explain ERR

(umask 077 && printf '%s' "$ASC_KEY_P8" | base64 --decode > "$ASC_KEY_PATH")
token=$(swift scripts/asc-token.swift)
api() { curl -gsS --fail-with-body -H "Authorization: Bearer $token" -H 'Content-Type: application/json' "https://api.appstoreconnect.apple.com/v1/$1" "${@:2}"; }
pbx=app/Beacon.xcodeproj/project.pbxproj
ids=$(sed -n 's/.*PRODUCT_BUNDLE_IDENTIFIER = \(.*\);/\1/p' "$pbx" | sort -u)
bundle=dev.jirathip.beacon
group=group.dev.jirathip.beacon
for id in "$bundle" "$bundle.widget"; do
  grep -qx "$id" <<< "$ids" || { echo "error: $pbx has no PRODUCT_BUNDLE_IDENTIFIER $id" >&2; exit 1; }
done
version=$(sed -n 's/.*MARKETING_VERSION = \(.*\);/\1/p' "$pbx" | head -1)

register() {
  local id=$1 name=$2 rec body rid
  rec=$(api "bundleIds?filter[identifier]=$id&fields[bundleIds]=identifier,seedId" | jq -c --arg b "$id" '.data | map(select(.attributes.identifier == $b))[0] // empty')
  if [ -z "$rec" ]; then
    body=$(jq -n --arg b "$id" --arg n "$name" '{data: {type: "bundleIds", attributes: {identifier: $b, name: $n, platform: "IOS"}}}')
    rec=$(api bundleIds -X POST -d "$body" | jq -c .data)
    echo "registered the bundle id $id"
  fi
  rid=$(jq -r .id <<< "$rec")
  if ! api "bundleIds/$rid/bundleIdCapabilities" | jq -e '.data | any(.attributes.capabilityType == "APP_GROUPS")' > /dev/null; then
    body=$(jq -n --arg r "$rid" '{data: {type: "bundleIdCapabilities", attributes: {capabilityType: "APP_GROUPS"}, relationships: {bundleId: {data: {type: "bundleIds", id: $r}}}}}')
    if ! api bundleIdCapabilities -X POST -d "$body" > /dev/null; then
      echo "error: The API key couldn't turn on App Groups for $id. Once, by hand: developer.apple.com → Certificates, Identifiers & Profiles → Identifiers → App Groups → + → $group; then under Identifiers tick App Groups on $bundle and $bundle.widget and assign $group to both. Then rerun this pipeline." >&2
      return 1
    fi
    echo "turned on App Groups for $id"
  fi
  seed=$(jq -r .attributes.seedId <<< "$rec")
}
register "$bundle.widget" "beacon widget"
register "$bundle" beacon
team=$seed
app=$(api "apps?filter[bundleId]=$bundle&fields[apps]=bundleId" | jq -r --arg b "$bundle" '.data | map(select(.attributes.bundleId == $b))[0].id // empty')
if [ -z "$app" ]; then
  echo "error: No App Store Connect app for $bundle. Create it once (Apps → + → New App): platform iOS, name Beacon, primary language English (U.S.), bundle id $bundle, SKU beacon-ios, user access Full Access. Then rerun this pipeline." >&2
  exit 1
fi
latest=$(api "builds?filter[app]=$app&sort=-uploadedDate&limit=1&fields[builds]=version" | jq -r '.data[0].attributes.version // "0"')
build=$((latest + 1))

(cd app && xcodebuild archive -skipMacroValidation -project Beacon.xcodeproj -scheme Beacon -destination 'generic/platform=iOS' \
  -archivePath "$tmp/Beacon.xcarchive" -allowProvisioningUpdates \
  -authenticationKeyPath "$ASC_KEY_PATH" -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER_ID" \
  DEVELOPMENT_TEAM="$team" CODE_SIGN_STYLE=Automatic CURRENT_PROJECT_VERSION="$build" \
  INFOPLIST_KEY_ITSAppUsesNonExemptEncryption=NO 2>&1 | tee -a "$LOG")

cat > "$tmp/export.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>method</key><string>app-store-connect</string>
  <key>destination</key><string>$([ "$upload" = true ] && echo upload || echo export)</string>
  <key>signingStyle</key><string>automatic</string>
  <key>teamID</key><string>$team</string>
  <key>manageAppVersionAndBuildNumber</key><false/>
</dict></plist>
EOF
xcodebuild -exportArchive -archivePath "$tmp/Beacon.xcarchive" -exportOptionsPlist "$tmp/export.plist" \
  -exportPath "$tmp/export" -allowProvisioningUpdates -authenticationKeyPath "$ASC_KEY_PATH" \
  -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER_ID" 2>&1 | tee -a "$LOG"

if [ "$upload" = true ]; then
  echo "Beacon $version ($build) uploaded to TestFlight: https://appstoreconnect.apple.com/apps/$app/testflight/ios"
else
  echo "Beacon $version ($build) built and exported, not uploaded"
fi
