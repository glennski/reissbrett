# Fonts

Where Reißbrett's fonts come from, which of them are inside the program, and what happens to a
document that names a font this machine lacks (RSB-113, RSB-112, RSB-108).

## Where a font comes from

| Origin | What it is | Managed in the Fonts window (Text > Fonts) |
|---|---|---|
| built-in | The core embedded in the program (below) | listed, cannot be removed |
| system | The operating system's and the user's font folders | listed |
| own | Files the user added (`font.add`), where they are | `font.forget` takes them off the list, never deletes |
| store | Families downloaded from the font store (Google Fonts, Noto) into `Reissbrett/Fonts` in the user's data folder (`~/Library/Application Support`, `%LOCALAPPDATA%`, `$XDG_DATA_HOME`) | `font.remove` deletes the files; nothing else does |
| session | Loaded for this session only (`text.loadFont`) | listed |
| in document | A font file an open document embeds, and no other copy is installed (Embedded fonts, below) | listed as "In document" |

A family a document needs and the user downloads lands in the store origin, so it is in the local font
catalog like any other installed family: `font.installed` and the Installed tab show it with its
source and licence, and it is there the next time any document names it.

## In the browser (RSB-114)

The browser build has the same Fonts window, Missing fonts window and `font.*` commands as the
desktop. What differs is where things are kept. The engine decides everything (consent, what is
fetched, the check against the catalog's size and sha256, upload checks, what is kept) in
`crates/engine/src/fonts/web.rs`, against two traits, `FontSource` (fetch) and `FontStorage` (keep);
the tests run it on every target with in-memory fakes. `apps/reissbrett-web/src/web_fonts.rs` is the
thin browser side.

| What | Where |
|---|---|
| The choice to allow downloads | `localStorage`, key `reissbrett.fonts.download-allowed` (`1`). Set by the first **Load** in the consent dialog, which is asked per file and source as on the desktop ([Consent to downloads](#consent-to-downloads)); the dialog names the hosts and says they see the IP address |
| Downloaded families and uploaded files | IndexedDB, database `reissbrett-fonts`, object store `fonts` (one record per file). Per browser and site, not per account; read back at start |
| Network | `fetch` with `mode: cors`, `credentials: omit`, `referrerPolicy: no-referrer`, only after consent and only for a family the user asked for |

- **Download.** `font.download {family}` queues the family; a file is loaded only when its size and
  sha256 match the catalog (a family is never half installed), then stored. A failed or mismatching
  download loads nothing and shows in `font.downloads` as failed; retry once online.
- **Upload.** The Add tab's "Upload font files" and `font.add {name, data}` (`data` is base64, as the
  browser's file picker hands it over) take `.ttf`, `.otf` and `.woff2` (WOFF 2 is unpacked
  in the page). The file is judged by its content, not its name; WOFF 1, collections (`.ttc`) and
  files over 64 MiB are refused with a message. The embedding permission (`fsType`) is reported as on the
  desktop (`font.info`); an upload is "Uploaded by you" in the list.
- **Remove.** `font.remove {family}` takes a downloaded or uploaded family out of the page and out of
  IndexedDB. There is no `font.forget` in the browser: it keeps no list of folders.
- **Quota.** A font is loaded into the page first and stored second. When the browser refuses to
  store it (`QuotaExceededError`), the font stays usable until the page is reloaded and a message
  says it was not kept; nothing already stored is touched. A browser that offers no IndexedDB (or
  refuses it) gets a message too.
- **Content security policy.** The server's page policy lists the two hosts under `connect-src`
  (`https://cdn.jsdelivr.net`, `https://raw.githubusercontent.com`); a static host that sends its own
  policy must allow them too ([`packaging/web/README.md`](../packaging/web/README.md)). A test checks
  the list covers every host of the catalog's URL templates.
- **Not in the browser.** The licence text and notice files of a family are not fetched or kept
  (the desktop copies them next to the font); the `REISSBRETT_EMBED_FONTS` switch does not apply (the
  web build keeps its own allow-list).
- **Status.** Written without a compiler or a browser: the engine logic has tests; the fetch, IndexedDB
  and quota behaviour in real browsers, and the size the font catalog adds to the WebAssembly
  bundle (RSB-107 limit), are not measured yet.

## The core embedded in a desktop build

A desktop build (the app and `reissbrett-cli`) embeds a small core of fonts, not every family of
craft-fonts. `crates/text/core-fonts.txt` is the one place that defines it: one row per family, the
styles kept and the reason, and the build refuses a row without a reason. A family may be in the core
for one of three reasons:

- `ui:` the app draws it without being asked: Inter (the UI font, the default of the Text tool and the
  stand-in for any font a machine lacks), the wordmark font, and one font per script whose UI language
  the app ships (Arabic, Hebrew, Georgian, Thai, Japanese, Korean), so a machine without system fonts
  shows its UI in every language.
- `fallback:` it is in the glyph fallback list (`FALLBACK_FAMILIES` in `crates/text/src/fontdb.rs`):
  Devanagari and the two symbol fonts, so text in those scripts and arrows or shortcut glyphs are drawn
  where the text's own font lacks them.
- `no-store:` the font store has no family of that name, so it could not be fetched later: the
  Liberation faces (the stand-ins for Arial, Times New Roman and Menlo) and NanumGothic (the store
  lists it as "Nanum Gothic").

Every other family of the craft-fonts manifests is left out of the binary and is listed in
`reissbrett_text::EXTERNAL_FONTS` (family, style, file size). They are Carlito, Caladea, Lato,
Merriweather, Montserrat, Nunito Sans, Open Sans, Playfair Display, Poppins, Roboto, BIZ UDMincho and
Shippori Mincho, as measured below. Chinese was never embedded by default (`REISSBRETT_EMBED_CJK`).

### What happens to a document that names a left-out family

Nothing disappears; the font is one download away.

1. Opening the file lists the family as missing, with where it comes from (`source`: Google Fonts or
   Noto), in the Missing fonts window and in `text.missingFonts`. The text is laid out and drawn in
   the stand-in font (Inter) until the font is there.
2. The window offers Download, with the user's consent as for any font (`font.download`; see
   Consent to downloads). The font is checked against the store's pinned checksum, lands in the store
   origin and the text is fitted to it. The window also offers a dropdown to replace the family by an
   installed one (`font.replace`) and Use it again to take that back exactly.
3. The font catalog is built into the program (`Index::bundled`): there is no request at start-up and
   no standing connection. A request goes out only when the user asks for a download.

`cargo test -p reissbrett-engine every_family_a_core_build_left_out_can_be_downloaded` checks that the
store knows every family the build left out, so adding a family to the exclusion without a store
entry fails a test, not a user.

### Consent to downloads

A download needs the person's yes for the **file**, the **person** (the signed-in account, else this
computer) and the **source** (Google Fonts, Noto). Before the first one the app asks, naming the
source and the hosts it connects to (jsDelivr, GitHub), with *Cancel* and *Load*; Cancel, Escape and
closing allow and fetch nothing. One yes covers the source's further fonts in that file
(`crates/engine/src/fonts/consent.rs`).

