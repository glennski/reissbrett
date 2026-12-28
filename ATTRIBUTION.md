# Attribution

Every asset bundled in this repository (images, icons, fonts, data files) is listed here with its
author, source and licence. `cargo xtask assets` fails if a file under `assets/`, `docs/reissbrett_brand/` or
`docs/images/` is missing from this list.

Reißbrett's general user-interface icons are Google's Material Symbols Rounded (Apache-2.0, listed
below). Its layout and design marks, layer kinds, logo and window buttons are drawn in code
(`crates/ui-egui/src/icons.rs`): original work, MIT OR Apache-2.0. The Icons tab can download Phosphor Icons
(`@phosphor-icons/core` 2.1.1) and Bootstrap Icons (`bootstrap-icons` 1.13.2), both MIT, and Material
Symbols (`@material-symbols/svg-400` 0.51.0, Apache-2.0), from the npm
registry when the user asks; each library's licence file is unpacked beside its icons and nothing of
them is in this repository or its builds.

## Assets in this repository

| Path | Author | Source | Licence | Notes |
|---|---|---|---|---|
| `assets/app-icon/` (all files: `reissbrett.svg`, `reissbrett-*.png`, `reissbrett.ico`, `reissbrett-nightly*`, `hicolor/`) | The project owner (pixel-art blackletter "R", drawn as vector art) | Original work, see [`assets/app-icon/README.md`](assets/app-icon/README.md); derived files rendered by `cargo xtask icon`, the Nightly variants by `packaging/nightly-icons.py` | MIT OR Apache-2.0, [`assets/app-icon/LICENSE.txt`](assets/app-icon/LICENSE.txt) | Reissbrett app icon (stable and Nightly) |
| `assets/icons/material-symbols/` (all files: `rounded/*.svg`, `LICENSE`) | Google | [google/material-design-icons](https://github.com/google/material-design-icons/tree/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/symbols/web), commit `10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7`, `symbols/web/<name>/materialsymbolsrounded/<name>_24px.svg`, saved as `rounded/<name>.svg` | Apache-2.0, [`assets/icons/material-symbols/LICENSE`](assets/icons/material-symbols/LICENSE) | Material Symbols Rounded (weight 400, unfilled, 24 px), unmodified; rasterized at run time by `crates/ui-egui/src/icons/material.rs` |
| `assets/cursor/` (all `*.svg`) | The project owner (mouse pointer set, drawn as vector art) | Original work | MIT OR Apache-2.0 | Mouse pointers of the desktop app (`crates/ui-egui/src/os_cursor.rs`) |
| `docs/reissbrett_brand/` (all files: `logo_reissbrett-dark.svg`, `logo_reissbrett-bright.svg`, `logo_reissbrett-*_<height>h.png`) | The project owner (pixel-art blackletter wordmark, drawn as vector art) | Original work, see [`docs/reissbrett_brand/README.md`](docs/reissbrett_brand/README.md); the PNGs are renders of the SVGs | MIT OR Apache-2.0, [`docs/reissbrett_brand/LICENSE.txt`](docs/reissbrett_brand/LICENSE.txt) | Reissbrett wordmark for light and dark backgrounds |
| `docs/images/` (all screenshots and exports: `shot-*.png`, `art-*.png`) | Reißbrett contributors | Screenshots of Reißbrett showing synthetic demo documents made in Reißbrett, and PNG exports of those documents by Reißbrett's renderer | MIT OR Apache-2.0 | No third-party artwork |
| `examples/*.figcraft` | Reißbrett contributors | Synthetic demo documents built through Reißbrett's command API; invented copy, shapes and vectors drawn from scratch, no images or embedded fonts | MIT OR Apache-2.0 | Text uses Inter (OFL, from craft-fonts or the system); no third-party artwork |

## Code taken from upstream

| Path | Author | Source | Licence | Notes |
|---|---|---|---|---|
| `crates/format/src/xd.rs`, `crates/format/src/xd/tests.rs` | ArtCraft Team and the FigCraft contributors | [storytold/figcraft](https://github.com/storytold/figcraft) pull request 2912 (commit `c7546e9e0`, "Open and import Adobe XD (.xd) files, best effort"), a fork of the same repository | MIT OR Apache-2.0 | The `.xd` reader, taken with the crate names changed and extended here (ratio and size limits, a loss report with counts, an error when no artboard reads). Its notes say it was written from XD files published under open licences and Adobe's public plug-in API reference; no Adobe code was read for this fork either |
| `crates/format/src/xd/fixtures.rs` | Reißbrett contributors | Written for this fork | MIT OR Apache-2.0 | `.xd` archives built from made-up JSON (layers, names, colours and a 4 × 4 generated PNG), plus a zip bomb, deeply nested JSON and a recursive clip path built in code. No Adobe sample or XD file is used or shipped |
| `crates/engine/src/assets/components/multi_edit.rs`, `crates/engine/src/variant_multi_edit_tests.rs` | ArtCraft Team and the FigCraft contributors | [storytold/figcraft](https://github.com/storytold/figcraft), shared variant editing as of commit `d957b950` (from `108182ad`, `48cccce7` and `4b19616d`) | MIT OR Apache-2.0 | Taken with the crate names changed and adapted here: counterparts have the same type (one matcher for selecting and editing), prototype interactions stay per variant, and the tests follow this repository's behaviour |
| parts of `crates/ui-egui/src/panels/assets_panel.rs`, `crates/ui-egui/src/panels/assets_panel/tests.rs`, `library.place`'s `snapshot` in `crates/engine/src/cmd/library.rs` | ArtCraft Team and the FigCraft contributors | [storytold/figcraft](https://github.com/storytold/figcraft), the Assets variant preview, library filter and description search as of commit `d957b950` (from `b480faec`, `60238e59`, `06becea4`, `73e94fdd`, `9837543e` and `064d0857`) | MIT OR Apache-2.0 | Taken with the crate names changed and fitted to this panel; documentation links, the hidden-components section and built-in libraries were not taken |
| `crates/format/src/video_write.rs` | ArtCraft Team and the FigCraft contributors | [storytold/figcraft](https://github.com/storytold/figcraft) `crates/format/src/video.rs` (commit `d957b950`), a fork of the same repository | MIT OR Apache-2.0 | The MP4 and WebM writers, taken without their sound tracks and joined with a GIF writer behind one interface; the motion export around them (`crates/engine/src/cmd/motion/render.rs`) follows the same project's GIF and video jobs |
| `crates/collab-net/src/web_images.rs`, `crates/collab-net/src/image_cache_tests.rs`, `crates/collab/src/image_cache_tests.rs` | ArtCraft Team and the FigCraft contributors | [storytold/figcraft](https://github.com/storytold/figcraft) (commit `461cb7eb`), a fork of the same repository | MIT OR Apache-2.0 | The browser's cache of live-session images and its tests, ported with the crate names changed, together with the `image-cache` capability in the collaboration crates. Changed here to fit chunked snapshots, to keep each server's images apart and to empty a full cache |

## Fonts (build input, not in this repository)

Release builds embed fonts from the optional craft-fonts build input
([storytold/craft-fonts](https://github.com/storytold/craft-fonts), `CRAFT_FONTS_DIR`). Its own
`ATTRIBUTION.md` and licence files are authoritative; the packages ship each font's licence.

| Family | Licence | Upstream |
|---|---|---|
| Inter | SIL Open Font License 1.1 | https://github.com/rsms/inter |
| Archivo | SIL Open Font License 1.1 | [Google Fonts / Archivo](https://github.com/google/fonts/tree/6c70c829f09ea345d3590406693220ea35c6553f/ofl/archivo) |
| Roboto, Montserrat, Lato, Open Sans, Poppins, Nunito Sans, Merriweather, Playfair Display, Carlito, Caladea | SIL Open Font License 1.1 | Google Fonts / upstream repositories (see craft-fonts) |
| Liberation Sans, Serif, Mono | SIL Open Font License 1.1 | https://github.com/liberationfonts |
| BIZ UDPGothic, BIZ UDMincho, Shippori Mincho, Noto Sans Arabic, Noto Sans Georgian | SIL Open Font License 1.1 | Google Fonts (see craft-fonts) |

The central catalog also contains Adobe-authored Source Sans 3 and Source Serif 4.
Reißbrett filters both families from every build in accordance with its asset policy.

egui's default fonts (compiled into the `egui`/`epaint` crates) keep their own licences (OFL / Apache-2.0 / Ubuntu Font Licence); see those crates.

## egui dependency font icons

| Asset | Author | Source | Licence | Use |
|---|---|---|---|---|
| `epaint_default_fonts::EGUI_ICONS`, `epaint_default_fonts::EMOJI_ICON` (dependency font inputs) | John Slegers | [egui 6d518fc7](https://github.com/storytold/egui/tree/6d518fc799681571963842f95b55a6b68431b15a/crates/epaint_default_fonts/fonts), [emoji-icon-font](https://github.com/jslegers/emoji-icon-font) | MIT (Copyright (c) 2014 John Slegers; full upstream text in `NOTICE`) | egui-icons.ttf is the five-glyph subset, included by default_fonts independently of monochrome_emoji_fonts; emoji-icon-font.ttf is the full monochrome fallback. Dependency assets unmodified here; no font file copied into this repository. |

## Icon libraries (downloaded on request, not in this repository)

The Icons tab downloads these from the npm registry after the user clicks Download or Update. Each is
a pinned version checked against its size and sha256; its `LICENSE` is unpacked beside its icons, and
the tab shows the credit, the licence and the home page. Nothing of them is in this repository, in a
build or in a release. Icons placed in a design are the user's copies; keep the library's notice if you
redistribute them as a set.

| Library | Package | Author | Licence | Home page |
|---|---|---|---|---|
| Phosphor Icons | [`@phosphor-icons/core`](https://www.npmjs.com/package/@phosphor-icons/core) 2.1.1 | Phosphor Icons | MIT | https://phosphoricons.com |
| Bootstrap Icons | [`bootstrap-icons`](https://www.npmjs.com/package/bootstrap-icons) 1.13.2 | The Bootstrap Authors | MIT | https://icons.getbootstrap.com |
| Material Symbols | [`@material-symbols/svg-400`](https://www.npmjs.com/package/@material-symbols/svg-400) 0.51.0 | Google (packaged by marella/material-symbols) | Apache-2.0 | https://fonts.google.com/icons |

## Interface colours

| Path | Author | Source | Licence | Use |
|---|---|---|---|---|
| `crates/ui-egui/src/palette.rs` (the `zinc` scale and the whole steps of the `cyan` scale) | Tailwind Labs, Inc. | [Tailwind CSS v4 `theme.css`](https://github.com/tailwindlabs/tailwindcss/blob/main/packages/tailwindcss/theme.css) (`zinc`, given in OKLCH, rounded to sRGB) and [Tailwind CSS v3.4.17](https://github.com/tailwindlabs/tailwindcss/blob/v3.4.17/src/public/colors.js) (`src/public/colors.js`, `cyan`) | MIT (Copyright (c) Tailwind Labs, Inc.; full text in `NOTICE`) | The colour values of `zinc` 50 to 950 and `cyan` 50 to 950, as published. The `cyan` steps between them (75, 150 … 925) are Reißbrett's own OKLab midpoints of two neighbours. No Tailwind code is included. |

## Arabic interface catalog

| Path | Contributor | Source | Licence | Review |
|---|---|---|---|---|
| `crates/ui-egui/locales/ar.toml` | @hussain-hz with OpenAI Codex (AI-assisted) | Original Arabic wording from Reißbrett's English catalog and engine command labels; no proprietary localisation consulted | MIT OR Apache-2.0 | Draft; native-speaker review and maintainer approval pending |
