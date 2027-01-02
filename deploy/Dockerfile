# syntax=docker/dockerfile:1
# Two images from one file:
#   docker build -f deploy/Dockerfile --target server -t relay-server .
#   docker build -f deploy/Dockerfile --target web    -t relay-web .
# Everything it starts from is named by its checksum, so that everybody builds from the same.

FROM node:26-trixie-slim@sha256:a74d637856659a6f5bb7e8e815a0c9c0be1901711ae0d0279c1e8a53e8d0c27e AS node

FROM rust:1.101.0-trixie@sha256:5acc77a1b13f4770295cabb9bec92ad15fea1f773af2e468a26af954b2fb31be AS rust
WORKDIR /src
ENV CARGO_TARGET_DIR=/target
RUN rustup target add wasm32-unknown-unknown

FROM rust AS server-build
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,id=relay-server,target=/target \
    cargo build --locked --release -p relay-server -p relay-admin \
 && cargo build --locked --release -p relay-plugin-poll --target wasm32-unknown-unknown \
 && mkdir -p /out/bin /out/plugins /out/data \
 && cp /target/release/relay-server /target/release/relay-admin /out/bin/ \
 && cp /target/wasm32-unknown-unknown/release/relay_plugin_poll.wasm /out/plugins/poll.wasm

# No shell, no package manager, and not root.
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd AS server
COPY --from=server-build /out/bin/ /usr/local/bin/
COPY --from=server-build /out/plugins/ /plugins/
COPY --from=server-build --chown=nonroot:nonroot /out/data /data
ENV RELAY_LISTEN=0.0.0.0:8080 RELAY_DATA_DIR=/data RELAY_TRUST_PROXY=true
EXPOSE 8080
VOLUME /data
HEALTHCHECK --interval=15s --timeout=5s --start-period=60s --start-interval=1s CMD ["/usr/local/bin/relay-server", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/relay-server"]

# The load generator of deploy/pair.sh. Not part of a normal installation.
FROM rust AS load-build
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,id=relay-load,target=/target \
    cargo build --locked --release -p relay-client --example load && cp /target/release/examples/load /load

FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd AS load
COPY --from=load-build /load /usr/local/bin/load
ENTRYPOINT ["/usr/local/bin/load"]

FROM rust AS web-build
COPY --from=node /usr/local/bin/node /usr/local/bin/
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN <<'S'
set -eu
ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm
ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx
case $(uname -m) in
  x86_64)  DX=4363e4ed2a3f1eb7f4d38d2d59aed59ce43271c44c16b425e92c89a64761fbe7 B=x86_64-unknown-linux-musl BG=98086fb6ceb07d67906c476c7d1ea86fa1a0c6b8ccf5d1023acdaf7088fec862 ;;
  aarch64) DX=8f1a17d3218700ffbe15e6540d936a178b2556fc801121a31082e3ba4ab9ef55 B=aarch64-unknown-linux-gnu BG=53f98cf62011e94bf073516921f15e48498a153677959921280a075797ca4709 ;;
esac
get() { curl -fsSL "https://github.com/$1" -o /tmp/x.tgz; echo "$2  /tmp/x.tgz" | sha256sum -c -; tar xzf /tmp/x.tgz -C "$3" --strip-components="$4"; rm /tmp/x.tgz; }
get "DioxusLabs/dioxus/releases/download/v0.7.10/dx-$(uname -m)-unknown-linux-gnu.tar.gz" $DX /usr/local/bin 0
get "wasm-bindgen/wasm-bindgen/releases/download/0.2.131/wasm-bindgen-0.2.131-$B.tar.gz" $BG /usr/local/bin 1
S
COPY clients/web/package.json clients/web/package-lock.json clients/web/
RUN --mount=type=cache,target=/root/.npm npm --prefix clients/web ci --no-audit --no-fund
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,id=relay-web,target=/target \
    cd clients/web && npm run wasm && npm run build && npm run rust-app

# Only the files that browsers load, see web-package.sh.
FROM scratch AS web-files
COPY --from=web-build /src/clients/web/dist /

FROM caddy:2.11.9-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0 AS web
# Copied without its special right to open low ports: the container listens on high ones instead.
RUN cp /usr/bin/caddy /tmp/caddy && mv /tmp/caddy /usr/bin/caddy && chown -R 1000:1000 /data /config
COPY deploy/Caddyfile /etc/caddy/Caddyfile
COPY --from=web-build /src/clients/web/dist /srv
USER 1000:1000
EXPOSE 8080 8443
HEALTHCHECK --interval=15s --timeout=5s --start-period=30s --start-interval=1s CMD ["wget", "-qO", "/dev/null", "http://127.0.0.1:2019/config/"]
