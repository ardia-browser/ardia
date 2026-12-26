#!/usr/bin/env bash
set -euo pipefail
tree=$1; shift
for crate in ardia-sync ardia-sync-merge ardia-state; do rm -rf "${PWD:?}/crates/$crate"; done
tar -xzf "win-check/$tree.tgz"
exec bash "$@"
