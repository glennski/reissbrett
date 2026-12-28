# Designing

[Documentation](../README.md) › Designing

## Frames

A **frame** is a screen or a container: it has a size, can clip its content, holds layout grids and
can lay out its children. Draw one with **F**, or with the Frame tool chosen pick a device size in
the right panel. **Object ▸ Frame selection** (⌥⌘G) wraps a frame around layers. A **section** (⇧S)
groups work on a page; a **slice** (S) marks an area to export.

## Auto layout

Auto layout arranges a frame's children for you.

1. Select layers or a frame and press **⇧A**.
2. In the Design panel choose the direction (horizontal, vertical, wrap or grid), gap, padding and
   alignment. You can also drag the padding and gap handles on the canvas.
3. Set how each layer is sized: **Fixed**, **Hug** (as big as its content) or **Fill** (the space
   left in its parent), with optional minimum and maximum.

- Grid layouts have fixed, hug and `fr` tracks, and cells can span.
- A child can **ignore auto layout** and be placed absolutely.
- Arrow keys move a child along the flow.
- **⌥⇧A** removes auto layout; **Object ▸ Suggest auto layout** proposes one.

Without auto layout, **constraints** say how a layer follows its frame when the frame is resized,
and **layout grids** (⇧G shows them) give columns and rows to align to.

## Arranging

The **Arrange** menu and the top of the Design panel align and distribute, **Tidy up** spaces a
selection evenly, and **Object** has rotate, flip and layer order (⌘] and ⌘[ one step, ⌥⌘] and
⌥⌘[ to front and back on macOS).

## Text

Press **T** and click for a text that grows sideways, or drag a box for wrapping text. Text is edited
in place, with mixed styles within a paragraph, lists, links, OpenType features, variable font axes,
text on a path and right-to-left text.

**Text** in the main menu has bold, italic, alignment, size, weight, line height, letter spacing,
case and direction, each with a key ([shortcuts](shortcuts.md#text)).

### Fonts

Text uses the fonts built into Reißbrett, the fonts installed on your computer, files you add and
families you download. **Text ▸ Fonts…** manages them; **Text ▸ Missing fonts…** lists what a file
names and you don't have, and shows it in a stand-in until you download or replace it.

**Downloading asks first.** The dialog names the source (Google Fonts or Noto) and the servers, per
file. Only you can allow it; agents and scripts can list and revoke permissions, not give them.
Revoke in **Preferences ▸ Privacy ▸ Manage permissions**. You can embed a font in the file where its
licence allows. Everything about fonts: [fonts](../fonts.md).

## Shapes and vectors

Rectangle, ellipse, polygon, star, line and arrow are on the toolbar. Rectangles take smooth
corners; ellipses become arcs and rings in the **Arc** fields.

- **Pen** (P) draws vector networks, **Pencil** (⇧P) freehand paths. Press Enter on a selected vector
  to edit its points; **Done** leaves.
- **Boolean groups** (Object ▸ Boolean groups: union, subtract, intersect, exclude) stay editable.
- **Shape builder** (⇧M) merges or removes regions of overlapping shapes.
- **Flatten** (⌘E) and **Outline stroke** (⌥⌘O) turn layers into paths.

## Images

Place with **File ▸ Place image…** (⇧⌘K), drop or paste. An image is a fill, so it can be set to
fill, fit, crop or tile, and adjusted. **Object ▸ Crop image** and **Object ▸ Vectorize** work on it.

## Paint and effects

- Fills and strokes can be solid, linear, radial, angular or diamond gradients, or images; several
  per layer, each with a blend mode.
- Effects: drop and inner shadow, layer and background blur, noise, texture and glass. **Object ▸ Use
  as mask** masks the layers above.
- Every colour shows as a round swatch: checkers for transparency, a struck disc for no fill, a dash
  for mixed values, and a mark when it is bound to a variable or style. Click it for the colour
  picker (HEX and other formats, opacity, styles and variables). **I** picks a colour from the
  canvas.
- Files are sRGB or Display P3 (**File ▸ Color profile…**).

**View ▸ Panels** and **Preferences** change what you see; neither changes the file.

## Review a design

The Design panel's page section offers **Check designs**, which lists hard-coded values that should
be styles or variables. Agents can run the wider audit with `design.audit`, `design.fix` and
`design.assert` ([MCP](../mcp.md)).

## Export

See [files, "Export"](files.md#export). For code, see
[Developer Mode](prototype-and-handoff.md#developer-mode).
