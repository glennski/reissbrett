# Changelog

## [0.23.0] - unreleased

### Added
- **Documentation by task.** [One index](docs/README.md) with a path for users, agents, plugin authors, developers and server operators; a new user guide in `docs/guide/`; a page on [working with agents](docs/agents.md); and a walk from [idea to installed plugin](docs/plugins.md#from-idea-to-installed-plugin). (RSB-45)
- **Context documents on the canvas.** Drag the dot on a context card onto a layer to link it: a
  connector joins the two, the card can be linked to several layers, a link's end can be dragged to
  another layer, and the links of what you select stand out. "Add context document here" (and "Add
  annotation") in the canvas menu start one where you are. `context.bind` takes `add` and `replace`,
  `context.unbind` one `target`, `context.add` a size. RSB-54
- **Dots that answer the pointer.** The canvas dots near a moving pointer light up and fade when it
  rests. They stay still with reduced motion, and Preferences (or `pref.dotHighlight`) turns the
  light off. RSB-53
- **Hide context.** One switch (View ▸ Context on canvas, the Context tab, or
  `view.contextOnCanvas`) hides every card, annotation and connector; the documents stay in the file
  and the list, and exports and presentations never hold them. RSB-54
- **Folders for your files.** A server account's files can be arranged in folders and folders inside
  folders. Each account has its own arrangement: it changes no file, no link and no one's access, and
  deleting a folder never deletes a file (what it holds moves to the folder above). Available as
  `account.folders.*` and `account.files.move`, `reissbrett-cli files folders` and `files move`, and
  the server's MCP tools `create_folder`, `update_folder`, `delete_folder` and `move_file`. Files on
  this computer have app folders of their own (`folders.*`) that move nothing on disk. (RSB-36)
- **Folders on the home screen.** Your files and Recents show folders above the files, as cards with
  pictures of what is in them or as rows: open one and go back up with the path above it, drag files
  and folders onto a folder, or use the "…" menu to make, rename, move and delete them. Deleting a
  folder says what is in it first and never deletes a file. The search finds folders too. (RSB-36)
- **Who is in your files, live.** The server says in one answer which of your files people or their
  agents are in right now, to those with access only: several windows of one account count once,
  an agent is shown apart from a person, "editing" means a change in the last minute, and a session
  that does nothing for five minutes or loses its connection drops out. Available as
  `account.files.presence`, `reissbrett-cli files presence` and the MCP tool `list_files`. (RSB-55)
- **See who is in a file from the home screen.** Cards and rows of your account's files show the
  people and agents in them as small avatars, with names, "editing" and "AI agent" in the tooltip,
  the popup and what a screen reader reads. (RSB-55)
- **Plugins can read from your own servers (plugin API 8).** A plugin asks in its manifest; only
  you can allow a server, and give it an access token, in Plugins ▸ Manage plugins. Scripts and
  agents can look (`plugin.network.status`) and take access back (`plugin.network.revoke`), but
  never grant it. Reißbrett sends the requests itself: HTTPS only (HTTP for this computer), no
  redirects, and the plugin never sees the token, which is kept until you quit. Desktop only. (RSB-40)
- **A Periscope example plugin** that lists a server's projects and tickets in a docked panel, and a
  quickstart for your own plugins in the plugin guide. It has been run against a test server only
  and expects the small read API described there. (RSB-40)
- **Look in the libraries first.** `component.search` finds the components and variant sets of the
  enabled libraries and of this file by name, description or variant values, says which to place,
  and names the page a new one belongs on. `component.create` warns when another component has the
  name. RSB-69
- Components, variant sets, variants and instances say where they come from (`provenance`: local or
  library, key, version, update or offline status) in `get_node`, `inspect_document`,
  `component.list`, `design_context`, `dev_component` and after placing or importing one. RSB-69
- `rename_file` in the MCP server sets a file's title. RSB-37
- **Your own icon sets.** `icons.import` turns SVG files into linked vector components (safe:
  nothing they reference is loaded or run), a library publishes them, and the Icons tab's new "This
  design and libraries" source searches, previews and places them by click or drag; `icons.sets`
  lists them for agents. RSB-67
- An icon import takes several files at once or a folder of them (also by drag and drop), with
  search words, a licence or source and optional replacing of icons of the same name, in the browser
  build too (files only). The icon rows are walked with the arrow keys, and Manage libraries sits
  beside the import buttons. RSB-67
- **Material Symbols** (Apache-2.0) in the icon catalogues: outlined, rounded and sharp, each also
  filled, downloaded on request like the others. RSB-67
- On its first start the desktop app asks for your server's address and then your email and password. Wrong credentials and a server that can't be reached are told apart, and you can try again or change the address. Profiles that already have settings are not asked (RSB-31).
- A sign-in there is the same one as in Preferences: the home screen shows your account's files, and changes are kept in step with the server. It is kept for the next start; files you have open on this computer are not uploaded (RSB-32).
- **Continue without signing in** is offered on every step, also while the sign-in is running, and is remembered. You can sign in later in Preferences. The command `account.setup` reads or answers the question, and `ui.inspect` shows it as `setup` (RSB-33).

### Changed
- **Home has the same four places for everyone:** Your files, Recents, Online and Templates, also
  when connected to a server account and when not signed in (then Your files is this computer's
  files). On Templates the sidebar's field searches templates. (RSB-57)
- The editor window has its own layout and surface system on top of egui: the rail, the side panels, the motion timeline and the canvas are placed from one calculation, and the panels, toolbar, dialogs and menus share one glass material, which is opaque where there is no blurred canvas behind it. See [UI architecture](docs/ui-architecture.md). (RSB-38)
- The interface moves in one way: menus, popovers and pickers open from what opened them, dialogs and tooltips come and go softly, side panels slide in from the window's edge, and hover, press and selection share one set of short timings. Nothing bounces, closing does not delay the next click, and reduced motion turns it all off. (RSB-56)
- The general icons of the interface (tools, navigation, panels and actions) are Google's Material Symbols Rounded (Apache-2.0), drawn sharp at every size in the theme's colours. Layout, alignment and boolean marks, components and the logo are unchanged. (RSB-63)
- The editor is one page with floating parts: the icon rail, the side panels and the top bar with its tabs and actions are separate rounded surfaces, outlined and without shadows. The canvas runs behind them to the window's edges: sharp between them, blurred only inside the side panels' glass. (RSB-52, RSB-74, RSB-82)
- Zoom, Present, Export, Share, the people in a live session, notifications and theme are at the end of the top bar, with larger targets and Share as the filled button. In a narrow window the less urgent ones move into a More menu; Share stays. (RSB-52, RSB-74)
- The right panel can be closed and opened on its own, with the button at the end of its tab row, which stays at the canvas edge while the panel is closed (also View ▸ Panels ▸ Show/Hide right sidebar). (RSB-52, RSB-74)
- The icon rail is as wide as its widest label needs in your language. A label longer than it allows ends in "…", and tooltips and screen readers give it in full. (RSB-75)
- The bottom toolbar and its icons are about 8 % larger. (RSB-77)
- Menus, dropdowns and toolbar flyouts open from the edge they hang on and their rows follow in that direction, all within half a second. Opened from the keyboard or with reduced motion they are there at once. (RSB-79)
- Colour fields and closed dropdowns are pill-shaped, with the swatch and the opacity concentric inside them. (RSB-81)
- Side panels are 240 pt wide by default and can be sized from 200 to 420 pt; which panels are closed is remembered. F6 also reaches the top bar. (RSB-52)

- Downloading a font now asks first, once per file and source: the dialog names the source and the servers it connects to, and Cancel fetches nothing. It replaces the one switch that allowed downloads everywhere. Preferences ▸ Privacy lists the permissions and revokes them; downloaded fonts stay. Agents can list and revoke permissions (`font.consents`, `font.revokeConsent`) but not give one (RSB-66).
- **One name per file.** On a server, renaming a file in the list retitles its document, and
  renaming the document renames the file in the list, for everyone who can edit it. Files whose two
  names differ already keep both until the next rename. RSB-37
- Exported, downloaded and suggested file names are lowercase, with `ae oe ue ss` for umlauts and
  `ß` and `-` for spaces and punctuation; a taken name gets `-2`. The command line's exports name
  files the same way, so scripts that expect `Home.png` now get `home.png`. RSB-37
- Saving under such a name keeps the title as typed, and the home screen shows it. RSB-37
- `file.rename` refuses a blank title and returns the title. RSB-37

- **File ▸ Open recent** stays available while you are signed in to a server account, so files on this computer can still be opened without being uploaded (RSB-33).
- **A settings window that stays put.** Preferences keeps one size whatever the category holds, inside any screen, with the categories down the left (a menu in a narrow window), each category scrolling on its own under a fixed header, and settings grouped into rows that switch on a click anywhere in them. (RSB-65)
- **Round colour swatches.** Fills, strokes, effects, gradient stops, the colour picker and variable and style lists show the same round swatch, with checkers under transparency, a struck disc for no fill, a dash for mixed values, a mark on a colour bound to a variable or style, and a focus ring of its own. The picker and the other popovers are glass with rounded square and sliders, and closing the picker from the keyboard returns to the swatch that opened it. (RSB-64)
- Context cards are calmer: title and text, with Edit, the menu and the resize grip showing on the
  card under the pointer, with the keyboard or picked in the list. RSB-54
- The canvas dot grid follows the zoom: the dots stay about as far apart on screen at any
  magnification, change level softly, and are round and fainter than before. RSB-53
- The layer list is built for deep and large files: 28 pt rows, 16 pt type icons (auto layout rows
  and stacks, frames, text and main components each have their own), and indentation that stops after
  three levels with a guide line beside deeper layers. A name that doesn't fit fades out; resting the
  pointer on it scrolls that name once, or shows it in full with its path under reduced motion and on
  keyboard focus. The list no longer scrolls sideways, and each open file keeps its own open layers.
  (RSB-72)
- Dialogs, Preferences included, are modal: the window behind them is dimmed and takes no clicks or keys, the keyboard stays
  inside, and Escape closes them. Find and replace, the variables, fonts, missing fonts, keyboard
  shortcuts, import report and plugin windows stay open beside the work. (RSB-38)
- Document tabs are 220 pt wide when there is room, the title takes what the file mark, the live mark
  and the close button leave, and a file only you can open in a live session shows a padlock. (RSB-52)
- In a window too narrow for both side panels and the canvas, the right panel closes by itself and
  comes back with the room; opening it again closes the other one instead. (RSB-52)
- A narrow right panel reads in full: auto layout sizing modes move onto a row each when two columns
  would cut their names, the gap mode shows its short name, and fill and stroke hex values keep their
  room. (RSB-52)

### Fixed
- The rail's last label (Variables) no longer spills over the rounded foot of its card, the Recents place has its own clock icon, and the notifications bell and the dialogs' close buttons are named in German.
- Tab no longer stops in the top bar on the invisible areas that drag the window. (RSB-74)
- Automation: `ui.inspect {a11y: true}` answers with the screen-reader tree on the home screen, the first start and while presenting; before, it stayed `pending` there.
- Moving a linked context card in Reißbrett 0.22 during a live session no longer removes the card's further links for everyone: the server keeps them. Update the server before the apps; a 0.22 app that saves a file on its own still drops the further links (RSB-54).
- Saving a copy of a shared file under another name no longer renames the shared file (RSB-37).
- The built-in AI agent asks before it imports SVG icons from files (RSB-67).
- A plugin's waiting requests are delivered into the document they were asked in, and a plugin can't open an address outside what it asked for (RSB-40).
- The rename dialogs for server and online files no longer say the document inside keeps its own name: a server rename sets the document's title too. (RSB-45)
- The README and the maintainer notes said the app contacts no server on its own, that plugins run in the browser and that the fork's releases are not seen by its update check. The desktop app checks for updates at every start, the browser runs no plugins, and the check reads this fork's releases. (RSB-45)
- The plugin guide named the wrong module to import host functions from (`figcraft` is right) and
  said plugins run in the browser version; they don't. (RSB-40)

- Cancelling a sign-in with email and password, or disconnecting while it runs, now stops it: an answer that arrives later no longer signs you in (RSB-33).
- The search on Home lists your own files, the account's files included, instead of templates; templates are searched in their own area (RSB-46).
- Escape clears the search box of the Icons tab. RSB-67
- Downloaded fonts stay: they are kept in the user's data folder instead of the system's cache folder, which the system and cleaning tools may empty, and the fonts already downloaded move there. A damaged font file is fetched again on the next download. In the browser, Reißbrett asks to keep its storage for good and says so when the browser won't promise it (RSB-68).

## [0.22.0] - 2026-12-28

Version 0.22.0 makes a coding agent build a design the way it was drawn. Until now an agent that was
given a Reißbrett design read a layer tree too big for its client, got CSS that turned grids into
rows, and guessed the rest. It now asks what there is to build, picks the framework and styling, and
gets one screen at a time as facts, code and a picture.

The server also stops filling its memory and keeps backups of its own data. This was prepared as
0.21.2, which only got a release candidate, and is part of this version.

### Added
- **Hand a design over in pieces.** Four tools, the same in the full MCP profile and in the read-only
  development profile: `dev_overview` (screens, components with their use, flows, tokens, output
  formats), `dev_tokens` (the variables as CSS, SCSS, Tailwind, DTCG, JSON or Dart), `dev_component`
  (properties, variants, use, code) and `dev_screen` (facts, code as files, and a picture of the
  screen). They are the commands `dev.overview`, `dev.tokens`, `dev.component` and `dev.screen`, so the
  CLI and the control channel run them too. Answers stay near 60,000 bytes (`maxBytes`); a screen
  that is bigger comes as `parts` (the frames it is made of) instead of a tree cut from the top.
- **Choose the output.** `framework` and `styling` select the code: React with Tailwind (the
  default), CSS, CSS modules or SCSS modules; HTML and Vue with CSS or Tailwind; Svelte, Angular and
  Leptos; and SwiftUI, Compose, Flutter, ArkUI and Uno as approximate starting points. `dev_overview`
  says how far each goes.
- **Facts the file states.** Per screen: size, responsive context (a React and Tailwind screen is
  built mobile-first from the frame marked as its mobile version), annotations, components with
  their code connection, fonts, assets, and the prototype: what a layer does on click or hover, which
  screen it reaches, and the flows. `dev.spec` has the same as a `prototype` block per layer.
- **Documentation for integrators.** An [integration guide](docs/integration.md) says which
  interface to use and has local and remote quickstarts, sign-in and rights, design handoff, errors,
  limits and what changed since 0.21.1. A [tool reference](docs/mcp-tools.md) generated from the MCP
  server and an [HTTP reference](docs/http-api.md) are checked against the software by tests. (RSB-26)
- **Say which frames are app screens.** The Inspect tab's Implementation section, and
  `dev.setImplementation`, mark a frame or section as an app screen or as a helper that isn't to be
  built. `dev_overview`, `dev_screen` and `design_context` report it as `implementation`
  (`unmarked` where nobody said) beside the development status, and `dev_overview {skipHelpers: true}`
  leaves the helpers out. A screen reader says which of the two buttons is pressed. (RSB-30)
- **A compact design context.** `design_context {compact: true}` lists only the auto layout settings
  that take effect, variables as the values they resolve to in the modes in effect, and a component
  used more than once in `definitions`, each instance as what differs from it. `fields`, `derived`,
  `absoluteBounds`, `modes` and `aliases` choose more or less; `truncated.remaining` names the layers
  still to ask for. Without `compact` the answer is as before. (RSB-28)
- **Get a design's pictures over the connection.** `dev_assets` (command `dev.assets`), in the full
  and the read-only development profile, returns the images and SVGs of a screen as files, without
  writing anything on Reißbrett's side; `implement_design` and the code notes point to it. The
  generated web code names the raster images as these files are named and carries SVGs inline as
  data URIs. (RSB-2)
- **A handover stays on one design state.** `dev_overview`, `dev_tokens`, `dev_component`,
  `dev_screen` and `dev_assets` say the `revision` they read; with `expectRevision` a later call is
  refused, naming the revision now, if the design changed in between, and a screen's facts, code and
  picture are always of the same one. (RSB-3)
- **Export the animation.** A motion clip leaves the editor as versioned JSON, as CSS `@keyframes`
  for the class names of the generated HTML, or as an animated SVG: **Export** ▸ Animation, or
  `motion.export {format: json|css|svg, clip?, ids?, path?}` from the CLI and MCP. Position, size,
  turn, opacity, corner radius, colour and text size keep their easing; what a format cannot show is
  named in `warnings`, and a call that would animate nothing is refused. The document is not changed.
  (RSB-23)
- **GIF and video of a motion clip.** A frame of the clip is written as an animated GIF, an MP4
  (H.264) or a WebM (VP9), at a chosen frame rate, quality and size, the GIF repeating or playing
  once: **Export** ▸ Animation, or `motion.export {format: gif|mp4|webm, fps?, quality?, loop?, scale?}`.
  The window stays usable and shows the progress with a **Cancel** button. Exports too large to draw
  or encode are refused before they start. Desktop and CLI; no sound. (RSB-24)
- **Resize context cards.** A card on the canvas is resized at its right or bottom edge or its
  corner grip (with the grip focused, the arrow keys), in one undo step, and keeps the size with the
  file. CLI and MCP: `context.resize`. (RSB-6)
- **Copy prompt for a coding agent.** Edit ▸ Copy as, and the canvas context menu, put words on the
  clipboard that send an agent to these tools with the selected layer's link (`edit.copyForAgent`; it
  needs the clipboard, so it has no headless form).
- **`implement_design` takes `framework` and `styling`** and walks through tokens, components, screen,
  assets and behaviour with the new tools.
- **Edit matching layers in all variants together.** Object ▸ Edit matching layers in all variants
  (Alt+Shift+Cmd/Ctrl+M, `component.multiEditVariants`) sends an edit of a layer inside a variant to
  its counterparts in the other variants of the set, in one undo step: padding, colours, fonts,
  relative moves and typing. Only what you changed goes over; each counterpart keeps its own
  formatting and overrides. Edit ▸ Select matching layers in all variants (Q in a design file,
  `select.matchingVariants`) selects them first, to check what an edit will reach; on a board Q is
  still the sticky tool. The mode belongs to the window and is not saved, and the Design panel says
  while it is on. The variant frames themselves are not changed together, and adding, removing,
  reordering or swapping layers stays in its variant. (RSB-18)
- **A library can carry your design rules.** **Assets ▸ Libraries** now lists the file's context
  documents under the things to publish. None is checked until you check it, and the next publish
  remembers the choice. In a file that uses the library, agents get the checked documents with
  `context.list`, named with their library and version and kept apart from the file's own entries;
  they are read-only there and are not copied. Publishing again updates them, and unchecking one
  takes it back. CLI and MCP: `library.publish {context}`. (RSB-22)
- **Look at a variant before you insert it.** A click on a component set in **Assets** opens a
  preview: switch between the variants, then **Insert instance** places the one you see, or cancel
  and nothing changes. A library set with an update you have not accepted shows the copy the file
  already has, which is what gets inserted; if the components change while the preview is open, it
  closes and asks you to open it again. A new menu in the panel narrows the list to this file or
  one library, and the search now reads component descriptions as well as names. (RSB-21)
- **Copy and paste variables.** In **Local variables**, select rows and press Cmd/Ctrl+C (or choose
  Copy on a row), then Cmd/Ctrl+V, or Paste on a collection's menu, to put them into another
  collection or another file, as one undo step. Names, types, descriptions and each mode's value come
  along; modes are matched by name, and a mode without a match takes the copied default mode's value.
  A taken name gets "copy". Aliases and colour calculations are pasted as the values they show, not
  as links, and the notice after copying says so. Scopes and code syntax are not copied, and library
  collections take no paste. CLI and MCP: `variable.copy`, `variable.paste` (no system clipboard
  needed). (RSB-15)
- **Import a token file into one mode.** In **Local variables**, a mode's header menu (right-click,
  or Shift+F10 with the header focused) has **Import into this mode…**: a variables JSON or design
  tokens file fills just that mode, such as Dark, and leaves the others and the text styles alone.
  Variables are matched by name and take the file's mode of the same name, else its default mode;
  new ones are added. In an extended collection a different value becomes an override and the
  inherited value removes it. A type that does not fit is skipped and named; a name that occurs
  twice refuses the import. CLI and MCP: `variable.import {collection, mode}`. Without them the
  import is as before. In the browser, choosing a file here or with **Import…** now imports it;
  before, nothing happened. (RSB-16)
