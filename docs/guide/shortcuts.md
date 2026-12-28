# Keyboard shortcuts

[Documentation](../README.md) › Keyboard shortcuts

The default keys of Reißbrett 0.23.0. In the app, the help menu ▸ **Keyboard shortcuts** shows them,
searches them and lets you change them. ⌘ on macOS is Ctrl on Windows and Linux. A browser keeps
some combinations for itself.

The last column is the id behind each action, for scripts and agents. A few actions, such as copying
a PNG or a link to the clipboard, exist only in the window.

## Essential

| Action | macOS | Windows and Linux | Command |
|---|---|---|---|
| Actions | `⌘K`, `⌘/` | `Ctrl+K`, `Ctrl+/` | `app.actions` |
| Keyboard shortcuts | `⌃⇧?` | `Ctrl+Shift+?` | `help.shortcuts` |
| Show/Hide UI | `⌘\`, `⌘.` | `Ctrl+\`, `Ctrl+.` | `view.toggleUi` |
| Full screen | `⌃⌘F` | `F11` | `view.fullscreen` |
| Pick color | `I`, `⌃C` | `I` | `edit.pickColor` |
| Preferences | `⌘,` | `Ctrl+,` | `app.preferences` |
| New design file | `⌘N` | `Ctrl+N` | `file.new` |
| Open | `⌘O` | `Ctrl+O` | `file.open` |
| Save | `⌘S` | `Ctrl+S` | `file.save` |
| Save as | `⇧⌘S` | `Ctrl+Shift+S` | `file.saveAs` |
| Save to version history | `⌥⌘S` | `Ctrl+Alt+S` | `file.saveVersion` |
| Close tab | `⌘W` | `Ctrl+W` | `file.close` |
| Find and replace | `⌘F` | `Ctrl+F` | `edit.findReplace` |
| Cursor chat | `/` | `/` | `collab.cursorChat` |
| Run last plugin | `⌥⌘P` | `Ctrl+Alt+Shift+P` | `plugins.runLast` |

## Tools

| Action | macOS | Windows and Linux | Command |
|---|---|---|---|
| Move | `V` | `V` | `tool.move` |
| Scale | `K` | `K` | `tool.scale` |
| Hand | `H` | `H` | `tool.hand` |
| Frame | `F`, `A` | `F`, `A` | `tool.frame` |
| Section | `⇧S` | `Shift+S` | `tool.section` |
| Slice | `S` | `S` | `tool.slice` |
| Rectangle | `R` | `R` | `tool.rectangle` |
| Line | `L` | `L` | `tool.line` |
| Arrow | `⇧L` | `Shift+L` | `tool.arrow` |
| Ellipse | `O` | `O` | `tool.ellipse` |
| Place image or video | `⇧⌘K` | `Ctrl+Shift+K` | `file.placeImage` |
| Pen | `P` | `P` | `tool.pen` |
| Pencil | `⇧P` | `Shift+P` | `tool.pencil` |
| Text | `T` | `T` | `tool.text` |
| Comment | `C` | `C` | `tool.comment` |
| Annotation | `⇧T` | `Shift+T` | `tool.annotation` |
| Shape builder | `⇧M` | `Shift+M` | `tool.shapeBuilder` |
| Sticky note (boards) | `Q` | `Q` | `tool.sticky` |
| Shapes | `B` | `B` | `tool.shape` |
| Connector | `X` | `X` | `tool.connector` |
| Marker | `M` | `M` | `tool.marker` |
| Highlighter | `U` | `U` | `tool.highlighter` |
| Eraser | `E` | `E` | `tool.eraser` |
| Stamp | `W` | `W` | `tool.stamp` |
| Code block tool | `` ` `` | `` ` `` | `tool.codeBlock` |
| Board: a new sticky beside the selected one, the next shape joined to it, or a mind map node's next sibling | `⇧⌘↵` | `Ctrl+Shift+Enter` | `board.nextSticky` |
| Board: a child of the selected mind map node | `⌘↵` | `Ctrl+Enter` | `board.mindMapAdd` |

Gestures and held keys:

| Action | macOS | Windows and Linux |
|---|---|---|
| Pan the canvas | Space drag | Space+drag |
| Pan with nothing selected (Shift: farther) | ← ↑ → ↓ | ← ↑ → ↓ |
| Place a shape or frame (its tool chosen) | ↵ | Enter |
| Show and move the placement crosshair (its tool chosen, nothing selected) | ← ↑ → ↓ | ← ↑ → ↓ |

## View

| Action | macOS | Windows and Linux | Command |
|---|---|---|---|
| Pixel grid | `⇧'`, `⌘'` | `Shift+'`, `Ctrl+'` | `view.pixelGrid` |
| Layout grids | `⇧G`, `⌃G` | `Shift+G`, `Ctrl+Shift+4` | `view.layoutGrids` |
| Rulers | `⇧R` | `Shift+R` | `view.rulers` |
| Show outlines | `⇧⌘O` | `Ctrl+Shift+O` | `view.outlines` |
| Pixel preview | `⌃P` | `Ctrl+Alt+P` | `view.pixelPreview` |
| Comments | `⇧C` | `Shift+C` | `view.comments` |
| Multiplayer cursors | `⌥⌘\` | `Ctrl+Alt+\` | `view.multiplayerCursors` |
| Snap to pixel grid | `⇧⌘'` | `Ctrl+Shift+'` | `view.snapPixel` |
| Layers panel | `⌥1` | `Alt+1`, `Ctrl+1` | `view.layers` |
| Larger interface | `⌥⇧⌘=` | `Ctrl+Alt+Shift+=` | `pref.uiScaleUp` |
| Smaller interface | `⌥⇧⌘-` | `Ctrl+Alt+Shift+-` | `pref.uiScaleDown` |
| Default interface size | `⌥⇧⌘0` | `Ctrl+Alt+Shift+0` | `pref.uiScaleReset` |
| Assets panel | `⌥2` | `Alt+2` | `view.assets` |
| Open libraries | `⌥3` | `Alt+3` | `libraries.open` |
| Motion timeline | `⌥4` | `Alt+4` | `view.motion` |
| Design panel | `⌥8` | `Alt+8` | `view.design` |
| Prototype panel | `⌥9` | `Alt+9` | `view.prototype` |
| Switch between Design and Prototype | `⇧E` | `Shift+E` | `view.designPrototype` |
| Developer Mode on/off | `⇧D` | `Shift+D` | `view.devMode` |
| Minimize the interface | `⇧⌘\` | `Ctrl+Shift+\` | `view.minimize` |
| Focus the next region (toolbar, layers, canvas, properties) | `F6` | `F6`, `Ctrl+F6` | `view.nextRegion` |
| Focus the previous region | `⇧F6` | `Shift+F6` | `view.previousRegion` |
| Context menu of the selection (the focused layer row or the canvas) | `⇧F10`, `Menu` | `Shift+F10`, `Menu` | `view.contextMenu` |
| Collapse layers | `⌥L` | `Alt+L` | `layers.collapseAll` |
| Next tab | `⌃Tab` | `Ctrl+Tab` | `doc.nextTab` |
| Previous tab | `⌃⇧Tab` | `Ctrl+Shift+Tab` | `doc.previousTab` |
| Previous page | `PageUp` | `PageUp` | `view.prevPage` |
| Next page | `PageDown` | `PageDown` | `view.nextPage` |

Gestures and held keys:

| Action | macOS | Windows and Linux |
|---|---|---|
| Next or previous control | ⇥ / ⇧⇥ | Tab / Shift+Tab |
| Move along the toolbar or the layer rows | ← → ↑ ↓ | ← → ↑ ↓ |
| Back to the canvas from a focused region | Esc | Esc |

## Zoom

| Action | macOS | Windows and Linux | Command |
|---|---|---|---|
| Zoom in | `⌘=`, `⇧=`, `⇧⌘=`, `=` | `Ctrl+=`, `Shift+=`, `Ctrl+Shift+=`, `=` | `view.zoomIn` |
| Zoom out | `⌘-`, `-`, `⇧-`, `⇧⌘-` | `Ctrl+-`, `-`, `Shift+-`, `Ctrl+Shift+-` | `view.zoomOut` |
| Zoom to 100% | `⇧0`, `⌘0` | `Shift+0`, `Ctrl+0` | `view.zoom100` |
| Zoom to fit | `⇧1` | `Shift+1` | `view.zoomFit` |
| Zoom to selection | `⇧2` | `Shift+2` | `view.zoomSelection` |
| Zoom to previous frame | `⇧N`, `Home` | `Shift+N`, `Home` | `view.prevFrame` |
| Zoom to next frame | `N`, `End` | `N`, `End` | `view.nextFrame` |

Gestures and held keys:

| Action | macOS | Windows and Linux |
|---|---|---|
| Zoom tool: click to zoom in, drag an area | Hold Z | Hold Z |
| Zoom tool: zoom out | Hold ⌥Z | Hold Alt+Z |
| Zoom around the pointer | ⌘ scroll | Ctrl+scroll |

## Text

| Action | macOS | Windows and Linux | Command |
|---|---|---|---|
| Bold | `⌘B` | `Ctrl+B` | `text.bold` |
| Italic | `⌘I` | `Ctrl+I` | `text.italic` |
| Open link | `⌥↵` | `Alt+Enter` | `text.openLink` |
| Underline | `⌘U` | `Ctrl+U` | `text.underline` |
| Strikethrough | `⇧⌘X` | `Ctrl+Shift+X` | `text.strikethrough` |
| Create link | `⇧⌘U`, `⌘K` | `Ctrl+Shift+U`, `Ctrl+K` | `text.link` |
| Bulleted list | `⇧⌘8` | `Ctrl+Shift+8` | `text.bulletList` |
| Numbered list | `⇧⌘7` | `Ctrl+Shift+7` | `text.numberList` |
| Indent list | `⌘]` | `Ctrl+]` | `text.listIndent` |
| Outdent list | `⌘[` | `Ctrl+[` | `text.listOutdent` |
| Text align left | `⌥⌘L` | `Ctrl+Alt+L` | `text.alignLeft` |
| Text align center | `⌥⌘T` | `Ctrl+Alt+T` | `text.alignCenter` |
| Text align right | `⌥⌘R` | `Ctrl+Alt+R` | `text.alignRight` |
| Text align justified | `⌥⌘J` | `Ctrl+Alt+J` | `text.alignJustify` |
| Increase font size | `⇧⌘.` | `Ctrl+Shift+.` | `text.sizeUp` |
| Decrease font size | `⇧⌘,` | `Ctrl+Shift+,` | `text.sizeDown` |
| Increase font weight | `⌥⌘.` | `Ctrl+Alt+.` | `text.weightUp` |
| Decrease font weight | `⌥⌘,` | `Ctrl+Alt+,` | `text.weightDown` |
| Increase line height | `⌥⇧.` | `Alt+Shift+.` | `text.lineHeightUp` |
| Decrease line height | `⌥⇧,` | `Alt+Shift+,` | `text.lineHeightDown` |
| Increase letter spacing | `⌥.` | `Alt+.` | `text.trackingUp` |
| Decrease letter spacing | `⌥,` | `Alt+,` | `text.trackingDown` |

Gestures and held keys:

| Action | macOS | Windows and Linux |
|---|---|---|
| While editing text: next or previous text layer | ⇥ / ⇧⇥ | Tab / Shift+Tab |

## Shape

| Action | macOS | Windows and Linux | Command |
|---|---|---|---|
| Flatten | `⌥⇧F`, `⌘E` | `Alt+Shift+F`, `Ctrl+E` | `vector.flatten` |
| Outline stroke | `⌥⌘O` | `Ctrl+Alt+O` | `vector.outlineStroke` |
| Union | `⌥⇧U` | `Alt+Shift+U` | `bool.union` |
| Subtract | `⌥⇧S` | `Alt+Shift+S` | `bool.subtract` |
| Intersect | `⌥⇧I` | `Alt+Shift+I` | `bool.intersect` |
| Exclude | `⌥⇧E` | `Alt+Shift+E` | `bool.exclude` |
| Remove fill | `⌥/` | `Alt+/` | `object.removeFill` |
| Remove stroke | `⇧/` | `Shift+/` | `object.removeStroke` |
| Swap fill and stroke | `⇧X` | `Shift+X` | `object.swapFillStroke` |
| Join selection | `⌘J` | `Ctrl+J` | `vector.join` |
| Smooth join selection | `⇧⌘J` | `Ctrl+Shift+J` | `vector.smoothJoin` |
| Delete and heal selection | `⇧⌫` | `Shift+Delete` | `vector.deleteHeal` |

## Selection

| Action | macOS | Windows and Linux | Command |
|---|---|---|---|
| Select all | `⌘A` | `Ctrl+A` | `select.all` |
| Select inverse | `⇧⌘A` | `Ctrl+Shift+A` | `select.inverse` |
| Select matching layers | `⌥⌘A` | `Ctrl+Alt+A` | `select.matching` |
| Select matching layers in all variants (design files) | `Q` | `Q` | `select.matchingVariants` |
| Select none | `Esc` | `Esc` | `select.none` |
| Select children | `↵` | `Enter` | `select.children` |
| Select parent | `⇧↵`, `\` | `Shift+Enter`, `\` | `select.parent` |
| Select next sibling | `Tab` | `Tab` | `select.next` |
| Select previous sibling | `⇧Tab` | `Shift+Tab` | `select.previous` |
| Group selection | `⌘G` | `Ctrl+G` | `object.group` |
| Ungroup selection | `⇧⌘G`, `⌘⌫` | `Ctrl+Shift+G`, `Ctrl+Delete` | `object.ungroup` |
| Frame selection | `⌥⌘G` | `Ctrl+Alt+G` | `object.frameSelection` |
| Show/Hide selection | `⇧⌘H` | `Ctrl+Shift+H` | `object.toggleVisible` |
| Lock/Unlock selection | `⇧⌘L` | `Ctrl+Shift+L` | `object.toggleLock` |
| Rename | `⌘R`, `F2` | `Ctrl+R`, `F2` | `object.rename` |
| Select with a box from the keyboard (arrows move it, Shift or Cmd/Ctrl+arrows size it, Enter selects) | `⌥Space`, `F8` | `Ctrl+Space`, `F8` | `select.area` |

Gestures and held keys:

| Action | macOS | Windows and Linux |
|---|---|---|
| Deep select | ⌘ click | Ctrl+click |
| Measure to the selection | Hold ⌥ | Hold Alt |
| Selection box: switch to pick select | ⇥ or ⌥ Space again | Tab or Ctrl+Space again |
| Pick select: next or previous layer | ⇥ / ⇧⇥ | Tab / Shift+Tab |
| Pick select: into a layer, out to its parent | ↵ / ⇧↵ | Enter / Shift+Enter |
| Pick select: select the picked layer | Space | Space |

## Edit

| Action | macOS | Windows and Linux | Command |
|---|---|---|---|
| Undo | `⌘Z` | `Ctrl+Z` | `edit.undo` |
| Redo | `⇧⌘Z` | `Ctrl+Shift+Z` | `edit.redo` |
| Copy | `⌘C` | `Ctrl+C` | `edit.copy` |
| Cut | `⌘X` | `Ctrl+X` | `edit.cut` |
| Paste | `⌘V` | `Ctrl+V` | `edit.paste` |
| Paste over selection | `⇧⌘V` | `Ctrl+Shift+V` | `edit.pasteOver` |
| Paste to replace | `⇧⌘R` | `Ctrl+Shift+R` | `edit.pasteReplace` |
| Duplicate | `⌘D` | `Ctrl+D` | `edit.duplicate` |
| Delete | `⌫` | `Delete` | `edit.delete` |
| Copy properties | `⌥⌘C` | `Ctrl+Alt+C` | `edit.copyProperties` |
| Paste properties | `⌥⌘V` | `Ctrl+Alt+V` | `edit.pasteProperties` |
| Copy as PNG | `⇧⌘C` | `Ctrl+Shift+C` | `edit.copyAsPng` |
| Copy link to selection | `⌘L` | `Ctrl+L` | `edit.copyLink` |
| Export | `⇧⌘E` | `Ctrl+Shift+E` | `file.export` |
| Import from file | `⇧⌘I` | `Ctrl+Shift+I` | `file.import` |

Gestures and held keys:

| Action | macOS | Windows and Linux |
|---|---|---|
| Duplicate by dragging | ⌥ drag | Alt+drag |

## Transform

| Action | macOS | Windows and Linux | Command |
|---|---|---|---|
| Flip horizontal | `⇧H` | `Shift+H` | `object.flipH` |
| Flip vertical | `⇧V` | `Shift+V` | `object.flipV` |
| Use as mask | `⌃⌘M` | `Ctrl+Alt+M` | `object.mask` |
| Resize to fit | `⌥⇧⌘R` | `Ctrl+Alt+Shift+R` | `object.resizeToFit` |
| Move rotation origin | `⌥R` | `Alt+R` | `transform.rotationOrigin` |

Gestures and held keys:

| Action | macOS | Windows and Linux |
|---|---|---|
| Rotate a degree (Shift: 15) | ⌥⌘ ← ↑ → ↓ | Ctrl+Alt+← ↑ → ↓ |
| Nudge (Shift: big nudge) | ← ↑ → ↓ | ← ↑ → ↓ |
| Resize by the nudge amount | ⌘ arrows | Ctrl+arrows |
| Scrub a field faster (2x) or slower (1/2, 1/4) | Move up or down while dragging its label | Move up or down while dragging its label |
| Opacity 10%…90%, 0: 100% | 1…9, 0 | 1…9, 0 |
| Exact opacity (4 then 5: 45%) | Two digits | Two digits |
| Suspend snapping while dragging | Hold ⌃ or ⌘ | Hold Ctrl |

## Arrange

| Action | macOS | Windows and Linux | Command |
|---|---|---|---|
| Bring to front | `⌥⌘]` | `Ctrl+Shift+]` | `arrange.front` |
| Bring forward | `⌘]` | `Ctrl+]` | `arrange.forward` |
| Send backward | `⌘[` | `Ctrl+[` | `arrange.backward` |
| Send to back | `⌥⌘[` | `Ctrl+Shift+[` | `arrange.back` |
| Align left | `⌥A` | `Alt+A` | `align.left` |
| Align horizontal centers | `⌥H` | `Alt+H` | `align.hcenter` |
| Align right | `⌥D` | `Alt+D` | `align.right` |
| Align top | `⌥W` | `Alt+W` | `align.top` |
| Align vertical centers | `⌥V` | `Alt+V` | `align.vcenter` |
| Align bottom | `⌥S` | `Alt+S` | `align.bottom` |
| Distribute horizontal spacing | `⌃⌥H` | `Alt+Shift+H` | `distribute.horizontal` |
| Distribute vertical spacing | `⌃⌥V` | `Alt+Shift+V` | `distribute.vertical` |
| Tidy up | `⌃⌥T` | `Ctrl+Alt+Shift+T` | `arrange.tidy` |
| Add auto layout | `⇧A` | `Shift+A` | `layout.add` |
| Remove auto layout | `⌥⇧A` | `Alt+Shift+A` | `layout.remove` |
| Suggest auto layout | `⌃⇧A` | `Ctrl+Alt+Shift+A` | `layout.suggest` |

Gestures and held keys:

| Action | macOS | Windows and Linux |
|---|---|---|
| Edit padding on all sides | ⌘ click a padding field | Ctrl+click a padding field |
| Set hug contents | Double-click an edge of an auto layout frame | Double-click an edge of an auto layout frame |
| Set fill container | ⌥ double-click an edge of an auto layout child | Alt+double-click an edge of an auto layout child |

## Components

| Action | macOS | Windows and Linux | Command |
|---|---|---|---|
| Create component | `⌥⌘K` | `Ctrl+Alt+K` | `component.create` |
| Detach instance | `⌥⌘B` | `Ctrl+Alt+B` | `component.detach` |
| Go to main component | `⌃⌥⌘K` | `Ctrl+Alt+Shift+K` | `component.goToMain` |
| Edit matching layers in all variants | `⌥⇧⌘M` | `Ctrl+Alt+Shift+M` | `component.multiEditVariants` |
| Insert a component (Assets) | `⇧I` | `Shift+I` | `view.assets` |

## Prototype

| Action | macOS | Windows and Linux | Command |
|---|---|---|---|
| Present | `⌥⌘↵` | `Ctrl+Alt+Enter` | `proto.present` |
| Preview in the canvas | `⇧Space` | `Shift+Space` | `proto.preview` |

Gestures and held keys:

| Action | macOS | Windows and Linux |
|---|---|---|
| Presenting: next frame | →, Space or N | →, Space or N |
| Presenting: previous frame | ← | ← |
| Presenting: restart | R | R |
| Presenting: cycle the size options | Z | Z |
| Presenting: comments | C or ⇧C | C or Shift+C |
| Presenting: full screen | F | F |
