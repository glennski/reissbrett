# Components, styles and variables

[Documentation](../README.md) › Components, styles and variables

## Components and instances

A **component** is the master of something you repeat: a button, a card, an input. Select layers
and press **⌥⌘K** (**Object ▸ Create component**). Copies placed from the **Assets** panel are
**instances**: they follow the main component and keep their own changes (overrides).

| Task | How |
|---|---|
| Place an instance | drag from **Assets**, or ⇧I to jump there |
| Swap it for another component | the instance's section in the Design panel |
| Undo its own changes | Object ▸ Reset all changes |
| Turn it back into plain layers | Object ▸ Detach instance (⌥⌘B) |
| Edit the main | Object ▸ Go to main component |
| Copy the instance's changes to the main | Object ▸ Push changes to main component |

## Variants and properties

Select several components and choose **Object ▸ Combine as variants**: they become one set with
variant properties such as `State=Default` and `State=Hover`. Component properties (text, boolean,
instance swap, slot) define what may change from instance to instance.

## Where a component comes from

The Assets panel, search results and every automation answer say whether a component is **local**
to this file or comes from a **library**, with its key, version and update or offline status. Look in
the libraries first: creating a component with a name that already exists gets a warning, and
`component.search` finds published and local components by name, description or variant values.

## Libraries

A library shares components, styles and variables between files.

- **Publish** with **Libraries ▸ Publish library…** in the main menu, which opens the form in the
  Assets panel: to a library file, or to a server as a [team library](../server.md#team-libraries).
- **Use** one under **Assets ▸ Libraries** by adding the file or the server link. Components you
  place are linked copies; when the library publishes a newer version you are offered the update,
  and instance overrides are kept.
- A team library is contacted only when you added it or asked to check it on this computer. Offline,
  the last version stays in use.

## Styles and variables

- **Styles** name a paint, text, effect or grid setting. Apply them from the Design panel.
- **Variables** (colour, number, string, boolean) live in collections with **modes**, for example
  Light and Dark. Open the table with **Variables** on the rail. A variable can alias another, is
  bound to fills, strokes, effects, grids and instance properties, and a frame or page chooses the
  mode it shows.

## Icons

The **Icons** tab of the left panel has two sources.

**Catalogues** (desktop only): Phosphor and Bootstrap Icons (MIT) and Material Symbols
(Apache-2.0). Each is downloaded once when you choose **Download**, which is your permission; no
command or agent can allow it. Searching and placing work offline afterwards. Placed icons are
ordinary vector layers.

**This design and libraries** (also in the browser): your own icon sets.

1. Enter a **Set name** and choose **Import SVG…** or **Import folder…**, or drop files. Under
   **Import options** add tags and a licence or source.
2. Each SVG becomes a linked vector component. Nothing a file references is loaded or run; scripts
   and outside references are dropped and reported.
3. Publish the file as a library to use the set in other designs.
4. Search, and click or drag an icon to place it. Arrow keys walk the list.

Automation: `icons.libraries`, `icons.search`, `icons.insert`, `icons.import`, `icons.sets`
([MCP](../mcp.md#conventions-agents-must-know)).

## Code connect

A component can be linked to the component in your code, which Developer Mode and agents then use:
[command line](../cli.md), `codeConnect.*`.
