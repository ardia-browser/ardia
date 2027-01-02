# Releasing Reference

GitHub releases of `ardia-browser/ardia` (`v<version>`) ship on **stable** (`0.2.37`) and **nightly** (`0.2.37-nightly.1`, prerelease) via `.github/workflows/release.yml`.

## Release assets

- `Ardia-<version>.dmg` (`packaging/macos/dmg`: `render.sh`, `layout.sh`) and `Ardia-<version>.zip` (Sparkle payload).
- `Ardia<build>-<earlier>.delta` (optional Sparkle deltas; off while CI `APPCAST_DELTAS=0`).
- `appcast.xml` (both channels; `https://ardia.dev/appcast.xml` counts checks and redirects to `releases/latest/download/appcast.xml` via `infra/site/nginx.conf`).
- `Ardia-<version>-symbols.tar.xz` + `-uuids.txt` (`Ardia.app.dSYM` + UUIDs).
- Prebuilt engines live on `engine-<key:12>` prereleases (`ArdiaCore-<key>.tar.xz`, `-source.tar.xz` via `scripts/check/engine-source.sh`, `-symbols.tar.xz`, `-uuids.txt`), indexed in `engine/prebuilt/*.tsv` and `engine/windows/prebuilt.json`, fetched by `engine/scripts/fetch-engine.sh`.
- Notes: `apps/site/src/content/release-notes/<version>.md` (post-update launch opens `/release-notes#<version>` via `crates/app/src/ntp_extras.rs`, `crates/app/src/boot.rs`, `crates/app/src/coordinator.rs`; deploy site before users update).

## Channels

