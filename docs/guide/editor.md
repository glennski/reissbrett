# The editor

[Documentation](../README.md) › The editor

## The window

The canvas fills the window. Everything else floats over it:

| Part | Where | What it holds |
|---|---|---|
| Top bar | top | Home and the file tabs, and at its end zoom, preview and present, export, share, people in the session, notifications and theme |
| Rail | left edge | the main menu, and the switch between the left panels |
| Left panel | left | **File** (pages and layers), **Assets**, **Icons**, **Agent** (desktop), **Context**, and **Plugins** while a plugin's panel is docked. **Variables** on the rail opens a window |
| Inspector | right | **Design** and **Prototype** tabs, or the **Inspect** view in Developer Mode; the button at the end of the tab row closes it |
| Toolbar | bottom centre | tools, Actions and the mode switch |
| Motion timeline | bottom | when opened ([motion](prototype-and-handoff.md#motion)) |

Panels are 240 points wide by default; drag their inner edge to size them from 200 to 420. Widths
and which panels are closed are remembered. In a narrow window, less urgent top-bar actions move
into a **More** menu, and when both side panels and the canvas don't fit, one panel (the right one,
unless you just opened it) folds away and comes back when there is room.

Dialogs, Preferences included, are modal: the window behind them is dimmed and takes no input, and
**Esc** closes them. Windows you work beside stay open next to the canvas: find and replace,
variables, fonts, missing fonts, keyboard shortcuts, the import report and plugin windows.

| Task | Command | Key |
|---|---|---|
| Show or hide the whole interface | View ▸ Panels ▸ Show/Hide UI | ⌘\ / Ctrl+\ |
| Minimize the panels | | ⇧⌘\ / Ctrl+Shift+\ |
| Close or open the right panel | **Collapse inspector** in its tab row, **Show inspector** at the canvas edge, or View ▸ Panels ▸ Show/Hide right sidebar | |
| Move the keyboard between toolbar, layers, canvas, properties and top bar | | F6, Shift+F6 |
| Find any command | **Actions** | ⌘K / Ctrl+K |

## Tools

The toolbar groups tools; a group with more than one opens a flyout.

| Group | Tools (key) |
|---|---|
| Move | Move (V), Hand (H), Scale (K) |
| Frame | Frame (F or A), Section (⇧S), Slice (S) |
| Shape | Rectangle (R), Line (L), Arrow (⇧L), Ellipse (O), Polygon, Star |
| Drawing | Pen (P), Pencil (⇧P), Shape builder (⇧M) |
| Text | Text (T), Text on a path |
| Comment | Comment (C); in Developer Mode also Annotation (⇧T) |

The **mode switch** at the end of the toolbar has four modes: **Draw** (the pen and pencil as
buttons of their own), **Design**, **Prototype** and **Inspect** (Developer Mode). A
[board](boards.md) has a toolbar of its own. In a file you may only view, only moving around (and,
with a comment link, commenting) is offered.

## Moving around the canvas

| Task | How |
|---|---|
| Pan | Space+drag, or the Hand tool; with nothing selected, the arrow keys |
| Zoom | ⌘/Ctrl+scroll or pinch; **=** and **-**; hold **Z** and click or drag an area |
| Zoom to fit / selection / 100% | ⇧1 / ⇧2 / ⇧0 |
| Next or previous frame | N, ⇧N |
| Next or previous page | Page Down, Page Up |

**View** switches rulers (⇧R), layout grids (⇧G), the pixel grid, outlines and pixel preview.
The canvas's background dots stay about as far apart on screen at every zoom, and those near a
moving pointer light up (**Preferences ▸ Appearance** switches the grid and the light; reduced motion
keeps them still). Guides are dragged out of the rulers. Layers snap to geometry, to other objects and to pixels
(**Preferences** in the main menu switches each); hold Ctrl (on macOS ⌃ or ⌘) while dragging to
suspend snapping.

## Selecting

| Task | How |
|---|---|
| Select | click; Shift+click adds; drag a box |
| Reach a layer inside groups and frames | ⌘/Ctrl+click, or double-click to go one level in |
| Children / parent / siblings | Enter / Shift+Enter / Tab, Shift+Tab |
| All, none, inverse | ⌘A, Esc, ⇧⌘A |
| Layers like this one | Edit ▸ Select matching layers; Edit ▸ Select all with same ▸ Fill, Stroke, Font, … |
| Without a pointer | ⌥Space (Ctrl+Space on Windows and Linux) or F8 starts a selection box for the arrow keys |

## Layers and pages

The **File** panel lists **Pages** above **Layers**.

- Add, search, reorder and rename pages there. **Object ▸ Move to page** moves a selection.
- Layers are a tree: front-most first. Drag to reorder or to move into a frame. **⌘R** or **F2**
  renames; **Object ▸ Batch rename…** renames many.
- **⇧⌘H** hides, **⇧⌘L** locks, **⌥L** collapses the tree.
- Indentation stops after three levels; a deeper row has a guide line, and its tooltip says its
  depth. A name that doesn't fit fades out: resting the pointer on it scrolls it once, or, with
  reduced motion or keyboard focus, shows it in full with its path.
- Search finds layers by name; **⌘F** (**Edit ▸ Find and replace…**) finds text across the file.
- ⌘G groups, ⇧⌘G ungroups, ⌥⌘G frames the selection.

## Context notes

The **Context** panel holds Markdown notes that travel with the document: design principles, tone of
voice, notes on a screen. A note applies to the whole document, or sits on a page as a card, free or
linked to layers. People read them; agents are told to read them before designing (`context.list`,
`context.get`).

| Task | How |
|---|---|
| Add a note | **Edit ▸ Add context entry** |
| Add a card where you are | right-click the canvas: **Add context document here**, or **Add annotation** with a layer selected |
| Link a card to a layer | drag the dot on the card's side onto the layer (again for more layers), or the card's menu ▸ **Link to selection** |
| Move a link to another layer | drag the dot at the connector's end |
| Unlink, take off the canvas, delete | the card's menu: **Unlink**, **Remove from canvas** (the note stays in the panel), **Delete** |
| Hide all cards and links | **View ▸ Context on canvas**, or **Hide context** in the Context tab |

A linked card follows its first layer, and a connector joins it to each layer it is linked to.
Hiding is a view setting: the notes stay in the file, and exports and presentations never hold them.

## Every action is a command

Menus, shortcuts, Actions, the [command line](../cli.md), the [control channel](../control-protocol.md),
[MCP](../mcp.md) and plugins run the same commands. `reissbrett-cli commands --filter align` lists
them with their parameters. All default keys: [keyboard shortcuts](shortcuts.md).
