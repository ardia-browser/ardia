# ardia-sync

Syncs a profile's pins, open tabs, settings and more through a folder that every computer of a person can see. The records and
the merge rules are in [`ardia-sync-merge`](../ardia-sync-merge/README.md).

## A pin that arrives under an old key

A pin's record is named by its key. A tab whose pin has no key of its own uses its tab id. When a computer joins, its pins take
the keys of the matching pins and keep their tab ids. A computer that joins later can still know such a pin by its old key, and
that is now the id of a tab with another key.

`adapters/pinned/ids.rs` decides whether the record means the pin or folder in that tab (#17529). It does if

- that pin or folder was removed in sync, or
- it has the same address, or for a folder the same name or a page in common.

Otherwise both are kept. `old_key_tests.rs` has the cases with three computers.

What stays:

- If the later computer gave a pin another address before it joined, both pins are kept. Nothing tells whether it still means the
  same page.
- A computer with 0.2.53 doesn't have this rule. If the old key reaches it, it can still replace the other pin and sync that.