- **Paste into several frames at once.** With two or more frames selected, Paste puts a copy into each
  of them, where a paste into that one frame would put it, as one undo step. Several copied layers are
  spread over the frames in the copied order: one each when the counts match, again from the first
  when there are more frames, and the rest into the last frame when there are fewer. CLI and MCP:
  `edit.paste {targets}`. (RSB-20)
- **Check designs: find hard-coded values.** With nothing selected, the Design panel's **Check
  designs** section opens a window with every typed-in fill and stroke colour, auto layout gap and
  padding, corner radius, font size, line height, letter spacing and unstyled text of the page that
  a variable or style of this file or an enabled library holds, exact matches first, then near ones
  with their value. **Apply** binds one, **Apply to all** binds every row as one undo step; nothing
  changes until then. Escape closes the window. CLI and MCP: `variable.suggest {scope, ids}` returns the same list, also for
  the selection or the whole file. (RSB-17)
- **Find and replace lists what it found.** The window lists every match with its layer, page and
  text; a row, **Previous match** and **Next match** select and frame it, on its page. **All pages**,
  **Layer names** and a layer type say what is searched. **Replace** changes only the ticked results
  and **Replace all** every text match, each as one undo step; a layer deleted or rewritten since the
  search is left alone. CLI and MCP: `edit.findReplace` takes `scope`, `type` and `picked` and also
  returns `results`; a search without `replace` is no longer an undo step. (RSB-19)
