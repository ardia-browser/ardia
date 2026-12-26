set -uo pipefail
c=$(command -v google-chrome || command -v google-chrome-stable || command -v chromium); echo "STEP $c $($c --version)"; node --version
timeout 200 xvfb-run -a node lab/omnibox-ask.mjs "$c" lab/omnibox-cases.json look 2>&1 | grep -aE "^(STEP|LOOK|CASE)|Error"
exit 0
