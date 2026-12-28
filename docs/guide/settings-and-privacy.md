# Settings and privacy

[Documentation](../README.md) › Settings and privacy

## Preferences

**⌘,** (Ctrl+,) opens **Preferences**. The window keeps one size; the categories are on the left (in
a menu in a narrow window).

| Category | Holds |
|---|---|
| **General** | automatic saving, starting on Home, your name, language |
| **Editing** | tool behaviour, scroll and zoom direction, nudge amount |
| **Appearance** | theme, reduced motion, dot grid and its light near the pointer, interface size |
| **Sharing** | invite links, the server for online sharing, your server account |
| **Privacy** | the places the app can reach, downloads and permissions |
| **AI agents** | agent cursors, previewing agent changes |

Settings are kept in `%APPDATA%\Reissbrett` on Windows, `~/Library/Application Support/Reissbrett`
on macOS and `~/.config/Reissbrett` on Linux and FreeBSD, or in `config/` next to a portable copy.

## Language, theme and accessibility

- The interface follows your system's or browser's language, or the one you choose. English is the
  source; most translations are drafts ([localization](../localization-parity.md)).
- Light, dark or system theme. **View ▸ Theme** or **Preferences ▸ Appearance**.
- Interface size: **Preferences ▸ Appearance**, or ⌥⇧⌘= / ⌥⇧⌘- / ⌥⇧⌘0 (in the browser, use its
  zoom).
- **Reduce motion**, also taken from your system, turns interface animation off.
- F6 moves the keyboard between the regions of the window, Tab within them, Esc back to the canvas.
- Screen readers get names, roles and states for the controls on the desktop. Screen-reader use has
  not been reviewed by a person who relies on one.

## What goes over the network

Reißbrett has no account of its own and no telemetry. This is everything it contacts:

| What | When | What is sent | To switch off |
|---|---|---|---|
| **Update check** (desktop) | at every start, and on **Check for updates…** | a request for the release list; the hosts see your IP address | no setting |
| Online sharing | when you share or join a file; opening **Home ▸ Online** also asks your servers about your files | the file and your name | empty the server address |
| Server account | after you sign in, until you disconnect | your sign-in and the account's files | **Disconnect** |
| Team libraries | when you add one or check for updates; while the Assets panel shows, for the ones you added | a request for the library | remove the library |
| Font downloads | when you press **Load** for a family | the font you ask for | **Manage permissions ▸ Revoke** |
| Icon libraries | when you press **Download** or **Update** | the package you ask for | **Preferences ▸ Privacy** |
| Link cards on [boards](boards.md) | when you paste a web address on a board | a request for that page, to build its preview | no setting; don't paste an address you don't want opened |
| Plugin directory | when you press **Browse** or install | a request to the server you typed | don't browse |
| Plugin network access (API 8) | only to servers you allowed for that plugin | what the plugin sends | remove the permission in Manage plugins |
| AI agent tab (desktop) | when you send a message | your message and what the agent reads of the file, to the provider you chose | disconnect the provider |

The update check asks `getartcraft.com` and GitHub. **Preferences ▸ Privacy** lists the sharing,
account, library, font, icon and agent entries with the host each would contact; the update check,
link cards and plugins are not listed there.

A command-line agent you connect in the Agent tab runs as its own program with its own connections.

## Who is allowed to allow

Some permissions can only be given by you, in the app's own window. No command, script or AI agent
can grant them, and input injected through the control channel doesn't press these buttons:

- downloading fonts (per file and source)
- downloading icon libraries
- letting a plugin reach a server, and giving it an access token

Whoever starts a command-line or MCP run can allow font downloads for that run with
`--allow-font-downloads` or `REISSBRETT_ALLOW_FONT_DOWNLOADS=1`.

## Automation access

The desktop app opens no control port unless you start it with `--control <port>`; it listens on
this computer only. An MCP server or CLI run can be confined to folders with
`--automation-read-root` and `--automation-write-root`, and `mcp --headless` requires both
([MCP, "Confining file access"](../mcp.md#confining-file-access)).