- **A server memory report.** Every five minutes, and whenever the resident size moves by 128 MiB, the
  log gets an `event=memory` line (process size, connections and their queues, open files and
  backlogs, agent workspaces, and what the image, text and blur caches hold), plus
  `event=memory_room` and `event=memory_workspace` lines for the largest.
- **Memory settings.** `memory_budget_mb` (0: the container's limit or the machine's memory) sizes what
  a server caches; a server keeps far less than a desktop (decoded images 16 to 128 MiB, 200 undo
  steps, at most four render threads). `max_open_files_per_workspace` and `workspace_idle_leave_secs`
  as above. The packaged compose files cap the container at 3500m (`REISSBRETT_MEM_LIMIT`).
- **Server backups.** `backup_every_hours`, `backup_keep` and `backup_dir` make the server copy its
  data directory while it runs, into `reissbrett-YYYYMMDD-HHMMSS` folders, keeping the newest few. The
  Docker compose files turn it on: every 24 hours into a `/backups` volume, seven kept. A copy
  of a running server restores but may miss a file's changes since its last compaction (see *Backups*
  in `docs/server.md`), and it does not replace a copy on another disk.
- **Files nobody shows leave their live session.** A shared file in a tab that is in the background
  for two minutes is left (`collab.pause`); the server then holds nothing for it. Showing the tab
  joins again (`collab.reconnect`, now with an optional `session`), and a notice at the top says the
  file is being updated while what changed meanwhile arrives. The tab keeps the file as it was and
  shows no "connection lost"; your own changes made in between go on top, as after a lost connection.
