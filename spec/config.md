# Config files

Ardia can be set up from plain files, dotfiles style, and from the `ardia` command (`spec/cli.md`). Closes #716.

## Where

The config folder is `~/.config/ardia/`. An instance started with `ARDIA_DATA_DIR` uses `<data dir>/config` instead,
so test instances never read the owner's files. On macOS no other environment variable picks it (a Finder-launched app
never sees the shell's `XDG_CONFIG_HOME`, so honouring it would make the app and the CLI disagree). The app resolves it
in `ArdiaLaunchConfig`; the CLI resolves it the same way from `--data-dir` / `$ARDIA_DATA_DIR`.

On Linux, GPUI reads `${XDG_CONFIG_HOME:-~/.config}/ardia/` (an absolute `XDG_CONFIG_HOME` only).
The WebUI and CLI 0.11.0 use the nested `config/` folder under that root, or `$ARDIA_CONFIG_HOME/ardia/config/`
when an absolute override is set. If the GPUI config omits `theme`, an installed Linux app also reads and watches
the CLI theme choice and its sibling `themes/` folder. An explicit GPUI choice, including `null`, takes precedence.
This fallback applies only to themes. An explicit data directory keeps its own `config/` folder.

```
~/.config/ardia/
  config.json          settings and the theme choice
  hooks.json           automation hooks (spec/automation.md)
  themes/<name>.json   colour overrides
  plugins/<name>/      plugins (spec/plugins-v3.md)
  config.schema.json   written by the app
  theme.schema.json    written by the app
  plugin.schema.json   written by the app
```

Ardia never creates the folder. `ardia config init` does, or the user does.

## config.json

```json
{
  "$schema": "./config.schema.json",
  "theme": "nord",
  "settings": {
    "tabLayout": "top",
    "selectedTabGlow": "soft",
    "shortcuts": { "newTab": "cmd+shift+n", "reopenClosedTab": "" }
  }
}
```

- `settings` takes the keys on the config allowlist, `CONFIG_SETTING_KEYS` in
  `crates/ardia-app/src/plugins/defaults.rs`. A test makes every setting either allowlisted or deliberately
  left out, so a new setting never becomes file-writable by accident. Left out, because they grant control, send
  data somewhere or change which engine handles a site: `cliControl`, `showCliPill`, `allowJavaScriptFromAppleEvents`,
  `extensionSearchEngines`, `defaultProfileId`, `customSearchUrl`, `newTabUrl`, `customSearchEngines`, `engineMode`, `pageEngine`,
  `websiteEngines`, `protectedVideoInWebKit`, `offerWebKitForProtectedVideo`, `engineSwitchKeepsPage`,
  `engineSwitchAsksAboutUnsavedWork`, `engineSwitchCarriesSiteData`, `webKitFraudWarnings`. `searchEngine` must name an engine that already exists (built in, or
  one the user added in Settings).
- `interfaceScale` (0.8 to 1.5 in steps of 0.05, default 1; this Mac only, not synced) is Settings › Appearance ›
  Interface size: it scales the whole app's UI, not web pages, and applies live.
- `sidebarTextSize` (`default`, `large`, `larger`, or a whole number of points from 11 to 20; this Mac only, not
  synced) and `sidebarTextContrast` (`auto` follows macOS Increase Contrast, `standard`, `high`) are Settings ›
  Appearance › Size and text. Default is 13 pt titles, Large 15 and Larger 17; any other size from 11 to 20 pt is a
  custom size. A size that matches a preset is saved by its name (`17` saves as `larger`), so older builds and configs
  keep reading it; anything else (`10`, `21`, `14.5`, `"huge"`, `null`) is refused and leaves the size as it was. The
  size scales the sidebar's text, favicons and row metrics, a theme's `metrics` included; the rest of the app keeps
  its sizes. Settings has a slider (Left, Right, Up, Down, Home and End step it once it has keyboard focus), a menu
  of every size, and a reset button.
- `shortcuts` maps a command id from the command catalog to one shortcut, written `cmd+shift+t` (modifiers
  `cmd`/`command`, `opt`/`option`/`alt`, `ctrl`/`control`, `shift`, `fn`, then one key: a character, `f1`–`f20`,
  `space`, `tab`, `return`, `escape`, `delete`, `up`, `down`, `left`, `right`, `home`, `end`, `pageup`,
  `pagedown`) or in glyphs (`⌘⇧T`, what `formatShortcut` prints). `""` unbinds the command. A command left out keeps
  whatever it has. Fixed commands can't be rebound. The app translates to its stored form (`[key, ...modifiers]`); a
  command's own default shortcut drops its override. Each profile also has `switchProfile:<profile id>` and
  `newLittleArdia:<profile id>` (ids from `ardia call profiles.list`); the file takes them for any id, so a profile
  made later picks its key up, while `settings.set` refuses an id no profile has. Each entry stands alone: a bad one
  is reported and skipped, the others apply.
- `mouseShortcuts` maps a command id to a mouse button in its stored form: `["mouse:middle"]`, `["mouse:4"]` or
  `["mouse:5"]`, optionally followed by `"control"`, `"option"`, `"shift"`, `"command"`. It sits beside the command's
  key shortcut (setting one never takes the other), runs only on the Mac for now, and is what Settings › Shortcuts
  records when you press the middle or a side button over a shortcut field.
- `dragWindowFromAnySite` (`false`) lets a drag on a blank part of the top 54 pt of any http or https page move the
  window on the Mac, whatever the page frame is. Off, that works only on borderless pages and plain layout elements.
  Links, buttons, text, images and anything the page drags or listens to for the mouse keep the press.
- `appIconTintWithTheme` (`true`; this Mac only, not synced) is Settings › Appearance › Look › Tint the Default icon
  with the profile color, shown on the Mac under App Icon. On, the Winter (default) Dock icon takes the active
  profile's theme color and follows profile switches. Off, it stays the neutral icon that ships with Ardia across
  every profile, and turning it back on re-tints it at once. Other icons, Tinted and Clear icon styles, and dev
  builds never tint.
- `slidingTabHighlight` (`true`) slides the selected tab's highlight to the tab you switch to, in the sidebar and in
  tabs across the top. Off, it appears there at once. Reduce Motion always turns it off.
- `mouseGestures` (`false`) turns on Edge-style mouse gestures on the Mac: hold the right button over a page and draw
  (← Back, → Forward, ↑↓ Reload, ↓→ Close Tab, ←↑ Reopen Closed Tab, →↑ New Tab, ↑← Previous Tab, ↑→ Next Tab). A
  right-click that doesn't draw still opens the page's menu, on release.
- `middleClickAutoscroll` (`false`) turns on Chromium's middle-click autoscroll on the Mac, as Chrome has on Windows
  and Linux: press the middle button on a page, then move the pointer to scroll. The engine reads it only at launch,
  so a change takes effect after Ardia quits and reopens.
