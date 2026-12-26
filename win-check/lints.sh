#!/usr/bin/env bash
r=0; for t in "scripts/lint-patterns.sh" "node --test apps/browser/src/conventions.test.mjs" "node --test scripts/gpui-invariants.test.mjs" "node --test scripts/parity-check.test.mjs"; do ( $t > "/tmp/l$(echo "$t" | cksum | cut -d' ' -f1)" 2>&1; echo "$? $t" >> /tmp/lints ) & done; wait
cat /tmp/lints; grep -qv '^0 ' /tmp/lints && { r=1; grep -hE '^error|^not ok|✖|AssertionError|-->' /tmp/l[0-9]* | head -30; }; exit $r
