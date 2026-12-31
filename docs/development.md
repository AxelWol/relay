# Development

## Tools

Rust 1.94 or newer with `wasm32-unknown-unknown`, Node.js 26, PostgreSQL 18, `wasm-bindgen-cli` 0.2.131, `dioxus-cli` 0.7.10.

Tests need a PostgreSQL user that may create databases: `postgres://postgres:postgres@127.0.0.1:5432`, or set `RELAY_TEST_DATABASE_URL`. Each test creates a database of its own and removes it.

## Run

```bash
cd clients/web && npm ci && npm run wasm
cargo run -p relay-server --features testing --example dev     # throw-away server on port 8080, prints an invitation
npm run dev                                                    # http://localhost:5173
```

The throw-away server understands `RELAY_DEV_PEOPLE=5000` (that many accounts, to try large lists) and `RELAY_DEV_DIR=folder` (writes an invitation for an administrator and every e-mail into this folder instead of sending it). The browser tests use both.

The Rust client: `dx serve --desktop -p relay-app` from the root of the repository.

To look around without setting anything up, start `cargo run -p relay-client --example demo` instead of the throw-away server. It has example people and conversations on every security level; `anna` is the administrator, `ben`, `carla` and `david` are members. It prints their password, which is also in [demo.rs](../crates/relay-client/examples/demo.rs). In the app, enter `localhost:8080` as the address. To be two people at once, start the app a second time with `RELAY_DATA` set to another folder.

## Test

| What | Command |
|---|---|
| Libraries, server, command line | `cargo test --workspace --exclude relay-android` |
| Checks | `cargo clippy --workspace --all-targets`, `npm run check` |
| React components | `npm test` |
| React client in the browser | `npm run build && npm run rust-app && npm run e2e` |
| Rust client in the browser | `RELAY_CLIENT=rust npm run e2e` |
| Windows app | `RELAY_DESKTOP=path/to/relay.exe npx playwright test desktop` |
| Containers, backup, restore | `deploy/test.sh` |

The pictures of the documentation: `PICTURES=../../docs/images npx playwright test pictures`.

The browser tests are the same for both clients, so buttons and labels must be the same too. They run with the security headers of the container.

## Build the apps

| System | Command | State |
|---|---|---|
| Windows | `dx bundle --desktop --release -p relay-app --package-types msi` | tested |
| Linux | the same with `deb`; packages in `deploy/app-linux.Dockerfile` | starts on Ubuntu 24.04 |
| macOS (Apple Silicon) | the same with `dmg`, on a Mac | starts on macOS 15 and 26 |
| Android 11 and newer | `dx build --android --release -p relay-app --target aarch64-linux-android`, with SDK and NDK | starts in the emulator |
| iOS and iPadOS 26 and 27 | `dx build --ios --release -p relay-app`, on a Mac with **Xcode 26** | starts in the simulator |

iOS 27 ends apps that were built with Xcode 27 and do not use scenes. The window library of Dioxus 0.7 does not, so build with Xcode 26 until [this change](https://github.com/DioxusLabs/dioxus/pull/5893) is released.

`.github/workflows/apps.yml` builds all of them, starts all except the one for Windows, and checks a picture of the first page. To give the apps to people you need your own signing certificates from Microsoft, Apple and Google; the workflow builds unsigned packages.

## New emojis

`locales/emoji.json` is made by `clients/web/scripts/emoji.mjs`; the first lines there say how.

## Rules

* Cryptography only in `relay-crypto`, rules about rights only in `relay-proto::policy`.
* No text in code. Add each text to `locales/en.json` and `locales/de.json`; a test compares them.
* No `unsafe`, except in `relay-android` and in one function of `relay-plugin-sdk`.
* No request to other servers, no fonts or scripts from outside.
