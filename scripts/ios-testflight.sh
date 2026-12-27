#!/usr/bin/env bash
# Builds the iPhone app, signs it and uploads it to TestFlight, for testers of the own team only.
#
# Nothing about the account is in the repository. It needs:
#   ONSET_IOS_TEAM   the ten-character Apple team id
#   ONSET_ASC_DIR    a folder with AuthKey.p8, key-id and issuer-id of an App Store Connect API key
#                    (default ~/.local/share/onset-release/asc). The key needs Admin access.
# The app record, the three bundle ids and the App Group have to exist at Apple already.
#
#   ./scripts/ios-testflight.sh             Build, sign, upload
#   ./scripts/ios-testflight.sh --archive   Build and sign only
#
# ONSET_TEXT_ENGINE=rust before either puts the Rust text engine in, see scripts/build-ios-core.sh.
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")/.."

team="${ONSET_IOS_TEAM:?set ONSET_IOS_TEAM to the Apple team id}"
keys="${ONSET_ASC_DIR:-$HOME/.local/share/onset-release/asc}"
if [[ -n "$(git status --porcelain)" ]]; then
    echo "ios-testflight: commit first, so that the build can be told from its number" >&2
    exit 1
fi
# Grows with every upload, as Apple wants it.
build="$(date -u +%Y%m%d%H%M)"
login=(-allowProvisioningUpdates -authenticationKeyPath "$keys/AuthKey.p8"
    -authenticationKeyID "$(<"$keys/key-id")" -authenticationKeyIssuerID "$(<"$keys/issuer-id")")

./scripts/build-ios-core.sh
cd apps/ios
xcodegen generate -q
archive=.build/Onset.xcarchive
rm -rf "$archive" .build/export
echo "==> Archiving build $build of $(git rev-parse --short HEAD)"
xcodebuild archive -project Onset.xcodeproj -scheme Onset -quiet -destination "generic/platform=iOS" \
    -derivedDataPath .build/Release -archivePath "$archive" \
    ARCHS=arm64 DEVELOPMENT_TEAM="$team" CURRENT_PROJECT_VERSION="$build" "${login[@]}"

app="$archive/Products/Applications/Onset.app"
for program in "$app/Onset" "$app"/PlugIns/*.appex/Onset*; do
    if strings - "$program" | grep -F "$HOME" >/dev/null; then
        echo "ios-testflight: ${program##*/} carries this machine's home folder" >&2
        exit 1
    fi
done
python3 ../../scripts/check-ios-privacy.py "$app"
if [[ "${1:-}" == "--archive" ]]; then exit 0; fi

cat > .build/export.plist <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>method</key><string>app-store-connect</string>
<key>destination</key><string>upload</string>
<key>teamID</key><string>$team</string>
<key>signingStyle</key><string>automatic</string>
<key>testFlightInternalTestingOnly</key><true/>
<key>manageAppVersionAndBuildNumber</key><false/>
</dict></plist>
PLIST
echo "==> Uploading"
xcodebuild -exportArchive -archivePath "$archive" -exportPath .build/export \
    -exportOptionsPlist .build/export.plist "${login[@]}"
echo "ios-testflight: build $build is with Apple"
