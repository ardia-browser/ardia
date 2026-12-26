set -uo pipefail
c="-p ardia-omnibox -p ardia-state -p ardia-mobile"
cargo test $c > t.log 2>&1; echo "STEP with $?"; grep -E "^test (url::narrow|.*rule_site)|FAILED|panicked|left:|right:|^error|^test result: F" t.log | head -50; grep -A12 "^error" t.log | head -60
cargo clippy $c --all-targets -- -D warnings > c.log 2>&1; echo "STEP clippy $?"; grep -E "^(error|warning)" -A8 c.log | head -50
f=crates/ardia-omnibox/src/url/narrow.rs; sed -i 's/    narrowed(input).map_or(Cow::Borrowed(input), Cow::Owned)/    Cow::Borrowed(input)/' $f; sed -i 's/        \&\& !part.contains(narrow::is_wide_separator)//' crates/ardia-omnibox/src/url.rs; git diff --stat -- crates | tail -1
cargo test $c > b.log 2>&1; echo "STEP without $?"; cargo test $c --no-fail-fast 2>&1 | grep -E "^test .*FAILED|^error\[" | sort -u | head -30
rm -f t.log c.log b.log