- The file is the account's or the server's file (by its id), a file on this computer (by its path)
  or a joined file. A copy or *Save as* asks again, and so does a file renamed or moved outside the
  app; renaming the document's title or the account's file doesn't. A file that was never saved has
  its consent for this run; the first save keeps it.
- It is kept in the person's preferences, never in the document.
- Only the app's dialog gives it. There is no command for it, and input injected through the control
  channel doesn't press *Load*. Agents and scripts can list permissions and take them back
  (`font.consents`, `font.revokeConsent`).
- Preferences ▸ Privacy ▸ *Manage permissions* lists them, each with *Revoke*. Revoking stops new
  requests; downloaded fonts stay (`font.remove` deletes them). With the last one gone the store's
  own download switch is turned off too, which also beats an operator's flag below.
- Fonts that are installed or already downloaded are used without any request or question.

A change to what is sent, or to whom, raises `CONSENT_VERSION`, and everyone is asked again.

### Headless, offline

`reissbrett-cli` and the MCP server have no window to ask for consent, and a Docker image has no
connection. They keep working as if the font existed: text is measured and exported in the stand-in
font, and the result says so instead of failing: `missingFonts` and `fontWarning` in the results of
`file.open`, `file.export` and the CLI's `run`, a `warning:` line on stderr for `export` and `render`.
Treat sizes and exports of such a run as approximate. Settle it with `font.replace` (a script can
start with it), or let the run fetch the real font: whoever starts it allows downloads with
`reissbrett-cli --allow-font-downloads` or `REISSBRETT_ALLOW_FONT_DOWNLOADS=1` (the variable also
reaches the MCP server and the server image; `packaging/server/docker-compose.yml` passes it
through), and `font.download` then works as it does in the app. This is the operator's consent for
that process alone and covers every file it opens: nothing is saved for the app, the user's own saved
choice there (off) still wins, and no command, script or agent can turn it on. Without a connection, build the image with
`REISSBRETT_EMBED_FONTS=all` (`--build-arg` in `packaging/server/Dockerfile`).

