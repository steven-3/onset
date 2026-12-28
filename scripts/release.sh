#!/usr/bin/env bash
# Builds, notarizes, signs, and publishes an Onset release.
#
# Usage:
#   scripts/release.sh <stable|nightly> [version] [--dry-run <folder>] [--windows-installer <file>] [--skip-windows]
#   scripts/release.sh <stable|nightly> [version] --stage <build|notarize|sign|publish> <folder> [--windows-installer <file>] [--skip-windows]
#
# Stages allow CI to isolate secrets per step:
#   build    Needs only CODESIGN_IDENTITY (and optional CODESIGN_KEYCHAIN, CODESIGN_TIMESTAMP=1).
#   notarize Needs only NOTARY_PROFILE or NOTARY_APPLE_ID + NOTARY_PASSWORD + NOTARY_TEAM_ID.
#   sign     Needs only ONSET_RELEASE_SIGNING_KEY (or ONSET_RELEASE_SIGNING_KEY_FILE).
#            sign and publish take ONSET_RELEASE_OLD_PUBLIC_KEY while the key is being rotated.
#   publish  Needs only GH_TOKEN (for gh release); refuses ad-hoc signed Mac builds.
#
# ONSET_ENGINE=blood takes the Mac engine in Blood (scripts/build-apple.sh), which needs macOS 14.4.
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

REPO_SLUG="steven-3/onset"
SIGN_BIN="$REPO_ROOT/target/release/onset-release-sign"

usage() {
    cat >&2 <<'EOF'
usage:
  scripts/release.sh <stable|nightly> [version] [--dry-run <folder>] [--windows-installer <file>] [--skip-windows]
  scripts/release.sh <stable|nightly> [version] --stage <build|notarize|sign|publish> <folder> [--windows-installer <file>] [--skip-windows]
EOF
    exit 1
}

[[ $# -ge 1 ]] || usage
channel="$1"
shift
case "$channel" in
    stable|nightly) ;;
    *) echo "release.sh: channel must be 'stable' or 'nightly' (got '$channel')" >&2; usage ;;
esac

version_arg=""
dry_run_dir=""
stage=""
stage_dir=""
windows_installer_arg=""
skip_windows=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --dry-run)
            [[ $# -ge 2 ]] || { echo "release.sh: --dry-run needs a folder" >&2; exit 1; }
            dry_run_dir="$2"
            shift 2
            ;;
        --stage)
            [[ $# -ge 3 ]] || { echo "release.sh: --stage needs <build|notarize|sign|publish> <folder>" >&2; exit 1; }
            stage="$2"
            stage_dir="$3"
            shift 3
            ;;
        --version)
            [[ $# -ge 2 ]] || { echo "release.sh: --version needs a value" >&2; exit 1; }
            version_arg="$2"
            shift 2
            ;;
        --windows-installer)
            [[ $# -ge 2 ]] || { echo "release.sh: --windows-installer needs a file" >&2; exit 1; }
            windows_installer_arg="$2"
            shift 2
            ;;
        --skip-windows)
            skip_windows=1
            shift
            ;;
        -h|--help)
            usage
            ;;
        -*)
            echo "release.sh: unknown flag '$1'" >&2
            usage
            ;;
        *)
            if [[ -n "$version_arg" ]]; then
                echo "release.sh: unexpected argument '$1'" >&2
                usage
            fi
            version_arg="$1"
            shift
            ;;
    esac
done

if [[ -n "$stage" && -n "$dry_run_dir" ]]; then
    echo "release.sh: cannot combine --stage with --dry-run" >&2
    exit 1
fi

if [[ -n "$stage" ]]; then
    case "$stage" in
        build|notarize|sign|publish) ;;
        *) echo "release.sh: unknown stage '$stage' (expected build, notarize, sign, or publish)" >&2; exit 1 ;;
    esac
fi

