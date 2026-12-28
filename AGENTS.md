# Reißbrett development

## Work on the version branch

- Start from the current `X.Y.Z` branch. Read the tickets relevant to the task and trace the code before changing it. Keep commits small and stage only the intended paths and changes.
- Use a local `<type>/X.Y.Z/<topic>` branch for large changes, including CI, packaging, releases and authentication. Review the diff before merging it into the version branch. Open one pull request per version, from `X.Y.Z` to `main`. [Branch and release procedure](docs/branching.md)
- Get the maintainer's authorization before pushing, opening or merging the release PR, publishing or deleting shared branches or tags. Existing authorization covers the actions it names.
- Keep user-visible changes in the version's `CHANGELOG.MD` section. Update the parity checklist when command coverage changes. [Changelog format](docs/changelog.md)

## Pick checks for the change

- While developing, use `cargo fmt --all --check`, `cargo check -p <crate>` and the affected tests. `bash scripts/test/run.sh --quick -p <crate>` runs focused checks. Report what actually ran.
- Before the version PR or release, run the bundled checks in [the version procedure](docs/branching.md) and fix failures. For a UI change, check the running app with keyboard input, screenshots and the accessibility tree. For a browser change, use [Web preview](packaging/web/README.md#development-preview).
- For a bug with a useful regression case, add the smallest test that fails on the previous behavior. Keep the existing safety and compatibility coverage.

## Find the entry points

- `crates/engine/src/cmd/` is the command registry. Menus, shortcuts, CLI, the control channel and MCP use the same commands. Panels read engine state and write through `app.run` or `app.set_props`. Use theme tokens and translated UI labels with English as the key. `cargo xtask layers` checks crate boundaries and `cargo xtask parity` checks command coverage.
- `crates/ui-egui` holds the shared UI, `apps/reissbrett` runs it on desktop and `apps/reissbrett-web` in the browser. Run the desktop app with `cargo run -p reissbrett -- --control <port>`. [Architecture](docs/architecture.md) · [Control protocol](docs/control-protocol.md)
- `crates/mcp` and `apps/reissbrett-cli` expose the automation interface. Require automation read and write roots and enforce them on file access. `apps/reissbrett-server` handles online files, accounts and collaboration. [MCP](docs/mcp.md) · [Server](docs/server.md)
- See [local tools](docs/local-tools.md) for the portable Rust toolchain, [fonts](docs/fonts.md) for build inputs and [Graphify](docs/graphify.md) for optional code navigation.

## Preserve compatibility and provenance

- Follow the repository's MIT/Apache-2.0 licences, `NOTICE` and `ATTRIBUTION.md`. Record the provenance of new assets and fixtures. Check a new dependency's licence and keep shared `craft-libs` dependencies at the same revision. Run `cargo xtask assets` when assets change.
- Preserve existing documents and command contracts. Keep secrets and personal data out of code, fixtures, logs and requests. Report vulnerabilities through the repository's private security advisory.
