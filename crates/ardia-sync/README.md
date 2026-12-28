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

## A pin moved before a computer joins again

A computer that joins applies the shared records before it sends its own. `with_unsent_moves` and `shared_rows` in
`adapters/pinned/claims.rs` keep what a person did there in the meantime (#18457): a move that isn't sent yet wins over every
shared change that is older, also over a removed pin and an ungrouped folder. A newer shared change wins over the move. If the
folder itself was moved elsewhere, the pin goes along.

That also counts for a page that was never synced and was put into a folder there (#18528). A page opened directly in a folder
has no noted time, so it doesn't bring an ungrouped folder back.

What stays: Ardia notes a time only for moving a pin. A removal, a new name, a new address or a moved folder that wasn't sent
before is undone when the computer joins again (#18459).

## A removed pin that comes back

After a pin is removed elsewhere, its tab can stay open as an ordinary tab, and a person may go on in it. If the pin comes back,
it only takes a tab that still shows its page by `same_address` (#18537). Any other tab gets a key of its own, and the pin gets
a new tab.

With "All Open Tabs" synced, all computers share the left-over tab (#18575). So its new key is made of the old key and the
address, the same on each of them (`adapters/pinned/shared_key.rs`). The rule only covers tabs left over from a removed pin, known
by the pin's empty record (`removed_pins.rs`). A sleeping one nobody used is taken by the pin, so the page it showed isn't kept.
Which page the removed pin had is only known until Ardia restarts. After that such a tab stays beside the pin.

What stays:

- A tab at the pin's page after a redirect, with a `#part`, or with `www.` or `http` is there beside the pin.
- If a person goes on in a left-over shared tab and pins it, the old page can stay as an extra tab: if another computer has the
  tab awake, after a restart, or if sync was turned off and on just before.
- If an earlier left-over tab was cleaned up on only one computer, a shared tab can become two (#18731).
