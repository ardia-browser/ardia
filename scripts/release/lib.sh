root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
. "$root/scripts/lib/releases.sh"
. "$root/scripts/lib/launchservices.sh"
ardiacore="$root/packages/ardiacore"

die() { echo "error: $*" >&2; exit 1; }

sparkle_key_file_ok() {
  local file="$1"
  [ -n "$file" ] || {
    echo "error: set SPARKLE_KEY_FILE to the Sparkle EdDSA key file (CI's SPARKLE_ED_PRIVATE_KEY; .agents/guides/releasing-reference.md): the release scripts never read the login keychain" >&2
    return 1
  }
  [ -f "$file" ] && [ -s "$file" ] || { echo "error: SPARKLE_KEY_FILE ($file) is missing or empty" >&2; return 1; }
}

load_notary_auth() {
  local profile="${NOTARY_PROFILE:-ardia}"
  [ -f "$root/scripts/.notary.env" ] && . "$root/scripts/.notary.env"
  if [ -n "${NOTARY_KEY:-}" ]; then
    notary_auth=(--key "$NOTARY_KEY" --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER")
  else
    notary_auth=(--keychain-profile "$profile")
  fi
}

sign_as() {
  local identity="$1" attempt
  shift
  for attempt in 1 2 3 4 5; do
    codesign --force --timestamp --sign "$identity" "$@" && return 0
    echo "    signing failed (attempt $attempt), likely no timestamp from Apple; retrying" >&2
    sleep 5
  done
  die "couldn't sign ${*: -1}"
}

sign_chromium_helper() {
  local identity="$1" helper="$2" signing="$ardiacore/scripts/signing" options=restrict,kill,runtime
  case "${helper##*/}" in
    "Chromium Helper.app"|"Chromium Helper (Aperitif).app")
      if [ "${helper##*/}" = "Chromium Helper (Aperitif).app" ]; then options=kill,runtime; fi
      sign_as "$identity" --options "$options" --entitlements "$signing/widevine.entitlements" \
        --enforce-constraint-validity --library-constraint "$signing/widevine.plist" "$helper" ;;
    *"Renderer).app") sign_as "$identity" --options "$options" --entitlements "$signing/renderer.entitlements" "$helper" ;;
    *"GPU).app") sign_as "$identity" --options "$options" --entitlements "$signing/gpu.entitlements" "$helper" ;;
    *) sign_as "$identity" --options restrict,library,kill,runtime "$helper" ;;
  esac
}

grants_browser_passkeys() {
  security cms -D -i "$1" 2>/dev/null \
    | plutil -extract 'Entitlements.com\.apple\.developer\.web-browser\.public-key-credential' raw -o - - 2>/dev/null | grep -qx true
}