- **The desktop app sizes its caches to the computer.** The image cache and the undo history grow with
  the installed memory (128 MiB to 1 GiB of images), instead of one fixed size for every machine.

### Changed
- **Opening a shared file again in the browser loads only what changed.** The web version keeps the
  images of live files in the browser's storage and asks the server for the ones it lacks, so a file
  full of pictures no longer downloads them every time. Kept images are checked before use; a browser
  without storage, or a server or app of an earlier version, works as before. The pictures stay in
  the browser until its site data is cleared. (RSB-25)
- **A handed-over React screen calls its components.** `dev_screen` no longer writes out every
  instance's layers: each component is one file with a props interface, the screen imports and calls
  it with the variant, texts and nested variants of that instance, and a component connected to code
  stays the project's own. What no prop can say is listed in the notes. (RSB-1)
- **Roles and instances in the handover.** Screens, components, sets, variants and instances say what
  they are and are told apart by ids; `facts.components` lists each instance with its variant,
  properties, overrides and code connection. The `implement_design` prompt and the copied agent prompt
  ask for a selected component as a component, and for a screen's components before its code. (RSB-1)
- **The Context tab manages documents.** Selecting a row no longer unfolds a text editor in the
  list. Rows show the name and where the entry sits (the start of its text on hover); under the
  list, Edit opens the editor and one button places the entry on the canvas or shows its card. Each
  row has a menu for linking and unlinking, Remove from canvas (was Return to rail), Export as
  Markdown and Delete. A file without entries says so and offers the first document. The panel's
  title is Context documents. (RSB-5)