is_adhoc_identity() {
    [[ -z "${CODESIGN_IDENTITY:-}" || "${CODESIGN_IDENTITY:-}" == "-" ]]
}

# Verifies that the Mac zip contains a strictly valid, non-ad-hoc signed Onset.app.
verify_mac_zip_not_adhoc() {
    local zip_path="$1"
    if [[ ! -f "$zip_path" ]]; then
        echo "release.sh: Mac archive missing: $zip_path" >&2
        exit 1
    fi
    local tmp_verify
    tmp_verify="$(mktemp -d)"
    ditto -x -k "$zip_path" "$tmp_verify"
    local app="$tmp_verify/Onset.app"
    if [[ ! -d "$app" ]]; then
        rm -rf "$tmp_verify"
        echo "release.sh: Mac archive '$zip_path' does not contain Onset.app" >&2
        exit 1
    fi
    if ! codesign --verify --deep --strict "$app" >/dev/null 2>&1; then
        rm -rf "$tmp_verify"
        echo "release.sh: refusing to publish: Onset.app inside '$zip_path' failed codesign --verify --deep --strict" >&2
        exit 1
    fi
    local info
    info="$(codesign -dvv "$app" 2>&1 || true)"
    rm -rf "$tmp_verify"
    if grep -q '^Signature=adhoc$' <<<"$info" || ! grep -q '^Authority=' <<<"$info"; then
        echo "release.sh: refusing to publish an ad-hoc signed Mac build (no signing Authority); an ad-hoc release cannot update itself" >&2
        exit 1
    fi
}

# Refuses to ship a program that still carries the builder's home folder, and so their account name.
refuse_private_paths() {
    local folder="$1" file found=0
    while IFS= read -r -d '' file; do
        if LC_ALL=C grep -a -q -F "$HOME" "$file"; then
            echo "release.sh: refusing to release: '$file' contains the path of this machine's home folder" >&2
            found=1
        fi
    done < <(find "$folder" -type f -print0)
    [[ "$found" -eq 0 ]] || exit 1
}

resolve_commit_metadata() {
    if [[ -n "$(git status --porcelain)" ]]; then
        echo "release.sh: refusing to release from a dirty working tree. Commit or stash changes first." >&2
        exit 1
    fi

    commit="$(git rev-parse HEAD)"
    build="$(TZ=UTC git show -s --format=%cd --date=format-local:%Y%m%d%H%M HEAD)"
    published="$(TZ=UTC git show -s --format=%cd --date=format-local:%Y-%m-%dT%H:%M:%SZ HEAD)"
    commit_date="$(TZ=UTC git show -s --format=%cd --date=format-local:%Y%m%d HEAD)"
    base_version="$(awk '/^\[workspace\.package\]/ {s=1; next} /^\[/ {s=0} s && /^version *=/ {gsub(/^[^"]*"|".*$/, ""); print; exit}' Cargo.toml)"

    if [[ "$channel" == "stable" ]]; then
        # The commit can carry other tags, such as nightly.
        local head_versions
        head_versions="$(git tag --points-at HEAD --list 'v[0-9]*.[0-9]*.[0-9]*' | sed 's/^v//')"
        version="${version_arg#v}"
        if [[ -z "$version" && "$head_versions" == *$'\n'* ]]; then
            echo "release.sh: HEAD has more than one version tag, pass the version:" $head_versions >&2
            exit 1
        fi
        version="${version:-$head_versions}"
        if [[ -n "$head_versions" ]] && ! grep -qxF -- "$version" <<<"$head_versions"; then
            echo "release.sh: version argument '$version' does not match the version tag on HEAD:" $head_versions >&2
            exit 1
        fi
        if [[ -z "$version" ]]; then
            echo "release.sh: stable release requires a version argument or a v<version> tag on HEAD" >&2
            exit 1
        fi
        if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
            echo "release.sh: invalid stable version '$version'" >&2
            exit 1
        fi
        tag="v${version}"
    else
        if [[ -n "$version_arg" ]]; then
            echo "release.sh: nightly computes its version automatically; do not pass '$version_arg'" >&2
            exit 1
        fi
        # With the time (UTC), so that two Nightlies of one day differ in name and in file.
        version="${base_version}-nightly.${commit_date}-${build:8}"
        tag="nightly"
    fi
}

