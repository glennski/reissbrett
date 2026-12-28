# Prototypes, hand-off and motion

[Documentation](../README.md) › Prototypes, hand-off and motion

## Prototypes

1. Open the **Prototype** tab (⇧E switches between Design and Prototype).
2. Select a layer and drag its connection handle to another frame.
3. Choose the trigger (click, hover, press, drag, key, delay, …), the action (navigate, overlay,
   swap, scroll to, back, open link, set a variable, conditions) and the transition.
4. Set where a flow starts, then **Present** (⌥⌘↵ / Ctrl+Alt+Enter) or preview in the canvas
   (⇧Space).

While presenting: **→**, Space or N for the next frame, **←** back, **R** restart, **F** full
screen, **Z** size options. **File ▸ Export prototype as HTML…** writes one page that works offline.

Variables can drive a prototype: actions set them, and conditions and expressions read them.

## Developer Mode

**⇧D** or the **Inspect** mode on the toolbar. The design stays readable; you read it off.

- **Inspect** panel: sizes, spacing, colours, type and the layer's code.
- **Code** as CSS, HTML, React, Vue, Leptos, SwiftUI, Compose, ArkUI, Flutter or Uno C# Markup.
  Component properties become parameters; a component connected with
  [code connect](components.md#code-connect) shows your own code instead.
- **Measurements:** hold Alt (⌥) to measure distances; kept measurements are saved in the file.
- **Annotations** (⇧T), in colour-coded categories.
- **Ready for dev:** mark frames, see the list, and compare a frame with how it was when marked.
- **Assets:** export from the panel.

For a developer or agent without the app, the [development tools](../mcp.md#read-only-development-profile-mcpdev-mcp---dev)
serve the same information read-only.

## Motion

Keyframe animation lives in **clips**. Open the timeline with **Alt+4** or
**View ▸ Panels ▸ Motion timeline**, add a clip, and set keyframes for x, y, width, height,
rotation, opacity, corner radius, fill or font size, each with an easing.

Motion exports as JSON ([schema](../schemas/motion-1.schema.json)), CSS, SVG, GIF, MP4 or WebM
(`motion.export`), and a single frame of it as an image. SVG, PDF, image, `.fig` and Penpot exports
of the design carry no animation and say so.

This is the animation of **your design**. The interface's own transitions are fixed, short and off
when your system or **Preferences ▸ Appearance ▸ Reduce motion** asks for reduced motion.
