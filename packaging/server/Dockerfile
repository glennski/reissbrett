# reissbrett-server in a container, with the web editor and reissbrett-cli. How to run it:
# packaging/server/README.md (the server: docs/server.md). Build from the repository root:
#
#   docker build -f packaging/server/Dockerfile -t reissbrett-server .
#
# Three stages: the web client (trunk, wasm), the server and the CLI (cargo), and a small image
# with only the results. The image runs as an unprivileged user, keeps its files in the /data
# volume and reads /etc/reissbrett-server/server.toml: it listens on 0.0.0.0:47900, keeps its data
# in /data and serves the web client from /srv/reissbrett-web, which turns accounts on (the first
# start prints a setup token to the log). Mount your own server.toml without `web_dir` to run the
# plain collaboration server as before. `docker stop` sends SIGTERM: the server saves open files
# and stops gracefully.
#
# Fonts: Reissbrett embeds the optional craft-fonts checkout (CRAFT_FONTS_DIR, see .cargo/config.toml).
# The browser has no system fonts, so the web editor can't draw text without it. Pass a checkout of
# storytold/craft-fonts as a named build context (the release workflow does):
#
#   docker build -f packaging/server/Dockerfile --build-context craft-fonts=../craft-fonts ...
#
# Without it the context is empty and the build carries on with the fonts egui ships.
FROM scratch AS craft-fonts

# --- the web client ---------------------------------------------------------------------------
FROM rust:1-bookworm AS web
COPY packaging/web/install-trunk.sh /tmp/install-trunk.sh
RUN rustup target add wasm32-unknown-unknown \
 && sh /tmp/install-trunk.sh \
 && rm /tmp/install-trunk.sh
WORKDIR /src
COPY . .
COPY --from=craft-fonts / /craft-fonts
ENV CRAFT_FONTS_DIR=/craft-fonts
# Writes /src/dist/web (Trunk.toml: dist = "../../dist/web").
RUN cd apps/reissbrett-web && trunk build --release

# Export only the static browser build for Web preview.
FROM scratch AS web-dist
COPY --from=web /src/dist/web/ /

# --- the server and the command line ----------------------------------------------------------
FROM rust:1-bookworm AS build
# Which fonts the server and the CLI embed: `core` (the default: Inter, the UI languages' fonts and
# the glyph fallbacks, docs/fonts.md) or `all` (every family: Roboto, Open Sans, Lato, Poppins ...,
# about 25 MiB more). A container with a connection can instead fetch a missing family when it runs
# with REISSBRETT_ALLOW_FONT_DOWNLOADS=1; one without a connection needs `all`:
#
#   docker build -f packaging/server/Dockerfile --build-arg REISSBRETT_EMBED_FONTS=all ...
ARG REISSBRETT_EMBED_FONTS=core
ENV REISSBRETT_EMBED_FONTS=$REISSBRETT_EMBED_FONTS
WORKDIR /src
COPY . .
COPY --from=craft-fonts / /craft-fonts
ENV CRAFT_FONTS_DIR=/craft-fonts
RUN cargo build --release --locked -p reissbrett-server -p reissbrett-cli \
 && mkdir -p /out/data /out/backups \
 && printf 'listen = "0.0.0.0:47900"\ndata = "/data"\nweb_dir = "/srv/reissbrett-web"\n' > /out/server.toml

# --- the image --------------------------------------------------------------------------------
# glibc and libgcc only, no shell; "nonroot" is uid 65532.
FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /src/target/release/reissbrett-server /usr/local/bin/reissbrett-server
COPY --from=build /src/target/release/reissbrett-cli /usr/local/bin/reissbrett-cli
COPY --from=build /out/server.toml /etc/reissbrett-server/server.toml
COPY --from=web /src/dist/web /srv/reissbrett-web
COPY --from=build --chown=nonroot:nonroot /out/data /data
COPY --from=build --chown=nonroot:nonroot /out/backups /backups
# The server's allocator (mimalloc) hands freed memory back to the system at once; by default it
# waits for a later allocation, which an idle server may not make for a long time (measured: a
# 180 MB file's memory stayed resident for minutes after everyone left).
ENV MIMALLOC_PURGE_DELAY=0
USER nonroot
VOLUME /data
VOLUME /backups
EXPOSE 47900
STOPSIGNAL SIGTERM
ENTRYPOINT ["/usr/local/bin/reissbrett-server", "--config", "/etc/reissbrett-server/server.toml"]
