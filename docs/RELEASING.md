# Releasing Onset

Onset publishes two update channels as GitHub Releases on `steven-3/onset`:

- **Stable**: tested releases published under a `v<version>` tag (for example `v0.2.0`). The app checks `https://github.com/steven-3/onset/releases/latest/download/onset-stable.json`.
- **Nightly**: automated builds from `main` published under the moving `nightly` pre-release tag. The app checks `https://github.com/steven-3/onset/releases/download/nightly/onset-nightly.json`.

Every release uses `scripts/release.sh`. Both a local Mac build and GitHub Actions run the same script.

## What Stable promises

A Stable build is a commit from `main` that has passed the test suite and has been used on the Nightly channel without regressions. Nightly receives new features first and may contain bugs.

To promote a Nightly commit to Stable:

1. Verify that CI is green on the target commit and that dictation, focus, and behavior checks pass on macOS.
2. Update the workspace version in `Cargo.toml` if needed, commit the version bump on `main`, and wait for CI.
3. Create an annotated tag `v<version>` on that commit and push the tag:
	```sh
	git tag -a v0.2.0 -m "Onset 0.2.0"
	git push origin v0.2.0
	```
4. The `Stable Release` workflow (`.github/workflows/release.yml`) runs in the GitHub `release` environment (so required reviewers can gate Stable releases), builds, notarizes, signs, and publishes the release as the new `latest` release.

## Cutting a release locally

Start from a clean working tree. `scripts/release.sh` refuses to run on a dirty checkout.

The Mac app holds four helpers in `Contents/Helpers`. The one that follows T3 Code (`onset-helper`) needs Blood: `scripts/install-blood.sh` installs the version that `blood/workspace.blood` names, and a release build stops without it. `apps/macos/build.sh` compiles the one for Apple's on-device model (`inflect-apple-worker`) with the macOS 26 SDK: from the chosen Xcode, or from another one in `/Applications` when the chosen one is older. A release build stops when no Xcode has that SDK, and before it zips the app `scripts/release.sh` checks that all four helpers are in it and signed.

Dry run a Nightly build into a local folder without uploading:

```sh
./scripts/release.sh nightly --dry-run /tmp/onset-nightly-dry
```

Dry run a Stable build by passing the version or tagging `HEAD` with `v<version>`:

```sh
./scripts/release.sh stable 0.2.0 --dry-run /tmp/onset-stable-dry
```

The Mac app is released with the Blood engine, which needs macOS 14.4. Install Blood first (`scripts/install-blood.sh`).

Omit `--dry-run` to upload assets, the signature, and the manifest through `gh release`. Publishing requires a non-ad-hoc `CODESIGN_IDENTITY`: `scripts/release.sh` refuses to publish an ad-hoc signed Mac app because it could never validate future updates (`--dry-run` still allows ad-hoc builds and prints a warning). For Stable, the script creates a draft release, uploads assets, uploads the signature and manifest, and publishes the release as `latest`. For Nightly, the script uploads new binary assets first, uploads `onset-nightly.json.sig` and `onset-nightly.json` last, moves the `nightly` tag to `HEAD`, and removes older dated nightly binaries.

To isolate secrets across steps (used by GitHub Actions), run the four stages separately against one output directory:

```sh
./scripts/release.sh nightly --stage build /tmp/release-out
./scripts/release.sh nightly --stage notarize /tmp/release-out
./scripts/release.sh nightly --stage sign /tmp/release-out
./scripts/release.sh nightly --stage publish /tmp/release-out
```

`build` needs only `CODESIGN_IDENTITY` (and optional `CODESIGN_KEYCHAIN`) and compiles `onset-release-sign`; `notarize` needs only notarization credentials; `sign` executes the prebuilt `onset-release-sign` binary with only `ONSET_RELEASE_SIGNING_KEY`; `publish` verifies the signed manifest and non-ad-hoc Mac signature before uploading with only `GH_TOKEN`.

The model helpers in Blood need Apple's compiler for Metal, once per Xcode: `xcodebuild -downloadComponent MetalToolchain`. Their build stops and says so without it.

### Reading a crash report

The app ships without the names of its functions. The build puts the program that has them beside the release as `Onset-<version>-mac-symbols.zip`, which is not uploaded. A release made in one go keeps the newest 30 in `~/.local/share/onset-release/symbols`. With the load address and an address from the report:

```sh
atos -arch arm64 -o Onset -l 0x100a00000 0x100a4c1d8
```

A Release build without `scripts/release.sh` leaves it in `apps/macos/.build/Symbols`. The place of a Rust panic or a Blood trap is in the program itself, so the log names it in any case. GitHub Actions does not keep the file.

## Cutting a Nightly in GitHub Actions

`.github/workflows/nightly.yml` runs once a day at 06:00 UTC and also accepts manual runs through **Actions > Nightly Release > Run workflow**.

- If `main` has not moved since the `nightly` tag, a scheduled run exits without rebuilding. Set **force** to `true` on a manual run to override this check.
- If `ONSET_RELEASE_SIGNING_KEY` or the macOS signing certificate secrets are absent, the workflow prints why and exits without publishing.

## Secrets and environment variables

Configure these repository secrets in GitHub under **Settings > Secrets and variables > Actions**:

