---
name: release
description: Cut and ship an Ardia desktop release end to end (nightly or stable) — release notes, version bump, CI dry run, perf gate, promotion, feeds, Homebrew tap, and site deploy. Use whenever asked to ship, release, cut a nightly or stable build, bump the version, or write release notes.
---

# Releasing Ardia

Desktop releases (macOS GPUI `crates/app`, Windows, Linux) build, sign, notarize, smoke-test, and publish in GitHub Actions (`.github/workflows/release.yml`). For low-level machinery and recovery edge cases, see `.agents/guides/releasing-reference.md`.

## Hard Rules

- **Explicit owner go-ahead:** never cut, publish, or deploy unless the owner explicitly requested a release (or an owner-authorized schedule is active). Publishing a specific version requires owner approval for that version.
- **No publishing over failures:** never publish over a failed smoke test, `gpui-update-smoke`, or perf gate (`scripts/release/nightly-gate.sh` / `scripts/perf/desktop/stable-gate.sh` exit `1`) unless the owner explicitly says `"publish over the gate"`.
- **Use CI prebuilt engines:** when `engine/` changed, wait for Engine CI (`.github/workflows/engine-ci.yml`) on `main` to publish all six targets and merge its `engine-tables/*` PR first.
- **Never touch `/Applications/Ardia.app`:** test exported builds only hidden (`ARDIA_BACKGROUND=1`, throwaway `ARDIA_DATA_DIR`), never plain `open`.
- **Never cancel, rerun, or push over a live Release run**, never delete/move a published tag, and never run Sparkle key tools (`generate_keys`, `sign_update`, `generate_appcast`) locally without `--ed-key-file` pointing at a throwaway key.
- **Zero attribution lines** in commits or PRs (`AGENTS.md`).

## The nightly loop

Use `scripts/release/nightly.mjs` (`--help` for flags) to drive and inspect state:

```bash
scripts/release/nightly.mjs                      # read live state and next step
scripts/release/nightly.mjs --go                 # run the next step
scripts/release/nightly.mjs <version> --publish  # promote a passed dry run
```

1. **Notes (`apps/site/src/content/release-notes/<version>.md`):** follow `apps/site/src/content/release-notes/README.md`. Source from `git log --format='%h %s%n%b' <last-tag>..origin/main -- spec/data crates packages engine plugins`. Credit every outside contributor PR (`Thanks, [@handle](<PR url>).`) and verify with `scripts/release/note-credits.mjs <notes-file>`. Name every described `#PR` in the bump PR body.
2. **Bump & preflight:**
   - Update uBlock Origin / uBOL only when needed (`scripts/platform/update-ubo.sh`, `scripts/platform/update-ubol.sh`; if `UBO_VERSION` moves, bump `compiledMagic` and run `node --test engine/tests/ubo-compiled-lists.test.mjs`).
   - Bump `ARDIA_VERSION` and `ARDIA_BUILD` (strictly above every build in the live Mac appcast and both Windows feeds) in `version.env`, and append `v<version>` rows in `spec/data/official-plugins-history.json`.
   - Validate locally in ~1s: `scripts/release/preflight.mjs <version> --mode dry-run`.
   - Land onto `main` and wait for `main`'s push `ci.yml` run to pass on that commit.
3. **Dry run (zero-freeze):**
   ```bash
   gh workflow run release.yml -R ardia-browser/ardia --ref main \
     -f version=<version> -f dry_run=true -f commit=<green-main-sha>
   ```
   Watch with `gh run watch <id>`.
4. **Speed gate (`mini`):** once `macos-arm64` uploads (and `mini` is quiet/signed-in), run:
   ```bash
   scripts/release/nightly-gate.sh <version> <dry-run-id> --host mini
   ```
   Exit `0` = pass, `1` = fail (do not publish; report failing rows, medians, and per-round deltas), `2` = invalid (investigate before rerunning).
5. **Promote & publish** (only when both the dry run and speed gate pass):
   ```bash
   gh workflow run release.yml -R ardia-browser/ardia --ref main \
     -f version=<version> -f dry_run=false -f from_run=<dry-run-id>
   ```

## Stable releases (extras beyond nightly)

For a stable version (`0.2.x`), `<previous>` is the latest stable tag (`--exclude '*-nightly*'`), and notes cover everything since that stable (nightlies included).