- **One context editor, in a pop-up or in the card.** Edit in the Context tab or on a small card
  opens the editor in a pop-up; a card of at least 560×320 screen points is edited where it lies.
  Both are the same editor with the same toolbar, Markdown view, cursor and undo history. Open on
  canvas shows the entry's card, placing it first if it has none. Done or Escape close the editor,
  in the pop-up also a click outside, and the keyboard goes back to the row or card. The editor no
  longer unfolds inside the list. (RSB-7)
- **Context cards look like the design.** A card is larger (440×198 screen points until resized),
  with an icon tile, the title, where it sits, the text and an Edit button. Cards of existing files
  take the new default size at their stored position. (RSB-6)
- **The read-only development profile may render a picture.** `ui.render` without a `path` is allowed
  there, so `dev_screen` can attach a PNG; writing a file or capturing a window is still refused.
- **`design_context` points at the new tools** in its description, and names the page the layers are
  on instead of the page the workspace shows.

### Fixed
- **Screenshots of layers far apart can be read.** `screenshot {separate: true}` returns one picture
  per layer with its id and name, each at its own scale; a picture of several layers together now says
  so and gives their common bounds, and an id that is not in the file is an error. (RSB-29)
- **Galleries showed up as screens of a flow.** A click that only swaps a component's variant or
  scrolls no longer adds a screen to the flows of `dev_overview` and `dev_screen`. Overlay frames say
  `role: "overlay"`, every prototype action says what its target is, and a link defined on a main
  component now counts for the screens that place it. (RSB-9)
- **Listing commands with a file named failed.** `list_commands` and `dev_commands` now take `file`
  or `document` like the other MCP tools. The command catalogue is the same for every file, so they
  open and switch nothing. (RSB-27)
- **Grid frames were written as rows.** A frame with a grid layout is now a CSS grid with its tracks
  and gaps (and `grid-cols-[…]` in Tailwind); children keep their cell and span.
- **A layer that fills took a fixed size too.** It now states no width or height of its own along the
  axis it fills, so it follows its parent; children placed by hand get a `position: relative` parent.
- **Repeated siblings were written out every time.** Three or more identical siblings in Tailwind are
  one list.
- **Variable names.** A variable a design uses keeps its plain name and the primitive it points at
  takes the suffix, instead of `space-20-2`; image fills point at the exported asset files.
- **Images attached in the Agent panel are limited like a paste.** A file or clipboard image of
  more than 256 MB, or one that declares more than 100 megapixels, is refused with a message before
  it takes that much memory; a dropped file is no longer read whole first. (RSB-12)
- **Looking through saved versions keeps your place.** Switching from one version to another keeps
  the page, centre and zoom you are looking at (a version without that page shows one it has), and
  Back to current version returns to the page, selection, centre and zoom you came from. (RSB-14)
- **Large design systems import faster over the REST API.** Which components would end up inside
  themselves is now worked out once for the whole file instead of again for every instance. What is
  imported does not change. (RSB-13)
- **Embedded web editor: Save As and same-named tabs.** Save As now always reaches the host page
  as `saveAs: true`, also when the name did not change. Only the tab the host's file opened as (or
  the one a Save As made) saves under that name, so a second tab of the same name is a new file
  instead of silently replacing the host's, and an export never takes the host's file over. Not
  tried in a browser against a real host page. (RSB-11)
- **Mixed text styles stay mixed.** Opening a `.fig` file keeps the text and colour style each range
  of characters links to, with its size, line height, letter spacing and fill, also in scaled
  instances. Formatting at the text cursor changes only the style run the cursor is in, and a new
  colour for stacked fills keeps the other fills. (RSB-10)
- **A swapped component lost its variant in React code.** A screen that puts another variant into a
  component's swap property (a Markdown view in place of the formatted one) was written with the
  default variant. The call now names the variant and its texts. (RSB-1)
- **An overlay kept in a gallery showed the gallery as a screen.** A flow now lists the overlay
  itself, marked as a component where it is one. (RSB-9)
- **The overview of a large file was not small.** Its flows share a limit of listed screens; a flow
  that shows fewer says how many it reaches (`screenCount`), and `page` lists only that page's
  flows.
- **Component code showed layers a variant doesn't have.** A layer that only some variants have (a
  check mark, a badge, a hint) is now hidden in the others, or written hidden and shown in the
  variant that has it; a text or vector that differs between variants is one layer each. (RSB-4)
- **Mobile-first code left out what only the phone layout has.** A layer of the mobile frame alone
  (a status bar) was only named in a comment, to be added by hand, and a text or component call that
  reads differently on the phone showed the desktop one. Both are now in the code, where the mobile
  frame has them and hidden from the breakpoint. (RSB-4)
- **Mobile-first code stretched layers of a fixed size.** A 300 px illustration on the phone filled
  the whole width when desktop states that size without a cap. A layer desktop sizes the same, or one
  placed absolutely, now keeps its width on the phone. (RSB-4)
- **Layers placed inside a bordered box sat off by the border.** CSS and code output counted the
  position from inside the border, so a layer at 2 px in a frame with a 1 px stroke came out at
  3 px. It is now where the design has it. (RSB-4)
- **Saving a version of a shared file did not say it would be lost.** Versions stay with the session
  that saved them, so an agent on a server's MCP endpoint got "saved" and nothing was there later.
  The answer now says so, and `dev_changes` explains why it has no version to compare with. (RSB-4)
- **A big file no longer needs ten times its size in server memory.** A saved file holds one value per
  property of every node; read into parsed values they took about ten times their text, and the server
  held that while it opened the file and again when it saved it. The values now stay the JSON text
  they were written as and are parsed when a change is applied or merged. Measured on a 34,000-layer
  file of 181 MB: opening it peaked at 2.4 GB before and 0.45 GB now; the wire format is unchanged, so
  apps and servers of other versions still work together.
- **The memory comes back.** The server's allocator is now mimalloc and returns freed memory at once
  (the image and the systemd unit set `MIMALLOC_PURGE_DELAY=0`); a file everyone left is dropped from
  memory after a minute by a timer, not only when someone connects next; restoring a file builds it
  once instead of twice.
