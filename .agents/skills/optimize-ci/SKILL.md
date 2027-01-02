---
name: optimize-ci
description: Measure Ardia's GitHub Actions latency, cache health, and Blacksmith spend from live run data, identify the highest-ROI speed and cost levers, and land verified CI optimizations. Use whenever asked to speed up CI, cut CI or Blacksmith costs, estimate CI spend, investigate slow or regressed workflows, fix cache eviction, or audit runner sizing.
---

# Optimize Ardia CI

Measure first from live GitHub Actions data, target the largest dollar and critical-path bottlenecks, and land verified changes without weakening security, vouch gates, cache trust, or test coverage.

## 1. Measure First

```bash
python3 scripts/ci/audit.py                                          # 7-day volume, Blacksmith spend, cache GB
python3 scripts/ci/audit.py --steps ci.yml --sha "$(git rev-parse HEAD)"
python3 scripts/ci/audit.py --run-id <run-id>
python3 scripts/ci/audit.py --caches                                 # GitHub 30 GB cache budget
python3 scripts/ci/audit.py --json
```

Keep cost projections strictly non-overlapping (multiply independent reductions per job rather than summing) and label estimates as estimated until confirmed on live runs.

## 2. Core Speed & Cost Levers

- **Never offload heavy jobs to GitHub runners to save money:** GitHub runners share one org concurrency cap (and only 5 Macs). Keep GitHub runners for short jobs (~1m), vouch gates, signing/notarizing, and pinned `macos-26` / `windows-11-arm` verification; run heavy builds/tests on Blacksmith (see `.agents/guides/ci-runners.md`).
- **Scope & deduplicate:** test portable code once on Linux x64; keep macOS, Windows, and Linux arm64 to OS/arch builds, native backends, and smoke tests. Skip heavy builds on draft PRs (`full-ci` / `land` override), cancel superseded PR runs, and exclude test-only/mobile-only paths from unrelated build jobs.
- **Right-size Blacksmith vCPUs:** Blacksmith bills per started minute (`ceil(seconds / 60) * rate`). Match vCPU tier to actual parallelism (`8–16 vCPU` for most builds/packaging; `4 vCPU` for sharded/light suites; `32 vCPU` for Chromium engine builds).
- **Overlap & parallelize:** start independent downloads/setup in the background (or `background: true` + `- wait: [id]`) alongside cache restores; parallelize independent smoke/distro/package tests; shard multi-minute CPU-bound suites.
- **Cache hygiene:** GitHub's 30 GB repo cache turns read-only when full (pruned to <= 7.5 GB by `.github/workflows/caches.yml`). Keep Blacksmith cache prefixes out of GitHub cache (`--drop-prefix`), and check logs for `Cache not found` / cold hits.

## 3. Non-Negotiable Invariants

- **Vouch gates stay on free `ubuntu-24.04`** — never run paid jobs before vouch passes.
- **Cache trust:** untrusted `pull_request` runs never write a cache key restored by `main` or another PR (`scripts/ci/cache-trust.test.mjs`).
- **Runner allowlist & docs:** any Blacksmith runner label change must update `BLACKSMITH_ALLOWED` in `scripts/ci/runners.test.mjs`, `.agents/guides/ci-runners.md`, and `.agents/guides/testing.md`.
- **Zero comments in code/YAML** (`tools/checks/conventions/conventions.test.mjs`).
- **Workflow traps:**
  - `dorny/paths-filter` defaults to OR (`some`): never mix positive and `!negated` globs in the same filter list.
  - Calling a bash function under `fn || rc=$?` disables `set -e` inside `fn`: guard intermediate steps with `|| return 1`.
  - Keep `cancel-in-progress: false` on `release.yml` and `engine-ci.yml`.

## 4. Verify & Land

Run the relevant checks locally before pushing (local Cargo builds are optional — CI runs the full suite):

```bash
node --test \
  tools/checks/conventions/conventions.test.mjs \
  scripts/ci/runners.test.mjs \
  scripts/ci/cache-trust.test.mjs \
  scripts/ci/workflow-paths.test.mjs \
  scripts/ci/prune-caches.test.mjs \
  .github/land/gate.test.cjs
actionlint -ignore 'runner-label' -ignore 'unexpected key "background"' -ignore 'step must run script with' .github/workflows/*.yml
```

Run `scripts/ci/test-runner.test.py` (on CI/build host if local Cargo is off) and the `scripts/ci/*.test.mjs` file for the area when touching those areas. Measure live PR step timings with `audit.py --run-id <id>` before merging.
