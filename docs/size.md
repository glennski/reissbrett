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
