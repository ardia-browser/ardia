# Formal verification

Keep proofs next to the code they cover. Use deterministic `cargo test` loops and `tools/lint-rules/` alongside them.

| Tool | Proves | Lives in | CI |
| --- | --- | --- | --- |
| Kani (`cargo kani`) | Bounded model checking on real Rust (parsers, layouts, crypto, small loops) | `#[cfg(kani)] #[kani::proof]` (`crates/state/README.md`, `spec/engine/kani.md`) | `.github/workflows/verify-formal.yml` |
| Verus (PDD Kit) | Unbounded `requires`/`ensures` on shipping functions (orders, clocks, merges, state machines) | `verus! { … }` in crate source | `.github/workflows/verify-formal.yml` |
| TLA+ (PDD Kit) | Protocol interleavings across devices/processes/tabs | Beside protocol source | Not gated |
| LemmaScript (PDD Kit) | TypeScript `//@` contracts in Lean (`packages/`) | Not set up (`pdd-kit tool lemmascript knowledge`) | Not gated |

## Kani suites

Suites live in `scripts/ci/kani-suites.json`. Install `cargo install --locked --version 0.68.0 kani-verifier && cargo kani setup`, then run `node scripts/ci/kani.mjs check`, `node scripts/ci/kani.mjs list`, or `node scripts/ci/kani.mjs run app --harness placement`.

- `check` fails on unlisted `kani::proof`s; `run` requires the exact proof count declared in source.
- Split slow targets via explicit `proofs` + a catch-all suite without `proofs` (each split recompiles the target).
- Speed up slow proofs using `cargo kani --output-format regular` (`Runtime Symex` vs `Runtime Solver`): replace `iter().flatten()` with plain `for`/`let … else`; cap fixture arrays under `if cfg!(kani)` to max steps + 1; move rather than clone (and `std::mem::forget` duplicate drops); move non-symbolic proofs to `cargo test`; test `--solver cadical` vs `--solver minisat` (`#[kani::solver(minisat)]` where MiniSat wins, including floats).
- **Kani 0.68.0 bug**: `min_by_key` on `(bool, u64)` can pick the wrong element — filter by bool first, then `min_by_key` on the integer. Replay suspicious counterexamples in `cargo test` first.
- Include `app`/`ui` modules via `#[path]` in `crates/app/proofs/lib.rs` or `crates/ui/proofs/lib.rs`.
- CI runs on 16 GB Linux x64: keep proofs under ~10 GB (avoid `HashMap<String, _>`). Update hand-built fixtures when types change.
- Adding `land` or `full-ci` skips a Kani job only when it already passed on the same merge commit in the last day. The proofs check the merged code, not the pull request's head, so every planned proof runs again once GitHub rebuilds that commit on a newer `main`, which can lag a few commits behind (#18505).

## PDD Kit and Verus

```sh
curl -fsSL https://raw.githubusercontent.com/githubnext/pdd-kit/0.0.15/scripts/install.sh | bash -s -- --version 0.0.15 --minimal
pdd-kit tool verus install
pdd-kit tool backend crates/sync-merge/src/hlc.rs
```

Run Verus on a build machine. The trust gate reads stdlib source, so the Verus toolchain requires `rust-src` (`rustup component add rust-src --toolchain 1.100.0-<host triple>`).

From the crate folder:
- Ready: `pdd-kit tool verus ready`
- Verify + SPOTs: `eval "$(pdd-kit tool env)" && "${PATH%%:*}/cargo-verus" verus verify --fwd-verus-args-to roots --tests`
- Report / trust / refresh gate: `pdd-kit tool verus report`, `pdd-kit tool verus trust --crate .`, `pdd-kit tool verus trust-gate --dir .github/pdd-kit`

Passes only on `verification results:: N verified, 0 errors` and `trust account: justified`.

- Scaffold with `pdd-kit tool verus scaffold --crate <dir>` (Verus cfgs belong in root `Cargo.toml` `[workspace.lints.rust]`; add the crate to `.github/workflows/verify-formal.yml` `paths`).
- Prove shipping functions in place inside `verus! { … }`; keep I/O/framework code outside.
- Pair each SPOT (`#[test]` under `/// pdd_spot: <what>`) with a refuted twin (`#[cfg(pdd_refute = "<name>")]`).
- Annotate every unchecked impl (`Clone`, `PartialEq`, `Drop`) with `// TRUSTED: <why>` (only `TRUSTED` and `pdd_spot` comments are exempt from no-comments).
- Never use `assume`, `admit`, `assume_termination`, or `--cfg` in workspace `.cargo/config.toml` rustflags.
- On PDD Kit bumps, update `PDD_KIT_VERSION`, `VERUS_RUST_TOOLCHAIN`, `vstd`, and regenerate `.github/pdd-kit/trust-gate.mjs`.
