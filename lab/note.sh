t() { python3 -m unittest discover -s scripts/windows/engine/tests -p test_test_log.py > /tmp/t 2>&1; echo "STEP $1 exit $?"; grep -E "^(OK|FAILED|Ran|FAIL|ERROR)|error:|Assertion|host.cc" /tmp/t | head -12; }
f=scripts/windows/engine/src/ardia/win/main.cc; h=scripts/windows/engine/src/ardia/win/host.cc
t "with the fix"
cp $f /tmp/m; python3 - $f <<'P'
import sys
p = sys.argv[1]; s = open(p).read(); i = s.index("  if (!base::ThreadPoolInstance::Get())"); j = s.index("\n}\n", i)
open(p, "w").write(s[:i] + "  WriteLaunchLog(line);" + s[j:])
P
t "without the fix"; cp /tmp/m $f
echo 'void X() { ::CreateDirectoryW(a, b); }' >> $h; t "a file call added to host.cc"
exit 0
