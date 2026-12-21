#!/usr/bin/env bash
# Builds, packages, signs, and (without --dry-run) publishes an Onset release.
#
# Usage:
#   scripts/release.sh <stable|nightly> [version] [--dry-run <folder>] [--windows-installer <file>] [--skip-windows]
#
# Environment:
#   CODESIGN_IDENTITY              Developer ID or local signing identity SHA-1 / name.
#   CODESIGN_KEYCHAIN              Optional keychain path for CODESIGN_IDENTITY.
#   NOTARY_PROFILE                 Keychain profile for xcrun notarytool, OR set all three below:
#   NOTARY_APPLE_ID                Apple ID for notarization.
#   NOTARY_PASSWORD                App-specific password for notarization.
#   NOTARY_TEAM_ID                 Apple Developer Team ID.
#   ONSET_RELEASE_SIGNING_KEY      Base64 32-byte Ed25519 signing seed (used in CI).
#   ONSET_RELEASE_SIGNING_KEY_FILE Path to seed file (defaults to ~/.local/share/onset-release/signing-seed.b64).
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

REPO_SLUG="steven-3/onset"

usage() {
    echo "usage: scripts/release.sh <stable|nightly> [version] [--dry-run <folder>] [--windows-installer <file>] [--skip-windows]" >&2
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
windows_installer_arg=""
skip_windows=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --dry-run)
            [[ $# -ge 2 ]] || { echo "release.sh: --dry-run needs a folder" >&2; exit 1; }
            dry_run_dir="$2"
            shift 2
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

# 1. Refuse a dirty working tree so every release maps to an exact commit.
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
    head_tag="$(git describe --tags --exact-match HEAD 2>/dev/null || true)"
    tag_version=""
    if [[ "$head_tag" =~ ^v([0-9]+\.[0-9]+\.[0-9]+.*)$ ]]; then
        tag_version="${BASH_REMATCH[1]}"
    fi
    version_arg="${version_arg#v}"
    if [[ -n "$version_arg" && -n "$tag_version" && "$version_arg" != "$tag_version" ]]; then
        echo "release.sh: version argument '$version_arg' does not match HEAD tag '$head_tag'" >&2
        exit 1
    fi
    version="${version_arg:-$tag_version}"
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
    version="${base_version}-nightly.${commit_date}"
    tag="nightly"
fi

# Verify signing key availability before spending minutes building.
key_args=()
if [[ -n "${ONSET_RELEASE_SIGNING_KEY:-}" ]]; then
    :
else
    key_file="${ONSET_RELEASE_SIGNING_KEY_FILE:-$HOME/.local/share/onset-release/signing-seed.b64}"
    if [[ ! -f "$key_file" ]]; then
        echo "release.sh: missing signing key (set ONSET_RELEASE_SIGNING_KEY or ONSET_RELEASE_SIGNING_KEY_FILE; default $key_file not found)" >&2
        exit 1
    fi
    key_args=(--key-file "$key_file")
fi

# Resolve output directory (keep dry-run folder; clean temp dir after upload).
cleanup_out=0
if [[ -n "$dry_run_dir" ]]; then
    mkdir -p "$dry_run_dir"
    out_dir="$(cd "$dry_run_dir" && pwd)"
else
    out_dir="$(mktemp -d)"
    cleanup_out=1
    trap 'if [[ "$cleanup_out" -eq 1 ]]; then rm -rf "$out_dir"; fi' EXIT
fi

notary_mode="none"
if [[ -n "${NOTARY_PROFILE:-}" ]]; then
    notary_mode="profile"
elif [[ -n "${NOTARY_APPLE_ID:-}" && -n "${NOTARY_PASSWORD:-}" && -n "${NOTARY_TEAM_ID:-}" ]]; then
    notary_mode="credentials"
fi

export ONSET_VERSION="$version"
export ONSET_BUILD="$build"
export ONSET_CHANNEL="$channel"
if [[ "$notary_mode" != "none" && -n "${CODESIGN_IDENTITY:-}" ]]; then
    export CODESIGN_TIMESTAMP=1
fi

echo "==> Onset release: channel=$channel version=$version build=$build commit=$commit tag=$tag"

# 2. Build Mac app with compiled-in ONSET_* values.
./apps/macos/build.sh --release
app_path="$REPO_ROOT/apps/macos/.build/Build/Products/Release/Onset.app"
if [[ ! -d "$app_path" ]]; then
    echo "release.sh: expected Onset.app at '$app_path'" >&2
    exit 1
fi

mac_zip_name="Onset-${version}-mac-arm64.zip"
mac_zip="$out_dir/$mac_zip_name"
rm -f "$mac_zip"
ditto -c -k --keepParent "$app_path" "$mac_zip"

if [[ "$notary_mode" == "profile" ]]; then
    echo "==> Submitting $mac_zip_name for Apple notarization (profile)"
    xcrun notarytool submit "$mac_zip" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$app_path"
    rm -f "$mac_zip"
    ditto -c -k --keepParent "$app_path" "$mac_zip"
elif [[ "$notary_mode" == "credentials" ]]; then
    echo "==> Submitting $mac_zip_name for Apple notarization (App Store Connect credentials)"
    xcrun notarytool submit "$mac_zip" \
        --apple-id "$NOTARY_APPLE_ID" \
        --password "$NOTARY_PASSWORD" \
        --team-id "$NOTARY_TEAM_ID" \
        --wait
    xcrun stapler staple "$app_path"
    rm -f "$mac_zip"
    ditto -c -k --keepParent "$app_path" "$mac_zip"
else
    echo "==> Notarization skipped (set NOTARY_PROFILE or NOTARY_APPLE_ID, NOTARY_PASSWORD, and NOTARY_TEAM_ID to notarize and staple)"
fi

# 3. Build or stage Windows installer when toolchain or prebuilt installer is present.
win_exe=""
win_exe_name="Onset-Setup-${version}.exe"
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
    make windows-installer
    built_exe="$REPO_ROOT/target/windows-cross/Onset-Setup-${version}.exe"
    if [[ ! -f "$built_exe" ]]; then
        echo "release.sh: expected Windows installer at $built_exe" >&2
        exit 1
    fi
    win_exe="$out_dir/$win_exe_name"
    cp "$built_exe" "$win_exe"
else
    echo "==> Windows installer omitted: cross toolchain (mingw-w64, cmake, makensis) unavailable or skipped; windows-x64 left out of manifest"
fi

# 4. Write manifest and sign it with the shared signing tool.
manifest_name="onset-${channel}.json"
manifest_path="$out_dir/$manifest_name"
sig_path="${manifest_path}.sig"

python3 - "$manifest_path" "$channel" "$version" "$build" "$commit" "$published" "$tag" "$REPO_SLUG" "$mac_zip" "$win_exe" <<'PY'
import hashlib, json, os, sys

manifest_path, channel, version, build_str, commit, published, tag, repo_slug, mac_zip, win_exe = sys.argv[1:]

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
        "macos": "14.0",
        "windows": "10.0.19041",
    },
    "assets": assets,
}

