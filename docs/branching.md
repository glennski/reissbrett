# Branching in Reißbrett

This is how this fork works. It replaces upstream's habit of one branch and one pull request per
change; everything else in [`AGENTS.md`](../AGENTS.md) (checks, tests, licences, one topic per commit
series) still holds. `AGENTS.md` is a verbatim copy of upstream's standard and stays unedited, so the
branch rules live here. Where `AGENTS.md` speaks of a pull request for each change, this file wins.

The fork has one maintainer. The aim is one gate and one review point per **version**, not per change.
**There is exactly one pull request per version: `X.Y.Z` → `main`, opened when the version is
ready and followed by its release. No other change gets a pull request, however big or risky.**

## Branches

| Branch | Lives | Purpose |
|---|---|---|
| `X.Y.Z` (for example `0.20.0`) | for good, never deleted | One per version. Ordinary work is committed here directly. |
| `main` | for good | The latest merged version. Moves only when a version is merged into it. |
| `<type>/X.Y.Z/<topic>` (for example `ci/0.20.0/macos-split-build`) | until merged | A sub-branch of a version: for a major change (below) or for work in progress. It is merged into `X.Y.Z` with a merge commit, never through a pull request, and deleted after the merge. |

`<type>` is `feature`, `fix`, `docs`, `ci` or `chore`. `<topic>` is lower case with hyphens.
The type comes first and the version second because git cannot hold both `0.20.0` and
`0.20.0/feature/…` as branches (the first is a file in `refs/heads`, the second needs a directory).

## Order of work for a version

The maintainer's order for every version, whichever it is. It decides **when** checks run, so where
[`AGENTS.md`](../AGENTS.md) says to run the checks of a crate for each change (rule 33, "Checks"), this
file wins: they run bundled, after the development, not per change.

1. **Read every ticket of the version first** (all of them, with descriptions and comments).
2. **Develop the code for all tickets** and **commit locally**. While developing, compile only
   (`cargo fmt`, `cargo check -p <crate>`) and run just the targeted tests of the code you write.
   No full test suite, no workspace clippy, no review per change. Nothing is pushed and no release is cut.
3. **Then test once, bundled** (`scripts/test/run.sh` runs all of it and reports each stage; see [`scripts/README.md`](../scripts/README.md)): `cargo fmt --check`, `cargo xtask layers`, `cargo xtask parity`,
   `cargo xtask assets`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`, an
   independent review of the changes and, for UI work, a real run of the app with screenshots and
   the accessibility tree.
4. **Then correct:** fix what step 3 found and commit the corrections as commits of their own; run the
   bundled checks again.
5. **Only when everything counts as finished** do the changelog ([`changelog.md`](changelog.md)), the
   ticket states, the version's pull request and the release (prereleases first).

## Working on a version

1. **Start a version.** Branch `X.Y.Z` from `main` and set its version in the first commit
   (`cargo xtask version set X.Y.Z`).
2. **Commit on the version branch.** Work goes straight onto `X.Y.Z` in small commits, one topic per
   commit series. While you develop, compile (`cargo fmt`, `cargo check -p <crate>`) and run the
   targeted tests of what you write; the full checks (`cargo clippy`, `cargo test`, see "Order of
   work") run bundled once the tickets are developed, then the corrections follow as their own
   commits. No branch and no pull request per change.
3. **Major changes get a sub-branch.** Use `<type>/X.Y.Z/<topic>` for anything large, risky or
   experimental that may not land: changes to `.github/workflows/`, to the trust lists in
   `packaging/` (for example `REVIEWED_STABLE_RELEASE_CALLERS`), to release, signing, authentication
   or secrets handling, and anything that touches many crates. Small changes need no branch. Work on
   the sub-branch under the same rule as on the version branch (compile while developing, bundled checks afterwards), and read its diff yourself before
   merging (`git diff X.Y.Z...<branch>`). A sub-branch stays local; push it only to keep work from
   being lost (a long task, another machine): the pushed copy is a backup, not a review step.
4. **Merge the sub-branch into `X.Y.Z` yourself** with a merge commit (`git merge --no-ff`) once it
   is done and compiles (the bundled checks run on the version branch afterwards), then delete it, locally and on GitHub if it was pushed. **There is no
   pull request for it.** A sub-branch that does not land is deleted unmerged, or kept local.
5. **Check the version branch yourself, and run CI when it counts.** A push to `X.Y.Z` starts no
   workflow: the bundled checks (step 2 and "Order of work") are the gate while you work, and each push
   used to cost a full CI run. Continuous integration (`ci.yml`, `lockfile.yml`, `packaging-lint.yml`,
   `sonarcloud.yml`) runs on the version's pull request, on pushes to `main`, and when started by
   hand. Start it by hand before a prerelease, since its tag points at the branch tip:
   `gh workflow run ci.yml --ref X.Y.Z`, then `gh run list --branch X.Y.Z`. In `ci.yml` formatting and
   clippy run on a runner of their own beside the tests (`cargo xtask lint` and `cargo xtask verify`;
   `cargo xtask ci` runs both on your machine).
6. **Cut prereleases from the version branch** (see Releases). Fix what they show with more commits.
7. **Merge the version into `main` with the one pull request** `X.Y.Z` → `main` when the version is
   ready. The gate (`ci.yml`) runs on that pull request. Merge with a merge commit and keep `X.Y.Z`,
   then cut the release. `main` is then the latest merged version, not necessarily the tip of the
   newest version branch.

An older version branch (a fix for `0.19.1` while `0.20.0` is under way) takes fixes the same way and
goes into `main` with its own version pull request; carry the fix to the newer version branches if it
applies there too. A hotfix that must not wait is a patch version of its own (`0.19.2`), branched from
`main`, with the same one pull request when it is ready.

0.19.1 and its release candidates were cut from `main`, before this model; its final release is too.
The first version branch under this model is `0.20.0`.

## Releases

A prerelease is cut from the version branch: run [`prerelease.yml`](../.github/workflows/prerelease.yml)
with that branch as the ref and a version such as `0.20.0-rc.1`
(`gh workflow run prerelease.yml --ref 0.20.0 -f version=0.20.0-rc.1`). The release tag points at the
branch tip it was built from, so check the branch (step 5) before you start it.
The final release uses the same workflow with the plain version (`-f version=0.20.0`, the version the
branch carries): the release is not marked as a prerelease and the server image also gets `latest`.
Releases are unsigned (see [`fork-of-figcraft.md`](fork-of-figcraft.md)).

The macOS app is a separate run, so a missing hosted macOS runner never holds up the rest. After the
release exists (draft or published), start
[`prerelease-macos.yml`](../.github/workflows/prerelease-macos.yml) from the same commit with the same
version (`gh workflow run prerelease-macos.yml --ref 0.20.0 -f version=0.20.0-rc.1`). It attaches the
macOS files and their checksums to that release. If the branch has moved on since, it refuses; cut the
next release candidate instead.

## Agents

An agent commits on the version branch as described and runs the bundled checks of "Order of work" before it pushes (not a full test run per change). It
puts a major change on a `<type>/X.Y.Z/<topic>` sub-branch and merges it into the version branch
itself; it never opens a pull request for it. It asks before it opens the version's pull request,
merges a version into `main`, deletes a branch that was not its own sub-branch, or starts a release,
unless the maintainer has given a standing permission for that step.

## Deleting

Never delete a version branch or `main`. Delete a `<type>/…` sub-branch only after it is merged into
its version branch (or you have decided it does not land).
