# UI architecture

How the editor's window is put together in `crates/ui-egui`, and what it costs.

## Decision

The interface stays on egui and eframe, with a thin shell of its own on top (0.23.0, RSB-38).
Replacing the toolkit would rewrite every panel for no gain the design asks for: what the design
needs (floating panes over one canvas, shared glass materials, motion, panels that move between
containers) is layout and painting, and egui allows both once its side panels are out of the way.

Before 0.23.0 the window was a stack of egui side panels: the rail, three empty "gutter" panels
around the workspace, the two side panels with margins that differed by side, the timeline and a
central panel. Where something ended up depended on the order of those calls, and floating panes
needed their shadow painted a second time from a list kept in the frame function. Panel bodies were
tied to the egui panel that hosted them.

## The layers

| Part | Where | What it does |
|---|---|---|
| Layout | `shell/layout.rs` | A pure function from the window and what is open to the rectangles of rail, panels, dock and canvas. |
| Shell | `shell.rs` | Draws one frame in those rectangles: rail, panels, dock, canvas with its toolbar, then the floating outlines and the panels' resize edges. |
| Top bar | `tabs.rs`, `topbar.rs` | One rounded, opaque panel docked at the top, over the canvas: Home and the file tabs, and the global actions at its end. |
| Panels | `shell/panel.rs` | `Panel` (accessibility region, name, body) is what is shown; `side` and `pane` are the containers; `column` is a clipped child `Ui`; `resize_edge` sizes a panel. |
| Surfaces | `surface.rs` | The glass materials (`Panel`, `Toolbar`, `Dialog`): blurred canvas and tint, or the tint opaque without a blurred image. |
| Overlays | `popover.rs`, `panels/right/menu.rs`, `dialogs.rs` | Anchored panels (`Popover`), menus (`menu_popup`, `context_popup`), modal dialogs (`DialogExt::show_dialog`) and tool windows (`DialogExt::show_tool`); questions asked in the middle of another action use `egui::Modal`. How they come and go is `motion.rs`, below. |

## The floating workspace

(0.23.0, RSB-52, RSB-74, RSB-82.) There is no framed workspace and no gutter strip: the canvas is
painted over the whole window, and the top bar, rail and panels are outlined surfaces on it without
a shadow. Its image shows sharp between them and blurred only inside the glass of the panels; no
coarser copy of the document is laid into the gaps. `canvas::show` puts the image into the place
`tabs.rs` reserves under everything else (`CanvasState::backdrop`). The rail is a card as high as
what it holds and as wide as its widest label needs (56 to 112 pt, `layers::rail_width`); the side
panels are floating surfaces 8 pt from the window's edges. `Layout::canvas` is the area between
them, and the only one the document is fitted to, zoomed in, hit-tested and ruled in: fitting puts
nothing behind a panel, and what is panned there stays in sight behind it. The toolbar is centred in
that area, 20 pt above the window's bottom edge.

- Panels are anchored. Their facing edge resizes them: 240 pt by default, 200 to 420, and narrower
  than asked where the canvas would get less than 480 pt (`fit_panels`). Widths and which panels
  are closed are kept in the preferences (main window, not while the window is narrow).
- Without room for both panels at 200 pt and the canvas's 480, one folds away (the inspector,
  unless it is the one just opened) and comes back with the room. A folded panel is not kept as
  closed in the preferences (`fold_panels`).
