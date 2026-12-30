gate_directory() {
  mkdir -p "$1" && cd -P "$1" && printf '%s/' "$PWD"
}

gate_output() {
  local prefix="$1" version="$2" suffix="$3" limit=100
  local base deepest_socket
  if [ -z "$out" ]; then
    base="$(gate_directory "$HOME/ardia-scratch")" || code=64 die "couldn't resolve the default work folder"
    out="$base$prefix-$version"
    if [[ "$version" = 0.* ]] && [ "$(printf %s "$out/$suffix" | LC_ALL=C wc -c)" -gt "$limit" ]; then
      out="$base$prefix${version#0.}"
    fi
  fi
  [[ "$out" = /* ]] || out="$PWD/$out"
  out="$(gate_directory "$out")" || code=64 die "couldn't resolve --out"
  out="${out%/}"
  deepest_socket="$out/$suffix"
  [ "$(printf %s "$deepest_socket" | LC_ALL=C wc -c)" -le "$limit" ] ||
    code=64 die "--out $out is too deep: $deepest_socket would pass Ardia's $limit-byte Unix socket path limit, so the bench could never reach the app; pass a shorter --out"
}
