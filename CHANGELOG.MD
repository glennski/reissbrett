# Changelog

## [0.20.1] - 2026-12-07

Version 0.20.1 makes the server's sign-in for AI apps easier on clients that don't register the way
ChatGPT does, so Claude can connect to a Reißbrett server (for example in Docker) over MCP, and makes the addresses it hands out match the
`public_url` exactly.

### Fixed
- **Claude could not connect to the server's MCP address.** Claude registers itself asking for a
  client secret and a scope of its own (`claudeai`), sends that secret to the token endpoint and
  repeats its scope when it refreshes; the server refused all three and the connection broke off.
  It now takes a registration that asks for `client_secret_post` or `client_secret_basic` (the client
  stays a public one with PKCE, and is told so), leaves out scopes it does not know instead of failing
  (the token says what was granted), ignores a secret or `Authorization: Basic` header at the token
  endpoint, and accepts the server's address as the `resource` with or without a trailing slash. A
  `GET` on `/mcp` without a token now gets the same `401` sign-in pointer as a `POST`. Apps that
  connected before, ChatGPT included, keep their access and need nothing done.
- **The server's addresses carried a port the operator never wrote.** With `public_url` set to
  `wss://reissbrett.example.com/` the server said `https://reissbrett.example.com:443` as its sign-in
  issuer, in its endpoints, in the MCP resource and in the `WWW-Authenticate` pointer. Clients compare
  these as exact text (RFC 8414 section 3.3), and a browser never writes `:443`, so a strict one could
  refuse the server and a browser's `Origin` check on `/mcp` could fail. The server now leaves out a
  port that is the scheme's own (443 for `wss://`, 80 for `ws://`) and keeps any other port; the host
  name is lower case. A client that still asks for the `:443` form as the `resource` is accepted.
  (RSB-142)
- **The server log shows where a sign-in stopped.** `event=oauth_register`, `oauth_allowed`,
  `oauth_token`, `mcp_initialize` and `mcp_token_refused` now say what each step saw.

### Known gaps
- This was written against Claude's published requirements and tested with its requests replayed;
  it was not verified against a live Claude connector. If Claude still fails, the log lines above
  say at which step.
- Claude's "client ID metadata document" way of identifying itself (an `https` address as client id)
  is not offered: Claude falls back to registering itself, which is what is fixed here.

## [0.20.0] - unreleased

Version 0.20.0 adds a font manager and a much smaller font core, a Context tab for notes next to the
design, icon libraries, keyframe animation with a timeline, Adobe XD import and a notification centre.
It also makes opening the same file in two windows safe, and fixes how frames paint their outline.
There are no release candidate sections: everything that shipped in the 0.20.0 release candidates is
listed here.

### Added
- **Share a file with people, by role or by email.** In a file of your server account the Share
  popover now shows who has access (you, the owner and everyone the owner gave a role) with the
  roles view, comment and edit. The owner changes a role or removes a person; anyone can leave. The
  server enforces the role when a person opens the file, and a role change or removal cuts an open
  connection within seconds. *Invite by email* keeps an invitation for an address with a role; it is
  accepted when an account with that address signs in (or asks for its files). Pending invitations
  can be sent again (renewed for 14 days), given another role or revoked. Commands for CLI and MCP:
  `account.access.list`, `.invite`, `.resend`, `.revoke`, `.setRole`, `.remove`; server routes under
  `/api/v1/files/{id}/access`, `/invitations` and `/members` (`docs/server-accounts.md`). (RSB-167)
- **Links to a place in a file.** *Copy link* and *Copy app link* in the Share popover, and *Copy link
  to selection* in a file of your account, make a link to the file, to the selected layers, or to the
  canvas position, and to the branch when a branch is shown; a developer option opens the Inspect
  tab. The link holds ids only, no password or code: whoever opens it must sign in with an account
  the file is shared with, and the server sends a person who is not signed in to the sign-in page and
  back to the link. The browser form is `https://host/?open=<file>&branch=…&page=…&nodes=…&view=x,y,zoom`,
  the app form `figcraft://open?server=…&file=…`; the existing join links are unchanged. Commands
  `link.make`, `link.resolve` (reads a link without opening it) and `link.open`; `collab.join` takes
  them too, and the MCP account endpoint has `resolve_link`. (RSB-164)
