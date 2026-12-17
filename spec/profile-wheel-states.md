# Profile wheel states

Every state the sidebar profile switcher and its wheel can be in, so a change is checked against all of them. Code lives in `crates/ardia-ui/src/sidebar/footer/dots.rs` (dots row) and `crates/ardia-ui/src/sidebar/profile_wheel.rs` with `profile_wheel/` (wheel). Browser-level tests live in `crates/ardia-ui/src/tests/profile_wheel_states.rs`, and the design-system gallery's Profile Switcher page draws the held states. Status says how each row is held today.

Status key: **Test** means a unit test pins it. **Code** means the code handles it but no test pins it. **Gap** means it is wrong or missing today. **Manual** means only a look in Ardia Dev proves it.

## 1. When the switcher shows at all

| State | Expected | Status |
| --- | --- | --- |
| One profile | No dots, no wheel | Test (`a_single_profile_draws_no_switcher_and_no_wheel`) |
| Profiles fit the slots (three per side, two at 190pt or narrower) | Arc is centered, no scrolling | Test (`scroll_bounds(4, 3.0)`) |
| More profiles than slots (eight at three per side, six at two) | Wheel scrolls, opens on the active profile | Test |
| Incognito window | No dots, no wheel | Test (`an_incognito_window_draws_no_switcher`) |
| "Show profile dots" off | No dots, no wheel | Test (`turning_profile_dots_off_hides_the_switcher`) |
| Minimalism hides sidebar parts | No dots, no wheel | Code |
| Theme hides `profile` | No dots, no wheel | Code |
| Too many profiles to fit the row | A compact trigger still opens the wheel | Gap: the row and the wheel are both hidden, so those profiles can't be reached (#10692) |
| Sidebar collapsed or hidden | Nothing; the wheel closes | Manual |
| Horizontal tabs | No footer; the tab strip's profile pill fans a corner wheel | Test (`the_tab_strip_pill_fans_a_corner_wheel_below_and_left_of_it`) |

## 2. Footer layout around the dots

| State | Expected | Status |
| --- | --- | --- |
| Dots only | Row centered | Manual |
| Downloads button in the footer | Row shifts right of it; wheel keeps left of it (`keep_left`) | Manual |
| Update button in the footer | Same as downloads | Manual |
| Address field at the bottom | Wheel and blur center stay on the dots row | Code (`veil_center` reads the measured dots row) |
| Plugin footer band | Same as above | Code, same cause |
| Narrow sidebar (160 to 190pt) | Fewer slots per side, tiles never squeeze | Test |
| Wide sidebar (400pt) | Three slots per side | Test |
| Sidebar on the right | Arc mirrors correctly, labels stay inside the window | Manual |
| Floating or peek sidebar | Wheel stays inside the sidebar, peek does not hide while the wheel is open | Manual |

## 3. Dots: icons and faces

| State | Expected | Status |
| --- | --- | --- |
| Emoji icon | 17pt glyph | Code |
| No icon | Tile in the profile's color with its letter; two letters only when first letters clash | Test (`clashing_first_letters_get_two_letter_initials`) |
| Mix of emoji and letters | Same tile size, glyphs centered | Manual |
| Active profile | Small dot under its tile | Code |
| Profile color | Tile tinted toward the profile swatch | Code |
| Long profile name | Label stays inside the sidebar, or inside its 200pt tag in the tab strip, and ends in an ellipsis | Test (`a_long_name_label_stays_inside_the_sidebar`) |

## 4. Opening and closing

| State | Expected | Status |
| --- | --- | --- |
| Pointer rests on the dots | Opens after 90ms | Test (`resting_on_the_dots_opens_the_wheel_but_passing_over_them_does_not`) |
| Pointer crosses the dots on the way somewhere | Does not open | Test (same) |
| Click a dot, pointer stays on the dots | Switches profile, wheel stays shut until the pointer leaves | Test (`clicking_a_dot_keeps_the_wheel_shut_until_the_pointer_leaves`) |
| Pointer leaves the wheel | Closes after 160ms | Test (`leaving_the_wheel_closes_it_after_a_beat`) |
| Pointer leaves the window | Closes (GPUI sends hover-out on mouse exit) | Code |
| Click a tile | Switches profile, wheel closes | Test (`clicking_a_tile_switches_profile_and_closes_the_wheel`) |
| Click the active tile | Closes, no switch | Test (`clicking_the_active_tile_closes_the_wheel_without_switching`) |
| Right-click a tile | Profile context menu; wheel closes once the pointer moves to the menu | Manual |
| Reorder drag on the dots | Wheel closes and stays closed during the drag | Code (`allowed`) |
| Tab dragged over the footer | Wheel closes and stays closed | Code (`allowed`) |
| Profile switched by shortcut while the wheel is open | Active dot moves, wheel stays put | Manual |
| Profile added or deleted while open | Wheel rebuilds with no stale tile lit, and the scroll moves back inside the new bounds | Code (`settle` resets and refits, `follow_pointer` bounds the index) |
| Deleting down to one profile while open | Wheel and page blur go away | Code (`close`) |

## 5. Hover, scroll, label

| State | Expected | Status |
| --- | --- | --- |
| Hover a tile | Tile swells about a fixed pivot, label above it | Test (`hovering_a_tile_lights_it_and_labels_it_alone`) |
| Move between tiles | Only the tile under the pointer is lit | Code |
| Scroll with the pointer still | Label hides while spinning; if the wheel snaps back to the same tile its label returns, otherwise the tile under the pointer lights up after the next pointer move | Code |
| Hovered tile scrolls into the faded end | It lets go of the label | Test (`a_tile_scrolled_into_the_faded_end_lets_go_of_its_label`) |
| Faded end tiles | Blurred, not clickable, not in the accessibility tree | Test (`faded_end_tiles_cannot_be_clicked`) |
| Mouse wheel (line deltas) | One notch turns one profile | Test |
| Trackpad (pixel deltas) | Follows the fingers, snaps 120ms after release | Code |
| Scroll past either end | Rubber-bands at most 0.45 slot, snaps back | Code |
| Tab indicator pill under the wheel | Blurred and faded out fully | Manual |

## 6. Look

| State | Expected | Status |
| --- | --- | --- |
| Glass on, dark | Painted glass tiles, page blur radiates from the dots | Manual |
| Glass on, light | Same, light glass | Manual |
| Glass off | Solid tile wash with hairline | Manual |
| Increase Contrast | Hairline visible, text 4.5:1 | Manual |
| Reduce Transparency | Solid tiles, no blur | Manual |
| Saturated custom theme | Tiles and label readable | Manual |
| Linux and Windows | Wheel works; the radial blur is skipped (renderer ignores `focus`) | Manual |

## 7. Motion and access

| State | Expected | Status |
| --- | --- | --- |
| Reduce Motion | Wheel appears and leaves without the fan-out or springs | Test (`with_reduce_motion_the_wheel_appears_in_place_at_once`) |
| Keyboard | Tiles reachable by keyboard, arrows move, Return switches | Gap: tiles are a11y buttons but take no focus |
| VoiceOver | Each reachable tile reads its profile name | Code (`a11y_button`) |
| Two windows | Each window has its own wheel state | Code (keyed by window id) |
