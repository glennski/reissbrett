#!/usr/bin/env bash
# Build the server image (reissbrett-server with its web editor and reissbrett-cli) from this
# checkout, without a release, and pack it for a Docker host:
#
#   dist/docker/reissbrett-server-<version>-dev-<arch>.tar.gz   `docker save | gzip` of the image
#   dist/docker/reissbrett-server-<version>-dev-docker.zip       docker-compose.yml, .env.example,
#   dist/docker/docker-compose.yml                               Caddyfile, README (as a release's)
#
# The image is also loaded into the local Docker as local/reissbrett-server:<version>-dev (and
# :dev). `dist/` is ignored by git.
#
# Usage: scripts/docker/build.sh [--platform linux/amd64|linux/arm64] [--fonts core|all]
#                                [--exact] [--no-archive] [--no-fonts-checkout] [--clean | --no-clean]
#   --platform  default linux/amd64 (the other one is emulated here and slow)
#   --fonts     which font families the server and CLI embed (docs/fonts.md); default core
#   --exact     build packaging/server/Dockerfile, the release's file, with no build cache
#               (slow; to check that the release will build). The default is scripts/docker/Dockerfile.dev,
#               which keeps cargo's registry and target directory between builds.
#   --no-archive    only load the image into the local Docker
#   --no-fonts-checkout   don't fetch craft-fonts when ../craft-fonts is missing: the web editor
#                   then can't draw text (the image carries only egui's own fonts)
#   --clean     afterwards free the Docker build cache and unused images without asking
#   --no-clean  afterwards leave them alone, and don't ask
#               Without either, a terminal gets the question (scripts/clean/clean.sh --docker);
#               a script or CI run never cleans on its own.
#
# After the first build a rebuild after a small change takes minutes, not an hour. Docker Desktop
# needs enough memory for a release build of the workspace (8 GiB or more).
#
# On the host:  gunzip -c reissbrett-server-<version>-dev-amd64.tar.gz | docker load
#               then `docker compose up -d` with the docker-compose.yml from here.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"
die() { echo "error: $*" >&2; exit 1; }

PLATFORM=linux/amd64 FONTS=core EXACT=0 ARCHIVE=1 FETCH_FONTS=1 CLEAN=ask
while [[ $# -gt 0 ]]; do
  case "$1" in
    -h | --help) sed -n '2,/^set -euo/p' "$0" | sed '$d'; exit 0 ;;
    --platform) PLATFORM="${2:-}"; shift 2 ;;
    --fonts) FONTS="${2:-}"; shift 2 ;;
    --exact) EXACT=1; shift ;;
    --no-archive) ARCHIVE=0; shift ;;
    --no-fonts-checkout) FETCH_FONTS=0; shift ;;
    --clean) CLEAN=yes; shift ;;
    --no-clean) CLEAN=no; shift ;;
    *) die "unknown option: $1 (see --help)" ;;
  esac
done
[[ "$PLATFORM" == linux/amd64 || "$PLATFORM" == linux/arm64 ]] || die "--platform is linux/amd64 or linux/arm64"
[[ "$FONTS" == core || "$FONTS" == all ]] || die "--fonts is core or all"

command -v docker >/dev/null || die "docker isn't installed"
docker info >/dev/null 2>&1 || die "the Docker daemon isn't running (start Docker Desktop)"

ARCH="${PLATFORM#linux/}"
VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p;}' Cargo.toml | head -1)"
[[ -n "$VERSION" ]] || die "no version in Cargo.toml"
TAG="$VERSION-dev"
IMAGE=local/reissbrett-server
DIST="$ROOT/dist/docker"
mkdir -p "$DIST"

# The fonts: ../craft-fonts if there is one, else the checkout the release uses (same commit as
# .github/workflows/prerelease.yml), kept in .cache/ (git-ignored).
FONTS_DIR=""
if [[ -d "$ROOT/../craft-fonts/fonts" ]]; then
  FONTS_DIR="$ROOT/../craft-fonts"
elif [[ $FETCH_FONTS -eq 1 ]]; then
  REF="$(awk '/checkout-craft-fonts/{f=1} f && /ref:/{print $2; exit}' .github/workflows/prerelease.yml)"
  [[ "$REF" =~ ^[0-9a-f]{40}$ ]] || die "can't read the craft-fonts commit from .github/workflows/prerelease.yml"
  FONTS_DIR="$ROOT/.cache/craft-fonts"
  if [[ "$(git -C "$FONTS_DIR" rev-parse HEAD 2>/dev/null || true)" != "$REF" ]]; then
    echo "fetching craft-fonts $REF into .cache/craft-fonts"
    rm -rf "$FONTS_DIR"; mkdir -p "$FONTS_DIR"
    git -C "$FONTS_DIR" init -q
    git -C "$FONTS_DIR" fetch -q --depth 1 https://github.com/storytold/craft-fonts.git "$REF"
    git -C "$FONTS_DIR" checkout -q FETCH_HEAD
  fi
else
  echo "warning: no craft-fonts: the web editor will not be able to draw text" >&2
fi

if [[ $EXACT -eq 1 ]]; then FILE=packaging/server/Dockerfile; CACHE=(--no-cache); else FILE=scripts/docker/Dockerfile.dev; CACHE=(); fi
CTX=()
[[ -n "$FONTS_DIR" ]] && CTX=(--build-context "craft-fonts=$FONTS_DIR")

REV="$(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
DIRTY=""; git diff --quiet HEAD -- 2>/dev/null || DIRTY="+changes"

echo "building $IMAGE:$TAG ($PLATFORM, fonts $FONTS, $FILE, commit $REV$DIRTY)"
docker buildx build \
  --platform "$PLATFORM" \
  --file "$FILE" \
  --build-arg "REISSBRETT_EMBED_FONTS=$FONTS" \
  --label "org.opencontainers.image.version=$TAG" \
  --label "org.opencontainers.image.revision=$REV$DIRTY" \
  --tag "$IMAGE:$TAG" --tag "$IMAGE:dev" \
  ${CTX[@]+"${CTX[@]}"} ${CACHE[@]+"${CACHE[@]}"} \
  --load .

if [[ $ARCHIVE -eq 1 ]]; then
  OUT="$DIST/reissbrett-server-$TAG-$ARCH.tar.gz"
  docker save "$IMAGE:$TAG" | gzip > "$OUT"
  # The compose file and the folder a release ships, pointing at the local image.
  IMAGE="$IMAGE" GIT_URL=https://github.com/glennski/reissbrett.git DIST="$DIST" packaging/server/package-compose.sh "$TAG" >/dev/null
  echo
  echo "image:   $IMAGE:$TAG (loaded here, also as :dev)"
  echo "archive: $OUT ($(du -h "$OUT" | cut -f1))"
  echo "compose: $DIST/docker-compose.yml, $DIST/reissbrett-server-$TAG-docker.zip"
  echo
  echo "on the host: gunzip -c $(basename "$OUT") | docker load, then docker compose up -d"
fi

# The build cache grows with every build (cargo's registry and target directory are cache mounts):
# offer to free it, with the sizes in front of the question.
case "$CLEAN" in
  yes) "$ROOT/scripts/clean/clean.sh" --docker --yes ;;
  ask) if [[ -t 0 && -t 1 ]]; then "$ROOT/scripts/clean/clean.sh" --docker; fi ;;
esac
