---
name: design-system
description: Design system, component discipline, token usage, and Liquid Glass on/off architecture for Ardia's GPUI desktop app (`crates/ui`, `crates/theme`). Use whenever building, reviewing, or refactoring desktop UI views, controls, popovers, sheets, toolbars, sidebar elements, or glass surfaces.
---

# Ardia Design System

Desktop UI is built in Rust/GPUI (`crates/ui`, `crates/theme`). Read the actual primitives in `crates/ui/src/primitives/` and tokens in `crates/theme/src/tokens/` directly — do not duplicate or hand-roll them.

## Core Rules

1. **One primitive per role:** never hand-roll buttons, popovers, dialogs, menu rows, list rows, tooltips, or inputs with raw `div().on_click(...)`. Use `IconButton`, `PushButton`, `CloseButton`, `MenuRow`, `ListRow`, `virtual_list`, `Dialog` / `panel_surface`, `popover` / `glass_panel`, `tooltip`, `Toggle`, `Checkbox`, `radio`, `Slider`, `Segmented`, `Select`, `PopUp`, `field_box` / `search_field_box`, `separator`, `section_label`, `edge_fade`. If a shared variant is missing, extend the primitive once and show it in the Design System gallery.
2. **Pick a variant, never restyle:** call sites may only add layout (size, flex, margin, position — wrap in a parent `div()`). Colors, padding, radii, borders, shadows, and hover/press states belong to the primitive's variant/size (`no-restyle-primitive` lint enforces this).
3. **Tokens only:** never write raw `rgb()`, `rgba()`, `hsla()`, `black()/white().opacity()`, raw `BoxShadow`, raw `.rounded(px(>=4))`, or raw `.text_size(px(...))` in feature views. Use `Palette` / `ColorRoles`, `theme::tokens` (`space::*`, `radius::*()`, `concentric()`, `icon_button::nested_radius()`, `type_size::*()`, `line_height::*()`, `shadow::*`), and `theme::layout`. Never add a single-feature field to `ColorRoles` or `Palette` — reuse semantic roles (`control*`, `panel*`, `row_*`, `text_*`, `accent`).
4. **Motion follows frequency:** frequent interactions (tab hover/close/switch, pinned tiles, toolbar buttons, menus, command bar) are instant with zero bounce, squish, or overshoot. Reserve soft curves and glass for rare large transitions (floating sidebar, sheets, profile switcher, onboarding). Never use `Instant::now()` in sidebar/UI motion — use `sidebar::motion_clock::now()`.
5. **Delete old styling on migration:** when refactoring a view onto shared primitives, remove its bespoke styles and dead exceptions.
6. **Zero comments in code** (`node tools/checks/conventions/conventions.test.mjs`) and US English copy (`"color"`, `"behavior"`, `"center"`).

## 4 Elevation Layers & Liquid Glass On/Off

Ardia has 4 layers back to front:
- **0. Window Frame:** sidebar/window backdrop (`BackdropDriver`); no glass in native fullscreen.
- **1. Content & Page:** web page card (`PageFrame`) and internal pages (Settings, History, Downloads, Bookmarks, Reader) — **always solid** (`p.card` / `p.panel` / `p.group_fill`). One exception: the Settings nav-sidebar search field uses `GlassRole::Command` when glass is on. Don't leave square `.bg(...)` roots over rounded `PageFrame` corners (GPUI `overflow_hidden()` is rectangular).
- **2. Chrome & Resting Controls:** sidebar tab rows, toolbar buttons, URL pill, form controls — solid/wash states (`tab_hover`, `tab_selected`, `toolbar_hover`, `control`, `row_hover`). Discrete coarse Layer 0 chrome (e.g. pinned tiles in `PINNED_GRID_GLASS_GROUP`) may use grouped `Clear` glass.
- **3. Floating Overlays:** popovers, menus, command bar, find bar, dialogs/sheets, toasts — single `LiquidGlassStyle::Regular` shell (`glass_panel`, `popover`, `panel_surface`, `Palette::toast_panel`, `Palette::hover_panel`) when glass is on; `popover_material` / solid `p.panel` / `HudWindow` when glass is off, Reduce Transparency is on, or on non-macOS. Floating/peek sidebar over a webpage uses frosted vibrancy + strong tint cover, never clear refractive glass behind tab titles.

### Hard Glass Traps (Fail Review Immediately)

- **Never stack glass on glass:** zero `liquid_glass()`, `control_glass()`, `stateful_glass()`, or faux `surface_glass()` inside a `glass_panel` / `popover` / `panel_surface`. Use plain neutral washes (`p.menu_hover`, `p.row_hover`, `p.row_selected`, `p.control`). The single sanctioned exception is the sidebar tab hover card's coarse `ActionTile::glass` buttons.
- **Never glass on dense lists or tiny controls (`<= 24px`):** no glass on vertical tab rows, list rows, `TooltipView`, `CloseButton`, badges, keycaps, checkboxes, or toggles.
- **Never hardcode `glass = true`** or call raw `gpui::liquid_glass()` / `gpui::visual_effect()` in feature views — always pass `p.glass` / `look.glass` through shared surface helpers (respecting Reduce Transparency, Increase Contrast, and `liquid_glass_available()`).
- **Never mount 3 stacked `liquid_glass()` views** per control for rest/hover/press states; use at most one backing and paint a wash child on top.
- **Always punch `page_hole(radius)`** on floating GPUI surfaces over web content (native AppKit `NSPopover` owns its own window and doesn't need one).
- **Always pair translucent glass with `.shadow_outside_only()`** (unmasked `BoxShadow` darkens/inverts translucent glass; `BoxShadow.blur_radius` is 1:1 with `CALayer.shadowRadius`).
- **Native popovers (`Site Controls` / `Downloads`):** check both AppKit (`crates/app/swift/popovers/Popovers.swift`) and GPUI fallbacks (`crates/ui/src/site/parts.rs`, `popovers/downloads.rs`). Background mode disables the native route.

## Verification

- Run `tools/checks/lint-patterns.sh`, `node tools/checks/invariants.test.mjs`, and `visual_invariants.rs` / `a11y_labels.rs` (4.5:1 text, 3.0:1 controls across all 10 saturated themes + Increase Contrast + Reduce Transparency; every interactive control needs an ID + `Role`, plus `.aria_pressable()` for `on_mouse_down`).
- Verify relevant combinations: Glass ON vs OFF, Light vs Dark vs saturated theme, vertical (docked/floating) vs horizontal (`simple`/`genius`) vs minimalism, split view. Name which renderer (native AppKit vs GPUI fallback) was actually verified, and attach real before/after video for visible changes (`.agents/guides/verification.md`).
