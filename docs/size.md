# Binary size

How big the desktop binaries are, what is done about it and how to measure it (RSB-108). The first
measurement, on release 0.19.1-rc.1 for Linux x86_64 (ticket text, not repeated by a build here):
`reissbrett` 146.0 MB, `reissbrett-cli` 103.3 MB, `reissbrett-server` 58.7 MB; packages: macOS DMG
131.8 MB, Windows x64 MSI 92.5 MB, Linux deb 117 MB.

Release builds are switched off while 0.20.0 is developed, so none of the numbers below is a binary
size measured after the changes. Where a number is computed from files (fonts) it says so. Measure
the binaries with `cargo xtask size` once release builds are allowed (see
[Measuring](#measuring-cargo-xtask-size)).

## What is done

| Step | What | Gain | State |
|---|---|---|---|
| Font core | A desktop build embeds the core fonts only, the rest is downloaded on demand ([fonts.md](fonts.md)) | 25.4 MiB of font data out of the binary (embedded 45.1 -> 19.7 MiB) | done (RSB-113) |
| `strip = "symbols"` | The release profile removes symbols on every platform | see below | done (RSB-108) |
| Size report | `cargo xtask size` and the `size-report.yml` workflow | makes the numbers visible | done (RSB-108) |
| Packed native fonts | Embed the core zlib-compressed | about 9 MiB of the file, at a cost | not done, see [below](#packed-native-fonts-not-done) |

## `strip` in the release profile

`[profile.release]` in `Cargo.toml` has `strip = "symbols"`.

**Why.** The Linux, FreeBSD and server package scripts already run `strip` on the binaries
(`packaging/linux/package.sh`, `packaging/freebsd/package.sh`, `packaging/server/package.sh`). The
macOS script (`packaging/macos/package.sh`) and the Windows script (`packaging/windows/package.ps1`)
call none, so those builds shipped whatever the linker left. For the MSVC target that is little (the
symbols are in a `.pdb` the script does not ship), but the Windows GNU targets and macOS carry a
symbol table in the file. Setting it in the profile makes all platforms alike and also strips a build
nobody packages, such as a `cargo build --release` for a container (`packaging/server/Dockerfile`).
Cargo already drops debug info from a release build whose `debug` is off; `"symbols"` is the step
beyond it.

**What it costs: backtraces.** Without symbols a backtrace (`RUST_BACKTRACE=1`) shows addresses
instead of function names. Nothing else changes:

- The panic message and its `file:line:column` come from the `Location` the compiler embeds at the
  panic site, not from the symbol table. The default panic hook prints both and still does.
- `reissbrett_engine::guard` turns a panic in a command into `EngineError::Internal { cmd, msg }`
  from the panic payload only (`crates/engine/src/guard.rs`); it never reads a backtrace, so the
  error text the CLI, MCP and the control channel return is the same with or without symbols.
- The browser build already strips (`[profile.web-release]` has `strip = true`, the same setting)
  and its panic hook (`apps/reissbrett-web/src/web.rs`) prints through the previous hook.
- Tests and the dev profile are untouched: `RUST_BACKTRACE: 1` in the CI workflows applies to test
  builds, which keep their symbols and line tables (`[profile.dev]`).

A developer who needs function names in a release build asks for them:

```sh
CARGO_PROFILE_RELEASE_STRIP=none cargo build --release -p reissbrett-cli
```

**Double strip.** The package scripts keep their own `strip` call. On an already stripped file it
changes nothing and, with the `|| true` they have, cannot fail the script; it still does the work for
a build made with `CARGO_PROFILE_RELEASE_STRIP=none`. Signing happens after the build (macOS
`codesign` in `package.sh`, Windows `sign.ps1`), so stripping at link time cannot invalidate a
signature. No packaging script reads a symbol table (`nm`, `otool`, a `.dSYM`), so none breaks.

**Not measured.** The effect on the size of each binary was not measured: that needs a release build.
Linux binaries were stripped before, so their size does not change; macOS and the Windows GNU build are
where a gain can show. `cargo xtask size` prints the sizes; run it on a build made with and one made
with `CARGO_PROFILE_RELEASE_STRIP=none` to get the number.

## Measuring: `cargo xtask size`

```sh
cargo xtask size                       # what is on disk now, nothing is built
cargo xtask size --zlib                # also packs every embedded font to see what packing would save
cargo xtask size --require             # fail when there is no release file (CI)
cargo xtask size --bloat --no-files    # cargo bloat for the app and the CLI
cargo xtask size dist/                 # also list these files, or the files below this folder
```

It prints Markdown and builds nothing:

- **Release files:** `reissbrett`, `reissbrett-cli`, `reissbrett-server` (and `.exe`) in
  `<target>/release` and `<target>/<triple>/release`, and the browser build's `reissbrett-web.wasm` in
  `web-release`. The target folder is `--target-dir`, else `CARGO_TARGET_DIR`, else `target`. A folder
  with none says so; `--require` makes that a failure.
- **Fonts:** one row per family and state (embedded, or left out of the core), faces, bytes, MiB, and
  the totals. The rows come from the `reissbrett-text` crate the tool itself was built with, so they
  are those of a default (core) build unless the tool was built with `REISSBRETT_EMBED_FONTS=all`.
  `--zlib` adds the packed size per family, with the web build's setting (best compression).
- **Other data:** the folders under `assets/` and `crates/ui-egui/locales`, as files on disk. The
  binaries embed only part of `assets/` (a few app icons) and the translations packed, so these are
  upper bounds, not shares of a binary.
- **`--bloat`:** `cargo bloat --release --crates -n 30` for `reissbrett` and `reissbrett-cli`, when
  `cargo-bloat` is installed (otherwise it fails and says how to install it into `.bin/cargo`:
  `cargo install cargo-bloat --locked --root .bin/cargo`). cargo-bloat needs the symbols the release
  profile strips, so the command sets `CARGO_PROFILE_RELEASE_STRIP=none` for its build (unless you set
  it). The code is the same; the file is bigger. It builds, as `cargo bloat` always does, and a
  release build made with the stripping profile is probably not reused for it (unchecked).

The CI side is the workflow `size-report.yml` (below).

## Packed native fonts: not done

The ticket asks whether the native build should embed fonts zlib-packed, as the web build does
(`crates/text/build.rs` `pack_font`, `crates/text/src/embedded.rs`). It was looked at after the font
core reduction and **not done**, for lack of a measurement of its cost, which is the ticket's own
condition.

**Gain, computed from the files** of the craft-fonts commit CI pins (`37827adc`), zlib level 9 (the web
build's setting) over the faces of `crates/text/core-fonts.txt`:

| Family | Bytes | Packed | Saved |
|---|---:|---:|---:|
| BIZ UDPGothic | 9,310,284 | 6,046,672 | 3,263,612 |
| NanumGothic | 2,054,744 | 684,745 | 1,369,999 |
| Liberation Sans, Serif, Mono | 4,359,164 | 2,370,865 | 1,988,299 |
| Inter | 1,669,200 | 806,209 | 862,991 |
| Noto Sans Symbols 2 | 1,233,128 | 535,455 | 697,673 |
| Noto Sans Arabic | 844,676 | 453,558 | 391,118 |
| the other Noto Sans (Symbols, Devanagari, Georgian, Thai, Hebrew) | 1,167,160 | 651,020 | 516,140 |
| **Core** | **20,638,356** | **11,548,524** | **9,089,832 (8.7 MiB, 44%)** |

Against the binaries of the ticket less the 25.4 MiB the core already took out, that is about 8% of
`reissbrett` and 12% of `reissbrett-cli`, and the same off the Docker image's CLI. (An estimate: the
binaries after the core reduction were not built. `cargo xtask size --zlib` prints this table for
the build you have.)

**Cost, not measured.** The web build's catalog decodes every face on its first use. A native build
would pay that on the main path:

- The font database reads every embedded face when it is first used (`raw_db` in
  `crates/text/src/fontdb.rs`), and the UI hands the faces to egui at start-up
  (`crates/ui-egui/src/theme.rs`). Both need the bytes, so all 19.7 MiB would be inflated at the first
  frame (the order of 0.1 s on a 2019 Intel laptop, a guess).
- Embedded static bytes are demand-paged: pages nobody reads stay out of memory. Inflated bytes live
  on the heap: about 19.7 MiB resident for good, for every start, to save 8.7 MiB of disk.

A design that avoids both exists (decode per face, on the first use of that face, and index the
database by family without reading the bytes), but it changes the font database's start-up path, and
nothing can be measured while release builds are off. The ticket's condition is "not at the cost of
performance", so this waits. To pick it up: build the CLI and the app with and without packing, then
compare `cargo xtask size`, the time to the first frame (`reissbrett --control` and `ui.screenshot`)
and the resident memory of a started app. The stash of an earlier attempt (a `REISSBRETT_PACK_FONTS`
build switch that reuses `pack_font` for a native build) has the build-side half.

## CI: the size report

`.github/workflows/size-report.yml` (a pull request to `main`, or started by hand) builds the release
binaries of the app, the CLI and the server on Ubuntu, runs `cargo xtask size --require --zlib` and
writes the output to the job summary and to an artifact, and does the same with `--bloat` in a second
job for the crate table. It reports; it never fails the pull request on a size (no budget is set until
there is a measured baseline to set one from).
