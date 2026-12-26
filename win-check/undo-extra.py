p = "win-check/parts.sh"
t = open(p).read()
i = t.index('out "the order across parts"')
j = t.index("[ $bad = 0 ] && echo \"ALL AS EXPECTED\"")
new = r'''I=crates/ardia-sync-merge/src/scope/interrupted.rs; C=crates/ardia-sync-merge/src/scope.rs; L=crates/ardia-sync/src/links.rs
out "the order across parts" $M 'outlined.sort_by(|a, b| merge_order((&a.0.id, &a.1), (&b.0.id, &b.1)));' 'let _ = merge_order;' every_split ardia-sync-merge
out "the size of a part" $M 'Some(part) if file.bytes <= room => part.push(file.id)' 'Some(part) if file.bytes <= room || true => part.push(file.id)' stay_within ardia-sync-merge
out "undoing an interrupted round" $I '        before.put_back(state);' '        drop(before);' leaves_no_trace ardia-sync-merge
out "putting replaced records back" $I '        for (key, old) in replaced {' '        for (key, old) in Replaced::new() {' leaves_no_trace ardia-sync-merge
out "taking new records out again" $I '            .retain(|key, _| !matches!(replaced.get(key), Some(None)));' '            .retain(|_, _| true);' leaves_no_trace ardia-sync-merge
out "keeping the first old value" $I '            && !replaced.contains_key(key)' '            && (!replaced.contains_key(key) || true)' leaves_no_trace ardia-sync-merge
for field in skipped_oversized vv extra files seen; do
  [ $field = skipped_oversized ] || [ $field = extra ] || out "putting $field back" $I "        state.$field = self.$field;" "        drop(self.$field);" leaves_no_trace ardia-sync-merge
done
out "holding changes back for a lost file" $C 'let mut held_apply = state.waits_for_lost_files();' 'let mut held_apply = false;' takes_back_between ardia-sync-merge
out "giving up on a lost file after a day" $I ' && (0..=give_up).contains(&now.saturating_sub(*since))' ' && (now >= *since || give_up > 0)' for_a_day_at_most ardia-sync-merge
out "reading at once after 3 interruptions" $I '>= MOST_INTERRUPTIONS;' '> 1_000 + MOST_INTERRUPTIONS;' again_and_again ardia-sync-merge
out "pairing only with whole results" $L '    if app.waits_for_lost_files() {' '    if false && app.waits_for_lost_files() {' no_profile_is_paired ardia-sync
[ "${OS:-}" = Windows_NT ] || out "looking for the chain after the second read" $W 'self.chain_checked(files)' 'Ok(files)' chain_that_vanishes ardia-sync
out "looking through a big backlog first" $W '.sum::<u64>() > most' '.sum::<u64>() > most && false' looked_through_first ardia-sync
out "keeping recovery whole" $V 'self.look_through(scope, is_known, u64::MAX)' 'self.look_through(scope, is_known, self.part_bytes)' looked_through_first ardia-sync
'''
t = t[:i] + new + t[j:]
t = t.replace('--lib parts::tests > out.log', '--lib "$want" > out.log')
t = t.replace("--lib scope::parts > a.log", "--lib scope:: > a.log").replace("grep -aE \"^test .* ok$\" a.log;", "grep -aE \"^test .*(parts|interrupted).* ok$\" a.log;")
open("win-check/undo.sh", "w").write(t)
