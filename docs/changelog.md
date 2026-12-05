# Changelog (`CHANGELOG.MD`)

`CHANGELOG.MD` in the repository root tells, per released version, what changed, in prose that a
user can read. It is the source of the release message: the section of a version is attached to
that version's GitHub release. It sits next to [`AGENTS.md`](../AGENTS.md) (a verbatim copy of
upstream's standard, so this file carries the repo's own rule) and [`branching.md`](branching.md).
The file name is exactly `CHANGELOG.MD`; scripts must not guess another spelling.

## What is tracked

- **Every final version** (`X.Y.Z`) has its own section. Release candidates (`X.Y.Z-rc.N`) have none:
  their changes belong to the section of the version they lead to.
- The version in progress has its section at the top with the date `unreleased`. When the final
  release is cut, `unreleased` becomes the release date (ISO, `YYYY-MM-DD`).
- Newest version first. Old sections are not rewritten except to fix a mistake.

## Format (machine readable)

```markdown
# Changelog

## [0.20.0] - unreleased

A short paragraph: what this version is about, in plain words.

### Added
- **Font manager.** What the user can now do, then the names for CLI and MCP (`font.replace`).
  (RSB-112, RSB-113)

### Changed
- ...

### Fixed
- ...

### Known gaps
- What is not finished or not verified, so nobody has to find out by trying. (RSB-114)

## [0.19.1] - 2026-12-03
...
```

Rules a script can rely on:

- A version heading matches `^## \[(\d+\.\d+\.\d+)\] - (\d{4}-\d{2}-\d{2}|unreleased)$`. No suffix
  such as `-rc.1` ever appears in a heading.
- The text of a version runs from its heading to the next line that starts with `## [` or to the end of
  the file. That text, unchanged, is the release message.
- Sub-headings are `###` and only these: `Added`, `Changed`, `Fixed`, `Removed`, `Security`, `Known gaps`.
  Leave out the ones with no entry.
- One entry is one list item that starts with a short bold label, then the explanation. Ticket ids
  (`RSB-123`) and issue or PR numbers go in brackets at the end of the item.
- No HTML, no tables inside a version section (they do not survive a release message everywhere).

## How to write it

- Write for the person who uses the app or the CLI, not for the person who reads the diff: what can
  they do now that they could not, what behaves differently, what was broken. Name the command or
  window so they can find it.
- Be fuller than a commit subject: say why it matters, what the limits are, how to switch it
  off if there is a choice. Several sentences are fine; one line per item is not required.
- Say what does not work yet under `Known gaps` (AGENTS.md rule 15: no partial behaviour presented
  as finished). A feature that exists only in the desktop app, only after consent, or only
  unverified in a browser says so.
- Language: English, like the rest of the repository.

## Who writes it, and when

- The entry is written **on the version branch `X.Y.Z`**, by whoever merges or commits the work there,
  in the same series (not on a sub-branch: parallel sub-branches would all edit the same lines
  and conflict). A change with a user-visible effect needs an entry before the version is merged into `main`.
- Before the version's pull request, read the section once from top to bottom: every ticket targeted at
  the version appears with its real state, `Known gaps` is honest, the date is still `unreleased`.
- At the final release: set the date, commit, and attach the section as the release message
  (`gh release edit vX.Y.Z --notes-file <the section>`; prereleases keep the generated notes).
  Releases cut with `prerelease.yml` do not take the text themselves yet; that step is manual until
  a workflow change lands in its own sub-branch (docs/branching.md, step 3).
- Dependency bumps, CI and internal refactors without a visible effect do not need an entry.