with open(manifest_path, "w", encoding="utf-8") as fh:
    json.dump(manifest, fh, indent=2)
    fh.write("\n")
PY

echo "==> Signing $manifest_name"
cargo run --quiet --release -p inflect-update --bin onset-release-sign -- sign "$manifest_path" ${key_args[@]+"${key_args[@]}"}
cargo run --quiet --release -p inflect-update --bin onset-release-sign -- verify "$manifest_path"

# 5. Stop here for --dry-run, or publish via gh release (assets first, manifest last).
if [[ -n "$dry_run_dir" ]]; then
    echo "==> Dry run complete: $out_dir"
    ls -lh "$out_dir"
    exit 0
fi

if ! command -v gh >/dev/null 2>&1; then
    echo "release.sh: gh CLI not found; install GitHub CLI to publish" >&2
    exit 1
fi

asset_files=("$mac_zip")
if [[ -n "$win_exe" ]]; then
    asset_files+=("$win_exe")
fi

if [[ "$channel" == "stable" ]]; then
    echo "==> Publishing stable release $tag (draft -> assets -> manifest -> live)"
    gh release create "$tag" "${asset_files[@]}" \
        --repo "$REPO_SLUG" \
        --draft \
        --target "$commit" \
        --title "Onset $version" \
        --generate-notes
    gh release upload "$tag" "$sig_path" "$manifest_path" \
        --repo "$REPO_SLUG" \
        --clobber
    gh release edit "$tag" \
        --repo "$REPO_SLUG" \
        --draft=false \
        --latest
else
    echo "==> Publishing nightly pre-release (assets first, manifest last)"
    notes="Automated nightly build from main ($commit, build $build)."
    if gh release view nightly --repo "$REPO_SLUG" >/dev/null 2>&1; then
        # Upload new binary assets before the new manifest points to them.
        gh release upload nightly "${asset_files[@]}" \
            --repo "$REPO_SLUG" \
            --clobber
        gh release upload nightly "$sig_path" "$manifest_path" \
            --repo "$REPO_SLUG" \
            --clobber
        git tag -f nightly "$commit"
        git push -f origin refs/tags/nightly
        gh release edit nightly \
            --repo "$REPO_SLUG" \
            --prerelease \
            --target "$commit" \
            --title "Onset Nightly ($version)" \
            --notes "$notes"
        # Prune older dated nightly binaries now that the new manifest is live.
        keep_mac="$mac_zip_name"
        keep_win="$win_exe_name"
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
        git tag -f nightly "$commit"
        git push -f origin refs/tags/nightly
        gh release create nightly "${asset_files[@]}" \
            --repo "$REPO_SLUG" \
            --prerelease \
            --target "$commit" \
            --title "Onset Nightly ($version)" \
            --notes "$notes"
        gh release upload nightly "$sig_path" "$manifest_path" \
            --repo "$REPO_SLUG" \
            --clobber
    fi
fi

echo "==> Published $channel release $version (tag $tag)"