- **Agents do not pile up open files.** An agent workspace (MCP) keeps at most
  `max_open_files_per_workspace` (6) files open and closes the one used least recently to open
  another; a file not used for `workspace_idle_leave_secs` (300) is closed. The next call that names a
  closed file opens it again, so an agent notices nothing.
- **Near its limit the server sheds load.** From 80% of the memory it may use, the server ends the
  agent workspace nobody has asked anything of for the longest, every 30 seconds, and answers new
  workspaces with a 503 until it is below 65% again. It tells in the log (`event=memory_level`).

### Known gaps
- Svelte and Angular output is the static markup of a screen, without state or handlers; the native
  frameworks (SwiftUI, Compose, Flutter, ArkUI, Uno) are approximate.
- The picture of `dev_screen` is drawn with the file's own fonts; a server without them draws
  substitutes (the answer lists the fonts).
- **Joining again after a pause downloads the file again.** It takes the whole file as it is now, not
  only what changed; a cache of the file in the browser (so a pause costs only the difference) is not
  built yet. For a file of several hundred MB expect a wait, with the notice shown.
- **Only sessions of files a tab joined are paused.** A file you host yourself is never paused, and a
  tab shown in a second window counts as shown.
- **The memory limit guard ends agent workspaces only.** People's open files and their connections are
  never ended by it.
- **The command line (`reissbrett-cli`) keeps the desktop cache sizes.** Only the server and the
  desktop app size them.
- **macOS and FreeBSD memory detection is not tried here.** The app reads the installed memory with
  the system's own call on Windows, Linux and macOS, and `sysctl` on FreeBSD; if it can't, the fixed
  defaults stay. Only the Windows and Linux readings were built and run for this version.

## [0.21.1] - 2026-12-15

Version 0.21.1 finishes the glass look in the browser and the server image, and gives waiting a clear
face: one set of loading indicators for the whole app, and a branch list that says when it is still
on its way instead of looking empty.

### Added
- **One set of loading indicators.** A board mark (three blocks, the light rests on one and moves on),
  three dots for a line of text that is waiting, placeholder lines for text that has not arrived, a
  bar of unknown length, a status line that screen readers announce once, and a loading card. There is
  no invented percentage and nothing shimmers; with reduced motion switched on in the system the marks
  stand still. They replace the spinners and bare "…" labels in the branch menu, the account and
  server sections, the library list, the join dialogs and the agent connection settings. (RSB-183)
- **Loading card for files opened from the home screen.** Opening one of your files, a team file or a
  file by code shows the card until the file is there. After eight seconds it says the file takes
  longer and offers *Back to overview*; a failure shows the reason and *Try again*, which asks for the
  same file again. (RSB-183)