- **Selection:** `ACUpdateChannel` default (Settings > General), initialized on first launch from `Info.plist` (`AC_UPDATE_CHANNEL=nightly` for `-nightly.<n>`). Stable omits `<sparkle:channel>`; nightly sets `<sparkle:channel>nightly</sparkle:channel>` (`crates/app/src/updater/channel.rs`). Switching to Stable never downgrades.
- **Build numbers:** Sparkle compares `sparkle:version` (`ARDIA_BUILD` / `CURRENT_PROJECT_VERSION`), not version strings (`-nightly.1` and `-nightly.2` compare equal). `ARDIA_BUILD` is monotonic across both channels and **never drops below 15000** (#20274).
- **Feeds & links:** GitHub `latest` skips prereleases, so `releases/latest/download/appcast.xml` is always newest stable's asset. Nightlies `--clobber` upload merged `appcast.xml` (`scripts/release/appcast.py merge`, 3 items/channel) onto latest stable and `Ardia-Nightly.dmg` onto `nightly` (`https://ardia.dev/nightly`). Stable links pin one tag in `apps/site/src/data/release.json`.

### Intel Macs

- **Separate build and feed:** separate build (`ARDIA_ARCH=x86_64`, `engine/prebuilt/macos-x64.tsv`), separate feed `appcast-x86_64.xml` (`https://ardia.dev/appcast-x86_64.xml`; Sparkle 2.9.6 cannot filter arm64 vs x64 in one feed), and `https://ardia.dev/nightly-intel`.
  - Apple Silicon stable carries over `appcast-x86_64.xml`; Intel publish refuses auto-fallback to an older stable (`PUBLISH_FEED_FROM=<tag>` or `PUBLISH_NEW_FEED=1` required).
  - Restore lost `appcast-x86_64.xml`: download from newest stable carrying a valid one, validate with `node scripts/release/feed-check.mjs appcast-x86_64.xml <version>`, and `--clobber` upload to latest stable (never use pre-merge `macos-x64` artifact). `feed-check.mjs` does not see missing releases: compare the copy with the published Intel releases and merge any missing signed items first, since the next Intel publish merges onto it and does not bring them back. If no copy of an item is left, restore the feed without it and publish a newer Intel release on the same channel: a nightly never reaches Stable users.
- **Switching off Nightly:** `crates/app/src/updater/staging.rs` answers Skip to Sparkle (never delete Sparkle's cache); quit waits ≤8 s off main thread. Verify with `scripts/release/channel-test.sh <Ardia.app>`.

## Every platform

- **macOS:** Debug forces `AppIcon-Dev.icon`; Release uses `AppIcon.icon`.
- **iPhone:** pinned in `apps/ios/Config/release-version` (owner-only); TestFlight via `iphone=true` or `ios-release.yml` (`public-link` for public testers); App Store via `mode=listing` (`apps/ios/store/`) then `gh workflow run ios-release.yml -f mode=app-store -f build=<n> -f notes=<file>` (`ASC_APP_MANAGER_*`). Release stays manual.
- **Android:** `versionCode = major*1e8 + minor*1e6 + patch*1e3 + (nightly | 999)` (`apps/android/scripts/android-version.ts`); draft prerelease `android-v<version>` via `android-release.yml` (owner publishes; `android-site.yml` deploys site).
- **CLI:** separate releases (`cli-v<version>`, `release-plugins.yml`); desktop bundles pin in `spec/data/official-plugins.json`.
- **Windows:** builds `Ardia-<version>-windows-<cpu>-setup.exe` (x64, arm64), `Ardia-<version>-windows-source.tar.xz` (`scripts/platform/windows/engine-source.sh`), `.sha256`, and signed `windows-update.feed`. Missing assets abort `publish` before tagging.

## Source and licenses

GPL-3.0 §6(d): every binary ships with its source while hosted (`release-notes.md` Source section links tag tree + `ArdiaCore-<tree>-source.tar.xz` from `engine/prebuilt/macos-arm64.tsv`; `LICENSE*` + `NOTICE` in `Contents/Resources/Licenses`). **Never delete or move a `v*` tag or a release's source asset while the release is up.**

## Machine setup and secrets

- **Signing:** `Developer ID Application: mantra patel (U5L5T3NGVV)` + `RELEASE_PROVISIONING_PROFILE` (`scripts/lib/export-developer-id.sh`).
- **Sparkle key:** always via `SPARKLE_KEY_FILE` (never login keychain; `scripts/release/sparkle-key.test.mjs`). Public half: `SUPublicEDKey` in `crates/app/resources/release/Info.plist`. `SUVerifyUpdateBeforeExtraction` beside it makes Sparkle check the signature before unpacking (`verify.sh` refuses an app without it), so an app with the old key refuses a zip signed with a new one. To change the key, the first release with it and every one after must put the DMG, signed with the new key, in both feeds for as long as apps with the old key should update. `appcast.sh` and `check-sparkle.sh` handle only the zip, so change them first (#21175).
- **Notarization:** ASC API key (`NOTARY_KEY`, `NOTARY_KEY_ID`, `NOTARY_ISSUER` in untracked `scripts/.notary.env`; preferred over keychain profile `ardia` which fails when screen is locked). `ALLOW_UNNOTARIZED=1` skips notarization (Gatekeeper workaround: `xattr -dr com.apple.quarantine /Applications/Ardia.app`).
- **Local engine override:** pass both `ARDIACORE_FRAMEWORK` and `ARDIACORE_FRAMEWORK_ENGINE` (validated against `engine/engine-key.sh --platform macos`).

| Secret | Purpose |
|---|---|
| `MACOS_CERTIFICATE_P12`, `MACOS_CERTIFICATE_PASSWORD` | Base64 Developer ID `.p12` + password |
| `MACOS_PROVISIONING_PROFILE` | Base64 Developer ID profile for `com.ardia.browser` |
| `NOTARY_KEY_P8`, `NOTARY_KEY_ID`, `NOTARY_ISSUER` | Base64 ASC API key (`Developer` role) |
| `ASC_APP_MANAGER_KEY_P8`, `_KEY_ID`, `_ISSUER` | iOS `app-store` mode only (`App Manager` role) |
| `SPARKLE_ED_PRIVATE_KEY` | Raw `generate_keys -x` output |
| `HOMEBREW_TAP_TOKEN` (optional) | Push token for `ardia-browser/homebrew-tap` |

## Local build, publish, and smoke checks

- **Build:** `scripts/release/release.sh <version>` (`--rc` candidate; `--phase build|sign|codesign|package|dmg`) runs `scripts/release/preflight.mjs`, `scripts/platform/macos.sh --release`, `export-sign.sh`, `verify.sh`, `launch-check.sh`, `notarize.sh`, `package.sh`, `notes.sh`, `appcast.sh`.
- **Invariants:** `release.sh` stops if a release input (`version.env`, `crates`, `third_party`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `engine`, `spec/data`, `packaging/macos/dmg`, `scripts/platform`, `scripts/lib`, `scripts/release`, `LICENSE`, `LICENSE.Apache-2.0` or `NOTICE`) or the version's release notes have uncommitted changes; `ARDIA_BUILD` (≥15000) above macOS + live Windows feeds; Chromium ≥ newest shipped release (`RELEASE_ENGINE_FLOOR` overrides offline); `official-plugins.json` pin matches build; inside-out hardened-runtime signing (`allow-jit` on renderer helpers only — GPU helpers get it only if `ARDIA_PRUNE_SWIFTSHADER=off`); post-launch `codesign` immutability check; auto-selects `Ardia-ICloudPasskeys.entitlements` when profile grants `com.apple.developer.web-browser.public-key-credential`.
- **Pruning (`engine/scripts/prune-bundle.sh`):** strips non-declared locales, SwiftShader/Vulkan, first-run resources, unused uBO locales, RN `@3x`, Hermes local symbols (`ARDIA_PRUNE=off` or per-step `ARDIA_PRUNE_*` / `ARDIA_STRIP_HERMES`). Prebuilt engine archives stay unpruned.
- **Mandatory manual smoke check** (no workflow runs it; `publish` and `scripts/release/nightly.mjs` don't enforce it):

```bash
gh run download <dry-run id> -R ardia-browser/ardia -n macos-arm64 -D dist/<version>
scripts/release/macos-smoke.sh dist/<version> <version>
# After PASS and approval:
gh workflow run release.yml -R ardia-browser/ardia --ref main -f version=<version> -f dry_run=false -f from_run=<dry-run id>
```

- **Smoke gaps:** Deltas (`delta-test.sh` skips outside CI with `SMOKE_REAL_IDENTITY=1`), carry-over (`carryover.sh`/`signed-carryover.sh` deleted 2026-12-29), Intel (arm64 only). Manually unpack zip (`ditto -x -k`), launch with `ARDIA_BACKGROUND=1`, throwaway `ARDIA_DATA_DIR`, and `ARDIA_REMOTE_DEBUGGING_PORT`, load a page via CDP, re-verify `codesign --verify --deep --strict`, and check post-update tab with `ARDIA_INSTANCE=releaseNotes` + `release-notes.json` (`{"version":1,"lastVersion":"<prev>","pending":null}`): the first launch must open one `release-notes#<version>` tab, and a second launch none.
- **Release helpers:** `scripts/release/version-order.swift` checks with the Sparkle SDK that successive releases sort in ascending order, and `scripts/release/sparkle-host.swift` runs a real Sparkle update (both through `channel-test.sh` and `update-test.sh`). `scripts/release/check-runs.sh` reads paginated checks, `scripts/release/pack-build.sh` packs a build, and `scripts/release/quit.swift` stops the test app.
- **Publish & lock:** `scripts/release/publish.sh <version>` (`--dry-run`) and `scripts/release/rollout-everyone.sh <version>` take atomic `release-lock` branch (break stale >2 h lock only via `--break-lock`), and `publish.sh` merges the live feed and publishes the release + Homebrew cask (`PUBLISH_TAP=0` skips; `scripts/release/update-tap.sh <version>` updates the cask later). It doesn't update the site: `release.yml` does that in its own step, so after a local publish run `node scripts/release/site-version.mjs <version>`, land its changes on `main`, then `pnpm -C apps/site run deploy` (for stable with Intel, after both publishes).

## Linux package

`scripts/platform/linux/release.sh <version> --engine exact` pins `engine/prebuilt/linux-x64.tsv` / `linux-arm64.tsv` (`packaging/cli/install.sh`, `scripts/release/official-plugins.py`). Ships `.tar.xz`, `ardia-cli-<v>-linux-x64.tar.gz`, `.deb`, `.AppImage`, `.rpm` (+ signed repodata on stable via `LINUX_RPM_GPG_PRIVATE_KEY`), `.flatpak` (`scripts/platform/linux/linux_formats.py flathub --version <v> --sha256 <sha> --out <dir>`), `ardia-bin-<v>.src.tar.gz`. Container-failing formats are omitted. Stable pushes `ardia-bin` to AUR when `AUR_SSH_PRIVATE_KEY` is set (manual: `packaging/linux/arch/publish-aur.sh`; nightlies never go to AUR). See `scripts/platform/linux/linux-ci.md`.

## CI releases

`.github/workflows/release.yml` (manual dispatch; `dry_run=true` default):
- `generalized-tests`: `release-source.sh` + `preflight.mjs`, checks green `ci.yml` (and non-failing `verify-formal.yml`/`engine.yml`) on exact commit, saves `release-source-<sha>` (14 d).
- `macos`/`linux`/`windows` (`_os-*.yml`, runners in `ci-runners.md`): secretless `build` → isolated `sign` (`signing.sh cleanup` wipes secrets on failure) → `test`. macOS also runs unsigned `ux` and `perf-round`/`perf-verdict` (nightly) or `perf-gate-stable` (stable; `scripts/perf/README.md`, `scripts/perf/desktop/quick-gate.sh`, `scripts/perf/desktop/stable-gate.sh`).
- `perf-gate`: checks macOS perf verdict (`skip_perf` emergency hotfix only).
- `publish`: promotes `from_run` artifacts (3 d) after SHA-256 verification, refuses existing `v<version>` release/draft, holds `release-lock`, publishes all platforms, pushes site data (`site-version.mjs`).

### Feed recovery

If `publish.sh` stops on missing/broken `appcast.xml` on latest stable:
- **No release yet:** restore feed below, then re-run failed `publish` job (3 d artifact window).
- **Nightly release exists:** restore feed below, then publish a newer nightly (re-running `publish` aborts on existing tag and skips Intel/tap/Arch).

1. Download newest valid feed (newest release backward; avoid pre-merge `macos-arm64` artifact unless last resort):
   ```bash
   gh release download v<version> -R ardia-browser/ardia -p appcast.xml -D /tmp/feed --clobber
   node scripts/release/feed-check.mjs /tmp/feed/appcast.xml <version>
   ```
2. Diff feed versions against published Apple Silicon releases newer than the feed's oldest item:
   ```bash
   grep -o '<sparkle:shortVersionString>[^<]*' /tmp/feed/appcast.xml | cut -d'>' -f2
   gh api --paginate 'repos/ardia-browser/ardia/releases?per_page=100' --jq '.[] | select(.draft == false) | (.tag_name | ltrimstr("v")) as $v | select(any(.assets[]; .name == "Ardia-\($v).zip")) | $v'
   ```
3. Merge each missing release newer than the feed's oldest item, oldest-first (never hand-write items — EdDSA signatures):
   ```bash
   python3 -I scripts/release/appcast.py merge /tmp/feed/appcast.xml <feed-with-item> <missing-version> /tmp/feed/appcast.xml
   ```
   If no copy of an item is left, leave that release out and publish a newer one on the same channel.
4. Re-diff and upload as `appcast.xml`:
   ```bash
   gh release upload "$(gh release view -R ardia-browser/ardia --json tagName -q .tagName)" -R ardia-browser/ardia --clobber /tmp/feed/appcast.xml
   ```

Never use `PUBLISH_NEW_FEED=1` to bypass a lost feed (only for a new repo's first release).

### The DMG

A DMG's hash covers the stapled app ticket inside it:
1. Build writable image with 4 MB placeholder during app notarization (`package.sh --dmg-prepare`).
2. Staple exported app (`notarize.sh`).
3. Mount image, remove placeholder, staple & validate inner app, convert to `ULFO` DMG (4 MB chunks; `ARDIA_DMG_CHUNK=off` reverts to 1 MB), remount to re-validate, sign DMG (`package.sh --dmg-finish`).
4. Notarize & staple DMG. `check-packages.sh` with `REQUIRE_STAPLE=1` (`macos / test`) verifies all three tickets.

### Deltas

Controlled by `APPCAST_DELTAS` (CI var `0`; unset = 1 nightly / 3 stable). Stable uses earlier stables only; nightly uses either channel. Fetch budget: `APPCAST_DELTA_FETCH_SECONDS` (30 min; 180 s during notarization), verified against `SUPublicEDKey` before `BinaryDelta` (`scripts/release/sparkle-delta.sh`, `APPCAST_DELTA_JOBS`, `APPCAST_CROSS_APP_DELTAS=skip`). `generate_appcast` runs under a fresh `HOME` (stale `.delta..ignore` suppresses deltas) with `--versions <new build>`. Missing/invalid deltas warn and fall back to full zip.

### Engines

Engine CI (`.github/workflows/engine.yml`, `.agents/guides/engine.md`) builds all 6 targets, publishes `engine-<key:12>` / `windows-engine-<key:12>` with source + symbols, and opens an `engine-tables/*` PR updating `engine/prebuilt/*.tsv` and `engine/windows/prebuilt.json` (`engine/engine-key.sh --platform macos|linux|win`). Merge before releasing. Manual macOS publish: `scripts/check/publish-engine.sh`.

- **Symbol gate:** `scripts/lib/engine-symbols-published.sh` verifies `ArdiaCore-<key:12>-symbols.tar.xz` (>100k symbols, `symbol_level=0`) + `-uuids.txt` before table updates and release builds. App dSYMs pack via `scripts/lib/pack-symbols.sh --app` (`scripts/dev/symbolicate-crash.test.mjs`).
- **Local symbolication:** `scripts/dev/symbolicate-crash.sh <UUID> 0x<offset>` (`atos -offset`, not `-l 0x0`, since `Ardia`'s `__TEXT` starts at `0x100000000`). See `.agents/guides/symbolication.md`.
- **Backfilling an older engine's symbols** (local `AC_CHROMIUM_BUILD` matching published UUID):

```sh
key=<tree:12> dir="dist/engine-$key-backfill" release_out="${AC_CHROMIUM_BUILD:?}/chromium_git/chromium/src/out/Release_GN_arm64"
mkdir -p "$dir/dsyms"
scripts/dev/agent/locked chromium -- bash -c 'cp -cR "$1/Chromium Framework.framework" "$2/" && cp -cR "$1"/*.dSYM "$2/dsyms/"' copy "$release_out" "$dir"
scripts/lib/pack-symbols.sh "$dir/Chromium Framework.framework" "$dir/dsyms" "$dir/ArdiaCore-$key-symbols.tar.xz" "$dir/ArdiaCore-$key-uuids.txt"
gh release upload "engine-$key" -R ardia-browser/ardia --clobber "$dir/ArdiaCore-$key-symbols.tar.xz" "$dir/ArdiaCore-$key-uuids.txt"
```

## Legacy migrations and rollback

- **Identity continuity:** `com.ardia.browser`, `Ardia`, team `U5L5T3NGVV`, `Ardia Safe Storage`, and `~/Library/Application Support/com.ardia.browser/Chromium` are unchanged across CEF→ArdiaCore (0.2.22), Netnyahoo→Ardia (0.2.33; `crates/mobile-sync/src/companion/legacy.rs`, `netnyahoo.com` in `infra/site/hexclave.deploy.ts`), and RN→GPUI (0.2.50-nightly.1 / 0.2.51). Alerts helpers carry Ardia's name/icon for macOS notification prompts.
- **Profile adoption lock:** `chromium-profile-acquired-hook.patch` pauses Chromium after acquiring `Chromium/SingletonLock` so GPUI snapshots RN JSON/`*.nns`/engine prefs (excluding `sync-state.nns`/`sync-journal*.nns`) with fsync + SHA-256 manifest into `Backups/react-native-<ms>/` + `gpui-adopted.json` before touching the dir (failure exits 4; mock/unhooked engine on non-scratch dirs refused). Sync moves into `sync/` leaving stub `sync.json` + `sync/legacy-g<generation>/`.
- **Rolling back GPUI → React Native:**
  1. **Global:** release from `release/legacy-desktop` (`mac-rn-final`) with `ARDIA_BUILD` above GPUI's, on the channel whose users need it: a nightly never reaches Stable users, so they need a stable patch. Run `macos-smoke.sh` first.
  2. **Single user:** quit Ardia, install an RN release with Chromium **≥** GPUI's (never downgrade Chromium profiles), switch Settings > General to Stable, re-enable sync.
  3. **If RN cannot read GPUI data:** quit, restore `Backups/react-native-<ms>/` into `~/Library/Application Support/com.ardia.browser/` **excluding sync files** (`sync.json`, `sync-state*.nns`, `sync-journal*.nns`) to avoid sequence-number reuse, then relaunch and re-enable sync.
- **Release lock:** take, break and free it only through the release scripts, whose pushes fail if someone else holds it.