- On macOS, `openLinksInApps` (`true`, synced) is Settings › Tabs › Links › Open links in installed apps.
  Ardia opens links in an installed app when the origin and profile match, just like Open in App. This applies
  to links from other apps when Ardia is the default browser and plain mouse clicks on `_blank` links that
  open a foreground tab or a new window. An Air Traffic rule or hook that opens a link as a new window
  takes precedence, and Shift-clicks keep opening a window or Peek.
  Typed or pasted addresses, keyboard and scripted opens, named targets, ⌘-clicks, middle clicks, private
  windows, WebKit tabs and links inside the app's own window keep opening as before. Set it to `false` to turn it off.
- `launchActions` is a list of up to 20 Ardia command ids (`"newTab"`, or `"selectTab:2"` for a variant) that the app
  runs itself, once per launch, after the session is restored and the first window is up, in the focused window: no
  CLI control and no LaunchAgent needed. `"launchActions": ["newTab"]` keeps your tabs and lands on a new tab.
  Only commands the ardia command may run (`spec/automation.md`) are accepted; an unknown id or variant makes the
  whole setting invalid, with a message naming it (`config.json: launchActions: fooBar isn't a command`). Actions
  from the safe list (`newTab`, `newWindow`, `newLittleArdia`, `focusCommandBar`, `toggleSidebar`, `nextTab`,
  `previousTab`, `selectTab`, `selectLastTab`) run at once; any other waits for approval in Settings › Advanced ›
  Automation. Re-reading config.json never runs them again. The setting isn't synced: it belongs to this Mac.
- `theme` is a theme name (`^[a-z0-9][a-z0-9_-]*$`, the file `themes/<name>.json`) or `null`. A bad value, or a
  `config.json` that doesn't parse, keeps the theme that is showing. With no `theme` key (or no `config.json`), a
  plugin that is on and marks one of its themes `default` shows that theme while it stays on; when several do, the
  one turned on most recently wins. `"theme": null` always means Ardia's own colours, and a named theme always wins.
- `sidebarMediaControls` (the sidebar's media card and a pinned tab's media controls) and `adaptTextToColor`
  (an edited theme colour's text follows its colours), both `true` by default, `pageScrollBars` (`"system"`
  by default, following the OS, or `"thin"` for slim overlay scroll bars even with a mouse plugged in, except
  when macOS is set to show scroll bars Always)
  and `bookmarksImportDismissed` have no row in Settings. They keep a choice made in 0.2.46, whose Settings had
  them (the last as `hideBookmarksBarImport`); this file is the way to change them now.
- `addressBarAction` (`"copyLink"` by default, or `"bookmark"`, `"share"`, `"findOnPage"`) is Settings ›
  Appearance › Toolbar › Address bar quick action. It sets what the button at the end of the address bar does.
  In Site Controls, Customize address bar shows the current choice and opens this setting.
  `bookmark` falls back to Copy Link when `showBookmarks` is false; `share` and `findOnPage` fall back
  to Copy Link on pages with no site origin, and `share` also off the Mac, which has the only share sheet.
  Copy Link, Share and Find on Page act on an open Peek, as their commands do. Both layouts (toolbar and
  sidebar address bar) follow it.
- `copyUrlHintsShown` counts how many times the Copy URL shortcut hint has shown after copying the address from the bar. The
  hint shows 3 times, then copying only says "Copied URL". This Mac only, not synced; set it to 3 or more to turn the hint
  off, or 0 to see it again.
- Unknown keys inside `settings` are reported and ignored. Other top-level keys are ignored.

### Address bar providers

`settings.omniboxProviders` adds your own rows to the address bar. Each entry is one provider; a bad entry (or a bad
row in it) is reported and skipped, the others apply.

```json
"omniboxProviders": [
  { "keyword": "go", "title": "Linear", "url": "https://linear.app/team/issue/{query}" },
  { "keyword": "t", "title": "Team", "rows": [{ "title": "Wiki", "url": "https://wiki.example.com" }] },
  { "keyword": "pkg", "title": "npm", "suggest": "https://example.com/suggest?q={query}", "url": "https://www.npmjs.com/search?q={query}" },
  { "title": "Docs", "suggest": "https://docs.example.com/suggest?q={query}", "global": true }
]
```

- `keyword` (1–32 characters, no spaces or `/ ? # : @ . !`): typing it, then Space or Tab, enters the provider, shown
  as a chip like a site search. Only its rows show and Enter takes the first one (if none has arrived yet, Enter
  waits for the first). Backspace or Escape leaves it, as in a site search. A provider's keyword wins over a search
  engine's and a site's.
- Without a keyword a provider is **global**: its rows join the normal list in their own section, at most 3 per
  provider and 6 in all, below the first three history, bookmark and tab rows. They are never the inline completion
  or what Enter opens by default, and never push a built-in row out.
