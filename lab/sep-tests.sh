set -uo pipefail
c="-p ardia-omnibox -p ardia-state -p ardia-mobile"
cargo test $c > t.log 2>&1; echo "STEP with $?"; grep -E "^test (text_no|hosts_in|a_fullwidth|the_omnibox_answers)|^  (want|got|[a-z][A-Za-z]+\[)|FAILED|panicked|left:|right:|^error|^test result: F" t.log | head -40
cargo clippy $c --all-targets -- -D warnings > c.log 2>&1; echo "STEP clippy $?"; grep -E "^(error|warning)" -A8 c.log | head -40
python3 -c "p='crates/ardia-omnibox/src/possible_host.rs'; t=open(p).read(); a='idna::domain_to_ascii_cow(name, idna::AsciiDenyList::URL).is_ok()'; assert t.count(a)==1; open(p,'w').write(t.replace(a,'true'))"
cargo test -p ardia-omnibox --no-fail-fast 2>&1 | grep -E "^test .*(FAILED|text_no|hosts_in|a_fullwidth)|^error" | sort -u | head -20; echo "STEP without done"
rm -f t.log c.log
