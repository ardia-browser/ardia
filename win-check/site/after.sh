#!/usr/bin/env bash
bash win-check/site/drift.sh; a=$?
cd apps/site; for t in test check typecheck; do pnpm $t > /tmp/s-$t 2>&1; r=$?; echo "SITE $t exit $r"; [ $r = 0 ] || { tail -25 /tmp/s-$t; a=1; }; done; cd ../..
rm -rf win-check; node --test apps/browser/src/conventions.test.mjs > /tmp/s-conv 2>&1; r=$?; echo "SITE conventions exit $r"; [ $r = 0 ] || { sed -n '/failing tests/,$p' /tmp/s-conv | head -20; a=1; }
exit $a
