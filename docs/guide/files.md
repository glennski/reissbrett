# Files

[Documentation](../README.md) › Files

A Reißbrett file holds one document: pages, layers, components, styles, variables, comments and
versions. There is no separate "project": the file is the unit you name, share and export.

## Home and tabs

**Home** (the button left of the tabs) is where files are opened. Its sidebar has a search field and
the same four areas whether you are signed in to a server account or not:

| Area | Signed out | Signed in to an account |
|---|---|---|
| **Your files** | the files on this computer you have opened or filed, in your folders; **New file** and **Open file…** | the account's files, in its folders; **New file** and, on the desktop, **Import a file from this computer…** |
| **Recents** | the newest files opened on this computer, cards for a new design file, a new board and opening a file, and **Join with a code** | what was opened on this computer |
| **Online** | files you shared without an account, and your team's list ([working together](collaboration.md)) | the same |
| **Templates** | eight starter files; the search field searches templates here | the same |

Signed out, Home opens on **Recents**; signed in, on **Your files**. Outside Templates, **Search
files** looks through your own files and finds folders too.

Every open file has a tab. **Ctrl+Tab** and **Ctrl+Shift+Tab** move between tabs; **⌘W** (Ctrl+W)
closes one.

## New, open, save

| Task | Menu | Key |
|---|---|---|
| New design file | File ▸ New design file | ⌘N / Ctrl+N |
| New board ([boards](boards.md)) | File ▸ New board | |
| Start from a template | File ▸ New from template… | |
| Open | File ▸ Open… | ⌘O / Ctrl+O |
| Open a recent file | File ▸ Open recent | |
| Save | File ▸ Save | ⌘S / Ctrl+S |
| Save as | File ▸ Save as… | ⇧⌘S / Ctrl+Shift+S |
| Save a copy and keep working on this one | File ▸ Save a copy… | |
| Duplicate as a new document | File ▸ Duplicate | |
| Go back to what is saved | File ▸ Revert to saved | |

You can also drop a file on the window. The native format is `.figcraft`, a zip archive with the
document and its images. It is the same format FigCraft uses.

**Preferences ▸ General ▸ Save files automatically** writes files that are already saved again
shortly after a change (desktop).

### Recovery

While the desktop app runs, every document with unsaved changes is copied in the background to a
recovery folder in the app's settings, at most every ten seconds. After a crash, a forced quit or a
power cut, the copies open again as unsaved documents at the next start. Closing the app normally
removes them. In the browser, a page that stops keeps unsaved files in the browser's local storage
for the next visit.

## Names

A file has **one name: its title**. Tabs, Home, lists and exports all start from it.

- **Rename** it with **File ▸ Rename** (`file.rename`). The title is kept exactly as you type it,
  spaces, capitals and umlauts included. Renaming changes no file on disk and no IDs or links.
- In a server account, renaming the file in the list retitles the document, and retitling the
  document renames it in the list, for everyone who can edit it.
- **Save as** under a different file name takes that name as the new title. Saving under the name
  Reißbrett suggests keeps the title.

### File names of exports and downloads

Exports, downloads and suggested file names are derived from the title or layer name:

- lowercase; `ä ö ü ß` become `ae oe ue ss`
- every run of other characters that aren't letters, digits, `_` or `.` becomes one `-`
- no `-` or `.` at either end, at most 100 characters
- never empty (`untitled`), and Windows device names get a leading `_`
- a name that is taken gets `-2`, `-3`, …

| Title | File name |
|---|---|
| `Mein Projekt` | `mein-projekt` |
| `Übung & Größe 1` | `uebung-groesse-1` |
| `Startseite / Desktop` | `startseite-desktop` |

A `/` in a layer name still creates a folder when you export the layer's assets
(`icons/close` becomes `icons/close.png`).

## Import

**File ▸ Open…** opens a file as its own document. **File ▸ Import from file…** adds its content to
the current one. **File ▸ Place image…** (⇧⌘K / Ctrl+Shift+K) puts an image on the canvas.

| Format | Notes |
|---|---|
| `.figcraft` | native |
| `.fig`, `.jam` | best effort; check the result |
| `.sketch`, `.xd` | best effort; the import reports what it left out |
| `.penpot` | [Penpot files](../penpot.md) |
| `.json` | the file JSON of the public REST API of other design software, with variables and images |
| SVG | becomes editable vectors |
| PNG, JPG, WebP, GIF, BMP, TIFF, HEIC, camera raw | as images |

The browser build doesn't read Sketch or Penpot files and keeps fewer image formats
([web build](../../packaging/web/README.md#file-and-image-formats)). What exactly survives an import
is listed in the [file format comparison](../file-format-parity.md).

## Export

1. Select layers or frames.
2. In the **Design** panel, **Export** ▸ **+**, choose format, size (`2x`, `512w`, `512h`) and a
   suffix.
3. **File ▸ Export…** (⇧⌘E / Ctrl+Shift+E).

| Format | Notes |
|---|---|
| PNG, JPG, WebP | at any size |
| SVG | text outlined or kept as text |
| PDF | one page per frame; **File ▸ Export frames to PDF…** takes every top-level frame of the current page |
| XML | Android Vector Drawable |
| `.fig` | experimental, the whole file; [limits](../file-format-parity.md#export-to-fig-experimental) |
| `.penpot` | the whole file |
| HTML | **File ▸ Export prototype as HTML…**: the prototype as one page to open offline |

**Edit ▸ Copy as** puts text, CSS, SVG, PNG, a link to the selection or a prompt for a coding agent
on the clipboard. The same exports run without a window: [command line](../cli.md).

## Folders

Folders arrange a list of files. They never move, rename or delete anything on disk or change who can
open a file.

**Your files** and **Recents** show folders above the files, as cards with pictures of what is in
them or as rows.

| Task | How |
|---|---|
| Make a folder | **New folder**, or **New folder inside…** in a folder's **…** menu |
| Open one, and go back up | open its card or row; use the path above it |
| Move a file or folder | drag it onto a folder or a step of the path, or **…** ▸ **Move to…** / **Move to folder…** |
| Rename or delete | the folder's **…** menu, also on right-click |

Folders can sit inside folders, up to 32 deep. Deleting one that holds something says what is in it
first, moves that to the folder above and deletes no file.

There are two trees: the **files on this computer** (kept in the app's preferences) and the files of
a **server account** (the server keeps your own tree, which other people don't see; it needs a
0.23.0 server).

| Tree | Commands | Command line |
|---|---|---|
| This computer | `folders.*` | |
| Server account | `account.folders.*`, `account.files.move` | `reissbrett-cli files folders …`, `files move` |

The server's MCP endpoint has `create_folder`, `update_folder`, `delete_folder` and `move_file`.
Parameters: [server, "Folders"](../server.md#folders).
