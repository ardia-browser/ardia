#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
app="$root/apps/server"
bot="$root/apps/bot"
step="${1:-all}"
. "$here/../lib.sh"

case "$step" in
  all | build | deploy) ;;
  *) echo "usage: infra/server/deploy.sh [build|deploy]" >&2; exit 64 ;;
esac

if [ "$step" != deploy ]; then
  (cd "$app" && bun install --frozen-lockfile && bun run typecheck && bun test)
  rsync -a --delete --exclude node_modules --exclude test --exclude .env --exclude '.env.*' "$app/" "$here/app/"
  rsync -a --delete --exclude node_modules --exclude dist --exclude .env --exclude '.env.*' "$bot/" "$here/bot/"
fi

if [ "$step" != build ]; then
  cd "$here"
  hexclave_deploy
fi
