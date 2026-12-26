#!/usr/bin/env bash
set -uo pipefail
cd apps/site; corepack enable > /dev/null 2>&1 || true; npm i -g pnpm@12 > /tmp/p 2>&1; pnpm install --frozen-lockfile > /tmp/i 2>&1 || { tail -20 /tmp/i; exit 3; }
(pnpm exec playwright-core install --with-deps chromium --only-shell > /tmp/c 2>&1 || { tail -20 /tmp/c; exit 3; }) & a=$!; (pnpm build > /tmp/b 2>&1 || { tail -30 /tmp/b; exit 3; }) & b=$!
wait $a || exit 3; wait $b || exit 3; cd ../..; node win-check/site/drift.mjs "$@"
