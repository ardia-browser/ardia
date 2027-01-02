#!/usr/bin/env bash
set -euo pipefail
mode=""
state_dir=""
runtime=0
archives=""
while [ $# -gt 0 ]; do
  case "$1" in
    --start)
      [ $# -ge 2 ] || { echo "usage: linux-dev-packages.sh [--start <state-dir> | --wait <state-dir>] [--runtime] <archives-dir>" >&2; exit 64; }
      mode="start"
      state_dir=$2
      shift 2
      ;;
    --wait)
      [ $# -ge 2 ] || { echo "usage: linux-dev-packages.sh [--start <state-dir> | --wait <state-dir>] [--runtime] <archives-dir>" >&2; exit 64; }
      mode="wait"
      state_dir=$2
      shift 2
      ;;
    --runtime) runtime=1; shift ;;
    -*) echo "usage: linux-dev-packages.sh [--start <state-dir> | --wait <state-dir>] [--runtime] <archives-dir>" >&2; exit 64 ;;
    *)
      if [ -n "$archives" ]; then
        echo "usage: linux-dev-packages.sh [--start <state-dir> | --wait <state-dir>] [--runtime] <archives-dir>" >&2
        exit 64
      fi
      archives=$1
      shift
      ;;
  esac
done
if [ "$mode" = wait ]; then
  [ -z "$archives" ] || { echo "usage: linux-dev-packages.sh --wait <state-dir>" >&2; exit 64; }
  until [ -f "$state_dir/status" ] || (( SECONDS >= 600 )); do sleep 0.2; done
  [ -f "$state_dir/log" ] && cat "$state_dir/log"
  if [ ! -f "$state_dir/status" ]; then
    echo "::error::Linux packages installation did not finish within 10 minutes" >&2
    exit 1
  fi
  exit "$(cat "$state_dir/status")"
fi
[ -n "$archives" ] || { echo "usage: linux-dev-packages.sh [--start <state-dir> | --wait <state-dir>] [--runtime] <archives-dir>" >&2; exit 64; }
if [ "$mode" = start ]; then
  mkdir -p "$state_dir"
  rm -f "$state_dir/status" "$state_dir/status.part" "$state_dir/log"
  args=()
  [ "$runtime" = 1 ] && args+=(--runtime)
  args+=("$archives")
  nohup bash -c '
    state=$1
    script=$2
    shift 2
    rc=0
    bash "$script" "$@" || rc=$?
    printf "%s\n" "$rc" > "$state/status.part"
    mv "$state/status.part" "$state/status"
  ' linux-dev-packages "$state_dir" "$0" "${args[@]}" >"$state_dir/log" 2>&1 </dev/null &
  exit 0
fi
mkdir -p "$archives/partial"
libraries=(libxcb1-dev libx11-dev libx11-xcb-dev libxkbcommon-dev libxkbcommon-x11-dev
  libwayland-dev libfontconfig-dev libfreetype-dev libasound2t64 libasound2-dev libssl-dev mold pkg-config)
if [ "${NEED_MOLD:-1}" = 0 ]; then
  filtered=()
  for pkg in "${libraries[@]}"; do
    [ "$pkg" = mold ] || filtered+=("$pkg")
  done
  libraries=("${filtered[@]}")
fi
if [ "$runtime" = 1 ]; then
  libraries+=(xvfb xauth libvulkan1 mesa-vulkan-drivers dbus gnome-keyring lld bubblewrap)
fi
options=(-o Acquire::Retries=1 -o Acquire::http::Timeout=20 -o Acquire::https::Timeout=20
  -o Acquire::Languages=none -o Acquire::PDiffs=false
  -o Acquire::IndexTargets::deb::DEP-11::DefaultEnabled=false
  -o Acquire::IndexTargets::deb::DEP-11-icons::DefaultEnabled=false
  -o Acquire::IndexTargets::deb::DEP-11-icons-small::DefaultEnabled=false
  -o Acquire::IndexTargets::deb::DEP-11-icons-hidpi::DefaultEnabled=false
  -o Acquire::IndexTargets::deb::CNF::DefaultEnabled=false
  -o "Dir::Cache::archives=$archives")
dpkg_cmd=(sudo DEBIAN_FRONTEND=noninteractive NEEDRESTART_SUSPEND=1)
if [ -x /usr/bin/eatmydata ]; then
  dpkg_cmd+=(/usr/bin/eatmydata)
fi
dpkg_options=(--force-unsafe-io --auto-deconfigure
  '--path-exclude=/usr/share/doc/*'
  '--path-include=/usr/share/doc/*/copyright'
  '--path-exclude=/usr/share/man/*'
  '--path-exclude=/usr/share/info/*')
installed() { bash "$(dirname "${BASH_SOURCE[0]}")/../../scripts/build/linux/apt-install.sh" --installed "$@"; }
install_cached() {
  if installed liboss4-salsa-asound2 2>/dev/null; then
    "${dpkg_cmd[@]}" dpkg --purge --force-depends liboss4-salsa-asound2
  fi
  "${dpkg_cmd[@]}" dpkg "${dpkg_options[@]}" "$@" -i "${cached[@]}"
}
want=$(printf '%s\n' "${libraries[@]}")
shopt -s nullglob
stale=("$archives"/xvfb_*.deb "$archives"/mesa-vulkan-drivers_*.deb)
if [ -f "$archives/.packages" ] && [ "$(cat "$archives/.packages" 2>/dev/null || true)" != "$want" ]; then
  rm -f "$archives"/*.deb "$archives/.packages"
elif [ "$runtime" = 0 ] && (( ${#stale[@]} )); then
  rm -f "$archives"/*.deb "$archives/.packages"
fi
if installed "${libraries[@]}" 2>/dev/null; then
  printf '%s\n' "$want" > "$archives/.packages"
  exit 0
fi
cached=("$archives"/*.deb)
if (( ${#cached[@]} )) && install_cached --skip-same-version && installed "${libraries[@]}"; then
  printf '%s\n' "$want" > "$archives/.packages"
  exit 0
fi
if ! sudo apt-get "${options[@]}" install -y -qq --no-install-recommends --download-only "${libraries[@]}"; then
  sources=()
  if [ -r /etc/apt/sources.list.d/ubuntu.sources ]; then
    sources=(-o Dir::Etc::sourcelist=/etc/apt/sources.list.d/ubuntu.sources -o Dir::Etc::sourceparts=-)
  fi
  sudo apt-get "${options[@]}" "${sources[@]}" update -qq --allow-releaseinfo-change || true
  if ! sudo apt-get "${options[@]}" install -y --no-install-recommends --download-only "${libraries[@]}"; then
    sudo apt-get "${options[@]}" update --allow-releaseinfo-change
    sudo apt-get "${options[@]}" install -y --no-install-recommends --download-only "${libraries[@]}"
  fi
fi
cached=("$archives"/*.deb)
if (( ${#cached[@]} )); then
  install_cached
fi
installed "${libraries[@]}"
printf '%s\n' "$want" > "$archives/.packages"