- `rows`: a static list of `{ title, url, subtitle?, icon? }` (up to 200), matched against every word you type.
- `url`: a link template; `{query}` is what you typed after the keyword, URL-encoded. Needs a keyword.
- `suggest`: a suggestion endpoint, `https` with `{query}`. It may answer OpenSearch suggestions (`["q", [texts],
  [descriptions], [urls]]`; a text without a URL goes through `url`, else it's dropped) or `[{ "title", "url" }]`.
  Without a keyword it needs `"global": true`, since it then receives everything you type that doesn't look like an
  address.
- `title` names the provider on its chip and on each of its rows (default: the template's host).

**Approval.** A `suggest` endpoint and every global provider stay off until approved in Ardia. The approval is for
the exact definition: editing the entry needs a new one. Static keyword lists and URL templates send nothing and
need none. Pending ones appear in Settings › Advanced › Automation; in code they're `pendingOmniboxProviders()` and
`approveOmniboxProvider(key)` (`apps/browser/src/state/omnibox/`); approvals are kept in the app's data dir with
the other automation approvals and listed in Settings › Advanced › Automation (`spec/automation.md` › Approvals).

**Safety.** Rows only open `http` and `https` URLs (never `javascript:`, `data:`, `file:`, `chrome:` or Ardia's own
pages). Titles are capped at 120 characters and subtitles at 160, with control and bidi characters removed, and each
row shows the destination's host and the provider's title, which Ardia sets. Icons are `https` URLs or
`data:image` (png, jpeg, gif, webp, ico) up to 16 KB. Suggestion requests carry only what you typed: no cookies,
referrer, page, history or profile. They go only to `https` URLs on a plain DNS hostname: no IP
literal of any form (dotted, short, octal, hex or decimal IPv4, IPv6), no percent-encoding, user info or backslash,
a canonical port, and not `localhost` or a private suffix (`.local`, `.internal`, `.lan`, `.home.arpa`, `.test`,
`.onion`…). A DNS name that resolves to a private or loopback address is not blocked: Ardia checks the URL, not
what the name resolves to. They wait 120 ms after the last key, are cancelled by the next key, give up after 1.5 s, keep at most 4
requests in flight, and are cached for 5 minutes per profile. A reply over 128 KB (by its Content-Length, or as soon
as JS sees more than that arrive) is aborted and dropped. That's early cancellation, not a hard memory bound:
React Native's network task appends the bytes it receives before JS hears about them, so a fast endpoint can
deliver more before the abort lands. Only endpoints the user approved are ever fetched. A reply whose final URL
isn't allowed is dropped. Remote, program and extension providers never run in a private window; static lists and
templates do. A test instance (`.agents/guides/architecture.md` › Launch variables) may also use `http://127.0.0.1` (written
exactly so) endpoints, for fixtures; other builds refuse them.

**Extensions' `chrome.omnibox` keywords** don't reach Ardia's bar yet. The engine lists them (`ac_search_engines.cc`,
`isOmniboxExtension`), but Ardia's location bar has no `OmniboxController`, so nothing calls
`ExtensionOmniboxEventRouter::OnInputStarted/OnInputChanged/OnInputCancelled/OnInputEntered` or listens to
`OmniboxSuggestionsWatcher`. Wiring them needs engine calls (`ac_omnibox_input_*` wrapping those statics, plus an
`extensions.omniboxSuggestions` event from the watcher and the stored default suggestion). Accepting a row would also
hand the input to the extension (`OnInputEntered`) instead of opening a checked URL, which this design avoids, so it
stays off until that's decided.

### The command bar's start

`settings.commandBarStart` sets what a new tab's command bar (⌘T, with New Tab opening the command bar) lists before
you type. It has no Settings row: plugins (github.com/ardia-browser/plugins) and people write it here.

```json
"commandBarStart": { "openTabs": { "hidePinned": true, "hideTopApps": true, "limit": 5 } }
```

- `openTabs.hidePinned` leaves out pinned tabs (the sidebar's pinned rows), `openTabs.hideTopApps` leaves out Top Apps
  (the tiles). Typing still finds every open tab.
- `openTabs.limit` (0–20, default 8) is how many open tabs it lists; 0 lists none.
- Any other key, or a value of the wrong type, makes the whole setting invalid. `{}` is Ardia's default.
- Code: `state/omnibox/commandBarStart.ts`, used by `useOpenTabsStart` (`components/omnibox/dropdownStart.ts`).
  Telemetry: `settings_snapshot` carries `setting_commandBarStart_hidePinned`, `_hideTopApps` and `_limit` with their
  defaults.

### Press motion and folder style

`settings.pressMotion`, `settings.folderStyle` and `settings.liveFolderIcon` bring back how 0.2.47-nightly.6 felt and looked. They have no
Settings row: plugins (github.com/ardia-browser/plugins, `nightly6-feel`) and people write them here.

```json
"pressMotion": "bounce", "folderStyle": "neutral", "liveFolderIcon": "service"
```

- `pressMotion`: `"still"` (the default) or `"bounce"`. Bounce squishes what you press and springs it back about 13 %
  past rest, as in 0.2.47-nightly.6 (#2469): sidebar tab rows, group and live folder headers, live items, the New
  Tab row and folder panel rows to 0.975, pinned tiles, tile folders and top-strip pins to 0.94, an icon button's
  whole plate to 0.9 and other pressable controls to 0.97, holding the dip at least 90 ms. A New Tab card's lift and
  a finished live item's check mark settle on `springs.bouncy`. macOS Reduce Motion still turns it off.
- `folderStyle`: `"profile"` (the default: a folder with no colour of its own takes the profile's colour) or
  `"neutral"`, which draws it white in dark mode and #6E6E73 in light mode, as in 0.2.47-nightly.6 (#2250). A
  coloured group keeps its colour either way.
- `liveFolderIcon`: `"folder"` (the default) or `"service"`. Service shows a live folder's service icon (GitHub,
  Notion, …) instead of the folder, as in 0.2.47-nightly.6 (#2250). An icon you picked for the folder wins either way.
- None of them is synced: they belong to this Mac. A change applies at once.
- Code: `lib/pressMotion.ts` (the value `components/ui` reads), `useSquish` and `Squish` (`components/ui/Squish.tsx`),
  `usePressScaleMotion` and `liftSpring` (`components/ui/motion.ts`), `folderPalette` (`components/sidebar/tokens.ts`)
  and `LiveFolderIcon`. Telemetry: `settings_snapshot` carries `setting_pressMotion`, `setting_folderStyle` and
  `setting_liveFolderIcon` with their defaults; watch how many installs pick `bounce`, `neutral` and `service`.

### Chrome motion and the sidebar Library

`settings.chromeMotion` tunes how the sidebar and the space pager move, and `settings.sidebarLibrary` turns on the
Library page before the first space. Neither has a Settings row of its own yet: plugins and people write them here,
along with the other keys in this section.

```json
"chromeMotion": { "pageSettle": 0.4, "sidebarShow": { "response": 0.3, "damping": 1 }, "peekEdge": { "openDelay": 150 } },
"sidebarLibrary": true,
"sidebarLibraryViews": { "media": "list" },
"dragEdgeSwitch": { "hold": 500 },
"sidebarSnap": { "width": 240, "zone": 8 },
"swipePastLastCreates": true
```

- `chromeMotion`: an object, `{}` by default, which keeps Ardia's own motion. `pageSettle` (0.15–0.6 s) is how long
  the space pager takes to settle after a swipe (0.25 s when unset). `sidebarShow`, `sidebarHide`, `peekIn` and
  `peekOut` each take a spring `{ "response": 0.08–0.6 s, "damping": 0.8–1 }` for showing and hiding the sidebar and
  for the hidden sidebar peeking in and out; unset keeps today's tween. A damping of 1 settles without overshoot;
  down to 0.8 allows a small one. `peekEdge` tunes the hidden sidebar's edge peek: `zone` (2–12 points from the
  window edge), `openDelay` (0–400 ms resting at the edge before it peeks in) and `closeDelay` (0–600 ms after the
  pointer leaves before it slides away); each key unset keeps today's. Unknown keys, a missing `response` or
  `damping`, and values out of range refuse the whole value with `chromeMotion must be an object of springs: response
  0.08 to 0.6 s, damping 0.8 to 1; pageSettle 0.15 to 0.6 s; peekEdge zone 2 to 12, openDelay 0 to 400 ms,
  closeDelay 0 to 600 ms`. macOS Reduce Motion still jumps. Not synced: it belongs to this Mac.
- `sidebarLibrary`: `true` or `false` (the default). On, swiping past the first space, or the Library button in the
  sidebar footer, opens the Library. Synced.
- `sidebarLibraryViews`: how each Library section lays out, `"list"` or `"cards"` for `media` (default `"cards"`),
  `downloads` and `history` (default `"list"`). A missing section keeps its default; any other key or word refuses the
  whole value. Synced.
- `sidebarLibraryAllProfiles`: `true` (the default) or `false`. On, the Library shows items from every profile; off,
  only the current profile's. Synced.
- `dragEdgeSwitch`: how dragging a tab to the sidebar's edge switches spaces. `band` (12–40 points from the edge),
  `hold` (150–1000 ms resting in the band before the space switches) and `restartAfter` (0–8 points the pointer must
  move before the hold starts again); `{}` (the default) and each unset key keep today's. Not synced.
- `sidebarSnap`: a sidebar width that resizing snaps to. `{}` (the default) is off; otherwise give both `width`
  (160–400 points) and `zone` (0–16 points either side that snap). Not synced.
- `swipePastLastCreates`: `true` or `false` (the default). On, swiping past the last space starts a new one. Synced.
- `swipeBetweenTabs`: `true` or `false` (the default). Off, a sideways two-finger swipe anywhere on the sidebar,
  the address field and the toolbar included, pages between spaces. On, a swipe on the address field or the toolbar
  changes tabs instead, and the rest of the sidebar still pages spaces. Swipes over the page stay its own back and
  forward. A saved `true` that was never chosen is dropped once, so only people who turned it on keep it. Synced.
- Telemetry: `usage_counts.chrome_motion_custom` counts each time a non-empty `chromeMotion` is applied, from this
  file or a plugin's defaults. Never the values.

### The file wins

`config.json` is read-only to the app. Ardia never writes it, so there is nothing to race with.

- At launch, and every time `config.json` or the active theme changes on disk, Ardia applies every file setting
  whose value is valid and differs from the current one, through `updateSettings` (so it syncs like a change made in
  Settings).
- A change made in the app, or one that arrives from device sync, stands until the next launch or the next change to
  the file, which puts the file's value back. Sync arrivals don't trigger a re-apply, so two Macs with different
  files can't ping-pong.
- Taking a key out of the file stops the file from setting it; Ardia keeps the current value. To go back to the
  default, set the default value.
- Applying is idempotent: a change event means "read the file again and reconcile", never "something changed once".
  Several Ardia instances can share the folder.

### Files and links

The config folder, `config.json`, `themes/` and theme files may be symlinks (a dotfiles repo); reads follow them.
Ardia reads only regular files (checked after resolving), at most 1 MB, opened non-blocking so a FIFO can't hang the
watcher. The watcher re-resolves the folder when it changes and notices it appearing after launch.

On Linux the reads and the watcher are native (`ac_linux_config_core.cc`, `ac_linux_config.cc`): reads also refuse
text that isn't UTF-8, and the watcher is inotify. It watches the resolved folder, the folder of each watched file and
of its resolved target, `themes/` and its target, and the folder's parent for the folder itself appearing, going or
being re-linked. It resolves links itself, so every link on the way (`config -> ~/dotfiles/current/ardia`,
`current -> release-a`) and a link's missing target are watched too: re-linking `current`, or creating the target of a
dangling theme link, applies at once. Replacing a real directory further up a link's target (renaming
`~/dotfiles/themes`'s parent aside and putting another in its place) isn't noticed until the next change, as on
macOS. Events for other files (the schemas, Chromium's files) are ignored. Changes are coalesced for 50 ms
before every window hears of them, and one watcher serves all windows. The shared code reads synchronously, so each
window keeps the last reads of `config.json` and its themes; it reads `config.json` and the theme it names before the
UI starts, and on a change it reads them again (the newly named theme included) before the shared code reconciles.
Only the launch window applies the file's settings at start, and so restores the session as the file says; a window
opened later takes the theme but leaves settings changed in the app alone, as on macOS, where opening a window isn't
a launch.

### Errors

A file that doesn't parse, an unknown key, a wrong value or a missing theme never breaks anything: Ardia applies what
is valid, skips the rest (a bad value skips that whole setting), logs it and shows one toast that sums them up
("config.json has a problem: selectedTabGlow must be full, soft or off"; past two, "and N more"). The toast stays
until the file is fixed or you dismiss it; it comes back only for a new problem, waits for another toast (an Undo,
say) to finish instead of replacing it, and goes away by itself once the files are clean. An unparseable theme file
keeps the last good version of that theme. `ardia config check` reports the same problems.

## Themes

A theme is `<config folder>/themes/NAME.json`; `config.json`'s `theme` picks one. It holds colour roles per
appearance and four look blocks. Every key is optional, and a block left out is Ardia's own look.

```json
{
  "$schema": "../theme.schema.json",
  "dark": { "accent": "#88C0D0", "panel": "#2E3440", "textPrimary": "#ECEFF4" },
  "light": { "accent": "#5E81AC" },
  "type": { "family": "Avenir Next", "scale": 1.05, "sizes": { "small": 13 }, "weights": { "medium": "600" } },
  "metrics": { "rowHeight": 30, "rowGap": 2, "sidebarWidth": 240, "radius": { "row": 6, "panel": 10 } },
  "layout": { "hide": ["navButtons", "profile"], "addressField": "bottom", "newTab": "top" },
  "icons": { "plus": "plus.circle", "sidebar.left": "rectangle.lefthalf.inset.filled" }
}
```

### Colours

- `dark` and `light` take any colour role of `colorRoles` (`apps/browser/src/components/ui/tokens.ts`). Colours are
  `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(r,g,b)` or `rgba(r,g,b,a)` (r, g, b integers 0–255, a 0–1). Number roles are
  finite: `grain` and the `…Opacity` roles 0–1, the `…Radius` roles 0–100. `tabSelectedBorder` takes two colours.
- `pageCardShadow` (a colour), `pageCardShadowBlur` (0–24) and `pageCardShadowY` (−8 to 8) give the page card a soft
  shadow; by default it is transparent with no blur, so no shadow is drawn. `commandBarPanel` and `commandBarBorder`
  colour the command bar's panel and its edge; by default they are the command bar's colours today.
- More roles, each defaulting to what the chrome draws today: the command bar (`commandBarDivider`,
  `commandBarText`, `commandBarSecondaryText`, `commandBarPlaceholder`, `commandBarShadowBlur` 0–64,
  `commandBarShadowY` −8 to 32, `commandBarSelectedOpacity` 0–1, `commandBarSelectedText`,
  `commandBarSelectedSecondaryText`, `commandBarIconTile`, `commandBarMaterialTint`, `commandBarHintKey`); the sidebar (`tabSelectedInactive`, `pinnedSelectedFillInactive`,
  `windowControlsDimmed`, `newTabText`, `spaceTitle` (the space name over the tab list), `rowChild`, `groupTitle`, `loadingIndicator`, `pinnedSelectedShadow`,
  `pinnedSelectedShadowBlur` 0–24, `pinnedSelectedShadowY` −8 to 8); popovers
  (`popoverShadow`); tooltips and hover cards
  (`tooltipPlainFill`, `tooltipPlainText`, `hoverCardTile`); dragging (`dragShadow`, `dragShadowBlur` 0–32); peek and
  small windows (`peekScrim`, `peekScrimBorder`, `smallWindowField`, `smallWindowFieldHover`); split view, the tab
  switcher and downloads (`splitEmptyFill`, `switcherText`, `switcherCard`, `downloadRowHover`);
  focus and media (`focusRing`, `mediaControl`); the new tab page (`ntpCard`, `ntpCardBorder`, `ntpText`,
  `ntpSecondaryText`); pills and popups (`selectedPillFill`, `selectedPillStroke`, `reportPill`,
  `extensionPopupBorder`); and the Library (`libraryItem`, `libraryItemHover`, `libraryItemOutline`).
- A few of these follow another role when the theme sets that role but not them: `tabSelectedInactive` follows
  `tabSelected`, `pinnedSelectedFillInactive` follows `pinnedSelectedFill`, `smallWindowFieldHover` follows `toolbarHover`, and `focusRing` follows `formAccent` at half its opacity.
- The Library roles (`libraryItem`, `libraryItemHover`, `libraryItemOutline`) are used only in an appearance where
  the theme sets them; anywhere else the Library keeps its own colours.
- In the command bar (centred and floating only): `commandBarSelectedOpacity` is how strongly the space colour fills
  the selected result (by default 0.56 dark, 0.3 light); `commandBarSelectedText` and `commandBarSelectedSecondaryText`
  colour that result's title and detail; `commandBarIconTile` draws a rounded tile behind its favicon;
  `commandBarMaterialTint` turns the panel into a blurred material under this tint, and with Reduce Transparency on it
  keeps `commandBarPanel`; `commandBarHintKey` fills the Tab key shown with the search hint.
- `pinnedSelectedShadow`, `pinnedSelectedShadowBlur` and `pinnedSelectedShadowY` give the selected favourite a drop
  shadow; by default it is transparent, so none is drawn.
- `panelShadowOpacity` also sets the shadows under dialogs, cards, sheets and the peek panel (cards at 0.8 of it).
- A custom profile look (a space's own colours, including spaces imported from Arc) uses Ardia's own selected-tab
  fill. When the theme sets `tabSelected` or `pinnedSelectedFill` itself, that fill is kept for custom looks too,
  adjusted only as far as it needs to stay visible.
- The file's roles replace Ardia's in the base palettes, before anything else. Profile colours and custom profile
  themes keep adding what they add today (backdrop, tint, accent); incognito uses the dark palette, with the file's
  dark roles, plus its tint.

### type

Fonts and text sizes in the interface. Web pages keep their own fonts.

| Key | Values | Default | Affects |
| --- | --- | --- | --- |
| `family` | a font family name, 1–64 characters, no space at either end | the system font | every interface font: the Text component, every style of the type scale, the sidebar's tab and row titles, fields. A family macOS doesn't have falls back to the system font |
| `mono` | a font family name | `"Menlo"` | codes, keys, logs and other monospaced text |
| `scale` | 0.85–1.3 | 1 | multiplies every text size, after `sizes` |
| `sizes.badge` | 7–14 | 9 | counts on badges |
| `sizes.tiny` | 8–16 | 10 | the smallest labels |
| `sizes.caption` | 8–18 | 11 | captions, section labels, URLs under titles |
| `sizes.small` | 9–19 | 12 | sidebar tab titles, secondary text |
| `sizes.body` | 10–21 | 13 | most text: menus, fields, folder and group names |
| `sizes.title` | 11–24 | 15 | panel and dialog titles, the command bar's results |
| `sizes.large` | 13–27 | 17 | large headings, the command bar's field |
| `weights.regular`, `.medium`, `.semibold`, `.bold` | `"100"`–`"900"` in steps of 100, string or number | `"400"`, `"500"`, `"600"`, `"700"` | what each weight name draws with |

The seven sizes are Ardia's text sizes everywhere in the chrome; line heights scale with them.

### metrics

Sizes and corner radii, in points.

| Key | Values | Default | Affects |
| --- | --- | --- | --- |
| `rowHeight` | 24–56 | 34 | every sidebar row: tabs, folders, groups, live folders, New Tab, the sidebar address field. Drag targeting, list motion and scrolling to a tab follow it |
| `rowGap` | 0–12 | 3 | the space between sidebar rows, with the same followers |
| `pinnedHeight` | 28–72 | 41 | pinned tiles in the sidebar's top apps grid, and the grid's drop slots |
| `sidebarWidth` | 160–400 | none: the width is yours | the sidebar takes this width when you switch to the theme or change the value, and a double-click on the sidebar edge returns to it |
| `windowControlsX` | 14–26 | none: 25 | the centre of the first window button (close) from the window's left edge, in the sidebar layouts and the peeking sidebar. The top strip and Little Ardia keep theirs |
| `radius.row` | 0–24 | 10 | sidebar rows, the sidebar address field, top-strip tabs |
| `radius.pinned` | 0–24 | 10 | pinned tiles |
| `radius.tile` | 0–24 | 8 | list and menu rows, fields, cards, icon tiles |
| `radius.control` | 0–12 | 4 | small controls: steppers, chips, keys |
| `radius.toolbar` | 0–24 | 8 | toolbar button plates |
| `radius.panel` | 0–28 | 12 | popovers, menus and panels |
| `radius.sheet` | 0–32 | 16 | sheets, the tab switcher, search and other large panels |
| `radius.pageCard` | 0–24 | none: follows the page frame | the page card around the web page, its split panes and the page itself. With a page frame of 0 the card stays square |
| `radius.floating` | 0–28 | 16 | Little Ardia and other small floating windows |
| `sidebarInset` | 4–16 | 9 | the sidebar's inset from the window edge |
| `rowFavicon` | 12–24 | 16 | the favicon in sidebar rows |
| `rowTitleGap` | 4–16 | 7 | the gap between a row's favicon and its title |
| `fieldHeight` | 28–48 | 34 | the sidebar address field |
| `pinnedGap` | 2–16 | 6 | the gap between pinned tiles |
| `pinnedFavicon` | 12–24 | 16 | the favicon on pinned tiles |
| `pinnedMinWidth` | 32–120 | 50 | the narrowest a pinned tile gets before the grid starts another row |
| `fieldTextLeft` | 4–24 | 10 | where the sidebar address field's text starts when no button sits before it |
| `fieldGap` | 0–24 | 6 | the space under the sidebar address field |
| `newTabGlyph` | 6–24 | unset | when set, the New Tab row's plus is drawn as two rounded bars this long, in the `icon` colour; unset keeps the plus icon |
| `newTabStroke` | 0.5–4 | 1.5 | the thickness of those bars (only with `newTabGlyph`) |
| `commandBar.width` | 480–900 | none: follows the window | the centred command bar's width |
| `commandBar.inputHeight` | 44–80 | 55 | its field |
| `commandBar.rowHeight`, `.rowGap`, `.rowRadius`, `.rowInset` | 28–64, 0–8, 0–16, 0–16 | 36, 2, 8, 8 | its result rows |
| `commandBar.radius` | 0–28 | 20 | its panel's corners |
| `commandBar.top` | 0.1–0.5 | 0.22 | how far down the page it sits, as a share of the page's height |
| `commandBar.inputText`, `.rowText` | 13–24, 11–18 | none: the type scale | its field's and rows' text sizes |
| `commandBar.dividerInset` | 0–40 | 0 | how far the line under the field stays from the panel's sides |
| `commandBar.iconTile`, `.iconTileRadius` | 16–32, 0–12 | 24, 5 | the size and corners of the tile behind the selected result's favicon, when `commandBarIconTile` is set |
| `commandBar.rowWeight` | 100–900 | none: regular | the weight of each result's title, rounded to a step of 100 |
| `commandBar.maxRows` | 1–12 | 8 | how many results it lists |
| `commandBar.iconLeft`, `.textLeft`, `.iconSize` | 8–40, 32–80, 10–24 | none: 21 in the centred bar, 18 in the new-tab field, 13 in the dropdown; the text follows the icon; 18 | where its field's leading icon sits, where the typed text starts, and the icon's size |
| `headerButtons.size`, `.pitch`, `.toggleX` | 24–36, 28–40, 60–120 | 30, 35, 97.75 | the sidebar header's buttons: their size, the distance between them and where the sidebar button sits |
| `headerButtons.glyph` | 10–20 | 15 | the size of the symbols in the sidebar header's buttons |
| `headerButtons.trailing` | 12–40 | the sidebar inset + 1 + half a button | how far the reload button's centre sits from the sidebar's trailing edge; back and forward follow at the pitch |
| `profileDock.width`, `.height`, `.pitch`, `.glyph` | 24–48, 24–40, 24–48, 10–18 | none: the profile dots | each profile's cell in the profile dock at the foot of the sidebar, and the glyph inside it |
| `profileDock.newGlyph` | 10–20 | 14 | the size of the plus in the new-space button at the foot of the sidebar |
| `profileDock.emoji` | 8–18 | `profileDock.glyph` | the size of an emoji space icon in the profile dock; when set, an emoji in an inactive cell is drawn in grey at 50 % (35 % on a dark sidebar) |
| `peek.inset` | 0.02–0.2 | none: 16 points or 0.055 of the window, whichever is larger | the peek panel's inset, as a share of the window |
| `peek.insetX`, `.insetY` | 0–240, 0–48 | none: `peek.inset` decides | the peek panel's inset from the window's sides and from its top and bottom, in points |
| `peek.radius` | 0–28 | none: `radius.floating` | the peek panel's corners |
| `peek.shadowOpacity`, `.shadowBlur`, `.shadowY` | 0–1, 0–40, 0–24 | none: today's peek shadow; blur and offset 0 once the opacity is set | the peek panel's shadow |
| `peek.openResponse`, `.openDamping` | 0.08–0.6 s, 0.8–1 | 0.26 s, 1 | the spring that opens a peek |
| `peek.closeResponse`, `.closeDamping` | 0.08–0.6 s, 0.8–1 | 0.2 s, 1 | the spring that closes it |
| `splitView.dividerHit` | 4–32 | none: the divider's width plus 2 points each side | how wide the area is that grabs a split view's divider |
| `splitView.handleFade` | 0–0.4 s | none: no fade | how long a split view's divider handle takes to fade in and out |
| `tooltip.delay`, `.fade` | 0–2 s, 0–0.4 s | none: the system's delay; 0 | how long the pointer rests before a tooltip shows, and how long it takes to fade in |
| `tooltip.text`, `.maxWidth` | 10–16, 120–640 | 11; none: one line | a tooltip's text size, and the width it wraps at |
| `tooltip.radius`, `.padding` | 0–16, 2–16 | 5, 6 | a tooltip's corners and the space around its text |
| `tooltip.paddingY`, `.pointerRadius` | 0–16, 0–16 | half the padding; the radius | the space above and below a card tooltip's text, and the corner nearest the pointer |
| `findBar.height`, `.radius` | 24–48, 0–16 | 40, 12 | the find bar's height and corners |
| `smallWindow.width`, `.height` | 300–2400, 300–1600 | 900, 640 | the size Little Ardia opens at before you resize it |
| `smallWindow.minWidth`, `.minHeight` | 200–900, 200–900 | 420, 300 | the smallest Little Ardia can get |
| `hoverCard.delay` | 0–2 s | 0.8 s | how long the pointer rests on a tab before its hover card shows |
| `tabSwitcher.card`, `.cardHeight` | 100–240, 80–200 | 168; the card's width ÷ 1.6 | the size of each card in the Ctrl-Tab switcher |
| `tabSwitcher.radius`, `.gap` | 0–20, 0–24 | 12, 4 | the switcher cards' corners and the space between them |
| `sidebarText.row`, `.field`, `.spaceTitle` | 11–18 each | 13, 13, 13 | the text size of tab titles in the sidebar, of the sidebar address field, and of the space's name above its tabs; the Sidebar text size setting still scales them |

`commandBar`, `headerButtons`, `profileDock`, `peek`, `splitView`, `tooltip`, `findBar`, `smallWindow`, `hoverCard`,
`tabSwitcher` and `sidebarText` must be objects; a key they don't have is reported and left out.

### layout

| Key | Values | Default | Affects |
| --- | --- | --- | --- |
| `hide` | a list of parts (below) | `[]` | hides those parts of the sidebar |
| `addressField` | `"top"` or `"bottom"` | `"top"` | where the sidebar address field sits, when the address bar is in the sidebar. At the bottom (or hidden), ⌘L and a click on the field open the command bar centred |
| `newTab` | `"top"` or `"bottom"` | none: Settings › Tabs decides | the New Tab row at the top or bottom of the tab list; set, it wins over Settings › Tabs while the theme is active |
| `profileSwitcher` | `"dots"` or `"icons"` | none: whichever fits | how the profile dock at the foot of the sidebar shows each profile |
| `footerNewButton` | `true` or `false` | `false` | a New button in the sidebar footer |
| `profileTitle` | `"header"` or `"list"` | `"header"` | where the profile's name sits: in the sidebar header or above the tab list |
| `fieldControls` | `"hover"` or `"always"` | `"hover"` | whether the sidebar address field's page and site buttons show only on hover or all the time |
| `closeButton` | `"hover"` or `"selected"` | `"hover"` | whether a tab's close button shows on hover, or also stays on the selected tab |
| `searchGlyph` | `true` or `false` | `false` | a magnifier at the start of the sidebar address field when it's empty |
| `navGlyph` | `"chevron"` or `"arrow"` | `"chevron"` | whether the sidebar's back and forward buttons draw chevrons or arrows |
| `pinnedRows` | `"fill"` or `"balanced"` | `"fill"` | whether the pinned grid fills each row before the next, or spreads tiles evenly over its rows |
| `commandBarHint` | `"row"` or `"field"` | `"row"` | whether the command bar's "Search … Tab" hint sits on the first result or at the end of its field |
| `openTabLabel` | `"action"` or `"host"` | `"action"` | whether an open tab's result reads "Switch to Tab" or the page's host; choosing it still switches to the tab |
| `pointerCursor` | `true` or `false` | `true` | `false` shows the arrow instead of the pointing hand over buttons; text and resize cursors are unchanged |
| `fieldHost` | `"strong"` or `"quiet"` | `"strong"` | whether the sidebar address field's host is medium weight in the text colour, or regular in the secondary colour |
| `spaceDivider` | `"dashed"` or `"solid"` | `"dashed"` | the line under the space's name: dashed, or one solid hairline in the `divider` colour |
| `spaceIcon` | `"muted"` or `"vivid"` | `"muted"` | the space's icon or initial beside its name and in the space switcher: the name colour, or the space's hue at full strength |
| `darkChrome` | `"dark"` or `"tinted"` | `"dark"` | `"tinted"`: the sidebar side (sidebar, field, tiles, tab rows, footer, sidebar entry points) is dark-on-light or light-on-dark by the space alone, whatever the system appearance: a Light or Dark space mode forces it, and Auto (or any space while spaces follow the appearance) picks whichever title colour has more WCAG contrast on the space colour, a tie taking light text. Light-content spaces in dark appearance keep the light roles over the space colour 0.216 lower per sRGB channel (same hue), unless `spaceTint` is `"full"`; dark-content spaces in light appearance take the dark roles and backdrop. The page card, web content, menus, Command Bar panel and floating overlays always follow the system |
| `spacePalette` | `"stock"` or `"derived"` | `"stock"` | `"derived"`: each space's palette comes from its base colour. Four tones are found by moving HSL lightness in Display P3 by 0.01 until the WCAG luminance lands inside a band: tinted light 0.85 to 0.95, mid tone 0.3 to 0.5, shaded up to 0.5 and shaded dark up to 0.1. The Command Bar's selected and hover rows then take the shaded dark tone at 50 % and 20 % over white in light appearance, and at 65 % over 45 % white and 35 % over 20 % white in dark. Space icons keep their usual colour |
| `windowMaterial` | `"hud"` or `"vibrant"` | `"hud"` | The macOS material behind the window's tint. `"hud"` is the grey HUD material (the dark material in dark appearance). `"vibrant"` uses the older vibrant light and vibrant dark materials, which let more of the desktop's colour through, so a space colour reads stronger |
| `spaceTint` | `"stock"` or `"full"` | `"stock"` | How strongly a space colour covers the window. `"stock"` lays the colour at 0.2 + 0.55 x intensity over a light underlay. `"full"` lays it at its intensity straight over the window material with no underlay, so a space shows at its own colour with the material just showing through, and with `darkChrome` `"tinted"` a light-content space keeps that colour in dark appearance with no 0.216 shift |
| `tabTooltip` | `"address"` or `"rename"` | `"address"` | What the second line of a sidebar tab's tooltip says when Show tab hover menu is off: the site's host, or "Double-click to rename" on rows that rename on a double-click (top apps keep the host). The tooltip is a card plate with the title at medium weight and the second line dimmer; with `spacePalette` `"derived"` every plain tooltip takes the space's background and primary text inks and this line its secondary ink |
| `migrationBanner` | `false` or an object | `false` | Reserves a strip at the bottom of the page card, whose corners square off above it, with a countdown badge, a title, an optional detail line, a Learn more link that opens ardia.dev/docs and a button that opens Import. The object takes `title` (required, where `{days}` becomes the whole local days left), `titleOneDay`, `detail`, `unit` and `unitOneDay` (the badge label, Days and Day when unset), `button` (Import when unset), `until` (a `"YYYY-MM-DD"` date the count runs down to and stops at 0; unset shows 0), and `colors` with any of `fill`, `badgeTop`, `badgeBottom`, `badgeSeam`, `text`, `unit`, `detail`, `link`, `button` and `buttonText` as hex colors over neutral gray defaults. Text fields take at most 120 characters |
| `toolbarSwipe` | `"none"` or `"spaces"` | `"none"` | What a two-finger swipe over the toolbar does when swiping between tabs is off: nothing, or page between spaces like a swipe over the sidebar |

The parts `hide` takes, all in the sidebar: `pinned` (the top apps grid, with its drop slots: tabs can't be dragged
into a hidden grid), `newTab` (the New Tab row, inline or docked), `addressField` (the sidebar address field, when the
address bar is in the sidebar), `navButtons` and `sidebarButton` (back, forward, reload and the Hide Tabs button in the
sidebar header, when the address bar is in the sidebar; the toolbar's own buttons stay), `downloads` (the sidebar's
downloads button), `profile` (the profile name in the sidebar header and the profile dots at the bottom) and
`scrollBar` (the tab list's scroll bar). One part is outside the sidebar: `emptyCard`, which, when a space shows no
page, keeps the content card's place and corners but draws only a faint wash over the window's backdrop, with no
shadow.

### spacePresets

A list of up to 24 swatches that replaces the built-in colours in the space colour picker (Settings → Profiles) while the theme is active:

```json
"spacePresets": [{ "name": "Pink", "color": "#F29BBB", "intensity": 0.83, "grain": 0 }]
```

`name` is 1 to 24 characters and `color` is `#RGB` or `#RRGGBB`. `intensity` and `grain` are optional numbers from 0 to 1. When they're missing, the space keeps the defaults a new custom colour starts with (see `spaceDefaults`). Picking a swatch gives the space that exact colour. Spaces that already store a colour keep it. Entries past the 24th, bad entries and unknown keys are reported and left out.

### spaceDefaults

Where a new space's own look starts while the theme is active:

```json
"spaceDefaults": { "intensity": 0.8, "grain": 0 }
```

`intensity` and `grain` are optional numbers from 0 to 1. When the key is set, a new space gets a look of its own in its stock colour at these values, and a custom colour picked in the editor, or a swatch without its own values, starts at them too. A value that's missing keeps today's start (intensity 0.6, grain 0). Without the key a new space keeps the stock look. Spaces that already exist keep theirs. Bad values and unknown keys are reported and left out.

### icons

An object from an SF Symbol name to the one to draw instead, both lowercase letters, digits and dots
(`"sidebar.left": "rectangle.lefthalf.inset.filled"`). Default `{}`. It replaces the symbol everywhere in the chrome
and in Ardia's context menus. A name macOS doesn't have draws nothing.

### How a theme applies

- Each bad key or value is reported on its own, in the app's words (`metrics.rowHeight must be a number from 24 to
  56`, `layout.hide has "toolbar", which isn't a part (pinned, newTab, …)`), and the valid rest still applies. A bad
  key falls back to Ardia's value for that key only. Keys other than `$schema`, `dark`, `light`, `type`, `metrics`,
  `layout` and `icons`, and names that aren't roles or look keys, are reported (the schema has
  `additionalProperties: false`).
- A file that doesn't parse keeps the last good version of that theme.
- `theme: null`, a missing theme file, or no `theme` key with no plugin offering a default theme, means Ardia's own
  palette and look.
- A plugin's theme can come with options (`contributes.options` in spec/plugins-v3.md): each option that is on merges
  its partial theme over the plugin's theme before it is read, and each option's on or off lives in
  `<data>/PluginsV3/grants.json`, set from the plugin's card in Settings › Plugins.
- Saving the active theme's file, or switching themes, restyles every window at once: no restart, and no page
  reloads. The effective base palette carries a revision, and every cache and snapshot built from roles or the look
  depends on it.

## Schemas

The app writes `config.schema.json`, `theme.schema.json` and `plugin.schema.json` (JSON Schema 2020-12) to `<data dir>/config-schema/` at
every launch, and into the config folder whenever it exists, rewriting only when the content changed (temp file and
rename, replacing a symlinked schema rather than writing through it). They are generated from the allowlisted
`SETTING_SPECS` entries (each spec carries its schema; a test checks schema and validator agree on samples and
defaults), the command catalog (the property names of `shortcuts`), `colorRoles` (each role's `default` is
Ardia's dark or light value) and the look spec in `apps/browser/src/lib/themeLook.ts` (ranges, parts and defaults
of `type`, `metrics`, `layout` and `icons`), so they never drift. They help editors and the CLI; the app always validates with its
own code.

They use only this subset, which `ardia` checks itself without a JSON Schema library (other keywords are ignored):
`type` (one or a list), `enum`, `const`, `default`, `description`, `minimum`, `maximum`, `exclusiveMinimum`,
`pattern`, `items`, `prefixItems`, `minItems`, `maxItems`, `properties`, `additionalProperties` (boolean or schema),
`propertyNames`, `required`, `anyOf`.

## The ardia command

None of these need Ardia running; they read and write the files, and a running Ardia picks the change up at once.
Keys, values and defaults come from the schemas in the config folder, else `<data dir>/config-schema/` (the
`--data-dir` / `$ARDIA_DATA_DIR` one, else the installed app's). With neither, `set` writes without checking and says
so. Exit codes: 0 done, 1 a check failed or the input is wrong.

- `ardia config path` prints the config folder.
- `ardia config init` creates the folder, a `config.json` (`$schema`, `theme: null`, `settings: {}`) and the schemas
  it can find. It never overwrites a file.
- `ardia config get [KEY] [--json]` prints one setting from the file (exit 1 if the file doesn't set it), or the whole
  file. KEY is a setting name, or `shortcuts.<command id>`.
- `ardia config set KEY VALUE` parses VALUE as JSON, else takes it as a string (also when the JSON value fails the
  check and the string passes), checks it, and writes it, creating `config.json` first if needed. It rewrites
  the file even when the value is already there, so a running Ardia re-applies it. An unknown
  key names the closest ones; a wrong value names what's allowed. The left-out settings are refused with or
  without a schema, and `cmd+shift+t` shortcuts are parsed (modifier and key names) so typos fail; glyph
  shortcuts pass if the schema allows them.
- `ardia config unset KEY` removes it from the file. Ardia keeps the current value. A key the file doesn't set
  is a no-op (exit 0); a name that isn't a setting is an error.
- `ardia config list [--json]` lists every key with its type or allowed values, default and file value.
- `ardia config edit` opens `config.json` (created first if needed) in `$VISUAL`, `$EDITOR` (split like a shell
  word list), else `vi` (as git does), waits for the editor to exit, then runs `check`.
- `ardia config check [--json]` checks `config.json` and the theme it names. Theme problems use the app's wording;
  the theme schema supplies the role names, each role's kind (from its `default`), the look blocks' keys, ranges,
  parts and defaults. Without a schema, roles are checked by the kind of value given and the look blocks against
  the ranges built into `ardia`. `--json` prints
  `{"ok", "files": [{"file", "problems": [{"key", "message"}]}], "warnings"}`.
- `ardia theme new NAME [--from THEME]` writes `themes/NAME.json` with every role and every look key that has a
  default (so no `type.family`, `metrics.sidebarWidth` or `layout.newTab`), from Ardia's defaults or from another
  theme, whose values win key by key. The file passes `ardia theme check`. It never overwrites.
- `ardia theme use NAME|none` sets `theme` in `config.json`, creating it first if needed.
- `ardia theme list [--json]` lists the themes and marks the active one.
- `ardia theme check [NAME|FILE] [--json]` checks a theme (default: the active one).
- `ardia theme set KEY VALUE [--theme NAME]` writes one key to the active theme (or NAME), the way `config set`
  does: VALUE is parsed as JSON, else taken as a string, the whole theme is checked with the new value, and a
  problem under that key refuses it and leaves the file as it was (problems elsewhere in the file don't block it).
  KEY is a dotted path whose first part is the block: `dark.accent`, `type.sizes.body`, `metrics.radius.row`,
  `layout.hide`. Under `icons` everything after `icons.` is one SF Symbol name (`icons.chevron.down`). Missing
  blocks are created; the file keeps its key order and is rewritten even when the value is unchanged, so a running
  Ardia re-applies it. With no active theme and no `--theme`, it creates `themes/custom.json` (`$schema` plus the
  key) and makes it the active theme, saying so on stderr. Without a schema it writes unchecked and says so.
- `ardia theme get [KEY] [--theme NAME] [--json]` prints one key from the theme, or the whole file. A key the file
  doesn't set exits 1 with Ardia's default when the schema has one.
- `ardia theme unset KEY [--theme NAME]` removes the key and the blocks it leaves empty, so Ardia's own value comes
  back. A key the file doesn't set is a no-op (exit 0). `get` and `unset` exit 1 when no theme is active and no
  `--theme` is given, and a theme name that doesn't exist names the closest ones.

`set`, `unset` and `theme use` refuse to touch a `config.json` that doesn't parse or whose root or `settings` isn't an
object. Writes keep the file's key order and other keys, use 2-space indents and a final newline, and go through an
exclusive temp file and a rename. A symlinked `config.json` is written through: the resolved target is replaced, in
its own folder, so the link survives. `theme new` refuses a name that exists, a dangling link included.
