# Scripts

| Folder | What |
|---|---|
| `docker/` | `build.sh` builds the server image from this checkout and packs it for a Docker host (`packaging/server/README.md`); `Dockerfile.dev` keeps cargo's downloads and build output between builds. |
| `test/` | `run.sh` runs the bundled checks of [`docs/branching.md`](../docs/branching.md) (format, layers, parity, assets, clippy, tests, doctests) with one line per stage, the short reason for a failure, and a log per stage under `target/test-logs/`. `--quick` limits it to the crates that changed. |
| `clean/` | `clean.sh` shows what fills the disk (Docker's build cache, `target/`, `dist/`, `.cache/`) and asks before it removes each group. `docker/build.sh` offers it when it ends. |

Each script has `--help`. Source `.bin/env.sh` first when the toolchain is the local one
([`docs/local-tools.md`](../docs/local-tools.md)); `test/run.sh` does it for you.