check_signing_key_available() {
    key_args=()
    if [[ -n "${ONSET_RELEASE_SIGNING_KEY:-}" ]]; then
        :
    else
        local key_file
        key_file="${ONSET_RELEASE_SIGNING_KEY_FILE:-$HOME/.local/share/onset-release/signing-seed.b64}"
        if [[ ! -f "$key_file" ]]; then
            echo "release.sh: missing signing key (set ONSET_RELEASE_SIGNING_KEY or ONSET_RELEASE_SIGNING_KEY_FILE; default $key_file not found)" >&2
            exit 1
        fi
        key_args=(--key-file "$key_file")
    fi
}

stage_build() {
    local out_dir="$1"
    local allow_adhoc="$2"

    resolve_commit_metadata

    if is_adhoc_identity; then
        if [[ "$allow_adhoc" -eq 1 ]]; then
            echo "==> WARNING: CODESIGN_IDENTITY is unset; building an ad-hoc signed Mac app (--dry-run only; publishing ad-hoc builds is refused because they cannot update themselves)"
        else
            echo "release.sh: refusing to build for publish without CODESIGN_IDENTITY (an ad-hoc signed Mac build cannot update itself; pass --dry-run <folder> for an ad-hoc local build)" >&2
            exit 1
        fi
    fi

    export ONSET_VERSION="$version"
    export ONSET_BUILD="$build"
    export ONSET_CHANNEL="$channel"
    if [[ -z "${CODESIGN_TIMESTAMP:-}" ]] && ! is_adhoc_identity; then
        if [[ -n "${NOTARY_PROFILE:-}" ]] || [[ -n "${NOTARY_APPLE_ID:-}" && -n "${NOTARY_PASSWORD:-}" && -n "${NOTARY_TEAM_ID:-}" ]]; then
            export CODESIGN_TIMESTAMP=1
        fi
    fi

    echo "==> Onset release build: channel=$channel version=$version build=$build commit=$commit tag=$tag"

    ./apps/macos/build.sh --release
    local app_path="$REPO_ROOT/apps/macos/.build/Build/Products/Release/Onset.app"
    if [[ ! -d "$app_path" ]]; then
        echo "release.sh: expected Onset.app at '$app_path'" >&2
        exit 1
    fi
    local helper
    for helper in inflect-stt-worker inflect-llm-worker inflect-apple-worker onset-helper; do
        if ! codesign --verify --strict "$app_path/Contents/Helpers/$helper" >/dev/null 2>&1; then
            echo "release.sh: $helper is missing from Onset.app or not signed" >&2
            exit 1
        fi
    done
    refuse_private_paths "$app_path"

    local mac_zip_name="Onset-${version}-mac-arm64.zip"
    local mac_zip="$out_dir/$mac_zip_name"
    rm -f "$mac_zip"
    ditto -c -k --keepParent "$app_path" "$mac_zip"

    if [[ "$allow_adhoc" -eq 0 ]]; then
        verify_mac_zip_not_adhoc "$mac_zip"
    fi

    # The program with the names of its functions, to read a crash report with (docs/RELEASING.md).
    # It is not published.
    local symbols="$REPO_ROOT/apps/macos/.build/Symbols/Onset"
    if [[ "$(dwarfdump --uuid "$symbols" | cut -d' ' -f2)" != "$(dwarfdump --uuid "$app_path/Contents/MacOS/Onset" | cut -d' ' -f2)" ]]; then
        echo "release.sh: $symbols is not from this build" >&2
        exit 1
    fi
    refuse_private_paths "$(dirname "$symbols")"
    ditto -c -k "$symbols" "$out_dir/Onset-${version}-mac-symbols.zip"

    # Build the manifest signing tool now so the later sign stage executes the binary directly
    # without invoking cargo or build scripts while ONSET_RELEASE_SIGNING_KEY is in the environment.
    echo "==> Building onset-release-sign"
    cargo build --quiet --release -p inflect-update --bin onset-release-sign

    local win_exe=""
    local win_exe_name="Onset-Setup-${version}.exe"
    if [[ -n "$windows_installer_arg" ]]; then
        if [[ ! -f "$windows_installer_arg" ]]; then
            echo "release.sh: --windows-installer file not found: $windows_installer_arg" >&2
            exit 1
        fi
        win_exe="$out_dir/$win_exe_name"
        cp "$windows_installer_arg" "$win_exe"
        echo "==> Included prebuilt Windows installer: $win_exe_name"
    elif [[ "$skip_windows" -eq 0 ]] \
        && command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1 \
        && command -v x86_64-w64-mingw32-objdump >/dev/null 2>&1 \
        && command -v cmake >/dev/null 2>&1 \
        && command -v makensis >/dev/null 2>&1
    then
        echo "==> Building Windows cross-compiled binaries and installer"
        make windows-cross
        # The setup program is compressed, so check what goes into it.
        refuse_private_paths "$REPO_ROOT/target/windows-cross/Onset"
        make windows-installer
        local built_exe="$REPO_ROOT/target/windows-cross/Onset-Setup-${version}.exe"
        if [[ ! -f "$built_exe" ]]; then
            echo "release.sh: expected Windows installer at $built_exe" >&2
            exit 1
        fi
        win_exe="$out_dir/$win_exe_name"
        cp "$built_exe" "$win_exe"
    else
        echo "==> Windows installer omitted: cross toolchain (mingw-w64, cmake, makensis) unavailable or skipped; windows-x64 left out of manifest"
    fi

    local min_macos
    min_macos="$(plutil -extract LSMinimumSystemVersion raw "$app_path/Contents/Info.plist")"
    local manifest_path="$out_dir/onset-${channel}.json"
    python3 - "$manifest_path" "$channel" "$version" "$build" "$commit" "$published" "$tag" "$REPO_SLUG" "$mac_zip" "$win_exe" "$min_macos" <<'PY'
import hashlib, json, os, sys

manifest_path, channel, version, build_str, commit, published, tag, repo_slug, mac_zip, win_exe, min_macos = sys.argv[1:]

def asset_entry(path: str) -> dict:
    h = hashlib.sha256()
    size = 0
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(65536), b""):
            h.update(chunk)
            size += len(chunk)
    name = os.path.basename(path)
    return {
        "url": f"https://github.com/{repo_slug}/releases/download/{tag}/{name}",
        "size": size,
        "sha256": h.hexdigest(),
    }

