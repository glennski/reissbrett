# HTTP reference of reissbrett-server

Every HTTP route the server answers, for 0.22.0. A test compares the route tables with the server's
own (`apps/reissbrett-server/src/docs_tests.rs`). Which interface to use for what is in the
[integration guide](integration.md); how accounts and sign-in are designed is in
[server-accounts.md](server-accounts.md).

The server has no rendering endpoint, no webhooks and no HTTP route that reads or writes the content
of a file (layers, variables, exports). Content goes over the live WebSocket session or over
[MCP](#mcp-endpoints). Importing a REST API file JSON is a file format the editor reads, not an
endpoint of this server.

## Conventions

- **Base URL.** `https://<server>` behind a reverse proxy, `http://127.0.0.1:47900` for a server
  on your own computer with the default `listen`.
- **Accounts.** Every route below except `/healthz` exists only with accounts enabled
  (`accounts = true`, or `web_dir` set). Without accounts the server serves live sessions and share
  links only. While there is no account yet, everything but `/setup`, `/api/…`, `/favicon.svg` and
  `/healthz` redirects to `/setup`.
- **`HEAD`** is answered like `GET`, without a body.
- **Cross-site `POST`.** A `POST` whose browser says another site started it (`Sec-Fetch-Site`
  other than `same-origin` or `none`) is `403`, on every route. There is no CORS: only the OAuth
  metadata documents may be read from another origin.
- **Body sizes.** A request body is at most 1 MiB; only the snapshot upload of `POST /api/v1/files`
  may be as large as a file the server keeps. A larger one is `413` with the plain text `too large`,
  on every route, before the request is looked at.
- **Headers on every answer:** `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`,
  `Cache-Control: no-store` (unless the route sets its own).

## Health and pages

| Request | Auth | What it does |
|---|---|---|
| `GET /healthz` | none | `200 ok`; any path ending in `/healthz` answers, accounts or not |
| `GET /favicon.svg` | none | the icon of the server's pages |
| `GET /setup` | none | the first-run page that makes the first account; `303 /login` once there is one |
| `POST /setup` | setup token from the server log | makes the first account (form) |
| `GET /login` | none | the sign-in page (`?next=` says where to go after it) |
| `POST /login` | email and password (form) | makes a web session cookie |
| `POST /logout` | session cookie | ends it |
| `GET /account/connections` | session cookie | the apps the account allowed |
| `POST /account/connections/revoke` | session cookie and CSRF field | ends one app's access and its MCP sessions |

With `web_dir` set, any other path is served from the web client's files to signed-in people.

## JSON API (`/api/v1`)

### Authentication

Either of:

- `Authorization: Bearer <access token>` with the scope `files`. A token without it is
  `403 insufficient_scope` (only `DELETE /api/v1/session` takes a token of any scope).
- The web session cookie. It has every scope; each request that isn't a `GET` also needs the header
  `X-CSRF: <value>` with the value `GET /api/v1/me` returns as `csrf`.

Tokens come from `POST /api/v1/session` (first-party clients) or from [OAuth](#oauth-21).

| Credential | Prefix | Lifetime |
|---|---|---|
| Web session cookie | `fcs_` | 30 days, renewed by use |
| Access token | `fct_` | 1 hour |
| Refresh token | `fcr_` | 90 days, replaced on each use |
| WebSocket ticket | `fcw_` | 60 seconds, single use |
| Authorization code | `fcc_` | 60 seconds, single use |

A new password, removing the account, *Connected apps ▸ Revoke* and `DELETE /api/v1/session` end
the credentials they concern. After `401`, renew with the refresh token; after a failed renewal
(`401 invalid_grant`), sign in again.

### Bodies and errors

Bodies are JSON objects with `Content-Type: application/json` (else `415`). Errors are:

```json
{"error": "not_found", "message": "There is no such file in your account."}
```

| Status | `error` | When |
|---|---|---|
| 400 | `bad_request` | the body isn't a JSON object, or a snapshot or picture can't be read |
| 400 | `refused` | the values are not accepted; `message` says why |
| 401 | `unauthorized` | no credential, or a wrong, expired or revoked one (with `WWW-Authenticate: Bearer error="invalid_token"` for a token) |
| 401 | `invalid_credentials` | wrong email or password |
| 401 | `invalid_grant` | the refresh token isn't valid or was used already |
| 403 | `insufficient_scope` | the token lacks the scope `files` |
| 403 | `csrf` | a cookie request without the right `X-CSRF` |
| 403 | `forbidden` | a cross-site request, or something only the file's owner may do |
| 404 | `not_found` | no such route, or a file this account has no role in (indistinguishable from a file that isn't there) |
| 405 | `method_not_allowed` | the route doesn't take this method (`Allow` header) |
| 409 | `limit_reached` | the account has as many files as it may |
| 409 | `duplicate` | the person already has that access or invitation |
| 413 | `too_large` | a cover over the limit (a body over 1 MiB is `413` in plain text, without `error`) |
| 415 | `unsupported_media_type` | not `application/json` |
| 429 | `too_many_attempts` | too many failed sign-ins or renewals |
| 500 | `server_error` | the server's log says why |

### Sign-in and account

| Request | Body | Answer |
|---|---|---|
| `POST /api/v1/session` | `{email, password, client?}` | `200` `{access_token, refresh_token, token_type: "Bearer", expires_in, account: {id, name, email, admin}}`. For first-party clients. 10 failures per address or 5 per account in 15 minutes: `429` |
| `POST /api/v1/session/refresh` | `{refresh_token}` | `200`, a new pair as above without `account`. 30 failures per address in 15 minutes: `429` |
| `DELETE /api/v1/session` | none | `204`; revokes the presented credential (a bearer token ends its whole pair) |
| `GET /api/v1/me` | none | `200` `{id, name, email, admin, csrf?}` (`csrf` for the cookie only). Accepts pending invitations for the account's address, as `GET /api/v1/files` does |
| `GET /api/v1/ws-ticket` | none | `200` `{ticket, expires_in}` for one WebSocket connection |

### Files

| Request | Body | Answer |
|---|---|---|
| `GET /api/v1/files` | none | `200` `[{id, name, bytes, updated, shared, role}]`: the account's files and those others gave it a role in, last changed first. `role` is `owner`, `edit`, `comment` or `view`; `updated` is seconds since 1970 |
| `POST /api/v1/files` | `{name?}` | `201`, the new file (empty, `Untitled` without a name). With `Content-Type: application/vnd.figcraft.snapshot` and `?name=`, the body is a document snapshot (`reissbrett_collab::message::encode`) and the file starts as that document |
| `PATCH /api/v1/files/{id}` | `{name}` | `200`, the file; renames it in the list (owner only; `404` for a member) |
| `DELETE /api/v1/files/{id}` | none | `204`; deletes it for good and disconnects whoever is in it (owner only; `404` for a member) |
| `GET /api/v1/files/{id}/cover` | `?since=<version>` | `200` `{version, png}` (base64), `{version, unchanged: true}` when `since` is current, or `{version: 0}` without a cover. Owner only |
| `POST /api/v1/files/{id}/cover` | `{png}` | `200` `{version}`; an empty `png` removes it. PNG of at most 256 KB and 1024 pixels a side (`400`, `413`). Owner only |

A cover is the small picture of a file's first page on the home screen's cards. The server never
draws one: the app that has the file open makes it and sends it.

### Folders and presence

| Request | Body | Answer |
|---|---|---|
| `GET /api/v1/folders` | none | `200` `{folders: [{id, name, parent, created, updated}], files: {file id: folder id}}`: the account's own folders and which file is in which |
| `POST /api/v1/folders` | `{name, parent?}` | `201`, the folder |
| `PATCH /api/v1/folders/{id}` | `{name?, parent?}` (`parent: null`: the top level) | `200`, the folder. `400` for a move into itself or a folder inside it |
| `DELETE /api/v1/folders/{id}` | none | `200` `{id, removed, movedFolders, movedFiles}`; `409 not_empty` for one that holds something, unless `?contents=move` |
| `GET /api/v1/presence` | none | `200` `{files: {file id: [{name, color, agent, you, editing}]}}`: who is in the account's files right now |

`PATCH /api/v1/files/{id}` with `{folder}` moves a file in the asker's folders, whatever their role;
`POST /api/v1/files` takes `folder`. Folders change no file and no one's access
([details](server.md#folders)).

### Sharing

| Request | Body | Answer |
|---|---|---|
| `GET /api/v1/files/{id}/access` | none | `200` `{file, role, can_manage, people: [{account, name, email?, role, you}], invitations: [{id, email, role, created, expires, state, delivery, resent}], mail_delivery}`. Anyone with a role may ask; only the owner sees addresses and invitations |
| `POST /api/v1/files/{id}/invitations` | `{email, role}` | `201`, the invitation. `role` is `view`, `comment` or `edit`. The server sends no email (`delivery: "not_configured"`). The account with that address accepts it with `GET /api/v1/files` or `/me`, not by signing in or over MCP |
| `PATCH /api/v1/files/{id}/invitations/{invitation}` | `{role}` | `200`, the invitation |
| `POST /api/v1/files/{id}/invitations/{invitation}/resend` | none | `200`, the invitation, renewed |
| `DELETE /api/v1/files/{id}/invitations/{invitation}` | none | `204` |
| `PATCH /api/v1/files/{id}/members/{member}` | `{role}` | `200` `{account, role}` |
| `DELETE /api/v1/files/{id}/members/{member}` | none | `204`; a member may remove themselves |

Changing access is the owner's (`403 forbidden` for a member, except to leave). See
[Sharing a file with people](server-accounts.md#sharing-a-file-with-people) for the roles.

## OAuth 2.1

For apps that act for a person, MCP clients among them. Public clients only, PKCE (`S256`) always.
Scopes: `files` (the JSON API and live sessions), `mcp` (`/mcp`), `mcp.dev` (`/mcp/dev`, read
only). `mcp.dev` is granted only when asked for by name. Errors are RFC 6749 JSON
(`{"error", "error_description"}`). Details and limits are in
[server-accounts.md](server-accounts.md#oauth-21-and-mcp).

| Request | Auth | What it does |
|---|---|---|
| `GET /.well-known/oauth-authorization-server` | none | RFC 8414 metadata |
| `GET /.well-known/oauth-protected-resource` | none | RFC 9728 metadata of `/mcp` |
| `GET /.well-known/oauth-protected-resource/mcp` | none | the same |
| `GET /.well-known/oauth-protected-resource/mcp/dev` | none | RFC 9728 metadata of `/mcp/dev` |
| `POST /oauth/register` | none | registers a public client (JSON, `201`) |
| `GET /oauth/authorize` | web session | the consent page (authorization code) |
| `POST /oauth/authorize` | web session and CSRF field | the person's Allow or Deny |
| `POST /oauth/token` | code, refresh token or device code | the token pair (form encoded) |
| `POST /oauth/device_authorization` | client `reissbrett-cli` only | starts a device sign-in |
| `GET /oauth/device` | web session | the page where the person types the code |
| `POST /oauth/device` | web session and CSRF field | the person's Allow or Deny |

## MCP endpoints

MCP's Streamable HTTP transport with JSON answers: no SSE stream. The tools are in the
[MCP reference](mcp-tools.md).

| Request | Auth | What it does |
|---|---|---|
| `POST /mcp` | bearer token with `mcp` | one JSON-RPC message (or batch); `200` with the answer, `202` for a notification |
| `GET /mcp` | none or bearer | without a token `401` with the sign-in pointer; with one `405` |
| `DELETE /mcp` | bearer token with `mcp` | `204`; the workspace stays until it has been idle |
| `POST /mcp/dev` | bearer token with `mcp.dev` or `mcp` | the read-only development profile |
| `GET /mcp/dev` | none or bearer | as `GET /mcp` |
| `DELETE /mcp/dev` | bearer token | `204` |

Headers: `Content-Type: application/json` (else `415`), an `Accept` that allows `application/json`
(else `406`), and, when sent, an `MCP-Protocol-Version` of `2025-06-18`, `2025-03-26` or
`2024-11-05` (else `400`). `Mcp-Session-Id` is returned by `initialize` and repeated, but never
required: the workspace belongs to the account and the app.

| Status | When |
|---|---|
| 401 | no token, or a wrong, expired or revoked one (`WWW-Authenticate: Bearer resource_metadata=…`) |
| 403 | a token without the needed scope (`error="insufficient_scope"`), or an `Origin` that isn't the server's |
| 413 | a request over 1 MiB (plain text `too large`) |
| 429 | more than 240 requests a minute per token (`Retry-After: 30`) |
| 503 | an earlier call is still running after 120 seconds, the workspace ended, or the server has no room for another |

Limits: 1 MiB per request, 24 MiB per answer (JSON-RPC error `-32603` beyond), four workspaces per
account, 64 in all, 30 idle minutes.
