#!/usr/bin/env bash
set -uo pipefail
bad=0
G=crates/ardia-mobile-store/src/gone_pages.rs
L=crates/ardia-mobile-store/src/store_library.rs
filter() { grep -a -E "^error|^warning|test result|panicked|FAILED"; }
echo "== clippy"
cargo clippy --locked -p ardia-mobile-store -p ardia-mobile --all-targets -- -D warnings > clippy.log 2>&1 && echo clean || { bad=1; grep -E "^(error|warning)" -A12 clippy.log | head -90; }
echo "== both crates"
cargo test --locked -p ardia-mobile-store -p ardia-mobile > all.log 2>&1 || bad=1
filter < all.log
grep -a -E "gone|clean_up|page_deleted|deletions_add|library_lists.*ok" all.log | grep "^test " 
[ "$(grep -a -cE '^test .*(gone|take_no_page|page_deleted_in_one_space|bring_it_back|the_answer_fits).*ok$' all.log)" -ge 8 ] || { echo "UNEXPECTED: new tests missing"; bad=1; }
out() {
  local name=$1 file=$2 from=$3 to=$4 want=$5
  cp "$file" keep.rs
  python3 -I - "$file" "$from" "$to" <<'P' || { echo "UNEXPECTED: $name can't be taken out"; bad=1; return; }
import sys
p,a,b=sys.argv[1:]; s=open(p).read(); assert a in s; open(p,"w").write(s.replace(a,b))
P
  cargo test --locked -p ardia-mobile-store -p ardia-mobile --no-fail-fast "${6:-gone_pages}" > out.log 2>&1
  cp keep.rs "$file"
  if grep -a -qE "^test .*$want.*FAILED" out.log; then echo "ok, without $name fails $want"; grep -a -A3 "panicked" out.log | grep -a "round\|left:\|right:" | head -3; else echo "UNEXPECTED: without $name"; filter < out.log; bad=1; fi
}
cargo test --locked -p ardia-mobile-store --test integration the_answer_fits -- --nocapture 2>&1 | grep -a "CROSSED\|panicked" -A3
echo "== taken out"
out "the page rule" "$G" 'visits.push((page_key(&row.get::<_, String>(0)?), row.get(1)?));' 'visits.push((row.get::<_, String>(0)?, row.get(1)?));' a_page_is_gone_exactly
out "the look for visits left" "$G" 'left.entry(page).or_default().insert(space);' 'drop((page, space));' a_page_is_gone_exactly
out "addresses with a part" "$G" "(url >= ?1 || '/#' AND url < ?1 || '/\$')" "0" a_page_is_gone_exactly
out "the Space asked for" "$G" 'self.spaces_of(url).extend(spaces);' 'drop(spaces); self.spaces_of(url).insert(None);' a_page_is_gone_exactly
out "keeping them until asked" "$L" 'self.gone_pages.lock().add(gone);
        Ok(removed)' 'drop(gone);
        Ok(removed)' every_deletion_says
out "asking the database again" "$L" 'gone.keep_visited(conn)' '{ let _ = conn; Ok(()) }' a_page_visited_again_before
out "asking the database again" "$L" 'gone.keep_visited(conn)' '{ let _ = conn; Ok(()) }' the_answer_fits
out "saving visits first" "$L" 'let saved = self.db.writer().flush();' 'let saved = StoreResult::Ok(());' the_answer_fits
out "the document as it was noted" "$G" 'pages.map(|page| document_of(page))' 'pages.map(|page| document_key(page))' only_pages_without
out "giving back an answer nobody received" crates/ardia-mobile/src/library.rs '.return_gone_pages(std::mem::take(&mut self.pages));' '.return_gone_pages(ardia_mobile_store::gone_pages::GonePages::default());' an_answer_nobody an_answer_nobody
out "forgetting which visits were found" "$L" 'gone.unchecked()' 'gone' an_answer_nobody an_answer_nobody
out "leaving out an empty answer" "$G" 'self.by_space.retain(|_, pages| !pages.is_empty());' '' a_page_deleted_in_one_space
[ $bad = 0 ] && echo "ALL AS EXPECTED"
exit $bad
