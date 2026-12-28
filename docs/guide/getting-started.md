# Getting started

[Documentation](../README.md) › Getting started

Reißbrett designs user interfaces: screens made of frames, auto layout, components, styles and
variables, clickable prototypes, and a hand-off view for developers. It works without an account and
without a network. A server of your own adds shared files.

Reißbrett is **alpha** software. Keep a copy of anything you can't afford to lose.

## Where it runs

| | Desktop app | Browser | `reissbrett-cli` |
|---|---|---|---|
| Systems | macOS 11+, Windows 10+, Linux, FreeBSD | a current browser with WebGPU or WebGL2 and WebAssembly SIMD (Safari 16.4+) | wherever the desktop app runs |
| Files | on your disk, or in a server account | in a server account, or downloads | on disk |
| Plugins | yes | no | yes, without windows |
| Icon library downloads | yes | no | only libraries already downloaded |
| Sketch and Penpot files | yes | no | yes |
| AI agent tab | yes | no | the CLI is itself what agents drive |

The browser version is served by your own `reissbrett-server` or hosted as static files
([hosting guide](../../packaging/web/README.md)). The releases of this fork don't include a web ZIP.

## Install

Download from the [releases page](https://github.com/glennski/reissbrett/releases). The releases are
prereleases and **unsigned** for now:

- **macOS:** a universal disk image, signed ad hoc and not notarized, so Gatekeeper warns.
- **Windows:** an MSI installer and a portable ZIP, for x64 and ARM64. SmartScreen warns.
- **Linux:** AppImage, Debian, RPM, Flatpak, Arch Linux and tarball.
- **FreeBSD:** a tarball for x86_64.

Or build it yourself:

```sh
git clone https://github.com/glennski/reissbrett reissbrett
git clone https://github.com/storytold/craft-fonts craft-fonts   # optional, for the built-in fonts
cd reissbrett
cargo run --release -p reissbrett
```

Without `craft-fonts` next to the repository, the app uses your system's fonts ([fonts](../fonts.md)).

A file named `portable` next to the program (next to the `.app` on macOS) keeps settings in a
`config/` folder beside it instead of your user folder.

### Updates

The desktop app looks for a newer release **each time it starts** and when you choose
**Check for updates…** in the help menu (the **?** button at the bottom right of the canvas). It asks
`getartcraft.com` for a signed release catalog and then GitHub for this repository's releases. There
is no setting that turns the check off. Nothing is installed without your click, and an unsigned
Windows copy is only sent to the download page.

## First start

On its first start the desktop app asks for your server:

1. Enter the **Server URL**, then **Next**.
2. Enter **Email** and **Password**, then **Sign in**.

Or choose **Continue without signing in**, which is offered on every step. That choice is
remembered; you can sign in later in **Preferences ▸ Sharing ▸ Server account**. Signing in never
uploads files that are on your computer. A profile that already has settings, and a start from an
invite link, are not asked. Details: [connect to a server account](../connect-account.md).

No server? Skip it. Everything below works locally.

Signed in, Home opens on **Your files**, the account's. Signed out, it opens on **Recents**
([Home](files.md#home-and-tabs)).

## Your first design

1. On **Home**, choose **New design file** (signed in: **New file**). **Templates** has eight
   ready-made starting points.
2. Press **F** for the Frame tool and drag a rectangle on the canvas, or pick a device size from
   the list in the right panel. A frame is a screen or a container.
3. Press **T**, click inside the frame and type a heading. Click elsewhere to finish.
4. Press **R** and drag a button shape below it. In the **Design** panel give it a fill and a corner
   radius.
5. Select both, then press **Shift+A** to add auto layout. The frame now arranges its layers and
   you set the gap and padding in the Design panel.
6. Select the button and press **⌥⌘K** (Ctrl+Alt+K on Windows and Linux) to make it a component.
   Copies of it now follow it.
7. Open the **Prototype** tab to connect screens, then press **⌥⌘↵** (Ctrl+Alt+Enter) to present.
8. Save with **⌘S** (Ctrl+S). The file is a `.figcraft` archive.
9. Export: select a layer, add an export setting in the Design panel's **Export** section, then
   **File ▸ Export…**.

The **File** and **Edit** menus named here are in the **main menu** at the top of the rail on the
left. **⌘K** (Ctrl+K) opens **Actions**, which finds any command by name.

## Next

[The editor](editor.md) explains the window. [Designing](design.md) goes through layout, text and
paint. To try a finished file, open one from [`examples/`](../../examples).
