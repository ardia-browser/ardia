# Multi-OS Test Lab (Apple Silicon Macs)

Optional local verification on always-on Apple Silicon Macs: macOS (arm64 + x86_64 via Rosetta 2), Tart Ubuntu 24.04 VM (Linux x64 under Rosetta on X11 & Wayland), and QEMU+HVF Windows 11 ARM64 VM. CI stays the gate.

Scripts in `scripts/dev/test-lab/` (`--help` on each) run locally (`local`) or remotely (`--host <ssh-alias>` / `ARDIA_LAB_HOST`; syncs your checkout's `scripts/` each run). Keep SSH aliases in `~/.ssh/config`, never in the repo. Overrides: `ARDIA_LAB_ROOT` (`~/test-lab`), `ARDIA_LAB_LOCK_TIMEOUT_SECONDS` (`600`).

- **Layout**: `~/test-lab/{ardia,runs/<id>,cache/releases/<tag>,results/<id>,windows/}` and `~/.ardia-lab/<id>` (0700 `ARDIA_DATA_DIR`, deleted post-run).
- **Status** (JSON/Mac): `scripts/dev/test-lab/lab.sh status <host>...` (or `ARDIA_LAB_HOSTS="a b"`).

## macOS

```sh
scripts/dev/test-lab/lab.sh macos --host <host> --release v0.2.51-nightly.3
scripts/dev/test-lab/lab.sh macos --host <host> --dmg dist/Ardia.dmg --arch x86_64
scripts/dev/test-lab/lab.sh macos --app apps/browser/build/Ardia.app
```

- Runs a hidden instance (`ARDIA_BACKGROUND=1`, `ARDIA_TEST_INPUT=1`, fresh 0700 `--data` under `~` with `cliControl: true`) checking `hello`, `status` (real engine), `new_tab`/`list_tabs`, `P_TRANSLATED` (x86_64), never frontmost (`lsappinfo front`), and clean `quit`. Refuses existing/symlink/outside-home `--data` and `/Applications` or `/System` (case-insensitive); claim-token guards cleanup.
- **Signed doorbell**: Developer ID builds prompt on socket control (auto-denied in background), so the check runs an ad-hoc copy (`prepareApp(..., { adhoc: true, entitlements: INJECTION_ENTITLEMENTS })` in `scripts/lib/app.mjs` — `disable-library-validation` loads Team-signed ArdiaCore); `--as-signed` tests directly. Runs `scripts/release/verify.sh launch` on the pristine copy (`--no-launch-check` skips).
- **Rosetta 2**: owner runs `softwareupdate --install-rosetta --agree-to-license` once; missing Rosetta reports `status: skip`. Releases ship arm64 only.
- **Page clicks**: hidden windows aren't key (`unverified: ["page-click"]`); verify in a visible copy (`.agents/guides/verification.md`).
- **Virtual Mac ~1,000-launch leak**: launches leak `AppleVideoToolboxParavirtualizationUserClient`, hitting 10 s watchdog quits. Check `ioreg -l -w0 | grep -c 'class AppleVideoToolboxParavirtualizationUserClient'`; reboot VM.

## Linux (Tart Ubuntu VM, X11 & Wayland)

```sh
scripts/dev/test-lab/lab.sh linux-vm up
scripts/dev/test-lab/lab.sh linux-vm provision
scripts/dev/test-lab/lab.sh linux-vm ssh-config
scripts/dev/test-lab/lab.sh linux --host <host> --release v0.2.51-nightly.3 --require-ubo
scripts/dev/test-lab/lab.sh linux --host <host> --package Ardia-<v>-linux-x64.tar.xz --modes wayland
```

Runs `scripts/platform/linux/smoke/index.mjs` on Xvfb (`--no-xvfb`) and headless sway (`--wayland`).

- **Rosetta crashes**: check logs for `true_path_length_self underflowed|is_rosetta_process`; retry or test arm64.
- **Wayland right-click**: Rosetta/sway sidebar right-click can fail; cross-check CI's x64 Wayland smoke first.
- **Stale VM**: if an old VM stops loading pages, build a fresh one (`ARDIA_LAB_LINUX_VM=<new> ... up && provision`).
- **Data dir & SSH**: use `chmod 700` under guest home (not `/tmp`), seed `session.json`, drive tabs via socket. Lab key is `~/.ssh/vm_ed25519` (`ARDIA_LAB_VM_KEY`, never `id_*`); `up` installs via `tart exec`, pins host key in `~/test-lab/known_hosts/<vm>`, and disables password auth.

## Windows 11 ARM64 (QEMU + HVF)

```sh
scripts/dev/test-lab/lab.sh win11-vm selftest
scripts/dev/test-lab/lab.sh win11-vm create ~/Downloads/Win11_25H2_English_Arm64.iso
scripts/dev/test-lab/lab.sh win11-vm ssh 'Get-ComputerInfo | Select-Object OsName, OsArchitecture'
ARDIA_SETUP=Ardia-<v>-windows-arm64-setup.exe scripts/dev/test-lab/lab.sh win11-vm prepare
```

Uses `virtio-win.iso` (SHA-256) + `scripts/dev/test-lab/win11-firstlogon.ps1` (OpenSSH + `administrators_authorized_keys` -> `C:\ardia-lab-ready` / `C:\ardia-lab-failed`, password in `<vm dir>/password.txt`).

- **ISO & TPM**: download ISO manually (`SentinelReject`). HVF rejects `tpm-tis-device` (Setup skips TPM via `LabConfig`).
- **VNC / SSH**: VNC off by default (`ARDIA_LAB_WIN_VNC=1` -> `<vm dir>/vnc.sock`; `lab.sh win11-vm shot NAME`); SSH on `127.0.0.1:2222`.
- **Key rotation**: shut VM down, `lab.sh win11-vm run`, run `win11-firstlogon.ps1 -KeyOnly` in admin PowerShell on the VM desktop.
- **10-min lockout**: 10 failed sign-ins lock Windows 10 min (reboot doesn't clear; wait 11 min; `net accounts` / event 4740). Reuse multiplexed SSH (`<vm dir>/ssh`).
- **Launching Ardia**: starting over `ssh` loads no pages — put launcher in Startup folder, reboot VM, read output over `ssh`.

## Safety

- Build Macs may gate VMs via `~/.config/ardia/build-gate` (exit 75); use `node scripts/dev/lock.mjs` for locks.
- Never touch `/Applications`, live profiles, or keychain; kill only recorded PIDs (`qemu`/`swtpm`), never by name.
