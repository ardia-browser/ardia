set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
bash lab/close-tests.sh app
exit 0
