# Integrating with Reißbrett

For developers and coding agents that connect to Reißbrett 0.22.0: which interface to use, two
quickstarts, sign-in and rights, examples, errors, what changed since 0.21.1 and what is missing.

| Reference | What is in it |
|---|---|
| [MCP tools, resources, prompts](mcp-tools.md) | every tool and parameter per profile, generated from the server |
| [MCP guide](mcp.md) | conventions, design handoff, comments, context, motion |
| [Control protocol](control-protocol.md) | the JSON channel to a running app, targets, revisions, undo, events |
| [HTTP API](http-api.md) | every route of reissbrett-server |
| [CLI](cli.md) | `reissbrett-cli` without MCP |

## Which interface

| Interface | Use it for | Reaches | Needs | Can change files |
|---|---|---|---|---|
| Local MCP (stdio): `reissbrett-cli mcp` | a coding agent on your computer | files under the automation roots, or the open app | the CLI; two folders | yes |
| Local read-only profile: `mcp --dev` | handing a design to a coding agent | a file that is already open in the app | a running app (`--attach`, or the ArtCraft Launcher's agents switch) | no |
| Remote MCP: `https://<server>/mcp` | agents that work on files of a server account, with people in them | that account's files, including those shared with it | an account; OAuth | yes, within the account's role |
| Remote read-only profile: `/mcp/dev` | handoff from a server file | the same files | the scope `mcp.dev` | no |
| [Engine commands](control-protocol.md) over the control channel | test harnesses, scripts that drive the window | the running desktop app | `reissbrett --control PORT` | yes |
| [Browser bridge](control-protocol.md#in-the-browser-windowreissbrett) `window.reissbrett` | driving the web client | the open page | the page opened with `?control` | yes |
| [CLI](cli.md) `run`, `export`, `info` | batch jobs and CI | local files; with `files`, account files | the CLI | yes |
| [HTTP JSON API](http-api.md) `/api/v1` | accounts, the file list, sharing, covers | names and rights, never the content of a file | a token with `files`, or the session cookie | the list only |

All of them run the same engine commands. There is no render endpoint and no webhook. Importing a
REST API file JSON is a file format the editor and the CLI open, not an endpoint of a server.

## Quickstart: local

**You need** `reissbrett-cli` 0.22.0 (`reissbrett-cli --version`), a folder the agent may read and
one it may write, and a file. The examples use `examples/ridgeline-onboarding.figcraft` from the
repository: copy it into the read folder.

**Start.** Both folders are required; every path an agent names is checked against them.

```sh
reissbrett-cli mcp --headless --automation-read-root /path/to/read --automation-write-root /path/to/write
```

`--headless` always works without a window. Without it, and with the ArtCraft Launcher's agents
switch on, the calls go to the open Reißbrett window instead.

**Configure the client.** Claude Code:

```sh
claude mcp add reissbrett -- /path/to/reissbrett-cli mcp --headless --automation-read-root /path/to/read --automation-write-root /path/to/write
```

Claude Desktop, and other clients with a JSON configuration:

```json
{
  "mcpServers": {
    "reissbrett": {
      "command": "/path/to/reissbrett-cli",
      "args": ["mcp", "--headless", "--automation-read-root", "/path/to/read", "--automation-write-root", "/path/to/write"]
    }
  }
}
```

**Talk to it.** The client does this for you; by hand, send one JSON-RPC message per line on stdin.
`<READ_ROOT>` and `<WRITE_ROOT>` stand for your two folders. Open the file and look at it:

<!-- run: local -->
```jsonl
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"quickstart","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"open_file","arguments":{"path":"<READ_ROOT>/ridgeline-onboarding.figcraft"}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"inspect_document","arguments":{"depth":1,"outline":true}}}
```

The answer to the last line has this shape. A tool's data is JSON text in `content`; tools with an
output schema repeat it as `structuredContent` (left out here):

```json
{
  "jsonrpc": "2.0",
  "id": 3,
  "result": {
    "isError": false,
    "content": [
      {
        "type": "text",
        "text": "{\"id\":2,\"name\":\"Ridgeline onboarding\",\"pages\":[{\"id\":1,\"name\":\"Onboarding\",\"type\":\"PAGE\",\"children\":[{\"id\":2,\"name\":\"1 Welcome\",\"type\":\"FRAME\",\"childCount\":3}]}]}"
      }
    ]
  }
}
```

**Change and save.** One `batch` is one undo step: a variable bound to the button, the design rules
of the file, a context note on the first screen and a short entrance animation. Then look at the
result and save a copy; `save_file` writes only under a write folder.

<!-- run: local -->
```jsonl
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"batch","arguments":{"label":"Brand, context and motion","commands":[{"command":"variable.createCollection","params":{"name":"Brand"}},{"command":"variable.create","params":{"collection":"Brand","name":"accent","type":"color","value":"#FF6A3D"}},{"command":"variable.bind","params":{"ids":[21],"field":"fill","variable":"accent"}},{"command":"design.configure","params":{"preset":"recommended","brand":["#FF6A3D"]}},{"command":"context.add","params":{"title":"Tone","markdown":"Keep the copy short and calm.","target":2}},{"command":"motion.clip.create","params":{"name":"Intro","duration":600}},{"command":"motion.keyframe.set","params":{"clip":"Intro","node":13,"property":"opacity","time":0,"value":0,"easing":"ease-out"}},{"command":"motion.keyframe.set","params":{"clip":"Intro","node":13,"property":"opacity","time":600,"value":1}}]}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"run_command","arguments":{"command":"motion.evaluate","params":{"clip":"Intro","time":300}}}}
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"screenshot","arguments":{"ids":[2,24],"separate":true,"maxSize":400}}}
{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"save_file","arguments":{"path":"<WRITE_ROOT>/onboarding-edited.figcraft"}}}
```

`screenshot` with `separate` answers, for each layer, an `image` item (`image/png`, base64) and a
`text` item with its `id`, `name`, `width`, `height` and `scale`. `save_file` answers
`{"path": …, "bytes": …}`.

## Quickstart: remote

**Server.** A server with accounts, here on your own computer (for a real one put it behind TLS:
[server.md](server.md)). `server.toml`:

```toml
listen = "127.0.0.1:47900"
data = "/path/to/data"
accounts = true
```

```sh
reissbrett-server user add you@example.com --name You --config server.toml
reissbrett-server --config server.toml
```

**Connect a client.** Two ways, both sign in as you and both need your consent in a browser.

A client that speaks MCP over HTTP with OAuth needs only the address. It registers itself, opens the
consent page and keeps its tokens:

```sh
claude mcp add --transport http reissbrett https://reissbrett.example.com/mcp
```

A client that speaks only stdio uses the CLI as a bridge. `login` prints an address and a code;
open it, check the code and choose **Allow**:

```sh
reissbrett-cli login http://127.0.0.1:47900
claude mcp add reissbrett-server -- /path/to/reissbrett-cli mcp --server
```

**Talk to it.** Over the bridge, or with `POST /mcp` and
`Authorization: Bearer <access token>` ([headers](http-api.md#mcp-endpoints)). There are no paths:
`create_file` or `open_file {file}` take a file id, every document tool takes `file`, and edits are
saved as they happen.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"quickstart","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"create_file","arguments":{"name":"Quickstart"}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_files","arguments":{}}}
```

The answers' `text` (the id is your server's own):

```json
{"file": {"id": "0de222952a40a207", "name": "Quickstart", "bytes": 352, "updated": 1798052742}, "document": 2, "live": true, "reused": false}
```

```json
{"files": [{"id": "0de222952a40a207", "name": "Quickstart", "bytes": 363, "updated": 1798052742}]}
```

To bring a file from your computer into the account, use the app (File ▸ Import a file from this
computer) or `POST /api/v1/files` with a snapshot ([HTTP API](http-api.md#files)). An agent on the
server can't read your disk.

## Sign-in and rights

| Credential | Made by | Lasts | Then |
|---|---|---|---|
| Access token | OAuth, `POST /api/v1/session` | 1 hour | renew with the refresh token |
| Refresh token | with it | 90 days, replaced on each use | sign in again |
| MCP workspace | the first call | until 30 minutes idle | made again by the next call |

| Scope | Allows |
|---|---|
| `files` | the JSON API and live sessions |
| `mcp` | `/mcp` (and `/mcp/dev`) |
| `mcp.dev` | `/mcp/dev` only: reading |

**Roles.** MCP reaches the files the account owns and those it was invited to as `view`, `comment`
or `edit`. The file enforces the role: a viewer's edit is refused. `list_files` doesn't say the
role; `GET /api/v1/files` does. Share links are not used by MCP.

**Read-only or full.** `/mcp/dev` and `mcp --dev` offer only reading tools, pass only reading
commands to the engine and join server files as a viewer. Use them for handoff.

**Signing in again.** A revoked, expired or replaced credential gets `401`; MCP clients then start
OAuth again, the bridge needs `reissbrett-cli login` again. *Connected apps* (`/account/connections`)
ends an app's access, its sessions included.

| You see | Meaning | Do |
|---|---|---|
| `401`, `WWW-Authenticate: Bearer resource_metadata=…` | no, wrong or expired token | sign in |
| `403`, `error="insufficient_scope"` | the token is for another purpose, such as `mcp.dev` at `/mcp` | ask for the scope |
| `403` `this endpoint isn't for web pages` | the request has an `Origin` | don't call MCP from a web page |
| `429`, `Retry-After: 30` | more than 240 requests a minute | wait |
| `503` | a slow call still runs, or the server is full | `workspace_status`, then retry |

## Handing a design to code

Use the read-only profile and keep to one state of the design: take `revision` from `dev_overview`
and pass it as `expectRevision`. On a server every call names `file`.

1. `dev_overview {file}`: screens with their `implementation` (`screen`, `helper`, `unmarked`) and
   `devStatus`, components, flows, tokens and the output formats. `skipHelpers: true` leaves out
   what was marked as not to be built.
2. `dev_tokens {file, format, expectRevision}`: the variables as `css`, `scss`, `tailwind`, `dtcg`,
   `json` or `dart`.
3. `dev_component {file, id, framework?, styling?, expectRevision}` for each component.
4. `dev_screen {file, id, framework?, styling?, expectRevision}`: facts, code as files, a picture.
5. `dev_assets {file, ids, expectRevision}`: the images and SVGs themselves, as embedded resources
   (`reissbrett://asset/<name>`, `text` for SVG, `blob` for pictures) under the names of the manifest.
   Your agent writes them into the project; the server exports and downloads nothing.

**How the code refers to assets** (by design): the React, HTML, Vue and Leptos code refers to raster
images by file name (`./assets/<hash>.<ext>`, so write them there under the manifest names) and
carries vectors inline as `data:image/svg+xml` URIs, so it needs no SVG files. `dev_assets` delivers
the SVG files all the same, under their manifest names, for a project that wants them as files.

<!-- run: handoff -->
```jsonl
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"open_file","arguments":{"path":"<READ_ROOT>/ridgeline-onboarding.figcraft"}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"dev_overview","arguments":{}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"dev_tokens","arguments":{"format":"css"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"dev_screen","arguments":{"id":2,"framework":"react","styling":"tailwind"}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"dev_assets","arguments":{"ids":[2]}}}
```

The same calls with `file` instead of the `open_file` line run against `/mcp/dev`.

In the full profile these help too:

- `list_commands {file, filter: "dev"}` (or `dev_commands` in the read-only profile): which commands
  exist. The list is the same for every file.
- `design_context {file, ids: [<screen>], depth: 6, compact: true}`: the layers with what each sets
  itself, variables as the values in effect and repeated components once
  ([compact context](mcp.md#design-context)).
- `screenshot {file, ids: [A, B], separate: true}`: one picture per layer, at most 8. Without
  `separate`, one picture of their common area. Not with `path` or `window`.
- Mark what is a screen and what is a helper with `run_command dev.setImplementation
  {ids, implementation: "screen"|"helper"|null}`. The development status is separate:
  `set_properties {ids, props: {devStatus: "readyForDev"|"completed"|"none"}}`.

## Errors

A failed tool call is a normal result with `isError: true` and the reason as text. A wrong request
(unknown tool, bad arguments to the protocol) is a JSON-RPC `error`. Both examples below are run by
the project's tests.

**The path is outside the write folders**:

<!-- run: local, refused: is outside the folders that may be written -->
```jsonl
{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"save_file","arguments":{"path":"<READ_ROOT>/blocked.figcraft"}}}
```

**The design changed since it was read** (the message names the revision now):

<!-- run: local, refused: the design changed -->
```jsonl
{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"dev_overview","arguments":{"expectRevision":"0000000000000000"}}}
```

**The read-only profile does not edit**:

<!-- run: dev, refused: unknown tool `create_node` -->
```jsonl
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"create_node","arguments":{"type":"rectangle"}}}
```

<!-- run: dev, refused: isn't available in the read-only development profile -->
```jsonl
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"dev_read","arguments":{"command":"node.set","params":{"ids":[1],"name":"x"}}}}
```

On a server, as the messages read:

| Situation | Message |
|---|---|
| a viewer edits | ``command `node.set` is not available right now: View only: the link you joined with lets you see this file, not change it`` |
| a file of another account, or none | ``no file `<id>` in this account (list_files has them)`` |
| both `file` and `document` | ``give `file` or `document`, not both`` |
| a read in `/mcp/dev` without `file` | ``name the file to read: `file` (an id from list_files) on a server, else `document` …`` |
| a branch that isn't open | ``no branch `<name>` on this file … The main file is not read in its place`` |
| `export {path}` | `automation path rejected: no folder may be written (no root for it was given): <path>` |
| `save_file` | JSON-RPC error `-32602` ``unknown tool `save_file` `` |

## Limits

| What | Limit |
|---|---|
| a line on local stdio or the control channel | 32 MiB |
| a request to `/mcp` | 1 MiB, so a large `compare_design` image can't be sent to a server |
| an answer of `/mcp` | 24 MiB |
| `inspect_document`, `get_node`, `design_context` | 8 MiB, or `maxBytes`; `truncated` says what to ask next |
| `dev_screen`, `dev_component` code | `maxBytes` (60,000 by default); more comes as `parts` |
| `dev_assets` | 4 MiB of data by default, at most 7 MiB; `remaining` lists the rest |
| `screenshot {separate: true}` | 8 layers, 8 MiB together |
| files an MCP workspace keeps open | 6; unused ones close after 5 minutes and reopen on use |

## Troubleshooting

| Problem | Cause and remedy |
|---|---|
| `headless mcp requires both --automation-read-root and --automation-write-root` | give both folders (they must exist) |
| the agent edits the wrong file | name `file` (server) or `document` (local) in each call; without it a tool acts on the file in front |
| `no open document` in `--dev` | the read-only profile opens nothing: open the file in the app, or use `/mcp/dev` |
| a branch is not found | a branch is readable only while open in the session: open it first (`branch.open`, full profile) |
| `no such node` | layer ids belong to one file; take them from `inspect_document` of the same file |
| `unknown argument` | the message lists the arguments the tool takes |
| no window in the picture, no screen-reader tree | without a window `screenshot {window: true}` draws the page and `inspect_ui {a11y: true}` adds no tree: use `--attach` with the running app |
| the answer is too large | lower `depth`, use `outline`, `fields`, `maxBytes`, or ask per screen |
| fonts look different | the machine lacks the file's fonts; `dev_screen` lists them |

## Changes since 0.21.1

Nothing that 0.21.1 offered was removed. New or different for integrations (details in the
[changelog](../CHANGELOG.MD)):

- New tools `dev_overview`, `dev_tokens`, `dev_component`, `dev_screen`, `dev_assets`, in the full
  and the read-only profile; `revision` and `expectRevision`.
- `design_context` has `compact`, `fields`, `derived`, `absoluteBounds`, `modes`, `aliases`; its
  answer without `compact` is as before, except that it names the page the layers are on.
- `list_commands` and `dev_commands` take `file` or `document`.
- `screenshot` has `separate`; an unknown layer id is now an error, also without it.
- The read-only profile may render a picture (`ui.render` without a `path`).
- New commands among others: `dev.setImplementation`, `motion.export`, `context.resize`,
  `variable.copy`, `variable.paste`, `variable.suggest`, `component.multiEditVariants`.
- Server (0.21.2): an MCP workspace keeps at most 6 files open and closes unused ones after 5
  minutes; a busy server answers new workspaces with `503`.

A client written for 0.21.1 keeps working; to move handoff code to the new tools, replace reading
`design_context` of a whole page with `dev_overview` and then one `dev_screen` per screen.

## Known limits

- `reissbrett-cli mcp --dev` without a window has nothing to read: the profile opens no file and the
  command line takes none. Use `--attach`, the open app, or a server's `/mcp/dev`.
- *Ready for development* is a status on a layer, not a reviewed revision.
- Code for Svelte and Angular is static markup; SwiftUI, Compose, Flutter, ArkUI and Uno are
  approximate starting points.
- A server without the file's fonts draws substitutes.
- `list_files` does not report the account's role in a file.
