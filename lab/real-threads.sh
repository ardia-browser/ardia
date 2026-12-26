set -uo pipefail
c=$(command -v clang++ || ls "/c/Program Files/LLVM/bin/clang++.exe"); "$c" --version | head -1
"$c" -std=c++20 -Wall -Werror -DUNICODE -D_UNICODE -DNOMINMAX -DWIN32_LEAN_AND_MEAN -Iscripts/windows/engine/src lab/real-threads.cc scripts/windows/engine/src/ardia/win/shutdown_threads.cc -o real.exe; echo "STEP compile $?"
./real.exe; echo "STEP real $?"; python engine/patches/build/tests/test_win_ends_at_once.py 2>&1 | tail -40
exit 0
