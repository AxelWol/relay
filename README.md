<h1><img src="design/icon.svg" width="40" height="40" alt=""> Relay</h1>

Messages for your team, sealed like a letter. Relay is a chat server that you run yourself, with teams, channels, files and end-to-end encryption that asks nothing difficult of the people who use it.

[![CI](https://github.com/axelwol/relay/actions/workflows/ci.yml/badge.svg)](https://github.com/axelwol/relay/actions/workflows/ci.yml)
[![Licence: MIT](https://img.shields.io/badge/licence-MIT-0b5d66)](LICENSE.md)

![A conversation in Relay. A picture from a message is open in a window beside the messages.](docs/images/preview.png)

> **State: 0.1, a first version.** The encryption has not been audited by outsiders. Calls, live streams, push notifications on phones and single sign-on are missing. Read [what it does not give you](docs/security/cryptography.md#what-this-does-not-give-you) before you rely on it.

[Why](#why) · [What it can do](#what-it-can-do) · [Start](#start) · [Apps](#apps) · [How it works](#how-it-works) · [Security](#security) · [Development](#development) · [Roadmap](#roadmap)

## Why

Slack and similar services can read what you write. Matrix cannot, but asks people to understand device verification, key backup and security phrases, and many give up. Relay looks for the point in between:

* **You learn three things:** a password or passkey, a recovery code on paper, and, if you want, a number to compare by phone.
* **Sign in, and everything is there.** Your history opens on each device. No second device is needed, and no key file.
* **You always see who can read a channel**, in words from everyday life:

| | Who can read it | New members see the past | Guests, bots | Other servers |
|---|---|---|---|---|
| **Postcard** | Members and the operator of the server | yes | yes | if you allow it |
| **Letter** | Members only | yes | yes, as visible members | if you allow it |
| **Sealed letter** | Members only | no | no | never |

The level of a channel can never be changed. If a server claims another one, the apps remember the right level, warn you and send nothing. Direct chats are always letters. In letters the apps also notice if the server leaves out, moves or swaps messages, or shows others something else.

![Creating a channel. The three levels are explained in one sentence each.](docs/images/levels.png)

## What it can do

* **Chat:** teams; private, team and public channels; direct chats with up to 10 people, to which more can be added; threads, reactions, mentions, editing, deleting for everybody. Buttons for bold, italic, headings and lists, and emojis.
* **Your own order:** the latest unread at the top, favourites, categories, groups that fold, a menu at each conversation, and an archive that can be searched, restored, saved to a file or deleted for good.
* **All your devices at once:** computers, phones and browsers show the same history, settings and order. Settings are encrypted, too.
* **Faces:** a photo, a drawn face or initials next to each name.
* **Files:** pictures, videos and PDF files appear as thumbnails. A click opens a window that does not block the conversation, can be moved and resized, and leads through all media and pages.
* **Nothing gets lost:** a line shows what is new since your last visit. Notices on the computer or by e-mail, for each conversation at once, hourly, daily or weekly, and never with the text of a message.
* **Search** across everything, on the device for encrypted channels.
* **Connected servers:** organisations write to each other, each on its own server. Administrators choose the servers, and people find the channels that are shared with them.
* **Extensions:** plugins in WebAssembly without access to network or files, webhooks, and bots with keys of their own.
* **Security for accounts:** passkeys, second factor, device list, new keys after a theft, safety numbers, app lock, and a note when somebody changes something.
* **Protection from strangers and scams:** they send a request first. You can block and report them, and your device warns of typical tricks.
* **Ways back in:** recovery code, key file for the safe, a new password by e-mail that cannot open old messages, and optional recovery by several administrators together, only for those who agree.
* **For thousands of people:** groups that open teams and channels, changes for many accounts at once, sign-up with few rights for new people.
* **A good start:** a bot greets new people with a message of the administrators and answers questions from the user manual, without AI.
* **Administration:** in the app and with one command line tool; tamper-evident audit log, storage periods, one encrypted file as backup.
* **Data protection:** one page in the settings for who reaches you and what others see. Place, time and device are removed from photos. E-mail addresses only if somebody wants them, no telemetry, export and erasure, templates for the GDPR.
* **For everybody:** built for WCAG 2.2 AA, keyboard, screen readers, light and dark.
* **Nine languages:** Danish, Dutch, English, French, German, Italian, Polish, Portuguese and Spanish, chosen by each person.
* **Your own look:** name, logo and colour of your organisation, always readable.

## Start

You need a Linux machine with Docker, for example Ubuntu 24.04 or newer, and a host name that points to it.

```bash
sudo apt install docker.io docker-compose-v2 docker-buildx git
git clone https://github.com/axelwol/relay.git
cd relay/deploy
sudo ./setup.sh
```

The script asks for host name and title, creates the keys, builds and starts the containers, gets a certificate and prints a link for the first administrator. Keep a copy of `deploy/secrets/relay_master_key` in a safe place.

To try it on your own computer without a host name:

```bash
cp .env.example .env    # set RELAY_SERVER_NAME=localhost and RELAY_TLS=internal
sudo ./setup.sh         # then open https://localhost and accept the certificate
```

[Administration](docs/admin-guide.md) explains settings, backup, updates and connecting servers.

## Apps

All clients use the same Rust library for encryption, sync and search.

| Client | Technology | State |
|---|---|---|
| Web, at `/` | React, TypeScript, Vite | Tested in Chromium and Edge |
| Web, at `/app-rs/` | Rust, WebAssembly | Tested in Chromium and Edge |
| Windows | Rust | Tested |
| Linux with a keyring, such as gnome-keyring | Rust | Tested by hand on Ubuntu 26.04; the package starts on Ubuntu 24.04 |
| macOS 15 and newer, Apple Silicon | Rust | The package starts on macOS 15 and 26; not tested by hand |
| Android 11 and newer, with *Android System WebView* 123 or newer | Rust | Starts in the emulator with Android 15 and 16; not yet run on a device |
| iPhone and iPad, version 26 and 27 | Rust | Starts in the simulator; not yet run on a device |

"Starts" means: a check on GitHub starts the app and looks at a picture of its first page. Signing in and chatting is tested automatically on Windows and in the browser, with the same code.

There are no signed packages yet, and no release. From the first release on, checksums and a proof of origin come with the files. [Development](docs/development.md#build-the-apps) shows how to build them. Passkeys work only in the React client.

## How it works

```mermaid
flowchart LR
  react[React client] & rust[Rust client] & bot[Bots] -- TLS 1.3 --> web[Caddy]
  web --> server[Relay server<br>Rust]
  server --> db[(PostgreSQL 18)] & files[(Files)]
  server <-- signed requests --> peer[Other Relay servers]
```

* **Groups** use MLS ([RFC 9420](https://www.rfc-editor.org/rfc/rfc9420)). When somebody leaves, the keys change in the same step.
* **Messages** are encrypted with AES-256-GCM and signed inside the encryption.
* **The history** is an archive of keys that only your account opens.
* **Two profiles:** `hybrid-pq` protects against future quantum computers; `bsi-c1` uses a suite listed by the German BSI. You choose once, at the first start.

| Folder | Content |
|---|---|
| [crates](crates) | Server, command line, Rust client and the libraries they share |
| [clients/web](clients/web) | React client and the browser tests for both clients |
| [plugins](plugins) | Example plugin |
| [design](design), [locales](locales) | Style sheet, fonts and texts of both clients |
| [deploy](deploy) | Containers, setup, backup, restore |
| [docs](docs) | Documentation |

[Architecture](docs/architecture.md) goes into detail, and the [critique](docs/critique.md) questions it.

## Security

* [Threat model](docs/security/threat-model.md): who might attack, where, what helps and what does not
* [Cryptography](docs/security/cryptography.md): the design and its limits
* [Recommendations of the BSI](docs/security/bsi.md): what is met and what is not
* [Report a weakness](SECURITY.md), not in a public issue

The most important limits: no external audit, the web client has to trust the server that delivers it, and the server sees who writes to whom and when.

## Documentation

| For | |
|---|---|
| People who chat | Using Relay: [English](docs/user-guide.md), [Dansk](docs/da/user-guide.md), [Deutsch](docs/de/benutzerhandbuch.md), [Español](docs/es/user-guide.md), [Français](docs/fr/user-guide.md), [Italiano](docs/it/user-guide.md), [Nederlands](docs/nl/user-guide.md), [Polski](docs/pl/user-guide.md), [Português](docs/pt/user-guide.md) |
| Administrators | [Administration](docs/admin-guide.md), [Data protection](docs/privacy/gdpr.md), [Accessibility](docs/accessibility.md) |
| Developers of other clients | [API and encryption](docs/api.md), with [test vectors](docs/api-vectors.json) and a [small client](docs/examples/first-client.mjs) |
| Developers | [Architecture](docs/architecture.md), [Development](docs/development.md), [Plugins and bots](docs/plugins.md), [Features compared](docs/features.md) |

## Development

You need Rust 1.94 or newer, Node.js 26 and PostgreSQL 18.

```bash
rustup target add wasm32-unknown-unknown
cargo test                                                      # libraries, server, command line
cd clients/web && npm ci && npm run wasm && npm test            # React client
cargo run -p relay-server --features testing --example dev      # throw-away server, RELAY_DEV_PEOPLE=5000 fills it
npm run dev                                                     # http://localhost:5173
```

[Development](docs/development.md) has the rest, [CONTRIBUTING](CONTRIBUTING.md) how to take part.

## Roadmap

In the order in which we think it helps most. [What is still missing](docs/features.md#what-is-still-missing) has the whole list.

1. External audit of the encryption
2. Notifications on phones, and while the app is closed
3. Signed packages for all systems
4. Voice and video calls, live streams
5. Single sign-on that cannot open messages
6. Key transparency, so that a false first key is noticed
7. Passkeys in the installed apps
8. Moving a channel to another server

## Licence

[MIT](LICENSE.md). The font Atkinson Hyperlegible Next in `design` has the [SIL Open Font License](design/FONT-LICENSE.txt), the names of the emojis have [these licences](locales/EMOJI-LICENSE.txt). Libraries keep their own licences.
