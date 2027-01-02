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

### Two connected servers

`deploy/pair.sh` starts two servers that know each other, *Relay North* and *Relay South*, each with its own database and its own Caddy, and a mail server for tests. It needs Docker, on Windows inside WSL.

| Command | |
|---|---|
| `deploy/pair.sh up` | Builds and starts everything. Again after changes in the code; the data stays |
| `deploy/pair.sh fill` | 1000 accounts and 100 channels on each server, some of them shared |
| `deploy/pair.sh load steady=45,20` | Load test: here 45 seconds with 20 messages per second. See [load.rs](../crates/relay-client/examples/load.rs) for the other steps |
| `deploy/pair.sh admin north user list` | The command line of one server |
| `deploy/pair.sh stop`, `start` | Stops, and starts again without building, for example after a restart of the computer |
| `deploy/pair.sh remove` | Deletes everything |

Apps connect to `localhost:18081` (north) and `localhost:18082` (south); browsers open <http://localhost:18081> and <http://127.0.0.1:18082>. Not `localhost` for both: browsers share cookies between ports, so signing in to one server would sign you out of the other. E-mails appear at <http://localhost:18025>. All accounts have the same password, which is in `load.rs`, so never let others reach these servers.

#### Results

31 December 2026, one PC with 8 logical processors (3.3 GHz) for *everything*: both servers, both databases, both Caddys and the 2000 simulated people. On a server of its own, more is possible. Half of all cases are quicker than the first number, 95 % quicker than the second.

| 2000 people connected | Send | Arrives, same server | Arrives, other server |
|---|---|---|---|
| 20 messages per second, channels almost empty | 0.3 s / 2.0 s | 0.3 s / 2.1 s | 0.7 s / 3.8 s |
| 10 messages per second, channels full | 0.2 s / 3.1 s | 0.1 s / 3.6 s | 0.4 s / 9.8 s |
| 20 messages per second, channels full | 1 to 7 s / 5 to 22 s | 1 to 8 s / 5 to 24 s | 3 to 15 s / 15 to 53 s |
| The same, one server restarts in between | 1.2 s / 7.8 s | 1.3 s / 8.7 s | 3.0 s / 15.3 s |

* In none of these runs was a confirmed message lost or received twice, and none could not be decrypted.
* The last two rows show the limit of this PC: all processors are busy, 3 of them with the simulated people. Each of them decrypts a full page of messages when they write for the first time.
* 200 files of 2 MB, 20 at a time: 29 MB per second. 1000 searches, 50 at a time: 21 ms / 35 ms.
* A server takes less than 170 MB of memory with 1000 people, its database less than 300 MB.

## Test

| What | Command |
|---|---|
| Libraries, server, command line | `cargo test --workspace --exclude relay-android` |
| Damaged data, longer than usual | `RELAY_FUZZ_SECONDS=300 cargo test --release -p relay-fuzz` |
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

For a tag such as `v0.2.0` the workflow also prepares a draft of a release, with checksums, a list of all parts and a proof of origin. It builds the web clients twice and stops if the files differ. `deploy/web-package.sh` does the same on your computer.

The window of an installed app runs no program except its own: `page()` in `main.rs` sets the policy. So call functions of `dom.js` only through `dom.rs`, and never use `document::eval`; it does nothing in a release.

## Dialogs

Both clients build dialogs from the same few parts with the same names, in `clients/web/src/ui.tsx` and `crates/relay-app/src/ui.rs`. Their look is in `design/relay.css`, their icons in `design/icons.json`.

| Part | For |
|---|---|
| `Panes` | A dialog with areas: names at the left, on phones behind a button |
| `Group` | What belongs together, in one frame under one heading |
| `Line` | One thing in a group: what it is, how it stands, and the button for it. Its form opens below |
| `Adder` | A button for something new, whose form goes away when it is done |
| `Form` | `stick`: the button of a long form stays in sight. `inline`: one field with its button beside it |
| `IconButton` | Only for actions that repeat in a list. Always with a label |

The phone apps draw to the edges of the screen. Whatever uses the whole screen leaves `--top` and `--bottom` free, for the clock and the bar at the bottom.

Choices apply at once; texts need *Save*. What cannot be undone is last, in red, and asks first.

## Languages and emojis

`locales/en.json` is the original; every other language has the same keys in the same order. Tests in both clients and in the server compare the keys and the gaps such as `{name}`.

* **Plurals:** texts with a number end in `_one` and `_other`. Polish also has `_few` for 2 to 4.
* **One more language:** add `locales/xx.json`, make the names of the emojis (below), and add a line to `LANGUAGES` in `clients/web/src/i18n.ts`, to `languages!` in `crates/relay-app/src/texts.rs` and to the list in `crates/relay-server/src/mail.rs`. Languages that are written from right to left, or have more plural forms, need more than that.
* **Emojis:** `clients/web/scripts/emoji.mjs` makes `locales/emoji.json` and the names in `locales/emoji/`; the first lines there say how.
* Only English and German were written by hand. The others were translated by machine and need a reader who speaks them. Corrections are very welcome.

## Rules

* Cryptography only in `relay-crypto`, rules about rights only in `relay-proto::policy`.
* `docs/api.md` describes every request, field and value. `crates/relay-server/tests/api_doc.rs` compares it with the code, `crates/relay-crypto/tests/api_vectors.rs` checks the test vectors, and the browser tests run the small client from `docs/examples`.
* No text in code. Add each text to all files in `locales/`; a test compares them.
* Whatever reads data from others gets a place in `crates/relay-fuzz`.
* Servers compare what their people sent with what comes back (`said` in `relay-store/src/peers.rs`). A new field in `Content` makes messages look forged to the sending server if the hub is older and drops it. So add fields for open channels only together with a new protocol number.
* No `unsafe`, except in `relay-android` and in one function of `relay-plugin-sdk`.
* No request to other servers, no fonts or scripts from outside.