### Build switch

| `REISSBRETT_EMBED_FONTS` | Embeds |
|---|---|
| `core` (default, unset) | `crates/text/core-fonts.txt` |
| `all` | every family of the manifests, as before this change |

The browser build ignores the switch: it keeps its own allow-list (`REISSBRETT_WEB_FONTS`,
`REISSBRETT_EMBED_SCRIPTS`). The build prints one `cargo::warning` line with the embedded and the left
out size.
`cargo test -p reissbrett-text embedded_font_sizes -- --nocapture` prints the table per family.

## Sizes

Measured with the pinned craft-fonts checkout used by CI (`CRAFT_FONTS_DIR`), from the file sizes the
build reads (uncompressed, as embedded):

| | Faces | Bytes | MiB |
|---|---|---|---|
| Embedded in a core build | 26 | 20,638,356 | 19.7 |
| Left out of a core build | 29 | 26,625,796 | 25.4 |
| Embedded with `all` (before) | 55 | 47,264,152 | 45.1 |

The sizes of the release binaries were not measured: release builds are switched off while 0.20.0 is
developed, so the table is the embedded font bytes, not a binary size. Measure `reissbrett-cli` built
with `REISSBRETT_EMBED_FONTS=all` and with the default, side by side, when release builds are allowed.
`cargo xtask size` prints this table and the sizes of the release files; [size.md](size.md) has what
packing the core would save (8.7 MiB) and why the native build does not pack it yet.
The core is bigger than "Inter and a wordmark" because of BIZ UDPGothic (8.9 MiB), the Japanese UI
font; dropping it would leave the Japanese UI on the system's fonts, which a machine without CJK fonts
(a container) lacks. That is the main candidate if the core must shrink further.

## Embedding fonts in a document (optional)

Embedding a font file in the document is **optional and never the default**: a convenience for passing a
file on, mainly with a custom font, like "Document Fonts" in a layout app. The file format part is in
[`file-format-parity.md`](file-format-parity.md#embedded-fonts).

- **Embed:** Fonts window, Installed tab, select a family, check *Embed in document* (or `font.embed
  {families}`, also through the CLI's `run` and MCP). The window says how much larger the file gets and
  the result carries `addedBytes`. *Embed in document* is a checkbox with its state in the accessibility
  tree; the line below it is a live region, and a toast says what was done. Unchecking (or
  `font.unembed`) takes the files out again. Both are undoable.
- **Licence:** the licence question is the user's, with one limit the font sets: a font whose OS/2
  `fsType` forbids embedding, allows it only to view and print (a design file is opened to be
  edited) or only as bitmaps is **not offered**, and the window and the command say why. A font built
  into the app is not offered either (every copy has it).
- **Saving:** `file.save` writes the fonts only while the document has any (`embeddedFonts` in its result). A
  `.fig` or Penpot export cannot carry them: they are left out, with a warning and `embeddedFontsLoss`.
- **Opening:** the embedded fonts are a source for the families the machine lacks. They are used from memory:
  no download, no consent (the document's own data), and an installed font is never replaced by an embedded
  one. The Fonts window lists such a family with the source *In document*, and the Missing fonts window
  lists it under *Provided by this document* (it needs no Download). A headless run (`reissbrett-cli`, MCP)
  carries no stand-in warning for it.
- **Limits:** 64 files, 64 MiB per file and 128 MiB per document. Live sessions do not sync the files
  between peers (a peer without the font sees it as missing); that is later work.
- A family stays loaded in the running program after its document closes (like a font loaded with
  `text.loadFont`), but it still counts as missing for any document that does not embed it itself.