assets = {
    "macos-arm64": asset_entry(mac_zip),
}
if win_exe:
    assets["windows-x64"] = asset_entry(win_exe)

manifest = {
    "schema": 1,
    "channel": channel,
    "version": version,
    "build": int(build_str),
    "commit": commit,
    "published": published,
    "notes_url": f"https://github.com/{repo_slug}/releases/tag/{tag}",
    "min_os": {
        "macos": min_macos,
        "windows": "10.0.19041",
    },
    "assets": assets,
}

with open(manifest_path, "w", encoding="utf-8") as fh:
    json.dump(manifest, fh, indent=2)
    fh.write("\n")
PY
}

stage_notarize() {
    local out_dir="$1"
    local manifest_path="$out_dir/onset-${channel}.json"
    if [[ ! -f "$manifest_path" ]]; then
        echo "release.sh: manifest not found for notarize stage: $manifest_path" >&2
        exit 1
    fi

    local notary_mode="none"
    if [[ -n "${NOTARY_PROFILE:-}" ]]; then
        notary_mode="profile"
    elif [[ -n "${NOTARY_APPLE_ID:-}" && -n "${NOTARY_PASSWORD:-}" && -n "${NOTARY_TEAM_ID:-}" ]]; then
        notary_mode="credentials"
    fi

    if [[ "$notary_mode" == "none" ]]; then
        echo "==> Notarization skipped (set NOTARY_PROFILE or NOTARY_APPLE_ID, NOTARY_PASSWORD, and NOTARY_TEAM_ID to notarize and staple)"
        return 0
    fi

    local mac_zip_name
    mac_zip_name="$(python3 - "$manifest_path" <<'PY'
import json, os, sys
from urllib.parse import urlparse
m = json.load(open(sys.argv[1], encoding="utf-8"))
print(os.path.basename(urlparse(m["assets"]["macos-arm64"]["url"]).path))
PY
)"
    local mac_zip="$out_dir/$mac_zip_name"
    verify_mac_zip_not_adhoc "$mac_zip"

    if [[ "$notary_mode" == "profile" ]]; then
        echo "==> Submitting $mac_zip_name for Apple notarization (profile)"
        xcrun notarytool submit "$mac_zip" --keychain-profile "$NOTARY_PROFILE" --wait
    else
        echo "==> Submitting $mac_zip_name for Apple notarization (App Store Connect credentials)"
        xcrun notarytool submit "$mac_zip" \
            --apple-id "$NOTARY_APPLE_ID" \
            --password "$NOTARY_PASSWORD" \
            --team-id "$NOTARY_TEAM_ID" \
            --wait
    fi

    local tmp_staple
    tmp_staple="$(mktemp -d)"
    ditto -x -k "$mac_zip" "$tmp_staple"
    xcrun stapler staple "$tmp_staple/Onset.app"
    rm -f "$mac_zip"
    ditto -c -k --keepParent "$tmp_staple/Onset.app" "$mac_zip"
    rm -rf "$tmp_staple"

    python3 - "$manifest_path" "$mac_zip" <<'PY'
