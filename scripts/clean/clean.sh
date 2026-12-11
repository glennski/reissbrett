#!/usr/bin/env bash
# Free the disk this repository fills: build output, Docker's build cache, packed images.
# Every group is shown with its size first and asked about one by one; nothing is removed
# without a yes (or --yes).
#
#   scripts/clean/clean.sh [--docker] [--build] [--dist] [--yes] [--deep] [--dry-run]
#
#   --docker   Docker's build cache and unused images (what scripts/docker/build.sh leaves)
#   --build    cargo's incremental data under target/ (compiles again where it is missing, quickly)
#   --dist     dist/ (packed images and archives) and .cache/ (the fonts checkout)
#              With none of the three, all of them are offered.
#   --yes      don't ask
#   --deep     remove all of it: Docker's whole build cache (the next image build compiles from
#              scratch, about 15 minutes) and the whole of target/ (`cargo clean`)
#   --dry-run  show what would go, remove nothing
#
# By default the Docker build cache keeps its newest 10 GB, so a rebuild stays fast.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

DO_DOCKER=0 DO_BUILD=0 DO_DIST=0 YES=0 DEEP=0 DRY=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    -h | --help) sed -n '2,/^set -euo/p' "$0" | sed '$d'; exit 0 ;;
    --docker) DO_DOCKER=1 ;;
    --build) DO_BUILD=1 ;;
    --dist) DO_DIST=1 ;;
    --yes) YES=1 ;;
    --deep) DEEP=1 ;;
    --dry-run) DRY=1 ;;
    *) echo "error: unknown option: $1 (see --help)" >&2; exit 1 ;;
  esac
  shift
done
if [[ $DO_DOCKER$DO_BUILD$DO_DIST == 000 ]]; then DO_DOCKER=1 DO_BUILD=1 DO_DIST=1; fi

size() { du -sk "$@" 2>/dev/null | awk '{k+=$1} END {printf "%.1f GB", k/1048576}'; }

# ask <question>: yes when --yes, or the answer starts with y; no without a terminal.
ask() {
  [[ $YES -eq 1 ]] && return 0
  [[ -t 0 ]] || return 1
  local a; read -r -p "$1 [y/N] " a || return 1
  [[ "$a" == [yYjJ]* ]]
}

# run <command...>: the command, or just its text with --dry-run.
run() {
  if [[ $DRY -eq 1 ]]; then echo "  would run: $*"; else "$@"; fi
}

if [[ $DO_DOCKER -eq 1 ]]; then
  echo "== Docker =="
  if command -v docker >/dev/null && docker info >/dev/null 2>&1; then
    docker system df 2>/dev/null | sed 's/^/  /'
    if ask "Free the build cache$([[ $DEEP -eq 1 ]] || echo ' (keeping the newest 10 GB)') and dangling images?"; then
      if [[ $DEEP -eq 1 ]]; then run docker buildx prune --all --force; else run docker buildx prune --force --keep-storage 10GB; fi
      run docker image prune --force
    fi
  else
    echo "  the Docker daemon isn't running: skipped"
  fi
fi

if [[ $DO_BUILD -eq 1 ]]; then
  echo "== target/ =="
  if [[ -d target ]]; then
    echo "  target/: $(size target)"
    if [[ $DEEP -eq 1 ]]; then
      if ask "Remove the whole of target/ (cargo clean)?"; then
        if [[ -x .bin/env.sh || -f .bin/env.sh ]]; then . .bin/env.sh; fi
        run cargo clean
      fi
    else
      inc="$(find target -type d -name incremental -prune 2>/dev/null)"
      if [[ -n "$inc" ]]; then
        echo "  incremental data: $(echo "$inc" | xargs du -sk 2>/dev/null | awk '{k+=$1} END {printf "%.1f GB", k/1048576}')"
        if ask "Remove the incremental data (the next build recompiles what it needs)?"; then
          echo "$inc" | while read -r d; do run rm -rf "$d"; done
        fi
      else
        echo "  no incremental data"
      fi
    fi
  else
    echo "  no target/"
  fi
fi

if [[ $DO_DIST -eq 1 ]]; then
  echo "== dist/ and .cache/ =="
  found=()
  for d in dist .cache; do [[ -d "$d" ]] && found+=("$d"); done
  if [[ ${#found[@]} -gt 0 ]]; then
    for d in "${found[@]}"; do echo "  $d/: $(size "$d")"; done
    if ask "Remove ${found[*]}?"; then
      for d in "${found[@]}"; do run rm -rf "$d"; done
    fi
  else
    echo "  neither exists"
  fi
fi
echo "done"
