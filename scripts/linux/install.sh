#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Usage: install.sh [--prefix DIR] [--destdir DIR]
       install.sh --uninstall [--prefix DIR] [--destdir DIR]

Installs an extracted Ardia Linux package, or removes one it installed.

  --prefix DIR   absolute install prefix (default /usr)
  --destdir DIR  staging root for distribution packages (default none)
  --uninstall    remove what install.sh put under PREFIX, its polkit policy and
                 AppArmor profile; your Ardia profile and data stay

Ardia goes under PREFIX/lib/ardia with PREFIX/bin/ardia, its desktop entries
(the hidden ones name Little Ardia, Settings and Import windows) and icon. The new lib/ardia is copied beside the old one and swapped in with
renames (one atomic exchange where mv has --exchange), so a running Ardia keeps
the files it has open and a failed copy leaves the old install whole. Run as root without --destdir, it makes lib/ardia/chrome-sandbox
setuid root, Chromium's sandbox where user namespaces are unavailable. The polkit policy always goes to DESTDIR/usr/share/polkit-1/actions,
the only directory polkit reads actions from, whatever the prefix; its update
action names PREFIX/lib/ardia/ardia-update, and is left out unless every
folder from / down to PREFIX/lib/ardia is owned by root and writable only by
root (with --destdir: unless PREFIX is /usr), since it runs that helper as
root without a password.
Without --destdir it must run as root, and installed files are owned by root.
On a host whose AppArmor reads the 4.0 ABI (Ubuntu 24.04 and later), an install
without --destdir also writes /etc/apparmor.d/ardia and loads it, so the
sandbox may create the user namespaces Ubuntu otherwise denies.
An install without --destdir keeps a copy of this script at
PREFIX/lib/ardia/install.sh, so sudo PREFIX/lib/ardia/install.sh --uninstall
removes it later. It refuses to remove an Ardia that a .deb or an Arch package
installed; remove that one with apt or pacman.
USAGE
}

prefix=
destdir=
mode=install
while (($#)); do
  case "$1" in
    --prefix) prefix="${2:?--prefix needs a directory}"; shift 2 ;;
    --destdir) destdir="${2:?--destdir needs a directory}"; shift 2 ;;
    --uninstall) mode=uninstall; shift ;;
    -h|--help) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
  esac
done

source_root=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
if [[ -z "$prefix" ]]; then
  prefix=/usr
  if [[ "$mode" == uninstall && -z "$destdir" && "$source_root" == */lib/ardia ]]; then
    prefix="${source_root%/lib/ardia}"
  fi
fi

if [[ ! "$prefix" =~ ^/[A-Za-z0-9._/+-]*$ ]]; then
  echo "install.sh: --prefix must be an absolute path of letters, digits and ._/+-: $prefix" >&2
  exit 2
