# Working together

[Documentation](../README.md) › Working together

There are two ways to work with others, and they need different things:

| | Server account | Sharing with a code or link |
|---|---|---|
| Needs | a `reissbrett-server` with accounts | a server for online sharing, or only your local network |
| Who gets in | the people you give a role | anyone who has the code or link |
| Your files | one list on the server, with copies on your computer | your own files, shared one at a time |

Running a server: [reissbrett-server](../server.md).

## Server account

Sign in on the [first start](getting-started.md#first-start) or in
**Preferences ▸ Sharing ▸ Server account** with the server's address and either **Connect with
browser** or email and password. The details, what is stored on your computer and what is sent are
in [connect to a server account](../connect-account.md).

- Home opens on **Your files**, the account's, in [your folders](files.md#folders). Signing in uploads
  nothing by itself;
  **Import a file from this computer…** (or opening one from that view) adds a copy to the account.
- Changes are saved to the account as you work. There is nothing else to publish.
- **Sharing a file with people:** the Share button gives people a role; see
  [server accounts](../server-accounts.md).

### Offline

Every account file you have **opened** on this computer has a local copy. Without the server you can
open and edit it, and the changes are sent when you reconnect. Each file in the list says how it
stands: **Synced**, **Syncing…**, **Offline**, **Changes waiting to be sent** or **Not uploaded
yet**. Things to know:

- A file you never opened here can't be opened offline.
- A closed file with unsent changes is sent only when you open it with the server reachable.
- If the same property was changed on two devices while apart, one of the two values wins.

More: [one list of files](../unified-files.md).

### Who else is in a file

On Home, the cards and rows of your account's files show who is in each one right now, as small
avatars: a person with their initials, an AI agent with a machine symbol. Pointing at them, or a
screen reader, gives the names and says who is editing (changed something in the last minute) and who
is an AI agent; a click or Enter opens the list. This needs a 0.23.0 server, and only people with a
role in a file are told.

The same is available as `account.files.presence`, `reissbrett-cli files presence` and the MCP tool
`list_files` ([server, "Who is in a file"](../server.md#who-is-in-a-file)). Inside an open file you
see the others as avatars and cursors.

## Sharing without an account

**Share** (top bar) ▸ **Online** ▸ **Start sharing** uploads the open file to the server set in
**Preferences ▸ Sharing ▸ Server for online sharing** and shows a **join code**, one for editing and
one for viewing. Others type it under **Share**, on Home, or in **File ▸ Join live session…**.

**Local network** instead of **Online** hosts the session from your app; no server is involved.

**Read this before you share:**

- Online sharing **uploads the file**. Unless you change it, the server is the public one of the
  upstream project, `collab.craftapps.dev`
  ([its terms](../online-sharing-terms.md)).
- The connection is encrypted, the stored file is **not end-to-end encrypted**: whoever runs the
  server can read it.
- **The code is the access.** Anyone with an edit code can change the file. **Stop sharing** revokes
  codes and links and disconnects everyone else.
- Local network sessions are not encrypted; use them on networks you trust.
- The file stays on the server after you stop sharing, until you remove it (**Share ▸ Advanced ▸
  Remove from server…**) or, on a public server, until nobody has opened it for 30 days.

Your shared files are listed under **Home ▸ Online**. To use your own server, set its address in
Preferences; an empty address turns online sharing off.

## In a live session

- Everyone sees cursors, selections and avatars. Click an avatar to **follow** someone.
- **Spotlight me** asks everyone to follow your view.
- A tab with a padlock is a file in a live session that only you can open.
- **/** opens cursor chat.
- **Undo takes back only your own changes.**
- A view link allows looking; a comment link also allows commenting.

## Comments

Press **C**, click the canvas or a layer and write. Threads take replies, @mentions and reactions,
can be resolved, and are saved in the file. **Shift+C** hides or shows them. Agents read and answer
them with the `comment.*` commands.

## Versions and branches

- **File ▸ Save to version history…** (⌥⌘S / Ctrl+Alt+S) names a version. **Show version history**
  previews, restores and duplicates versions.
- **File ▸ Create branch…** makes a copy to try something in, which can be reviewed, updated from
  Main and merged back. The branch menu is at the top of the File panel.

Versions you make in a tab joined to someone else's session stay on your computer.
