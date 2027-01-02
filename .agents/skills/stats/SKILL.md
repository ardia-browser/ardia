---
name: stats
description: Ardia's numbers in one short report — users and installs, site traffic and downloads, phone Send to my Mac, GitHub, errors, and performance by version (hangs, frames, memory, launch). Use whenever asked how things are going, "what are the stats", users/downloads/installs, "is the new version slower", or a growth check-in.
---

# Ardia stats

Run one command first, then reply — don't read other files up front.

```sh
node scripts/dev/stats.mjs                      # last 24 h (users, site, phones, GitHub, real errors, deltas)
node scripts/dev/stats.mjs --since "8:30pm IST" # or 6h, 2d, 1w, "21:00 UTC", "2026-10-14 15:00"
node scripts/dev/stats.mjs --perf               # 7-day perf by version (hangs, frames, memory, launch; add --json for all rows)
```

Relay the output trimmed to what was asked, adding a line only for items needing the owner. If the user asks for a chart/visual, call `html_render` with the `html` and `height` from the report's last line (don't build a custom page).

## Notes & Drill-Downs

- `--perf` compares the newest two nightlies and top three stables per OS (requires >= 50 installs to flag a >15% p95 regression, names newer nightlies once >= 5 installs). Tab switch is `j3_frame` across OSes (`j3_total` includes Mac page loads only, #20154). Telemetry can be posted by anyone, so treat small-N spikes as leads.
- New `perf_*` / freeze fields declared in `crates/telemetry/schema.toml` appear automatically under `NEW_SIGNAL`; wire columns in `scripts/dev/stats/perf-queries.mjs` (`NEW_SIGNAL`) and thresholds in `scripts/dev/perf-stats.mjs` (`METRICS`).
- Go deeper only when the default report doesn't answer the question:
  - Custom SQL (batch in one call): `node scripts/dev/telemetry-sql.mjs "<q1>; <q2>"` using [queries.md](queries.md) and `apps/site/growth.md` (WAU/MAU are ISO UTC calendar week/month).
  - Visitors, downloads and conversion by channel: `node scripts/dev/aeo-stats.mjs [days]` (default 30).
  - Installs per version/day: `node tools/checks/update-checks.mjs`.
  - Unexplained real errors under **Errors**: investigate and fix root cause (`AGENTS.md`).
- If `~/.config/ardia/telemetry.env` is missing, ask the owner for it.
- Only log notable milestones (launch, release day 1, major spike/fix) in `apps/site/growth.md` after replying.