fi
if [[ "/$prefix/" == */../* ]]; then
  echo "install.sh: --prefix must not contain ..: $prefix" >&2
  exit 2
fi
prefix=$(realpath -ms -- "$prefix")
prefix="${prefix%/}"
if [[ "$mode" == uninstall && -z "$prefix" ]]; then
  echo "install.sh: --uninstall needs the prefix Ardia was installed under, not /" >&2
  exit 2
fi
[[ -n "$prefix" ]] || prefix=/usr
if [[ "$mode" == uninstall && -n "$destdir" ]]; then
  staged_root=$(realpath -e -- "$destdir" 2>/dev/null) || { echo "install.sh: --destdir $destdir does not exist" >&2; exit 2; }
  if [[ "$staged_root" == / || "$staged_root" != "$(realpath -ms -- "$destdir")" ]]; then
    echo "install.sh: --uninstall --destdir must be a staging folder, not / or a path through a symlink: $destdir" >&2
    exit 2
  fi
  destdir=$staged_root
  if [[ -L "$destdir$prefix" || "$(realpath -m -- "$destdir$prefix")" != "$destdir$prefix" ]]; then
    echo "install.sh: $destdir$prefix leads out of the staging folder" >&2
    exit 2
  fi
fi

if [[ -z "$destdir" && "$(id -u)" != 0 ]]; then
  if [[ "$mode" == uninstall ]]; then
    echo "install.sh: removing Ardia from $prefix needs root (run it with sudo)" >&2
  else
    echo "install.sh: installing into $prefix needs root (run it with sudo), or pass --destdir to stage it" >&2
  fi
  exit 1
fi

if [[ -z "$destdir" ]]; then
  if [[ "$mode" == uninstall ]]; then
    exec 8>> /run/ardia-update.lock
    if ! flock -w 600 8; then
      echo "install.sh: an Ardia update is still running; try again when it finishes" >&2
      exit 1
    fi
  fi
  install -d -m 0755 /var/lib/ardia
  exec 9> /var/lib/ardia/lock
  flock 9
fi

target="$destdir$prefix"
policy="$destdir/usr/share/polkit-1/actions/dev.ardia.linux.policy"
icon=share/icons/hicolor/256x256/apps/ardia.png
registry="$destdir/var/lib/ardia/installs"

package_owner() {
  if command -v dpkg-query >/dev/null && dpkg-query -S "$1" >/dev/null 2>&1; then echo apt; return; fi
  if command -v pacman >/dev/null && pacman -Qqo "$1" >/dev/null 2>&1; then echo pacman; return; fi
  if command -v rpm >/dev/null && rpm -qf "$1" >/dev/null 2>&1; then echo rpm; return; fi
  return 1
}

package_owner_of_install() {
  local chrome="$target/lib/ardia/chrome" resolved
  package_owner "$chrome" && return
  resolved=$(realpath -e -- "$chrome" 2>/dev/null) || return 1
  [[ "$resolved" != "$chrome" ]] && package_owner "$resolved"
}

remove_if_ours() {
  local path=$1 marker=$2
  if [[ -f "$path" ]] && grep -qxF -- "$marker" "$path"; then
    rm -f "$path"
    echo "removed $path"
  fi
}

profile_names_prefix() {
  awk -v chrome="$prefix/lib/ardia/chrome" '$1 == "profile" && $3 == chrome { found = 1 } END { exit !found }' "$1"
}

other_install_uses_policy() {
  if [[ -n "$destdir" ]]; then
    local staged_other
    staged_other=$(find "$destdir" -path "$target/lib/ardia" -prune -o -path '*/lib/ardia/chrome' -print -quit)
    [[ -n "$staged_other" ]] && return 0
  fi
  [[ "$prefix" != /usr && -e "$destdir/usr/lib/ardia/chrome" ]] && return 0
  [[ -z "$destdir" ]] && package_owner "$policy" >/dev/null && return 0
  local other
  if [[ -f "$registry" ]]; then
    while IFS= read -r other; do
      [[ -n "$other" && "$other" != "$prefix" && -e "$destdir$other/lib/ardia/chrome" ]] && return 0
    done < "$registry"
  fi
  return 1
}

record_install() {
  install -d -m 0755 "$(dirname -- "$registry")"
  if [[ ! -f "$registry" ]] || ! grep -qxF -- "$prefix" "$registry"; then
    printf '%s\n' "$prefix" >> "$registry"
  fi
}

forget_install() {
  [[ -f "$registry" ]] || return 0
  local kept
  kept=$(grep -vxF -- "$prefix" "$registry" || true)
  if [[ -n "$kept" ]]; then printf '%s\n' "$kept" > "$registry"; else rm -f "$registry"; fi
}

pid_alive() { local why; [[ "$1" =~ ^[1-9][0-9]{0,9}$ ]] && (( $1 <= 2147483647 )) || return 1; why=$(LC_ALL=C; kill -0 "$1" 2>&1) || [[ "$why" == *"Operation not permitted"* ]]; }

entry_runs_prefix() {
  awk -v want="Exec=$prefix/bin/ardia " '/^\[/ { group = $0 } group == "[Desktop Entry]" && index($0, want) == 1 { found = 1 } END { exit !found }' "$1"
}

stays_in_stage() {
  local path
  for path in "$target/lib/ardia" "$target/bin" "$target/share/applications" "$(dirname -- "$target/$icon")" \
    "$(dirname -- "$policy")" "$(dirname -- "$registry")"; do
    [[ "$(realpath -m -- "$path")" == "$path" ]] || { echo "$path"; return 1; }
  done
}

registry_is_plain() {
  [[ ! -L "$registry" ]] && { [[ ! -e "$registry" ]] || [[ -f "$registry" && "$(stat -c %h -- "$registry")" == 1 ]]; }
}

uninstall() {
  local escaped
  if [[ -n "$destdir" ]] && ! escaped=$(stays_in_stage); then
    echo "install.sh: $escaped leads out of the staging folder through a symlink" >&2
    exit 2
  fi
  if ! registry_is_plain; then
    echo "install.sh: $registry is a link or not a plain file; fix it before uninstalling" >&2
    exit 2
  fi
  if [[ ! -e "$target/lib/ardia/chrome" || ! -e "$target/lib/ardia/ardia-launch" ]]; then
    echo "install.sh: no Ardia installed under $prefix (missing $target/lib/ardia/chrome)" >&2
    exit 1
  fi
  local owner
  if [[ -z "$destdir" ]] && owner=$(package_owner_of_install); then
    echo "install.sh: $prefix/lib/ardia belongs to a package; remove it with $owner instead" >&2
    exit 1
  fi
  local incomplete=
  if [[ -z "$destdir" && -f /etc/apparmor.d/ardia ]] && profile_names_prefix /etc/apparmor.d/ardia; then
    if command -v apparmor_parser >/dev/null && [[ "$(cat /sys/module/apparmor/parameters/enabled 2>/dev/null)" == Y ]] \
      && ! apparmor_parser -R /etc/apparmor.d/ardia >/dev/null 2>&1; then
      echo "install.sh: couldn't unload the AppArmor profile, so /etc/apparmor.d/ardia stays; run sudo apparmor_parser -R /etc/apparmor.d/ardia, then delete it" >&2
      incomplete=1
    else
      rm -f /etc/apparmor.d/ardia
      echo "removed /etc/apparmor.d/ardia"
    fi
  fi
  remove_if_ours "$target/bin/ardia" "exec \"$prefix/lib/ardia/ardia-launch\" \"\$@\""
  local file path main_entry_removed= listed=()
  if [[ -f "$target/lib/ardia/installed-files" ]]; then
    mapfile -t listed < <(grep -xE 'share/applications/ardia[a-z-]*\.desktop|share/icons/hicolor/256x256/apps/ardia\.png' "$target/lib/ardia/installed-files")
  else
    listed=(share/applications/ardia.desktop share/applications/ardia-little.desktop share/applications/ardia-settings.desktop share/applications/ardia-import.desktop)
  fi
  for file in "${listed[@]}"; do
    path="$target/$file"
    [[ "$file" == *.desktop && -f "$path" && ! -L "$path" ]] && entry_runs_prefix "$path" || continue
    rm -f "$path"
    echo "removed $path"
    [[ "$file" == share/applications/ardia.desktop ]] && main_entry_removed=1
  done
  if [[ -n "$main_entry_removed" && " ${listed[*]} " == *" $icon "* && -f "$target/$icon" && ! -L "$target/$icon" ]]; then
    rm -f "$target/$icon"
    echo "removed $target/$icon"
  fi
  local leftover
  for leftover in "$target"/lib/ardia.new-* "$target"/lib/ardia.old-*; do
    [[ -e "$leftover" || -L "$leftover" ]] || continue
    echo "kept $leftover: an interrupted install may have left it; delete it if you don't need it"
  done
  rm -rf -- "$target/lib/ardia"
  echo "removed $target/lib/ardia"
  forget_install
  if [[ -f "$policy" ]] && ! other_install_uses_policy; then
    rm -f "$policy"
    echo "removed $policy"
  elif [[ -f "$policy" ]] && grep -qF -- ">$prefix/lib/ardia/ardia-update<" "$policy"; then
    local survivor=/usr other
    if [[ ! -e "$destdir/usr/lib/ardia/chrome" && -f "$registry" ]]; then
      while IFS= read -r other; do
        [[ -n "$other" && -e "$destdir$other/lib/ardia/chrome" ]] && { survivor=$other; break; }
      done < "$registry"
    fi
    if [[ -z "$destdir" ]]; then
      echo "The polkit policy stays for the Ardia in $survivor, but its update action named the one just removed, so that Ardia can't update itself until it's installed again the way it was installed (its package, or its tarball's install.sh)."
    fi
  fi
  echo "Ardia is uninstalled. Each user's settings in ~/.config/ardia and documents in \${XDG_DATA_HOME:-~/.local/share}/ardia-gpui stay; delete those folders to remove them too."
  [[ -z "$incomplete" ]] || exit 1
}

if [[ "$mode" == uninstall ]]; then
  uninstall
  exit 0
fi

for required in lib/ardia/chrome share/polkit-1/actions/dev.ardia.linux.policy share/applications/ardia.desktop share/apparmor.d/ardia; do
  if [[ ! -e "$source_root/$required" ]]; then
    echo "install.sh: $source_root is not an extracted Ardia package (missing $required)" >&2
    exit 1
  fi
done

installed="$target/lib/ardia"
staged="$target/lib/ardia.new-$$"
retired="$target/lib/ardia.old-$$"
launcher=""


finish() {
  if [[ -e "$retired" && ! -e "$installed" && ! -L "$installed" ]]; then
    mv -T -- "$retired" "$installed" || true
  fi
  rm -rf -- "$staged"
  [[ -z "$launcher" ]] || rm -f -- "$launcher"
}
trap finish EXIT

install -d -m 0755 "$target/lib" "$target/bin" "$target/share/applications"
for leftover in "$target"/lib/ardia.new-* "$target"/lib/ardia.old-*; do
  [[ -e "$leftover" || -L "$leftover" ]] || continue
  owner_pid=${leftover##*-}
  if [[ "$owner_pid" =~ ^[0-9]+$ ]] && ! pid_alive "$owner_pid"; then
    if [[ "$leftover" == */ardia.old-* && ! -e "$installed" && ! -L "$installed" ]]; then
      mv -T -- "$leftover" "$installed"
      continue
    fi
    rm -rf -- "$leftover"
  fi
done
rm -rf -- "$staged" "$retired"
cp -R --preserve=mode,timestamps,links "$source_root/lib/ardia" "$staged"
if [[ -z "$destdir" ]]; then
  install -m 0755 "$source_root/install.sh" "$staged/install.sh"
fi
if [[ "$(id -u)" == 0 ]]; then
  chown -R 0:0 "$staged"
  if [[ -z "$destdir" && -f "$staged/chrome-sandbox" ]]; then
    chmod 4755 "$staged/chrome-sandbox"
  fi
fi
if [[ -d "$installed" && ! -L "$installed" ]] && mv --exchange -T -- "$staged" "$installed" 2>/dev/null; then
  mv -T -- "$staged" "$retired"
else
  if [[ -e "$installed" || -L "$installed" ]]; then
    mv -T -- "$installed" "$retired"
  fi
  mv -T -- "$staged" "$installed"
fi
rm -rf -- "$retired"

launcher=$(mktemp)
printf '#!/usr/bin/env sh\nexec "%s/lib/ardia/ardia-launch" "$@"\n' "$prefix" > "$launcher"
install -m 0755 "$launcher" "$target/bin/ardia"

entries=()
for entry in "$source_root"/share/applications/ardia*.desktop; do
  sed "s|^Exec=ardia |Exec=$prefix/bin/ardia |" "$entry" > "$launcher"
  install -m 0644 "$launcher" "$target/share/applications/${entry##*/}"
  entries+=("${entry##*/}")
done
written=("${entries[@]/#/share/applications/}")
if [[ -f "$source_root/$icon" ]]; then
  install -D -m 0644 "$source_root/$icon" "$target/$icon"
  written+=("$icon")
fi
printf '%s\n' "${written[@]}" > "$launcher"
install -m 0644 "$launcher" "$installed/installed-files"

update_action_is_safe() {
  if [[ -n "$destdir" ]]; then
    [[ "$prefix" == /usr ]]
    return
  fi
  local runtime="$prefix/lib/ardia" folder uid mode
  [[ "$(readlink -f -- "$runtime")" == "$runtime" ]] || return 1
  local helper
  for helper in ardia-update ardia-update-verify; do
    [[ -f "$runtime/$helper" && ! -L "$runtime/$helper" ]] || return 1
    [[ "$(stat -c '%u %a' -- "$runtime/$helper")" == "0 755" ]] || return 1
  done
  folder=$runtime
  while :; do
    [[ -d "$folder" && ! -L "$folder" ]] || return 1
    read -r uid mode < <(stat -c '%u %a' -- "$folder")
    [[ "$uid" == 0 ]] && (((8#$mode & 8#022) == 0)) || return 1
    [[ "$folder" != / ]] || return 0
    folder=$(dirname -- "$folder")
  done
}

if update_action_is_safe; then
  sed "s|>/usr/lib/ardia/ardia-update<|>$prefix/lib/ardia/ardia-update<|" \
    "$source_root/share/polkit-1/actions/dev.ardia.linux.policy" > "$launcher"
else
  echo "install.sh: $prefix/lib/ardia or a folder above it isn't root-owned and writable only by root, so Ardia won't update itself there" >&2
  sed '/<action id="dev.ardia.linux.update">/,/<\/action>/d' \
    "$source_root/share/polkit-1/actions/dev.ardia.linux.policy" > "$launcher"
fi
install -D -m 0644 "$launcher" "$policy"

if [[ -z "$destdir" ]]; then
  record_install
fi

if [[ -z "$destdir" && -e /etc/apparmor.d/abi/4.0 ]]; then
  sed "s|/usr/lib/ardia/chrome|$prefix/lib/ardia/chrome|" "$source_root/share/apparmor.d/ardia" > "$launcher"
  install -m 0644 "$launcher" /etc/apparmor.d/ardia
  if command -v apparmor_parser >/dev/null && [[ "$(cat /sys/module/apparmor/parameters/enabled 2>/dev/null)" == Y ]]; then
    apparmor_parser -r /etc/apparmor.d/ardia
  fi
fi
