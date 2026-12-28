#!/bin/sh
# Install the same prebuilt Trunk in both Linux Docker builds.
set -eu

version=0.22.2
arch=$(uname -m)
case "$arch" in
  x86_64) sha256=4a90216d93c553f3d8b7401fce0dee588e0fb1eb1c6a379ebac81fabe820f25b ;;
  aarch64) sha256=3485963cc854763d098a9702b5c98834fa7bfed7240a457ef00a5612b403c9e1 ;;
  *) printf 'Unsupported Trunk architecture: %s\n' "$arch" >&2; exit 1 ;;
esac

archive=$(mktemp)
trap 'rm -f "$archive"' EXIT
curl -fsSL --retry 3 -o "$archive" \
  "https://github.com/trunk-rs/trunk/releases/download/v$version/trunk-$arch-unknown-linux-musl.tar.gz"
printf '%s  %s\n' "$sha256" "$archive" | sha256sum -c -
tar -xzf "$archive" -C /usr/local/bin trunk
trunk --version
