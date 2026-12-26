set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo; out=$PWD/target/rev; mkdir -p "$out"
python3 - <<'P'
def sub(p,a,b):
    s=open(p).read(); assert s.count(a)==1,(p,s.count(a),a); open(p,'w').write(s.replace(a,b))
A='crates/ardia-app/src/'
sub(A+'shell/effects.rs','window.has_open_dialog()','open.is_some()')
sub(A+'control_doorbell/prompt.rs','if window.has_open_dialog() {','if window.has_active_prompt() {')
sub(A+'control_ops/windows/leaving.rs','let Some((tab, page)) = asks_next(c, &w, &left) else {','let Some((tab, page)) = asks_next(c, &w, &left).filter(|_| false) else {')
P
timeout 1500 cargo test --locked -p ardia-app --lib -- close_warnings control_doorbell::prompt > "$out/r.log" 2>&1; echo "STEP without the fix $?"; grep -aE "^test .*FAILED|^test result|^error|panicked" "$out/r.log" | sort -u | cut -c1-200 | head -30
exit 0