- **Agents build in view of everyone.** An AI agent that works in a shared file (one it joined over
  MCP on the server, or the app's own agent) is shown building: the design is already complete in the
  document, but on screen it appears element by element, from the outside in (a frame, then what is
  in it, then what is in that). Each element gets its own cursor and a 2 px box in the agent's
  colour that grows over it, and the element shows when its box is drawn. Every element takes a
  short time; a screen with many elements is sped up so that one top-level frame never takes longer
  than 90 seconds (Preferences ▸ AI agents ▸ *Longest build-up per screen*, 5 to 600 s;
  `pref.agentPreviewSeconds`), and an agent that builds several screens is paced per screen, not for
  the whole job. A new text shows its first few characters and types on in blocks of 3 to 5 characters; in a sped-up build
  it types faster. Layers that already existed and are changed flash their border once. Parts outside the
  visible area build up too. As soon as you click, move or edit, everything shows at once. The
  agent's client tells the server it is an agent (the word `agent-client` in its hello, optional, so
  older apps and servers keep working and show an agent's changes at once). Preferences ▸ *Preview
  agent changes* and *Show agent cursors* turn it off, and so does reduced motion.
- **Own mouse pointers.** The app now uses its own set of pointers (white edge, black body: arrow, hand, text, the resize arrows, grab, zoom and the rest) as the operating system's real cursors, instead of the system's; in the browser they are set as the canvas's CSS cursor. They are the same everywhere in the window and sit in `assets/cursor/`. The pen, eyedropper, comment, rotate and ink pointers on the canvas are still the ones the canvas draws itself.
- **Start screen in the browser.** Before the app has loaded, the page shows the board mark and a
  status line, without an external font or image. (RSB-183)

### Changed
- **Text sizes follow one scale.** Every size in the interface snaps to 11, 12, 13, 14 or 16 points, so
  neighbouring texts no longer differ by half a point.
- **One system notice for every message.** Short messages (saved, copied, a failed open), the lost
  connection and a file that changed on disk now share one card from the design (*System notices*): a
  compact rounded card (13 and 12 points) with an icon, a title, an optional second line and buttons, at the top centre of the
  canvas, 16 points from the edge, over the canvas and clear of the panels. There are six kinds
  (information, warning, error, success, progress, critical); a warning or an error tints the card,
  a critical one is solid. A card slides in from above. A message that goes by itself shows a ring
  round its icon that runs down with the time it has left, and slides out at the end; warnings and
  errors stay twice as long as a confirmation. A card that stays (a lost connection, a changed file)
  has no ring. Under *Reduce motion* it just appears, with no ring. The thin red strip across the
  canvas for a lost connection is gone, so the canvas no longer jumps when the connection drops.
  Several at once do not overlap: a bar of a mode (version preview, focus view, spotlight) comes
  first, then the connection's card, then the changed file's, then the toast. A message without a
  button lets clicks through to what is under it.
- **Follow an agent.** In the list of people in a shared file, clicking a connected AI agent follows it: the
  view goes to where it worked last, to its page when that changes, and moves along as it works
  somewhere else. An agent has no viewport of its own (its cursors are an effect of its changes), so
  the view takes the area it changed, zoomed out only when that area is bigger than the screen; the
  zoom you chose is kept otherwise. Moving the view yourself ends it, as with a person. Only
  agents that announce themselves (MCP sessions of the server and of `reissbrett-cli mcp`) are
  followed this way.
- **Pages and layers look like the right panel.** The pages list and the layers list used different sizes (11 and 13
  points), and top-level frames were set in bold. Both lists now use the right panel's sizes: 12 points
  regular for the rows and 12 points semibold for the titles, as the inspector's section headers and
  controls do, and the page rows have the same height (32) and gap (4) as the layer rows. The current
  page and a top-level frame are told apart by their fill and icon, not by weight.
- **Branch menu while branches load.** In a file in a live session the server names the branches after
  the welcome, which for a large file comes late. Until then the menu shows a status line and
  placeholder lines and claims neither "no branches" nor a count; known branches stay listed. After
  eight seconds it says it is still loading. If the connection is lost for good the menu says the list
  may be out of date and offers *Try again*. (RSB-184)

### Fixed
- **Glass panels float over the canvas in the browser and the server image.** The blurred canvas shows
  through the panels, the strips and rounded corners beside them show the canvas instead of a flat
  colour, and a panel's shadow follows its rounded corner. (RSB-172)
- **The icons of the left rail sit in the middle of what looks like the rail.** The rail and the strip between it and the first panel have the same colour, so the icons were 4 points left of the middle of that dark column. The rail now includes the strip, and the Home tab above it is as wide.
- **A panel's shadow follows its rounded corner.** The shadow beside and below a panel stopped at the square of the corner and left a light wedge with straight edges there. The corner now carries the shadow, so it fades along the curve. (RSB-172)

### Known gaps
- Export, import and save still report progress through their existing toasts and dialogs, not the
  loading card. (RSB-183)
- The branch list has no timeout of its own: a server that never sends it (one from before shared
  branches) reads as loading. (RSB-184)
- The loading indicators and the start screen are tested in the app's own tests; the browser start
  screen has not been checked in a real browser yet.
- **Own mouse pointers.** The pointers are drawn 29 px large on every screen, so on a high-resolution display they are not as sharp as they could be. In the browser they are set after each frame; this is checked to compile for WebAssembly but not yet looked at in a real browser.
- **Agent build-up.** The pace per element and the typing speed are fixed values; only the cap per top-level frame is a setting. The typing blocks are fixed lengths (3 to 5 characters), not words or syllables.
- **System notices.** Most short messages are still of the information kind, because the places that raise them do not say what kind they are yet; only the connection and file-changed cards use warning and error. Mode bars (version preview, focus view, branch, spotlight) keep their own look.

## [0.21.0] - 2026-12-09

Version 0.21.0 is the redesign of the whole interface plus the work that came with it. The shell is
neutral (Zinc greys, no cyan outside the canvas) with floating glass panels over a blurred copy of the
canvas, capsule tabs and a round tool pill, and controls fade in and out instead of switching. On top of
that: dialogs with one shared header, a timeline you can zoom, votes that close by themselves, a server
that hands out file roles, invitations and links to a place in a file, and agent connections that are
set up through commands.

### Added
- **Floating glass panels over a blurred canvas.** The side panels, the bottom toolbar, the motion
  timeline, dialogs and popovers are glass: what is under them (the canvas around the view) shows
  through as frosted colour, and a soft shadow and a hairline set them off from the page. No dark strip
  lies between a panel and the canvas any more, and the tab bar has the same room above and below the
  tabs. The blur is a downscaled copy that the canvas renders anyway, so it costs little. (RSB-172,
  RSB-181)
- **Micro-animations.** Hover, press and selection fade (80, 60 and 100 ms) across the interface, menus
  and windows grow in a little, the segmented control's highlight glides, and a cursor glow follows the
  pointer over buttons. With reduced motion switched on in the system there are no fades at all. (RSB-162,
  RSB-180)
- **Dialogs share one header.** Title on the left, a round close button on the right, 48 points high,
  no rule under it; the close button is named "Close <title>" for screen readers. Secondary buttons are
  filled, a checked box is filled. Text fields have a quiet 1 px edge (Zinc 700 on the dark theme)
  that lights up like a small lamp where the pointer comes near: the stretch of edge closest to it
  brightens and the light fades out along the edge, over about a tenth of the window's width. It
  touches only the edge, not the field. (RSB-174)
- **Votes with a time limit.** *Voting session* asks for a duration: quick (2 minutes), medium
  (15 minutes), until tomorrow, a number of minutes of your own, or no limit. The pill counts the time
  down and the vote closes by itself, keeping its results; votes after the end are refused. `board.vote
  start` takes `minutes` (1 to 10080) and reports `ends`. The vote dialogs are 360 points wide with a
  header and a close button. (RSB-175)
- **Zoom in the motion timeline.** A slider next to the transport zooms the time axis (up to 40
  times), *Fit all* shows the whole clip again, a sideways scroll pans, a pinch or Cmd or Ctrl with
  the wheel zooms around the pointer, and the axis follows the playhead while the clip plays. New
  *Go to start* button. A track's remove cross appears on hover or with the keyboard. (RSB-176)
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

- **Your files as a list or as cards.** The server-account list switches between cards and a list
  with aligned columns (name, last modified, size, state), sorts by name or last modified from the
  headers or a menu, and keeps the order and the chosen file across the switch. Cards show the cover of
  their file (its first page, whole), asked for from the server one at a time; a file without one shows
  a neutral placeholder. Server routes `GET` and `POST /api/v1/files/{id}/cover`, commands
  `account.files.cover` and `account.files.setCover`. (RSB-136)
- **Large files on a server with a storage quota.** Full snapshots travel as ordered, bounded chunks
  with a negotiated size, window and checksum; a file at its quota can be shrunk by deletions and is
  then compacted. Chunk size, shrink batch and restart cap are server settings. (RSB-138)
- **Agent models and connections.** An OpenRouter model catalog and picker (search, capability filters,
  favourites, recent, details, prices per million tokens, checks before a request), the Agent chat with
  readable history, composer and running states, agent connections configured through `agent.*`
  commands, and *Preview agent changes*: the canvas builds an agent's change up element by
  element, each in a box in the agent's colour (Preferences ▸ AI agents, `pref.agentPreview`). (RSB-129, RSB-150, RSB-151)
- **Read-only development MCP.** `reissbrett-cli mcp --dev` and the server's `/mcp/dev` endpoint give
  an AI app a read-only profile with explicit file and branch targets, and Dev Mode hands over a
  structured target, spec, preview and list of changes (`dev.target`, `dev.spec`, `dev.preview`,
  `dev.changes`). (RSB-165, RSB-166, RSB-168, RSB-169)
- **Preferences in categories, dot grid, constraints.** Preferences are tabs by category in the
  window's title bar, the design canvas can show a faint dot grid (Preferences ▸ Show dot grid), and
  the Position section has a constraints diagram with labelled Horizontal and Vertical selectors.
  (RSB-133, RSB-134, RSB-135, RSB-137)
- **Variables and libraries.** The variables table has fixed name and value columns, a toolbar above it
  (search, order menu, Create variable) and a drag handle with an insertion line to reorder; library
  usage shows layers and instances, files, insertions and detachments in labelled columns. (RSB-147,
  RSB-148)
- **Export and inspector.** JPG quality as a coupled slider and number field, a CMYK note saying no
  profile is embedded, an *Export prototype as HTML* dialog that names what the file leaves out, and
  visual controls for corner radii, stroke position, caps and joins. (RSB-141, RSB-156, RSB-157, RSB-158)
- **Context, comments, Dev Mode.** Context fields edit formatted or as Markdown without loss, comments
  and the Share dialog use the shared controls with honest view-only and copy states (and *Copy file
  ID*), Dev Mode has an annotation button, a 360 point inspector and a restyled compare dialog.
  (RSB-149, RSB-155, RSB-159)
- **Window dialogs on the shared controls.** Fonts, download consent, rename, colour profile, the
  shortcuts dialog (load and save: `pref.shortcutsExport`, `pref.shortcutsImport`), the Actions palette
  and the plugin manager. (RSB-152, RSB-153, RSB-154)
- **Boards.** A vote can ask a question of up to 200 characters, and new shapes: queue, file, folder,
  multiple documents, shield, summing junction and OR. (RSB-160)
- **Components.** Component states follow the design (description first, an *Add property* type menu,
  *Add variant* under a selected variant). (RSB-146)

### Changed
- **Neutral accent.** The interface's greys are Tailwind Zinc 50 to 950, selections, the text cursor,
  drop lines, file marks and unread dots are neutral. Cyan stays on the canvas (selection outlines,
  handles). The timeline is violet. (RSB-139, RSB-173)
- **New shell.** An outer top bar and rail, a rounded inner workspace, capsule document tabs, a round
  rail indicator, Home as the widened rail, layer rows of 36 points, a tool pill with round tools,
  menus and context menus as rounded surfaces with 28 point rows, controls 28 points high with radius
  8. (RSB-140, RSB-144, RSB-145)

- **Smaller design-audit changes.** The zoom menu offers *Zoom to previous frame* and *Zoom to next
  frame*; a selection of mixed layers says "3 layers" instead of "Mixed"; *Create variable* is a
  filled button; in a context entry the Markdown view comes first, *Place on canvas* is a neutral
  button and the selected row is inset and rounded instead of a block across the list. The preference
  tabs, the HTML export dialog and the agent texts now have German texts. (RSB-177, RSB-178, RSB-179)

### Fixed
- **Right panel spacing.** Under the Layout section, the page section (background, colour profile,
  local variables) and the local styles, a field or row no longer touches the divider below it.
  (RSB-182)

### Known gaps
- **Dialogs are not all redesigned.** Preferences, the Local variables window and a few others keep
  their own title bars or sizes. Dialogs can be dragged from anywhere in them, not only from the
  header. Escape closes only the dialogs that listed it before.
- **Blur only where the canvas reaches.** The frosted copy covers the canvas around the view; beyond it
  a surface shows the plain page colour. The canvas itself still ends at a panel's edge.
- **Field edges.** The resting 1 px edge of a text field on the dark theme (Zinc 700) is under the 3:1
  contrast WCAG asks of controls; the pointer's light lifts it only near the pointer, and the light
  does nothing for a keyboard user (the focus ring does). The light theme meets 3:1. (RSB-174)
- **Votes.** The end time is the starter's clock; a peer with a skewed clock ends or refuses early or
  late. In a live session every editor tries once to end a vote that ran out, so a rare race can keep
  the results twice. Opening a file whose timed vote ran out while it was closed ends the vote.
- **Board redesign unfinished.** The running pill is not the 400 by 36 design with a countdown only,
  there is no *Vote* button at the top right, and the sticky, connector, selection bar and mind map
  node styles of the audit are not applied. (RSB-175)
- **Motion panel.** No separate *Add track* button (a keyframe on the active track is added with *Add
  keyframe*); the timeline's zoom and pan were checked only by looking at the window, not with a
  recorded session or a touch screen. (RSB-176)
- **Motion of the interface** was checked by screenshots of the end states and by tests of the fade
  maths, not by a screen recording, and there are no close animations. (RSB-180)
- **Not yet done from the design audit (planned for 0.21.1).** The audit tickets are only partly
  done, and these parts are open: the inspector head (layer name, copy link and menu instead of the
  cut-off type menu), *Selection colors* after *Appearance*, the 240 point right panel, the variables
  table's swatch column, `#` before a colour value, the default mode name and the *Manual* order label,
  and the variables window clamped to the canvas (RSB-177); the AI welcome state without a model, the
  model picker from the composer, the agents panel with *Pause all* and the task on an agent's cursor,
  the Dev Mode head with its MCP card and the *Specs*, *Behaviour* and *Changes* views, a full-width
  *Place on canvas*, and fewer shortcut groups (RSB-178); and the preferences window in the design's
  size with five tabs, group cards and descriptions, the Share popover without a server session, version
  history sections, and the paths in *Open files* on Home (RSB-179). The audit's menu changes (no
  *Plugins* entry, a search capsule instead of *Actions…*, no agent items in the context menu) and the
  macOS arrange and mask shortcuts are not changed: they alter behaviour and wait for a decision.
- **No email is sent.** The server has no mail delivery: an invitation is a record that waits for the
  address, and the Share popover says so. Tell the person yourself, for example with the link. A mail
  setting (SMTP) is not part of this version. (RSB-167)
- **Design links: limits.** A link for a server on this computer is refused (nobody else could open
  it). The Inspect option is honoured only in a window (a script is told `dev: true`), the link does
  not pin a revision of the file, and a file opened from its offline copy on the desktop applies the
  place once the live session is up. Copying relies on the system clipboard and cannot report a
  failure. (RSB-164)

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
