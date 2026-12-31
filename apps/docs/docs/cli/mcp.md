---
title: "Connect an MCP client"
description: "Connect Claude Code, Codex, Cursor, T3 Code or another MCP client to the Ardia you're running, on macOS, Linux and Windows."
date: "2026-12-31"
---

`ardia mcp` is a Model Context Protocol server. It gives an MCP client tools to read and act on pages in the Ardia you're running, with your signed-in sites.

## Before you start

1. [Install Command Line](./index.md#install-it) in **Settings › Plugins** and leave its switch on.
2. Keep Ardia open. The server connects to it and doesn't start a browser.
3. Restart the client if it was open during the install, so it finds `ardia` on your PATH. This matters most on Windows.

The client starts the server itself and talks to it over standard input and output. There's no port or address to enter.

## Claude Code, Codex and Cursor

```bash
ardia mcp install
ardia mcp status
```

`install` adds Ardia to the clients it finds and keeps your other servers. It finds Claude Code by its config file, and Codex and Cursor by their config file or settings folder, where it creates the file if it's missing. Use `--client claude`, `--client codex` or `--client cursor` for one of them, and `--dry-run` to see the change first. `ardia mcp uninstall` removes only Ardia's entry.

## T3 Code

:::steps
### Open Settings › Tools [!toc]

Under **MCP servers**, click **Add server**.

### Choose Command and fill it in [!toc]

Set **Name** to `ardia` and **Command** to `ardia`, then add one argument: `mcp`.

### Click Add server [!toc]

Start a new thread, so its agent gets the tools.
:::

## Other clients

Add a server that runs a local command (often called **stdio**), with `ardia` as the command and `mcp` as its only argument. Many clients take this JSON:

```json
{
  "mcpServers": {
    "ardia": {
      "command": "ardia",
      "args": ["mcp"]
    }
  }
}
```

## If the client can't find ardia

Give it the full path. Print it with `command -v ardia` on macOS and Linux, or in PowerShell on Windows:

```powershell
(Get-Command ardia).Source
```

On Windows it's usually `C:\Users\you\AppData\Local\Ardia\bin\ardia.exe`. In JSON, double each backslash:

```json
{
  "mcpServers": {
    "ardia": {
      "command": "C:\\Users\\you\\AppData\\Local\\Ardia\\bin\\ardia.exe",
      "args": ["mcp"]
    }
  }
}
```

## Check that it works

Ask the client:

> Use Ardia to read the title of example.com in a temporary tab, then close it.

Expect **Example Domain**. If the tools are there but every call fails, run `ardia tabs`. Exit code `2` means Ardia isn't running or [control is off](./index.md#the-control-switch).

:::warning{notitle}
A connected client can use every site you're signed in to. On Windows, scripts it runs through Ardia also have your account's permissions, with no system sandbox. Only connect clients you trust.
:::
