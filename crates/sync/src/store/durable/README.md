# Flushing to the drive

On a Mac, this crate's own unit tests use a plain `fsync` (`full_fsync` in `macos.rs`), because they flush hundreds of
thousands of times and every full flush waits for the one drive (#20986). Every other build, including the tests in
`crates/sync/tests/`, asks for `F_FULLFSYNC`, and one unit test still calls that flush.
`tools/checks/invariants/sync-mac-full-flush-outside-unit-tests.mjs` keeps it that way.
