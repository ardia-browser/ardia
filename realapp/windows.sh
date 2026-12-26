set -euo pipefail
command -v ffmpeg >/dev/null || choco install -y ffmpeg --no-progress --limit-output
target=x86_64-pc-windows-msvc
build() { cargo build --locked --profile ci-package -p ardia-app-host --target $target; mkdir -p "target/$1"; cp "${CARGO_TARGET_DIR:-target}/$target/ci-package/ardia_app_host.dll" "target/$1/"; }
build after
git fetch -q --depth 1 origin "$1"
git checkout -q "$1" -- crates third_party Cargo.toml Cargo.lock packages
build before
git checkout -q HEAD -- crates third_party Cargo.toml Cargo.lock packages
mkdir -p target/realapp
cat > "$RUNNER_TEMP/engine.ps1" <<'P'
param([string]$Out)
function global:gh {
  $at = { param($name) $args2[[array]::IndexOf($args2, $name) + 1] }
  $args2 = $args
  $dir = & $at '--dir'; $asset = & $at '--pattern'; $repo = & $at '--repo'
  curl.exe -fsSL --retry 3 -o (Join-Path $dir $asset) "https://github.com/$repo/releases/download/$($args2[2])/$asset"
  $global:LASTEXITCODE = $LASTEXITCODE
}
& scripts/windows/fetch-engine.ps1 -Cpu x64 -Out $Out
P
pwsh -NoProfile -File "$(cygpath -w "$RUNNER_TEMP/engine.ps1")" -Out "$(cygpath -w "$RUNNER_TEMP/engine")"
for side in before after; do
  pwsh -NoProfile -Command "scripts/windows/assemble-gpui.ps1 -Engine '$(cygpath -w "$RUNNER_TEMP/engine")' -AppDll '$(cygpath -w "$PWD/target/$side/ardia_app_host.dll")' -LauncherName Ardia.exe -TestBuild -Out '$(cygpath -w "$RUNNER_TEMP/app-$side")'"
done
export PATH="$PATH:/c/ProgramData/chocolatey/bin"
node realapp/drive.mjs "$(cygpath -w "$RUNNER_TEMP/app-before")" before windows 3 target/realapp
node realapp/drive.mjs "$(cygpath -w "$RUNNER_TEMP/app-after")" after windows 5 target/realapp
grep -hE "RESULT|SUMMARY" target/realapp/*/log.txt