| Secret | Purpose |
| --- | --- |
| `ONSET_RELEASE_SIGNING_KEY` | Base64-encoded 32-byte Ed25519 seed that signs `onset-stable.json` and `onset-nightly.json`. |
| `MACOS_CERTIFICATE_P12` | Base64-encoded `.p12` export of the Developer ID Application certificate and private key. |
| `MACOS_CERTIFICATE_PASSWORD` | Password that unlocks `MACOS_CERTIFICATE_P12`. |
| `NOTARY_APPLE_ID` | Apple ID used by `xcrun notarytool submit`. |
| `NOTARY_PASSWORD` | App-specific password generated for `NOTARY_APPLE_ID`. |
| `NOTARY_TEAM_ID` | Ten-character Apple Developer Team ID. |

For local runs on a Mac:

- Set `CODESIGN_IDENTITY` and optionally `CODESIGN_KEYCHAIN` to sign `Onset.app` and its embedded helpers.
- Set `NOTARY_PROFILE` (a keychain profile created with `xcrun notarytool store-credentials`) or the three `NOTARY_*` variables to notarize and staple the Mac app. When none are set, `scripts/release.sh` prints that notarization was skipped.
- Set `ONSET_RELEASE_SIGNING_KEY` or `ONSET_RELEASE_SIGNING_KEY_FILE`. When neither is set, `scripts/release.sh` reads `~/.local/share/onset-release/signing-seed.b64`.
- If `x86_64-w64-mingw32-gcc`, `cmake`, and `makensis` are on `PATH`, `scripts/release.sh` also runs `make windows-cross` and `make windows-installer` and includes `windows-x64` in the manifest. Otherwise it prints a notice and omits `windows-x64`.

Never print, log, or commit any signing seed, `.p12`, keychain password, or notarization password.

## What the updater checks

The shared Rust core (`crates/inflect-update`) enforces these checks before any platform apply step runs:

1. **Detached Ed25519 signature.** The core fetches `onset-<channel>.json` and `onset-<channel>.json.sig` with `User-Agent: Onset/<version>` and verifies the signature over the exact manifest bytes against the compiled-in public key before parsing JSON.
2. **Schema and channel.** A validly signed manifest with `schema > 1` returns `UnsupportedSchema` and offers the GitHub Releases page instead of crashing. Unknown fields in schema 1 are ignored. The manifest `channel` must match the requested channel.
3. **Monotonic build number.** `build` is the commit UTC timestamp `YYYYMMDDHHMM`. An update is offered only when `manifest.build > running.build`.
4. **Platform and URL allowlist.** A platform missing from `assets` means no update for that platform, not an error. Asset URLs and redirect targets are parsed (not prefix-matched): asset URLs must use `https://github.com/steven-3/onset/releases/download/<tag>/<file>` with no userinfo, explicit port, query, fragment, or raw/percent-encoded path traversal (`..`, `%2e%2e`). Redirects are allowed only to `https://github.com/steven-3/onset/releases/`, `https://objects.githubusercontent.com/`, and `https://release-assets.githubusercontent.com/` with the same URL hygiene rules.
5. **Exact size, SHA-256, and stall timeout.** Asset downloads use a per-read stall timeout (so slow connections complete while stalled connections abort), stream to a unique `.part` file in the staging folder, reject mismatched `Content-Length`, oversized streams, truncated streams, and SHA-256 mismatches, and delete failed partial files. Right before applying an update, both Mac and Windows re-verify the staged file on disk via `verify_staged` against the signed manifest's size and SHA-256 without re-fetching.
6. **Platform verification on macOS.** Right before unpacking, the Mac app calls `verify_staged` on the staged zip. It then unpacks with `ditto -x -k`, checks `codesign --verify --deep --strict`, and checks `SecStaticCodeCheckValidity` against the running app's own designated requirement. An app signed by another identity is refused and deleted. The previous bundle moves to `<updates_dir>/rollback/Onset.app`, the new bundle moves into the install path, and the exact same strict signature and designated requirement check runs again at the final install path. If the move or post-move check fails, any bad bundle is deleted and the rollback copy is restored (or its exact path is reported if restoring also fails).

## Rotating the signing key

Because existing installs trust the compiled-in public key, rotate keys across a bridge release:

1. Generate a new keypair offline without printing the seed:
	```sh
	cargo run --release -p inflect-update --bin onset-release-sign -- keygen \
		--out-seed /secure/path/new-signing-seed.b64 \
		--out-pub /secure/path/new-public-key.b64
	```
2. Note the old public key, then put the new one into `RELEASE_PUBLIC_KEY_B64` in `crates/inflect-update/src/lib.rs` and into `RELEASE_PUBLIC_KEY` in `blood/update/update.blood`, which the Mac app with the Blood engine trusts. `make blood MODULE=update.check` fails when they differ.
3. Set `ONSET_RELEASE_OLD_PUBLIC_KEY` to the old public key: as a repository variable in GitHub (**Settings > Secrets and variables > Actions > Variables**), or in the shell of a local release. Leave the signing key as it is. The next Stable and the next Nightly are the bridge: they carry the new key and are signed with the **old** one, so existing installs accept them. While the variable is set, `scripts/release.sh` checks the signature against the old key.
4. Once installs have moved to the bridge release, replace `ONSET_RELEASE_SIGNING_KEY` in GitHub Secrets and `~/.local/share/onset-release/signing-seed.b64` with the new seed, and delete `ONSET_RELEASE_OLD_PUBLIC_KEY`. All later releases are signed with the new key. Until the first of them is out, an app on the bridge release says that it could not check for updates, because it trusts only the new key.
5. If a signing key is compromised, replace both public keys of step 2 and `ONSET_RELEASE_SIGNING_KEY` immediately, publish a fresh signed release, and direct users to download it manually from `https://github.com/steven-3/onset/releases`.