import hashlib, json, sys

manifest_path, mac_zip = sys.argv[1:]
with open(manifest_path, encoding="utf-8") as fh:
    manifest = json.load(fh)

h = hashlib.sha256()
size = 0
with open(mac_zip, "rb") as fh:
    for chunk in iter(lambda: fh.read(65536), b""):
        h.update(chunk)
        size += len(chunk)

manifest["assets"]["macos-arm64"]["size"] = size
manifest["assets"]["macos-arm64"]["sha256"] = h.hexdigest()

with open(manifest_path, "w", encoding="utf-8") as fh:
    json.dump(manifest, fh, indent=2)
    fh.write("\n")
PY
}

# With the key the installed apps trust. That is the one in this checkout, except in the bridge
# release of a key rotation (docs/RELEASING.md), which names the old one.
verify_manifest() {
    "$SIGN_BIN" verify "$1" ${ONSET_RELEASE_OLD_PUBLIC_KEY:+--pub-key "$ONSET_RELEASE_OLD_PUBLIC_KEY"}
}

stage_sign() {
    local out_dir="$1"
    local manifest_path="$out_dir/onset-${channel}.json"
    if [[ ! -f "$manifest_path" ]]; then
        echo "release.sh: manifest not found for sign stage: $manifest_path" >&2
        exit 1
    fi

    check_signing_key_available

    if [[ ! -x "$SIGN_BIN" ]]; then
        if [[ "${CI:-}" == "true" ]]; then
            echo "release.sh: prebuilt $SIGN_BIN missing in CI; run --stage build before --stage sign" >&2
            exit 1
        fi
        cargo build --quiet --release -p inflect-update --bin onset-release-sign
    fi

    echo "==> Signing onset-${channel}.json"
    "$SIGN_BIN" sign "$manifest_path" ${key_args[@]+"${key_args[@]}"}
    verify_manifest "$manifest_path"
}