### 4b. Stable perf gate (`scripts/perf/desktop/stable-gate.sh`)

Time the signed candidate against the previous stable release on the bench Mac (~40 min, takes perflab lock):

```bash
scripts/perf/desktop/stable-gate.sh dist/<version>-rc/Ardia-<version>.dmg
node scripts/release/quick-profiles.mjs <candidate Ardia.app> <prev-stable Ardia.app>
```

Add a `## Faster` section to release notes only for measurable wins.

### 4c. Site benchmarks (`scripts/perf/desktop/xbench.mjs`, never blocks binary)

Run on `mini` against stored rivals in `apps/site/src/data/bench.json` (`scripts/perf/vs-browsers.md` › Running it):

```bash
V=<version>; A=dist/$V/export/Ardia.app
X=$HOME/ardia-scratch/xbench-$V-$(plutil -extract CFBundleVersion raw $A/Contents/Info.plist)-$(codesign -dvvv $A 2>&1 | sed -n 's/^CDHash=//p' | cut -c1-12)
mkdir -p $X/apps/ardia && { [ -e $X/apps/ardia/Ardia.app ] || cp -Rc $A $X/apps/ardia/; }
codesign --force --deep --sign - $X/apps/ardia/Ardia.app
node scripts/perf/desktop/xbench.mjs run --out $X/out --apps $X/apps --browsers ardia --rounds 3 --launches 2 --gate off --deadline 60
node scripts/perf/desktop/xbench.mjs report --out $X/out --apps $X/apps --browsers ardia --rivals-from apps/site/src/data/bench.json --json apps/site/src/data/bench.json --md $X/table.md
node scripts/perf/desktop/xbench.mjs clean --out $X/out --apps $X/apps --browsers ardia && rm -rf $X
```

Verify only Ardia's numbers changed in `apps/site/src/data/bench.json`; note any `full rerun due:` line in the report.

### Staged rollout (high-risk releases, owner-approved)

Build with `scripts/release/release.sh <version> --phased 86400` to roll out 1/7th per day, monitor errors/crashes (`.agents/skills/stats/queries.md`), then open to everyone with `scripts/release/rollout-everyone.sh <version>`.

## 5e. Post-publish verification & feed recovery

Check every live target right after promotion succeeds:
- **GitHub release & tag:** `v<version>` points to the exact dry-run commit and carries macOS (`arm64` + `x86_64`), Windows (`x64` + `arm64`), Linux (`x64` + `arm64` `.tar.xz`/`.deb`/`.rpm`/`.AppImage`/`.flatpak` + `-update.txt`), and Arch assets.
- **macOS feeds:** `https://ardia.dev/appcast.xml` and `https://ardia.dev/appcast-x86_64.xml` list `<version>` and `ARDIA_BUILD`.
- **Windows feeds (`releases/latest/download/windows-update-<channel>.feed`):** nightly updates `windows-update-nightly.feed`; stable updates both (keeping a newer nightly feed intact). If `windows-sign` failed after all Windows tests passed, recover with:
  ```bash
  gh run download <run-id> -R ardia-browser/ardia -p 'windows-release-*' -D /tmp/win-artifacts
  mkdir -p /tmp/win && cp /tmp/win-artifacts/windows-release-*/* /tmp/win/
  node scripts/platform/windows/sign-update.mjs --release-dir /tmp/win --version <version> --key <pem> --verify-bin target/release/ardia-update-verify
  scripts/release/restore-windows-feeds.sh <version> /tmp/win/windows-update.feed
  ```
- **Homebrew tap:** if CI lacked `HOMEBREW_TAP_TOKEN`, run `scripts/release/update-tap.sh <version>`.
- **Site & release notes:** confirm `https://ardia.dev/release-notes/<version>/` returns HTTP 200. For stables (or if `apps/site/src/data/release.json` / `packaging/nix/*.json` lagged), run `scripts/release/site-version.mjs <version>` (or `--published`), update stale landing-page claims/screenshots (`apps/site/README.md`) only when user-visible UI/claims changed, and deploy with `pnpm -C apps/site run deploy`.
- **Before/after release film (when requested):** follow `apps/videos/DESIGN.md` and `apps/videos/README.md`.

Report concisely: version, headline, commit, dry-run & promote run IDs, speed-gate verdict, and live feed/tap/site status.