- **Font manager.** Text ▸ Fonts opens a window with three tabs: the fonts installed on this machine,
  the font store (Google Fonts and Noto) and your own font files, which are listed where they are and
  not copied. A download always asks first. For scripts and the automation interface:
  `font.manager`, `font.installed`, `font.search`, `font.info`, `font.add`, `font.forget`,
  `font.remove`. (RSB-112)
- **Replace a missing font.** The Missing fonts window and `font.replace` swap one family for another
  in the document. A headless run (CLI, MCP) now names
  the fonts it had to lay a file out without. (RSB-113)
- **Embed fonts in a document (optional).** `font.embed`, `font.unembed` and `font.embedded` store the
  font files a document uses inside the file, so it opens the same on a machine that lacks them.
  A font whose licence forbids embedding is not offered, the Export dialog names the embedded fonts a
  `.fig` export leaves out, and opening a file loads every embedded file of a family the machine
  lacks. (RSB-113)
- **Fonts in the browser.** The web app can load a font from Google Fonts on request, keeps it in the
  browser's cache and takes a font file you upload. (RSB-114, see Known gaps)
- **Context tab.** A new tab on the left holds Markdown notes that belong to the document: to the
  file, a page or a layer. Entries can sit on the canvas as cards, follow the layer they are bound to,
  be moved to the rail, unbound and bound again, and are saved in the native file. They work from the
  keyboard (F6 steps through the cards) and from automation: `context.add`, `context.edit`,
  `context.remove`, `context.place`, `context.bind`, `context.unbind`, `context.toRail`,
  `context.move`, `context.show`, `context.get`, `context.list`, `context.export`. An MCP client reads
  the same Markdown text the app shows. Exports to `.fig` and `.jam` leave context out and say so
  (`context.loss`). (RSB-115)
- **Icon libraries.** The Icons tab and `icons.search`, `icons.insert`, `icons.libraries`,
  `icons.download`, `icons.update`, `icons.remove` search a downloaded library (for example Phosphor)
  and insert an icon as editable vector layers at any size, colour and variant. A library is only
  downloaded after you allow it, its checksum is verified and a wrong one is refused; once installed it
  works offline and under automation roots. An icon dropped on another icon goes beside it, never
  inside it. (RSB-117)
- **Motion.** Keyframe animation for layer properties: clips with tracks, keyframes and easing
  (presets, cubic-bezier with two handles, steps). The timeline docks at the bottom (`view.motion`,
  Alt+4), the Design panel shows a diamond next to each animatable property, and a preview draws the
  document at time t without touching the real values. Commands: `motion.clip.create`,
  `motion.clip.rename`, `motion.clip.delete`, `motion.clip.duration`, `motion.clip.loop`,
  `motion.track.add`, `motion.track.remove`, `motion.keyframe.set`, `motion.keyframe.move`,
  `motion.keyframe.duplicate`, `motion.keyframe.delete`, `motion.easing.set`, `motion.list`,
  `motion.evaluate`, `motion.prune`. An export that cannot animate says so in its note and in the
  toast instead of silently writing a still. (RSB-120)
- **Adobe XD import.** `.xd` files open as editable documents: artboards, shapes, images and
  formatted text, as far as they are supported. What was left out is reported in the import report.
  Damaged or recursive archives end in a bounded error, not a crash. (RSB-121, see Known gaps)
- **Notification centre.** Messages of the session are kept in a list you can read by keyboard, copy
  and clear. A message says whether it came from the app or from automation. (RSB-122)
- **Prototype as one HTML file.** `file.exportPrototypeHtml` and the Export dialog write a standalone
  offline page with the visible frames and click areas for navigation, back and safe links; an
  interaction it cannot reproduce is reported as a warning. (RSB-116)
- **App assets in platform layouts.** Export writes iOS image sets, Android density folders and Flutter
  1x/2x/3x folders (`export --layout`, the Export dialog, `file.exportLayers`); in the browser the
  result is one ZIP. (RSB-123)
- **Text size on the canvas.** Dragging the text size handle vertically changes the font size, one
  gesture is one undo step, locked text stays as it is; F6 on the canvas moves to the Font size slider.
  (RSB-125)
- **Colour variable chip.** A click or key on a bound colour chip opens the matching picker with the
  current variable marked; one colour of a list can be switched without touching the others. A long
  variable name is shortened in the middle. (RSB-126)
- **Auto layout popover.** The auto layout settings open as a popover for the layer they were opened
  for; changing the selection, file or mode closes it. (RSB-127)
