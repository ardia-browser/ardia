# CI's GitHub API budget

All workflows share one `GITHUB_TOKEN`: **1,000 REST requests/hour** plus a separate GraphQL points budget. Exhaustion breaks `cla`, `identity`, gates, and `vouch` repo-wide.

## Main consumers

| Component | Trigger | Cost & caching |
| --- | --- | --- |
| `cla` (`.github/cla/cla.cjs`) | PR events, sign, `recheck`, merge | 1 GraphQL query (commits, comments, head, `cla-signatures:signatures/cla-v1.json`) + REST on writes/re-runs/lock |
| `gate` (fork PRs) / `vouch` (`.github/vouch/vouch.cjs`) | `pull_request`, daily/manual sweep, vouch list changes | 0 for team/bots; unvouched reads live `run-ci` label & author open items; sweep paginates PRs then issues/threads separately. Readiness notes cost 1 GraphQL query per extra page of 20 comments, even after the first match. |
| `Land gate` (`.github/land/gate.cjs`) | PR event (`evaluate`), cron/dispatch (`sweep`) | `evaluate`: per-PR concurrency (never fires on check completion), 2+ GraphQL + 1 REST on verdict change. `sweep`: shared `land-gate-sweep`, scans headers first, full PR read only on changes or >10m queued |
| PR shepherd (`.github/land/shepherd.cjs`) | 5m cron / nudge | REST for board/cache/Windows freshness + GraphQL headers; full PR read only for `land` PRs, changed headers (excluding `mergeable`), unsettled verdicts, rule changes, or oldest 20 entries >1h |
| `Land nudge` (`.github/land/nudge.cjs`) | `pull_request_target` | 0 API calls when `pr-board` `generatedAt` (anonymous `git fetch`) is <5m old; else <=1 list + 1 dispatch (`land-nudge` concurrency) |
| `Caches` (`scripts/ci/prune-caches.mjs`) & Cargo fallback copies (`windows-cache.sh`, `scripts/release/release.sh`) | 15m cron / cache miss / `main` save | REST only: cache pruning + 3–5 REST lookups per fallback check |

GitHub cron schedules drop often; `Land nudge` backs up the shepherd on PR activity.

## Keeping usage low

- Read `github.event.pull_request` first; read live only on re-runs (`GITHUB_RUN_ATTEMPT > 1`) or label-gated decisions (`run-ci`).
- Short-circuit team (`TEAM.td`) and bots before any API call.
- Price nested GraphQL lists (`parent * child / 100`) with `rateLimit(dryRun: true) { cost }`; `.github/land/gate.test.cjs` enforces 1 point/query (`gate.FACT_FIELDS` is shared with shepherd).
- Stop sweep/shepherd GraphQL reads below **500 points left** (shepherd still runs REST cache/Windows tasks); rate-limited sweeps wait inside their 50m budget.
- Batch reads into one GraphQL query (`cla`) and diff before writing comments, labels, or statuses.
- Use `waitForTheLimit` in `.github/quota/quota.cjs` (up to 20m; leave `timeout-minutes` headroom; never move GraphQL reads to REST).
- Never skip a required check job (skipped = passed); return early inside the step.
- Run bot scripts from default branch (`sparse-checkout: .github`, `persist-credentials: false`) and pin call counts with stubs in `.github/*/*.test.cjs`.
