# Ardia Assistant

A manifest 3 Ardia plugin that puts a chat assistant in the right dock, beside the page you are
reading. It follows Ardia's own theme, so it turns light, dark and gradient with the browser.

- Talks to Anthropic, OpenAI or any local OpenAI-compatible server. You bring the key and the
  address.
- Sends the tab's title and address with every question. Turn on **Page** to send the page's text
  too.
- Streams the answer as it arrives, in Markdown, with a Stop button and a keyboard shortcut.
- Keeps your API key in the system Keychain and everything else in the plugin's own storage.

## Commands

| Command | Keys |
| --- | --- |
| New Assistant Chat | ⌥⇧⌘N (Ctrl+Alt+Shift+N) |
| Stop the Assistant | ⌥⇧⌘K (Ctrl+Alt+Shift+K) |

## Setting it up

Open the panel and choose **Settings**.

1. Pick a provider: Anthropic, OpenAI or Local.
2. Leave the address and model as they are, or point them at your own server.
3. Paste your API key and press **Save**. The key goes straight to the Keychain and the field is
   emptied. The field is not masked, so hide the window before you paste.
4. Press **Find models** to list the models the server offers and pick one.

A local server needs no key. Ollama's default address, `http://127.0.0.1:11434/v1/chat/completions`,
is filled in for you.

An API key is never sent over plain `http` to a host that isn't on your machine. Use `https`, or a
loopback address.

## What it can see

- The tab's title and address, always.
- The page's text, only when you turn on **Page**. Ardia reads it with `tabs.snapshot`, which needs
  the plugin's `cdp` permission. Private tabs are never read. Ardia remembers the choice.
- Nothing else. The plugin has no filesystem, subprocess or clipboard access, and it never runs in a
  private window.

Your questions, the page context and your key go to the address you chose, and nowhere else.

## Install

Copy this folder to `~/.config/ardia/plugins/ardia-assistant`, then turn it on in
Settings › Plugins › Plugin Access after reviewing what it asks for.

## Test

```sh
node --test extras/plugins/ardia-assistant/test/*.test.ts
```
