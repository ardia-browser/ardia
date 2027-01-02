#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
fork="${T3CODE_FORK:-$HOME/t3code-ardia}"

cd "$fork"
pnpm install --frozen-lockfile --prefer-offline >/dev/null
cd apps/web
T3CODE_WEB_SOURCEMAP=0 pnpm exec vp build
mkdir -p "$here/target/web"
rsync -a --exclude index.html dist/ "$here/target/web/"
cp dist/index.html "$here/target/web/index.html.next"
mv -f "$here/target/web/index.html.next" "$here/target/web/index.html"
rsync -a --delete dist/ "$here/target/web/"
printf 'Built %s from %s\n' "$here/target/web" "$(git -C "$fork" rev-parse --short HEAD)"
