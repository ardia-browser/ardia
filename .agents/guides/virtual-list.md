# Virtual lists (GPUI)

Every GPUI list uses `crate::primitives::virtual_list` (`crates/ui/src/primitives/virtual_list.rs`). Never call GPUI's `uniform_list` or `ListState` directly (`list-outside-virtual-list` lint).

## How it works

Mounts inside any `div().overflow_y_scroll().track_scroll(&handle)` (sits beside headers/footers and nests inside open folders/groups). Each frame it stacks estimated point heights, renders only viewport + `overscan` (default 240 pt) + `keep` keys, replaces skipped runs with exact-height spacers, and measures drawn rows by key (redrawing once if height or list top changes). Lists with `<= SMALL_LIST_ROWS` (40) rows that fit viewport + overscan render every row without virtualizing.

## API

```rust
use crate::primitives::virtual_list::{virtual_list, VirtualItem};

let handle = virtual_list::scroll_handle("history:main");
div().id("history").overflow_y_scroll().track_scroll(&handle).child(
    virtual_list("history:main", &handle)
        .items(rows.iter().map(|r| VirtualItem::new(r.id.clone(), ROW_HEIGHT)))
        .gap(2.0).keep(selected.iter().cloned()).render_all(dragging)
        .scope(window_id.as_str()).empty(|| empty_state(c))
        .render(|ix, item| row(c, &rows[ix])),
)
```

Builder (optional except items + `render`):
- `.items(iter)`: `VirtualItem::new(key, h)` / `VirtualItem::header(key, h)`; unique keys, estimated pt heights (diffs O(N) per frame).
- `.items_with(revision, count, Fn(ix) -> VirtualItem)`: fast path for long lists; reuses cached layout when `revision` (e.g. `Arc` pointer) and `count` match — O(visible) per frame. Bump `revision` whenever any key or height changes.
- `.sections(Sections)`: uniform-height row/header lists (e.g. History) computed from `first_rows` (`row:N`/`header:N`). No measurement: draw exact heights, omit `.gap`, pass `.drawn_on(window.scale_factor())`.
- `.gap(pt)`, `.overscan(pt)`, `.small_list_rows(n)` (`0` always virtualizes), `.keep(keys)` (off-screen rows needed for selection/drag/geometry), `.render_all(bool)`, `.scope(str)`, `.empty(FnOnce() -> AnyElement)`, `.render(FnMut(ix, &VirtualItem) -> AnyElement)`.

Free functions (keyed by list key):
- `scroll_handle(key)` — persistent `ScrollHandle` across re-renders / reopen.
- `scroll_to(key, item_key)` — scrolls drawn or undrawn item into view.
- `step(key, from, delta)` — keyboard nav skipping headers, clamped at ends; pair with `scroll_to` + `.keep([selected])`.
- `item_top(key, item_key)` / `moved(key, item_key)` — top offset in pt / frame-to-frame delta for reorder slides.
- `visible_items(key)` / `painted_all(scope)` / `forget(key)`.
- `band(key, item_key)` + `outside_band(band, top, height)` — visible + overscan span in a container item's coordinates (`None` when all rows drew) so nested groups/folders can spacer-skip off-band children.

## Rules & Checks

- Give rows `flex_none` height matching the estimate (animated rows lay out naturally and are measured).
- Always `keep` (or `render_all`) rows whose geometry another element reads (selection pills, drop targets).
- Precompute O(N) work (sorting, grouping, lookups) per state change, never per frame.
- Benchmark: `cargo test -p ui --lib ten_thousand -- --ignored --nocapture`.
- Lint: `scripts/check/check.sh --touched fmt lint clippy` ([GPUI fast checks](desktop-checks.md)).
