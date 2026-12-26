set -uo pipefail
run() { python3 -m unittest discover -s engine/ardiacore-linux/tests -p "$2" > /tmp/$1-$2.log 2>&1; echo "STEP $1 $2 $?"; grep -E "^(OK|FAILED|Ran|FAIL|ERROR)" /tmp/$1-$2.log | sed "s/^/RESULT $1 /" | cut -c1-150 | head -12; grep -E "fatal error|not found|No such|Error:" /tmp/$1-$2.log | sort | uniq -c | sort -rn | head -4 | sed "s/^/RESULT $1 why /"; }
both() { run "$1" test_calendar.py & run "$1" test_app_host.py & run "$1" test_page_shortcuts.py & wait; }
both bare
bash scripts/linux/apt-install.sh libglib2.0-dev dbus dbus-x11 pkg-config python3-gi clang > /tmp/apt.log 2>&1; echo "STEP packages $?"
both with-packages
git fetch -q --depth 1 origin main && git checkout -q FETCH_HEAD -- engine scripts/linux && both plain-main
exit 0