stage_publish() {
    local out_dir="$1"
    local manifest_path="$out_dir/onset-${channel}.json"
    local sig_path="${manifest_path}.sig"
    if [[ ! -f "$manifest_path" || ! -f "$sig_path" ]]; then
        echo "release.sh: missing signed manifest or signature in $out_dir" >&2
        exit 1
    fi

    if [[ ! -x "$SIGN_BIN" ]]; then
        if [[ "${CI:-}" == "true" ]]; then
            echo "release.sh: prebuilt $SIGN_BIN missing in CI; run --stage build before --stage publish" >&2
            exit 1
        fi
        cargo build --quiet --release -p inflect-update --bin onset-release-sign
    fi

    verify_manifest "$manifest_path"

    local meta
    meta="$(python3 - "$manifest_path" "$channel" <<'PY'
import json, os, sys
from urllib.parse import urlparse
manifest_path, expected_channel = sys.argv[1:]
m = json.load(open(manifest_path, encoding="utf-8"))
if m.get("channel") != expected_channel:
    sys.exit(f"manifest channel {m.get('channel')!r} != {expected_channel!r}")
mac_name = os.path.basename(urlparse(m["assets"]["macos-arm64"]["url"]).path)
win_name = ""
if "windows-x64" in m["assets"]:
    win_name = os.path.basename(urlparse(m["assets"]["windows-x64"]["url"]).path)
print(m["version"])
print(m["build"])
print(m["commit"])
print(mac_name)
print(win_name)
PY
)"
    local pub_version pub_build pub_commit mac_zip_name win_exe_name
    pub_version="$(printf '%s\n' "$meta" | sed -n '1p')"
    pub_build="$(printf '%s\n' "$meta" | sed -n '2p')"
    pub_commit="$(printf '%s\n' "$meta" | sed -n '3p')"
    mac_zip_name="$(printf '%s\n' "$meta" | sed -n '4p')"
    win_exe_name="$(printf '%s\n' "$meta" | sed -n '5p')"

    local mac_zip="$out_dir/$mac_zip_name"
    verify_mac_zip_not_adhoc "$mac_zip"

    if ! command -v gh >/dev/null 2>&1; then
        echo "release.sh: gh CLI not found; install GitHub CLI to publish" >&2
        exit 1
    fi

    local asset_files=("$mac_zip")
    if [[ -n "$win_exe_name" ]]; then
        local win_exe="$out_dir/$win_exe_name"
        if [[ ! -f "$win_exe" ]]; then
            echo "release.sh: Windows installer referenced by manifest missing: $win_exe" >&2
            exit 1
        fi
        asset_files+=("$win_exe")
    fi

    if [[ "$channel" == "stable" ]]; then
        local pub_tag="v${pub_version}"
        echo "==> Publishing stable release $pub_tag (draft -> assets -> manifest -> live)"
        gh release create "$pub_tag" "${asset_files[@]}" \
            --repo "$REPO_SLUG" \
            --draft \
            --target "$pub_commit" \
            --title "Onset $pub_version" \
            --generate-notes
        gh release upload "$pub_tag" "$sig_path" "$manifest_path" \
            --repo "$REPO_SLUG" \
            --clobber
        gh release edit "$pub_tag" \
            --repo "$REPO_SLUG" \
            --draft=false \
            --latest
        echo "==> Published stable release $pub_version (tag $pub_tag)"
    else
        echo "==> Publishing nightly pre-release (assets first, manifest last)"
        # Through the API, so the write token never has to be stored in the checkout.
        move_nightly_tag() {
            gh api --silent -X PATCH "repos/$REPO_SLUG/git/refs/tags/nightly" -f sha="$pub_commit" -F force=true 2>/dev/null \
                || gh api --silent -X POST "repos/$REPO_SLUG/git/refs" -f ref=refs/tags/nightly -f sha="$pub_commit"
        }
        local notes="Automated nightly build from main ($pub_commit, build $pub_build)."
        if gh release view nightly --repo "$REPO_SLUG" >/dev/null 2>&1; then
            gh release upload nightly "${asset_files[@]}" \
                --repo "$REPO_SLUG" \
                --clobber
            gh release upload nightly "$sig_path" "$manifest_path" \
                --repo "$REPO_SLUG" \
                --clobber
            move_nightly_tag
            gh release edit nightly \
                --repo "$REPO_SLUG" \
                --prerelease \
                --target "$pub_commit" \
                --title "Onset Nightly ($pub_version)" \
                --notes "$notes"
            local keep_mac="$mac_zip_name"
            local keep_win="$win_exe_name"
            while IFS= read -r existing; do
                [[ -n "$existing" ]] || continue
                case "$existing" in
                    "$keep_mac"|"$keep_win"|"onset-nightly.json"|"onset-nightly.json.sig") ;;
                    Onset-*-mac-arm64.zip|Onset-Setup-*.exe)
                        gh release delete-asset nightly "$existing" --repo "$REPO_SLUG" --yes || true
                        ;;
                esac
            done < <(gh release view nightly --repo "$REPO_SLUG" --json assets --jq '.assets[].name')
        else
            move_nightly_tag
            gh release create nightly "${asset_files[@]}" \
                --repo "$REPO_SLUG" \
                --prerelease \
                --target "$pub_commit" \
                --title "Onset Nightly ($pub_version)" \
                --notes "$notes"
            gh release upload nightly "$sig_path" "$manifest_path" \
                --repo "$REPO_SLUG" \
                --clobber
        fi
        echo "==> Published nightly release $pub_version (tag nightly)"
    fi
}

