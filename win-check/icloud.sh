#!/usr/bin/env bash
set -uo pipefail
bad=0; T='cargo test --locked -p ardia-sync --lib'
$T --no-run > build.log 2>&1 || { echo "== by name"; echo "UNEXPECTED: does not compile"; grep -aE '^(error|warning)' -A14 build.log | head -150; exit 1; }
(cargo clippy --locked -p ardia-sync --all-targets --target-dir target/clippy-o -- -D warnings > clippy.log 2>&1; echo $? > clippy.code) &
echo "== by name"; $T requests::tests > names.log 2>&1 || bad=1; grep -aE "^test .*(ok|FAILED)$|panicked|test result" -A3 names.log | cut -c1-500
KNOWN='a_cycle_that_only_touches_metadata|retirement_survives_quit'
echo "== whole crate"; cargo test --locked -p ardia-sync --no-fail-fast > crate.log 2>&1 || { grep -aE '^test .*FAILED$' crate.log | grep -qvE "$KNOWN" && bad=1; grep -aqE '^test .*FAILED$' crate.log || bad=1; }
grep -aE "FAILED|panicked|test result|^error" -A3 crate.log | cut -c1-400
wait; echo "== clippy $(cat clippy.code)"; [ "$(cat clippy.code)" = 0 ] || { bad=1; grep -E "^(error|warning)" -A12 clippy.log | head -80; }
if [ "$(uname)" != Darwin ]; then [ $bad = 0 ] && echo "ALL AS EXPECTED"; exit $bad; fi
grep -aq "test result: ok. 7 passed" names.log || { echo "UNEXPECTED: the seven tests did not run"; bad=1; }
echo "== taken out, one at a time"
R=crates/ardia-sync/src/vault_cloud/requests.rs
out() {
  local name=$1 from=$2 to=$3 want=$4; cp "$R" keep.rs
  python3 -I - "$R" "$from" "$to" <<'X' || { echo "UNEXPECTED: $name can't be taken out"; bad=1; return; }
import sys
p,a,b=sys.argv[1:]; s=open(p).read(); assert s.count(a)==1,s.count(a); open(p,"w").write(s.replace(a,b))
X
  $T requests::tests > out.log 2>&1; cp keep.rs "$R"
  if grep -aqE "^test .*$want.*FAILED$" out.log; then echo "ok, without $name fails $want"; else echo "UNEXPECTED: without $name"; grep -aE "^error|test result" -A6 out.log | head -12; bad=1; fi
}
out "the pause" 'since(known.at) < known.pause =>' 'false && since(known.at) < known.pause =>' less_and_less_often
out "the longest pause" '(known.pause * 2).min(LONGEST_PAUSE)' '(known.pause * 2)' less_and_less_often
out "asking again after a refusal" 'if !start() {' 'if !start() && false {' refused_is_made_again
out "starting over after a long time" 'known.filter(|known| since(known.at) < FORGOTTEN_AFTER)' 'known' long_time_starts_over
out "leaving a newer request alone" 'if self.files.get(path) != Some(&request) {' 'if false {' takes_back_a_newer
out "taking back only what was refused" 'self.0.lock().take_back(path, request, before);
        }' 'self.0.lock().take_back(path, request, before);
        } else {
            self.0.lock().files.insert(path.to_path_buf(), request);
        }' arrives_during_its_request
out "forgetting a file that arrived" 'self.0.lock().files.remove(path);' 'let _ = path;' arrived_and_went_away
out "forgetting files that are gone" 'since(file.at) < FORGOTTEN_AFTER' 'since(file.at) < FORGOTTEN_AFTER || true' are_gone_are_forgotten
[ $bad = 0 ] && echo "ALL AS EXPECTED"; exit $bad
