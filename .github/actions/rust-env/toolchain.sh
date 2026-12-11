#!/usr/bin/env bash
set -euo pipefail
exec >"$RUST_TOOLCHAIN_LOG" 2>&1 </dev/null
trap 'printf "%s\n" "$?" >"$RUST_TOOLCHAIN_STATUS.part" && mv "$RUST_TOOLCHAIN_STATUS.part" "$RUST_TOOLCHAIN_STATUS"' EXIT
TOOLCHAIN=${TOOLCHAIN:-}
COMPONENTS=${COMPONENTS:-}
TARGET=${TARGET:-}
read -r -a retry_delays <<<"${RUST_TOOLCHAIN_RETRY_DELAYS-5 15}"

with_retries() {
  local attempt=0 code
  until "$@"; do
    code=$?
    if (( attempt >= ${#retry_delays[@]} )); then
      echo "::error::$* failed with exit code $code after $((attempt + 1)) attempts"
      return "$code"
    fi
    echo "::warning::$* failed with exit code $code on attempt $((attempt + 1)) of $((${#retry_delays[@]} + 1)); retrying in ${retry_delays[attempt]}s"
    sleep "${retry_delays[attempt]}"
    attempt=$((attempt + 1))
  done
}

install_rustup() {
  local init="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/rustup-init.sh"
  curl --proto '=https' --tlsv1.2 -sSf -o "$init" https://sh.rustup.rs && sh "$init" -y --profile minimal --default-toolchain none --no-modify-path
}

channel=$TOOLCHAIN
wanted_components=$COMPONENTS
wanted_targets=$TARGET
verifiable=true
if [ -z "$channel" ] && [ -f rust-toolchain.toml ]; then
  channel=$(sed -n 's/^channel *= *"\([^"]*\)".*/\1/p' rust-toolchain.toml)
  wanted_components="$wanted_components $(sed -n 's/^components *= *\[\(.*\)\].*/\1/p' rust-toolchain.toml | tr -d '",')"
  wanted_targets="$wanted_targets $(sed -n 's/^targets *= *\[\(.*\)\].*/\1/p' rust-toolchain.toml | tr -d '",')"
  if grep -Eq '^(components|targets) *= *\[[^]]*$' rust-toolchain.toml; then verifiable=false; fi
fi

toolchain_ready() {
  [ "$verifiable" = true ] || return 1
  [[ $channel =~ ^[0-9]+\.[0-9]+\.[0-9]+$ || $channel =~ ^(stable|beta|nightly)-[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || return 1
  local version host installed targets item
  version=$(RUSTUP_AUTO_INSTALL=0 rustup run "$channel" rustc -vV 2>/dev/null) || return 1
  host=$(sed -n 's/^host: //p' <<<"$version")
  installed=$(RUSTUP_AUTO_INSTALL=0 rustup component list --installed --toolchain "$channel" 2>/dev/null) || return 1
  for item in $wanted_components; do
    grep -Fxq -e "$item" -e "$item-$host" <<<"$installed" || return 1
  done
  targets=$(RUSTUP_AUTO_INSTALL=0 rustup target list --installed --toolchain "$channel" 2>/dev/null) || return 1
  for item in $wanted_targets; do
    grep -Fxq -e "$item" <<<"$targets" || return 1
  done
}

if ! command -v rustup >/dev/null && [ ! -x "$HOME/.cargo/bin/rustup" ]; then
  with_retries install_rustup
fi
export PATH="$HOME/.cargo/bin:$PATH"
if toolchain_ready; then
  echo "Rust $channel with every requested component and target is already installed, so nothing is downloaded from static.rust-lang.org"
  if [ -n "$TOOLCHAIN" ]; then rustup override set "$TOOLCHAIN"; fi
  exit 0
fi
if [ -n "$TOOLCHAIN" ]; then
  with_retries rustup toolchain install "$TOOLCHAIN" --profile minimal
  rustup override set "$TOOLCHAIN"
else
  with_retries rustup toolchain install --profile minimal
fi
if [ -n "$COMPONENTS" ]; then
  read -r -a comp_list <<<"$COMPONENTS"
  with_retries rustup component add "${comp_list[@]}"
fi
if [ -n "$TARGET" ]; then
  with_retries rustup target add "$TARGET"
fi
