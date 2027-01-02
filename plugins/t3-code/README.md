# T3 Code for Ardia

Your T3 Code threads as native tab groups in Ardia's sidebar, opened in the real T3 Code web app. It runs the
`ardia` branch of [mantrakp04/t3code](https://github.com/mantrakp04/t3code/tree/ardia), an MIT fork of
[pingdotgg/t3code](https://github.com/pingdotgg/t3code).

The version in `plugin.json` stays `1.0.0` until the plugin's first release.

| Command | Keys |
| --- | --- |
| T3 Code: New Thread | Cmd/Ctrl+Alt+Shift+T |
| T3 Code: Show or Hide Settings | Command bar, or the toolbar button |
| T3 Code: Sync Threads | Command bar |

## The sidebar

Folders are T3 Code's own sections, in its order: Pinned, Active, Working, Snoozed, Settled. They are pinned groups, so
they sit in Ardia's pinned section, show in every window of the Space and stay when the other tabs are cleared. A folder
exists while it has a thread, because Ardia drops empty groups. Snoozed and Settled start folded, and each folder stays
open or closed as it was left. Settled shows the newest 25, and its last row, Show more, adds 25 at a time.

T3 Code always decides where a thread belongs. A drag asks it for a change, then the tab goes wherever T3 Code says:

| Drop into | Asks T3 Code to |
| --- | --- |
| Pinned | pin |
| Settled | settle. T3 Code refuses while the thread runs, so it returns to Working |
| Active | unpin, unsettle or wake |
| Working, Snoozed or out of the groups | nothing; the tab goes back |

As with any pinned tab, the first ✕ or Cmd+W closes a thread's page and keeps its row. ✕ on a closed row removes it, which
archives the thread, and reopening the tab brings it back. Removing several at once or closing a window never archives. The side panel can turn archiving off.

## How it works

- `src/sidebar.ts` compares T3 Code's threads with Ardia's tabs and makes the difference. It has no Ardia imports, so
  `test/sidebar.test.ts` runs it against a pretend sidebar through every three-step mix of drags and live changes.
- New tabs come from `restoreLayout`, which makes them asleep, so a long list loads no pages.
- Moving tabs between groups needs the control method `apply`, which plugins can't call yet. The plugin tries it, then
  falls back to `ardia apply`, so Command Line must be on in Settings › Plugins.
- Show more is a tab at `/__ardia/more` whose row the plugin draws as a button (`src/more.tsx`). Where rows can't be
  replaced, as with tabs across the top, choosing that tab loads more and goes straight back to the page before it.
- T3 Code sends the 25 newest settled threads and counts the rest. Older ones are read with
  `orchestration.getOlderSettledThreads`, only when asked for.
- Ardia shows a tab moved into a closed group under its header, so such a move opens and closes the group in one batch.
- `src/client.ts` follows T3 Code's thread list over its WebSocket. Its access token lives in the system keychain.
- `serve.mjs` (Node.js or Bun) serves the web app on `127.0.0.1` and forwards T3 Code's own paths to one machine. It
  refuses other host names, and gives a pairing code only to its own page. Pages left without it are reloaded.
- The fork's `apps/web/src/ardia` paints T3 Code in Ardia's colors, hides its thread sidebar and pairs the page.
- A page can't be see-through: the engine always gives it an opaque background. `src/backdrop.ts` follows Ardia's own
  formula (`WindowTreatment::composite`) and the fork paints the result behind the app. What the desktop adds behind a
  translucent window can't be known, so the host's own stand-in for it is used.
- Ardia's `elevated` color can be strongly tinted, so the fork mixes its raised surfaces from the page color instead.
- `ardia/theme` says nothing when only the Liquid Glass setting changes, and the `LiquidGlass` widget ignores that
  setting, so the plugin reads it every 1.5 seconds and picks glass or a solid card itself. `ardia/state` would tell
  it at once, but that access covers the whole browser.
- `plugin.json` declares no dock. The plugin registers its settings panel itself and removes it to close it, because
  Ardia 0.2.53 has no button to close a dock. The toolbar button only shows in layouts that have a toolbar.
- `serve.mjs` compares real paths to know it was started directly, because `~/.config/ardia` can be a link.
- Ardia opened from the Dock may not have the shell's `PATH`, so `t3` and Node.js are also looked for in their usual
  folders and inside the T3 Code app.

## Machines

- **This computer**: found on the port T3 Code wrote to `~/.t3/userdata/server-runtime.json` or on 3773–3776, and connected with one click through `t3 auth pairing create`.
- **Network and Tailscale**: found on port 3773 from `arp` and `tailscale status --json`. Run `t3 pair` there and type
  the code.
- **T3 Connect**: not synced. Its sign-in only accepts T3's own domain, so use `https://app.t3.codes`.

## Build and install

```sh
git clone -b ardia https://github.com/mantrakp04/t3code ~/t3code-ardia
plugins/t3-code/build.sh
rsync -a --exclude index.html plugins/t3-code/ ~/.config/ardia/plugins/t3-code/
cp plugins/t3-code/target/web/index.html ~/.config/ardia/plugins/t3-code/target/web/
```

Then turn it on in Settings › Plugins. The web app is built into `target/web`, a folder hot reload skips. Rebuilding
into the installed folder refreshes the open page. `T3CODE_FORK` points at another checkout.

## Live reload

`node plugins/t3-code/dev.mjs` runs the fork's Vite server, points the installed plugin at it and copies
plugin edits over as you save. Web edits land in the open panel without a reload; plugin edits restart the plugin.
Ctrl-C goes back to the built app. Pass another plugin folder as the first argument.

## Update from upstream

```sh
cd ~/t3code-ardia && git fetch https://github.com/pingdotgg/t3code main && git merge FETCH_HEAD
```

The fork adds `apps/web/src/ardia/` and one import in `apps/web/src/main.tsx`. Keep it that way.

## Test

`node --test plugins/t3-code/test/*.test.ts`
