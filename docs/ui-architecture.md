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
| Layout | `shell/layout.rs` | A pure function from the window and what is open to the rectangles of rail, panels, dock, canvas and background. |
| Shell | `shell.rs` | Draws one frame in those rectangles: rail, gutter, panels, dock, canvas with its toolbar, then corners, outlines and the panels' resize edges. |
| Panels | `shell/panel.rs` | `Panel` (accessibility region, name, body) is what is shown; `side` and `pane` are the containers; `column` is a clipped child `Ui`; `resize_edge` sizes a panel. |
| Surfaces | `surface.rs` | The glass materials (`Panel`, `Toolbar`, `Dialog`): blurred canvas and tint, or the tint opaque without a blurred image. |
| Overlays | `popover.rs`, `panels/right/menu.rs`, `dialogs.rs` | Anchored panels (`Popover`), menus (`menu_popup`, `context_popup`), dialogs (`DialogExt::show_dialog`); blocking questions use `egui::Modal`. |

Two rectangles of the layout are kept apart. `background` is what the workspace paints: the page
colour and the canvas's image run under the floating panes and their gutters. `canvas` is the free
area: fit, zoom, rulers and hit tests use it, and nothing floating covers it except the toolbar,
whose strip is passed to Zoom to selection as `bottom_inset`.

### Order and input

Drawing order is also the order of the keyboard: rail, start-side panel, end-side panel, timeline,
canvas, toolbar. All of these are on egui's background layer and do not overlap, so a press reaches
exactly one. Above them, by `egui::Order`: dialogs are `Middle` (egui windows), menus and popovers
`Foreground`, tooltips `Tooltip`. `egui::Modal` blocks everything under it; dialog windows do not
block the canvas, as before (several of them are tools used beside it).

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

## What has moved, and what has not

On the shell: the editor window (rail, side panels, timeline, canvas, toolbar). The home screen,
the presenter, view-only windows and the tab bar (`egui::Panel::top`) lay themselves out; the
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