- **File changed in another window.** The window that notices a file changed under its tab offers
  reload, save anyway or save a copy. It can be checked with `ui.inspect fileConflict`. (RSB-118)
- **Privacy in the Preferences.** Preferences ▸ Privacy lists every place the app can contact: online
  sharing and the server account (`collab.craftapps.dev` unless you set another server; an empty
  address switches online sharing off), team libraries, font downloads (`cdn.jsdelivr.net` and
  `raw.githubusercontent.com`), icon libraries (`registry.npmjs.org`, desktop only) and the AI agent
  (the provider you chose). Each entry says when it is contacted and what is sent. Font downloads and
  icon library downloads have a switch that shows the real state and can turn them off again;
  anything already downloaded stays. Only your own click or key can turn a download on: no command,
  script or AI agent can. The Preferences window now scrolls, because the section made it taller than
  a small screen. (RSB-131)
- **Size report.** `cargo xtask size` and the `size-report.yml` workflow measure the desktop binaries
  and the font data in them. (RSB-108)

### Changed
- **Smaller font core.** A desktop build embeds 26 font faces (19.7 MiB) instead of 55 (45.1 MiB);
  every other family is fetched from the font store when a document needs it, after you agree.
  `REISSBRETT_EMBED_FONTS=all` embeds everything again; `docs/fonts.md` lists the core and why each
  family is in it. (RSB-113, RSB-108)
- **Figma import keeps variant bindings.** Light/dark mode variables switch the variant, sizes of
  stretched instances are kept, and the main component is followed otherwise. (RSB-124)
- **Release binaries are stripped.** The release profile sets `strip = "symbols"` on every platform.
  A backtrace shows addresses instead of function names; panic messages keep their file and line.
  (RSB-108)
- **Messages name their source.** A toast raised by automation or a server is read out with its
  origin first. (RSB-122)

### Fixed
- **Stale saves.** Two windows on the same file no longer overwrite each other: a foreign change is
  detected and a save against an old state is refused with a way out, not written silently.
  (RSB-118)
- **Paste and replace.** A pasted frame keeps its relative position when it fits, valid SVG replaces
  only the selected layers, and a failed clipboard read changes nothing and does not freeze the
  window. (RSB-128)
- **Frame outline.** A floating label now interrupts the outline of a frame without clipping, and with
  clipping the outline stays on top, in the canvas and in exports. (RSB-119)
- **`variable.bind`** refuses a field that only starts like a list item key (`fills/1`). (RSB-126)

### Known gaps
- **No email is sent.** The server has no mail delivery: an invitation is a record that waits for the
  address, and the Share popover says so. Tell the person yourself, for example with the link. A mail
  setting (SMTP) is not part of this version. (RSB-167)
- **Design links: limits.** A link for a server on this computer is refused (nobody else could open
  it). The Inspect option is honoured only in a window (a script is told `dev: true`), the link does
  not pin a revision of the file, and a file opened from its offline copy on the desktop applies the
  place once the live session is up. Copying relies on the system clipboard and cannot report a
  failure. (RSB-164)
- **Web fonts: storage limits are untested.** The browser run (Chrome, debug build) loaded a family
  from `cdn.jsdelivr.net` without a referrer, kept it across a reload without another request, took an
  uploaded font file and switched downloads off again. What happens when the browser's storage quota
  for the site is exceeded, and how the page behaves while offline, were not tried. (RSB-114)
- **XD import was never tried on a real Adobe file.** It is tested with archives built in code only,
  so a real file may import less than described. (RSB-121)
- **The effect on binary size is not measured.** Release builds were switched off while this version
  was built, so the 25.4 MiB of font data left out of the binary is computed from the files, not
  measured on a build; run `cargo xtask size` on a release build for the real numbers. (RSB-108)
- **Motion was not tried with the real mouse.** The timeline was driven by simulated input and read
  through the accessibility tree. Dragging a keyframe or an easing handle with a real mouse, contrast
  of the non-text parts and a real screen reader were not checked. (RSB-120)
- **Some tests fail on a busy machine.** `templates_tests::building_stays_within_its_time_budget` can
  miss its 3 s limit, and the file-lock tests `recovery_tests::a_lock_freed_a_moment_later_is_not_a_run_that_is_still_going`
  and `unified_files_tests::*` of `reissbrett-server` can report a folder as in use when the whole
  workspace runs in parallel on a slow machine. Each of them passes when run alone.
- **Releases are unsigned.** The macOS and Windows files are not signed or notarised.
