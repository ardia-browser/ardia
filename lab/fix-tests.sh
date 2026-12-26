set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo; f=crates/ardia-app/src/hosted_desktop/session_end.rs
t() { CARGO_INCREMENTAL=0 cargo test --locked -p ardia-app --lib -- session_end logout_announced > "$RUNNER_TEMP/$1.log" 2>&1; echo "STEP $1 exit $?"; grep -E "^error|^test .*(FAILED|ok)$|test result" "$RUNNER_TEMP/$1.log" | grep -E "FAILED|error|test result|hangup|further" | head -20; }
t fixed; cp $f "$RUNNER_TEMP/keep.rs"
python3 - <<'P'
p="crates/ardia-app/src/hosted_desktop/session_end.rs"; s=open(p).read(); a="        engines.extend(is_caught(&hangup).then_some((libc::SIGHUP, hangup)));\n"; assert a in s
open(p,"w").write(s.replace(a,"        let _ = hangup;\n").replace("let mut engines = vec!","let engines = vec!"))
P
t without-hangup; cp "$RUNNER_TEMP/keep.rs" $f
python3 - <<'P'
p="crates/ardia-app/src/hosted_desktop/session_end.rs"; s=open(p).read(); a="while next(&mut woken, Some(deadline)) == Some(ASKED) {}"; assert a in s
open(p,"w").write(s.replace(a,"next(&mut woken, Some(deadline));"))
P
t second-signal-cuts-short; cp "$RUNNER_TEMP/keep.rs" $f
git diff --stat -- crates
CARGO_INCREMENTAL=0 cargo clippy --locked -p ardia-app --all-targets -- -D warnings > "$RUNNER_TEMP/clippy.log" 2>&1; echo "STEP clippy exit $?"; grep -E "^(error|warning)" "$RUNNER_TEMP/clippy.log" | head
exit 0
