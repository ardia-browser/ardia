# Dusk for Ardia on Windows

The Windows host enables Dusk before loading settings. A new profile starts with a 356 px right sidebar, the address field in the sidebar and dark browser controls. Adaptive Dark Mode stays off. Websites keep their own colors and can follow the system setting.

Saved settings win. A profile that already has a left sidebar, a toolbar address bar or light appearance keeps it. A custom profile background or theme file takes precedence over the Dusk backdrop. Launch with `ARDIA_DUSK=0` to turn Dusk off. Changing this flag never resets saved settings. macOS and Linux never enable it.

## Where it lives

* Colors, type and spacing are in [dusk.json](../../crates/ardia-theme/src/dusk.json). The [theme module](../../crates/ardia-theme/src/dusk.rs) holds the backdrop, the shared sizes and the activation flag. The Windows host registers Inter and selects grayscale text rendering. The font comes from the Latin variable Inter 5.3.2 package from Fontsource, converted from WOFF2 to TrueType. See [the font license](OFL.txt).
* The menu, minimize, maximize and close controls sit flush in the top right corner in every layout, in Settings and in Little Ardia. The [corner module](../../crates/ardia-ui/src/window/caption_buttons/trailing_corner.rs) owns their position. Tabs, toolbar buttons and the right sidebar's header reserve room for them. A layout without a tab strip, toolbar or right sidebar at the top gets a 40 px title band, so the controls never cover a page.
* Settings, menus, dialogs, the import window and internal pages take their colors from the same roles. Settings draws its navigation on the Dusk gradient with line icons. The accent is violet.
* Settings hides the tab indicator where tab containers aren't available, because it only marks container tabs.
* The sidebar overflow menu uses Ardia's tab search and a single panel for history. Other menus use the existing placement rules.
* The sidebar address field rests on the `urlPill` role and bookmarks with a star. The divider under the pinned apps is solid, pinned favicons draw at 20 px, and dark favicons that would get a contrast plate draw as white marks in the pinned grid, tab rows, tab strip, folders, tab search and command bar.

## Checking a change

Run a hidden instance with a fresh data directory, as in the [verification guide](../../.agents/guides/verification.md). Check the right edge at 160 and 356 px, a left sidebar, tabs on top, a hidden sidebar, Settings, tab search, history and Back. Compare a light webpage with the dark frame and confirm a saved left sidebar stays left.
