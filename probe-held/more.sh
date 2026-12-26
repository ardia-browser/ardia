#!/usr/bin/env bash
set -uo pipefail
root=$(cygpath -m "$PWD"); B=crates/ardia-app/src/folder_watch/backend.rs; T0=crates/ardia-app/src/folder_watch/notify_backend/tests.rs
cat >> $T0 <<'Q'

#[test]
fn probe_stop_times() {
    let dir = tempfile::tempdir().unwrap();
    let folders = [dir.path().join("config"), dir.path().join("plugins")];
    folders.iter().for_each(|folder| mkdir(folder));
    let watcher = FolderWatcher::new(Box::new(|_| {}));
    let mut took: Vec<f64> = (0..150)
        .map(|_| {
            watcher.watch(folders.iter().map(|folder| to_s(folder)).collect());
            std::thread::sleep(Duration::from_millis(5));
            let start = Instant::now();
            watcher.stop();
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    took.sort_by(f64::total_cmp);
    eprintln!("STOP median {:.2} ms, 90% {:.2} ms, longest {:.2} ms", took[75], took[135], took[149]);
}
Q
build() { timeout 2400 cargo test --locked -p ardia-app --lib --no-run > build.txt 2>&1; grep -E "^error" -A9 build.txt | head -40 | sed 's/^/row:   /'; local b; b=$(grep -oE 'target[\\/][^)]*\.exe' build.txt | tail -1 | tr '\\' '/'); cp "$b" "$1.exe" && echo "row: built $1 $(sha256sum "$1.exe" | cut -c1-12)"; }
build new || exit 1
cp $B kept.rs; python3 - $B <<'Q'
import sys
p=sys.argv[1]; s=open(p).read(); a="holding.retain(|holding| !holding.ends_by(deadline));"; assert s.count(a)==1; open(p,"w").write(s.replace(a,"holding.clear(); let _ = deadline;"))
Q
build old || exit 1; cp kept.rs $B
cd crates/ardia-app
stops() { for i in 1 2 3; do for s in new old; do echo "row: $1, $s: $("$root/$s.exe" probe_stop_times --nocapture 2>&1 | grep -o 'STOP.*')"; done; done; }
stops calm
"$root/new.exe" -- plugins::v3 folder_watch shared_folders user_scripts config_theme sync_engine config_settings > "$root/all.txt" 2>&1; echo "row: neighbours, new: $(grep '^test result' "$root/all.txt" | cut -c1-110)"; grep -E "FAILED$" "$root/all.txt" | sort -u | head | sed 's/^/row:   /'
for _ in $(seq "$(nproc)"); do python3 -c "while True: pass" & done; spin=$(jobs -p)
stops busy
T=after_every_order_of_steps; one() { local a=$SECONDS; "$root/$1.exe" $T > "$root/r-$1-$2.txt" 2>&1; echo "$? $((SECONDS - a))" > "$root/r-$1-$2.rc"; }
end=$((SECONDS + ${SECS:-1200})); k=0; while [ $SECONDS -lt $end ]; do k=$((k+1)); p=(); for j in 1 2; do for s in new old; do one $s $k-$j & p+=($!); done; done; wait "${p[@]}"; done; kill $spin 2>/dev/null
for s in new old; do echo "row: busy, $s: $(cat "$root"/r-$s-*.rc | awk '{n++; if ($1) f++; else {t+=$2; g++}} END {printf "%d of %d runs failed, good runs took %.0f s on average", f, n, g ? t/g : 0}')"; grep -hE "panicked at" -A1 "$root"/r-$s-*.txt | grep -oE "tests.rs:[0-9]+|Access is denied" | sort | uniq -c | sed 's/^/row:   /'; done
