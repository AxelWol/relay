# Everything needed to build and test the Rust app for Linux (Ubuntu 24.04 or newer, Debian 13).
#   docker build -f deploy/app-linux.Dockerfile -t relay-app-build deploy
FROM ubuntu:24.04@sha256:541f4bc68ba6724c7bbf055e3f8e9fd1be134f690a5521a22e7904249ed82f09
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential pkg-config curl ca-certificates git file \
      libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev libssl-dev libdbus-1-dev libayatana-appindicator3-dev librsvg2-dev \
      xvfb xauth dbus-x11 gnome-keyring imagemagick x11-apps xdotool webkit2gtk-driver \
    && rm -rf /var/lib/apt/lists/*
RUN useradd -m build && install -d -o build -g build /src /target
USER build
ENV PATH=/home/build/.cargo/bin:$PATH CARGO_TARGET_DIR=/target
RUN curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0 \
    && curl -fsSL https://github.com/DioxusLabs/dioxus/releases/download/v0.7.10/dx-x86_64-unknown-linux-gnu.tar.gz | tar xz -C /home/build/.cargo/bin \
    && dx --version
WORKDIR /src