- The layers side closes from the rail or `view.leftSidebar`; the inspector from the toggle in its
  tab row (at the canvas's edge while it is closed, in the strip of a narrow window) or
  `view.rightSidebar`. Asking for one of the inspector's tabs opens it. Minimize
  and Hide UI work as before.
- Zoom, Present and Preview, Export, Share, presence, notifications and theme are in the top bar
  and nowhere else. Presence shows only with a live session or an agent at work. When the bar is
  short of room, theme, notifications, presence, export, preview and zoom move, in that order, into
  its More menu; Share stays (`topbar::fit`).
- The top bar is a keyboard region (F6 after the properties panel; `ui.set focusRegion topbar`).
  A press on it leaves the keyboard where it was.

### Order and input

Drawing order is also the order of the keyboard: top bar, rail, start-side panel, end-side panel,
timeline, canvas, toolbar. All of these are on egui's background layer and do not overlap, so a press reaches
exactly one. Above them, by `egui::Order`: dialogs are `Middle` (egui windows), menus and popovers
`Foreground`, tooltips `Tooltip`. `egui::Modal` and `show_dialog` block everything under them: the
pointer, the keyboard's focus and the editor's shortcuts (`dialogs::modal_up`), with Escape closing.
`show_tool` blocks nothing, for windows used beside the canvas (find and replace, variables, fonts,
keyboard shortcuts, the import report, plugin windows). Preferences draws itself and is modal the same way. Windows drawn without these helpers (Local
variables, Check designs, the branch review, Compare changes) block nothing.

A panel that is drawn before the canvas lays its glass over what the canvas published in the
previous frame (`canvas::publish_frost`); a surface drawn after it gets the current one. The image
is blurred once per canvas render, never once per surface.

## Extending it

- A panel: add a `Panel` (region, translated name, `fn(&mut FigApp, &mut Ui)`). The body must use
  only the `Ui` it is given, never a screen position, so any container can show it.
- A container: add its rectangle to `layout::Input` and `Layout`, solve it in `solve`, and draw it
  with `panel::pane` or `panel::column`.
- A surface: paint `surface::fill(ctx, rect, radius, material)` under the contents; shadow and
  outline belong to the kind of surface, not to the material.
- Plugin windows use the same popover and dialog helpers, so they inherit the materials.

## Motion

`motion.rs` is the one place for the interface's durations, curves, transitions and transforms
(0.23.0, RSB-56). The Motion timeline of a document is a different thing and does not use it.

| Token | In | Out | Used by |
|---|---|---|---|
| `IMMEDIATE_MS` | 0 | 0 | Selection, direct manipulation, resize, drag. |
| `Timing::PRESS` | 60 | 90 | Press feedback. |
| `Timing::HOVER` | 90 | 90 | Hover and focus washes. |
| `Timing::CHIP` | 120 | 90 | Chips, tabs, segmented indicators, chevrons, sections. |
| `Timing::TOOLTIP` | 100 | 80 | Tooltips: 4 pt travel. |
| `Timing::MENU` | 220 | 100 | Menus, flyouts, popovers, pickers: open from the anchor edge, unscaled; rows follow. |
| `Timing::DIALOG` | 180 | 120 | Dialog windows: scale 0.98. Blocking dialogs fade only. |
| `Timing::PANEL` | 200 | 160 | Side panels and the dock: 16 pt from the window's edge. |

Entering runs on `cubic-bezier(0.2, 0, 0, 1)`, leaving on `(0.4, 0, 1, 1)`, moving on
`(0.2, 0, 0, 1)`. Nothing is longer than `MAX_MS` (240) and nothing overshoots, with one exception:
a menu's surface opens in 220 ms (`MENU_REVEAL_MS`) and its rows then fade in from the anchor edge
(`anim::menu_row_in`), all of it within 500 ms (RSB-79). A menu opened from the keyboard is there at
once.

### Using it

- A value that changes with a state: `motion::value(ctx, id, target, timing)`, or
  `motion::presence(ctx, id, on, timing)` for 0 to 1. The first sight of an id is at its target; a
  new target goes on from the value shown; frames are asked for only while it moves.
- A widget wash, hover, press or selection: the helpers in `anim.rs`, which use the above.
- A new menu, popover or popup: nothing to do when it goes through `Popover`, `menu_popup`,
  `context_popup`, `combo_menu` or `show_dialog`. An `egui::Area` or `egui::Popup` of its own calls
  `motion::menu(&response)` right after it drew, `egui::Modal` calls `motion::modal`, and
  `motion::overlay` takes an explicit `Kind` and `Pivot`. Each only needs to be drawn in a layer of
  its own. Tooltips need nothing.
- A plugin's panel or window uses the same containers, so it gets the same motion.

An overlay comes with its transform on its layer, so hit testing follows what is seen. Once its code
stops drawing it, a picture of its last frame fades out; the picture takes no input, so closing is
as quick as before. With reduced motion (the system setting or Preferences) and when the window
loses focus, everything is at its end at once.

Travel, scale and leaving pictures happen only in a window someone looks at: the hosting app calls
`motion::enable` once (the desktop app through `framework::install`, the web app beside it). An
offscreen context, as the tests and the headless renderer use, shows overlays and panels at rest; a
test of motion switches it on itself.

### What moves, and what does not

Moved onto the shared tokens: hover, press, focus and selection washes, chevrons and sections,
tabs, menu rows, tooltips, menus and submenus, the command palette, toolbar flyouts, popovers and
pickers, comment popups, dialogs, side panels and the dock. Unchanged: the canvas, which takes its
new size at once when a panel comes or goes; the loading indicator; notice cards and content growing
in, which keep their own sequence and curve on the same reduced-motion switch; egui's combo boxes and the presenter's own menus,
which keep egui's fade.

## Icons

`icons::Icon` is the one registry: every icon of the interface has a name there, and callers paint
it into a rectangle (12, 16, 20 or 24 points) in the theme colour of the state shown.
`icons::button` adds the hit area, the pressed, hovered and selected looks and the accessible name.

The general icons are Material Symbols Rounded (0.23.0, RSB-63): the upstream SVG files, pinned by
commit, in `assets/icons/material-symbols/` with their Apache-2.0 licence (provenance in
`ATTRIBUTION.md`). `icons/material.rs` maps names to files; a symbol is rasterized once per pixel
size into a mask and tinted. SVG files were chosen over the variable font: the 62 in use are about
31 KB of source in the binary, the font is several megabytes, and nothing is fetched at run time.
The mapping follows the 0.23 design: shape, frame, text and image tools and layers use symbols too.
Layout, alignment and boolean marks, sections, slices, components, the logo, window buttons and the
single variable mark stay drawn in code, as their meaning is Reißbrett's own. A mark inside a
checkbox is drawn (`icons::paint_drawn`), so it stays crisp at that size. To add one, put the file
next to the others, add a line to the map and, if it is a new name, to `icons!`.

This departs from "icons are drawn in code" in `AGENTS.md`, by the decision in RSB-63.

## What has moved, and what has not

On the shell: the editor window (rail, side panels, timeline, canvas, toolbar). The home screen,
the presenter, view-only windows and the top bar (`egui::Panel::top`) lay themselves out; the
auto-hidden rail and the toolbar flyouts are egui areas placed by their own code. Some popups
(the command palette, the main menu tree, the context editor, toolbar flyouts) paint the dialog
tint without a blurred image, as before.

## Performance

Method: `cargo xtask bench 1000,10000` runs `perf_ui_frames` in release: the whole editor in a
headless egui context at 1440 by 900 points, 2x scale, `frames` passes per scene. It times the UI
pass and tessellation, counts vertices and texture uploads and whether the pass asked for another
frame. It does not measure the GPU, the platform layer or presentation, and it is run without the
optional fonts, so absolute times are lower bounds for a real window; compare runs with each other
only. The machine of the numbers below is an Intel i7-9750H with 16 GB RAM.

Scenes at 1920 by 1080, 60 frames each, UI pass plus its peak, in ms, on the 0.22 layout before
the change:

| scene, 1,000 layers | mean before | p95 before | max before | tessellate before | vertices before |
|---|---|---|---|---|---|
| idle | 0.44 | 0.49 | 0.53 | 0.16 | 10985 |
| idle, one layer selected | 0.74 | 0.86 | 1.35 | 0.27 | 18869 |
| hover the canvas | 0.84 | 1.07 | 1.28 | 0.29 | 19037 |
| zoom the canvas | 1.30 | 1.88 | 2.96 | 0.34 | 18905 |
| change the selection | 1.29 | 1.78 | 2.22 | 0.35 | 18921 |
| resize the Design panel | 0.99 | 1.17 | 1.40 | 0.39 | 19373 |
| context menu open | 0.89 | 1.14 | 1.17 | 0.35 | 21489 |
| Preferences open | 0.72 | 0.76 | 0.84 | 0.30 | 20961 |
| colour picker open | 0.93 | 1.02 | 1.32 | 0.49 | 25259 |
| motion timeline open | 0.75 | 0.89 | 0.91 | 0.32 | 21033 |

| scene, 10,000 layers | mean before | p95 before | max before | tessellate before | vertices before |
|---|---|---|---|---|---|
| idle | 0.66 | 0.75 | 0.76 | 0.23 | 17425 |
| idle, one layer selected | 0.95 | 1.06 | 1.15 | 0.34 | 25017 |
| hover the canvas | 2.10 | 2.90 | 4.04 | 0.46 | 25033 |
| zoom the canvas | 5.84 | 8.98 | 13.79 | 0.68 | 25045 |
| change the selection | 2.79 | 4.25 | 5.14 | 0.45 | 25069 |
| resize the Design panel | 1.16 | 1.32 | 2.19 | 0.38 | 25081 |
| context menu open | 1.21 | 1.41 | 2.88 | 0.41 | 27265 |
| Preferences open | 0.96 | 1.03 | 1.25 | 0.35 | 26669 |
| colour picker open | 0.97 | 1.14 | 1.21 | 0.45 | 30967 |
| motion timeline open | 0.95 | 1.09 | 1.10 | 0.36 | 26061 |

The canvas renders on its own thread (about 15 to 17 ms per render for these files), so it does not
add to the UI pass. The idle scenes upload no textures and ask for no further frame. Zooming and
changing the selection upload the new canvas image (up to 61 MiB over 60 frames at 10,000 layers).
The layers list only builds the rows in view; the Assets panel with 2,000 components costs about
20 ms on its first frame (thumbnails) and 5 ms afterwards, the largest single cost measured, and is
not changed here.

After all of the 0.23.0 shell work (layout and surfaces, motion, symbols, floating workspace), the
same harness on the same machine, now with motion switched on. Each cell is before / after, in ms
and vertices.

| scene, 1,000 layers | mean | p95 | max | tessellate | vertices |
|---|---|---|---|---|---|
| idle | 0.44 / 0.43 | 0.49 / 0.46 | 0.53 / 0.58 | 0.16 / 0.13 | 10985 / 9062 |
| idle, one layer selected | 0.74 / 0.75 | 0.86 / 0.79 | 1.35 / 0.82 | 0.27 / 0.26 | 18869 / 17174 |
| hover the canvas | 0.84 / 0.81 | 1.07 / 0.88 | 1.28 / 0.95 | 0.29 / 0.26 | 19037 / 17342 |
| zoom the canvas | 1.30 / 1.38 | 1.88 / 1.92 | 2.96 / 2.95 | 0.34 / 0.33 | 18905 / 17210 |
| change the selection | 1.29 / 1.02 | 1.78 / 1.42 | 2.22 / 1.76 | 0.35 / 0.24 | 18921 / 17194 |
| resize the Design panel | 0.99 / 0.81 | 1.17 / 0.86 | 1.40 / 0.90 | 0.39 / 0.25 | 19373 / 16494 |
| context menu open | 0.89 / 0.90 | 1.14 / 0.96 | 1.17 / 1.02 | 0.35 / 0.31 | 21489 / 18442 |
| Preferences open | 0.72 / 0.82 | 0.76 / 0.88 | 0.84 / 0.95 | 0.30 / 0.30 | 20961 / 17914 |
| colour picker open | 0.93 / 0.81 | 1.02 / 0.85 | 1.32 / 0.88 | 0.49 / 0.37 | 25259 / 22212 |
| motion timeline open | 0.75 / 0.75 | 0.89 / 0.81 | 0.91 / 0.91 | 0.32 / 0.28 | 21033 / 18354 |

| scene, 10,000 layers | mean | p95 | max | tessellate | vertices |
|---|---|---|---|---|---|
| idle | 0.66 / 0.65 | 0.75 / 0.66 | 0.76 / 0.75 | 0.23 / 0.19 | 17425 / 15402 |
| idle, one layer selected | 0.95 / 0.98 | 1.06 / 1.25 | 1.15 / 1.85 | 0.34 / 0.37 | 25017 / 23322 |
| hover the canvas | 2.10 / 1.86 | 2.90 / 2.21 | 4.04 / 2.46 | 0.46 / 0.44 | 25033 / 23426 |
| zoom the canvas | 5.84 / 4.86 | 8.98 / 6.97 | 13.79 / 9.55 | 0.68 / 0.52 | 25045 / 23350 |
| change the selection | 2.79 / 2.65 | 4.25 / 4.27 | 5.14 / 4.74 | 0.45 / 0.40 | 25069 / 23342 |
| resize the Design panel | 1.16 / 1.07 | 1.32 / 1.23 | 2.19 / 1.50 | 0.38 / 0.34 | 25081 / 22194 |
| context menu open | 1.21 / 1.10 | 1.41 / 1.19 | 2.88 / 1.33 | 0.41 / 0.34 | 27265 / 24198 |
| Preferences open | 0.96 / 0.96 | 1.03 / 1.06 | 1.25 / 1.89 | 0.35 / 0.32 | 26669 / 23614 |
| colour picker open | 0.97 / 1.04 | 1.14 / 1.10 | 1.21 / 1.28 | 0.45 / 0.42 | 30967 / 27912 |
| motion timeline open | 0.95 / 1.02 | 1.09 / 1.09 | 1.10 / 1.16 | 0.36 / 0.36 | 26061 / 23314 |

Every scene stays far inside a 60 Hz frame. Each side was measured once, on a machine that had just
been building, so read differences of a few tenths of a millisecond as noise. No scene is slower by
more than that: the largest rise of a mean is Preferences with 1,000 layers (0.72 to 0.82 ms).
Zooming and changing the selection with 10,000 layers remain the costliest, and remain dominated by
the new canvas image. The Assets panel with 2,000 components took 23.9 ms on its first frame and
5.6 ms idle (about 20 and 5 before). Not measured: the GPU, a real window, and several overlays
open at once.

### Blur and virtualization

The panels' glass stays a blur of the canvas image on the CPU (`canvas::frost`), not a wgpu pass:
it costs 0.26 ms for a 3000 by 2000 image (`perf_frost_cost`), once per canvas render, while the
render itself takes 10 to 17 ms on its own thread. A GPU pass would need its own paint callback and
a second path for the web build, to save less than that. Where there is no canvas image (first
frames, pixel preview) the materials are opaque. The layers list and the Assets
grid lay out only the rows in view.