if [[ -n "$stage" ]]; then
    mkdir -p "$stage_dir"
    out_dir="$(cd "$stage_dir" && pwd)"
    case "$stage" in
        build) stage_build "$out_dir" 0 ;;
        notarize) stage_notarize "$out_dir" ;;
        sign) stage_sign "$out_dir" ;;
        publish) stage_publish "$out_dir" ;;
    esac
    exit 0
fi

# Default all-in-one mode: check signing key and ad-hoc policy before spending minutes building.
check_signing_key_available
if [[ -z "$dry_run_dir" ]] && is_adhoc_identity; then
    echo "release.sh: refusing to publish an ad-hoc signed Mac build (CODESIGN_IDENTITY is unset or '-'); pass --dry-run <folder> for an ad-hoc local build" >&2
    exit 1
fi

cleanup_out=0
if [[ -n "$dry_run_dir" ]]; then
    mkdir -p "$dry_run_dir"
    out_dir="$(cd "$dry_run_dir" && pwd)"
    stage_build "$out_dir" 1
    stage_notarize "$out_dir"
    stage_sign "$out_dir"
    echo "==> Dry run complete: $out_dir"
    ls -lh "$out_dir"
else
    out_dir="$(mktemp -d)"
    cleanup_out=1
    trap 'if [[ "$cleanup_out" -eq 1 ]]; then rm -rf "$out_dir"; fi' EXIT
    stage_build "$out_dir" 0
    stage_notarize "$out_dir"
    stage_sign "$out_dir"
    stage_publish "$out_dir"
    # The folder goes away. The newest 30 are enough: Nightlies are replaced within days.
    symbols_dir="$HOME/.local/share/onset-release/symbols"
    mkdir -p "$symbols_dir"
    cp "$out_dir"/Onset-*-mac-symbols.zip "$symbols_dir/"
    ls -t "$symbols_dir"/Onset-*-mac-symbols.zip | tail -n +31 | while IFS= read -r old; do rm -f "$old"; done
fi
