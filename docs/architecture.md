# Architecture

Relay is a chat server for organisations with end-to-end encryption that people can use without
knowing what a key is. This page describes the parts, how they work together and why they are the
way they are. The [critique](critique.md) questions these decisions.

## Overview

```mermaid
flowchart LR
  subgraph people [Devices of people]
    react[Web client<br>React, TypeScript]
    rust[Rust client<br>browser, Windows, macOS,<br>Linux, Android, iOS]
    bot[Bots]
  end
  subgraph server [Your server, three containers]
    web[web<br>Caddy, TLS 1.3,<br>both web clients]
    api[server<br>Rust, axum]
    db[(db<br>PostgreSQL 18)]
    files[(files)]
  end
  peer[Other Relay servers]
  react & rust & bot -- HTTPS --> web
  web --> api
  api --> db & files
  api <-- signed requests over HTTPS --> peer
```

The database sits in a network of its own that has no way out. Only the `web` container can be
reached from outside.

## The repository

| Path | What it is |
|---|---|
| `crates/relay-proto` | Types that travel between client and server, and the rules who may do what. The server enforces exactly the functions that clients use to decide which buttons to show. |
| `crates/relay-crypto` | All cryptography: accounts, devices, groups (MLS), messages, files, recovery. |
| `crates/relay-client` | Everything a client does except drawing: sync, keys, sending, search. |
| `crates/relay-wasm` | `relay-client` for TypeScript. |
| `crates/relay-pdf` | Turns PDF pages into pictures and text. |
| `crates/relay-app` | The Rust client (Dioxus): one source for browser, Windows, macOS, Linux, Android, iPhone and iPad. |
| `crates/relay-android` | The few calls into Android, such as its key store. |
| `crates/relay-store` | PostgreSQL: schema and all queries. |
| `crates/relay-federation` | How servers talk to each other. |
| `crates/relay-plugin-host`, `crates/relay-plugin-sdk`, `plugins/poll` | Runs plugins, helps to write them, and an example. |
| `crates/relay-fuzz` | Gives damaged data to everything that reads data from others. |
| `crates/relay-server` | The server. |
| `crates/relay-admin` | The command line tool for administrators. |
| `clients/web` | The React client. |
| `design`, `locales` | Colours, type and texts in nine languages that both clients share. |
| `deploy` | Containers, setup, backup and restore. |

Both clients use the same `relay-client`, `relay-crypto`, style sheet and texts, and the same browser
tests run against both. A flaw in the encryption has to be fixed only once.

Others can write their own clients: [API and encryption](api.md) describes every request and every format.

## Conversations

A **server** has people, groups, teams and channels. A **team** is a place with channels of its own. A **channel** may belong to a
team. A **group** is a set of people that is given access to teams and channels, so that nobody has to assign thousands of people one by one. A **direct conversation** has 2 to 10 people and is always private and end-to-end encrypted.

Two properties describe a channel:

* **Visibility**, who can find and join it: *private* (people are added), *team*, or *public* (everybody
  on the server except guests).
* **Level**, who can read it. It is chosen once and never changes, because a promise that can be taken
  back is none:

| Level | In the app | Server can read | Joining | Guests, bots | Other servers | New members see the past |
|---|---|---|---|---|---|---|
| `open` | Postcard | yes | by visibility | yes | optional | yes |
| `protected` | Letter | no | is added | yes, as members with keys | optional | yes |
| `confidential` | Sealed letter | no | is added by a channel administrator | no | never | no |

Encrypted channels are always private. A channel that anybody may join has no secrets, and showing a
lock there would mislead people. The database checks these rules a second time.

### Adding people, archiving, deleting

Members can add people to a direct conversation. The app asks whether they want a new conversation instead, because in a protected one newcomers read the whole history.

An administrator can **close** a channel for everybody. **Putting away** is personal and only a setting. **Deleting** needs a closed channel. The hub removes its events, keys and files and tells every server with a copy to do the same; it repeats that until each has answered. A direct conversation has no administrator: who deletes it leaves it, and when the last person has left, nothing remains.

### Personal settings on all devices

Favourites, categories, folded groups, archive, colours, language, compared safety numbers, known and replaced keys of people, and the levels of encrypted channels are one sealed block per person, encrypted with the account key. The server stores it and a version number, and cannot read it. A device sends small steps (*add this favourite*) and not the whole block: if another device was faster, it takes the newer block and repeats its steps. So nothing gets lost when two devices change something at once.

### Who may reach whom

The server checks every new conversation and every new member of a channel against the choices of the person (`relay-store/src/reach.rs`). If it is not allowed, a *request* is stored in place of a membership. Between servers, the hub asks the server of the person, which answers only "added" or nothing: unknown, blocked, declined and not answered yet look the same. Blocking is enforced by the server for new conversations and invitations. Messages in common channels still arrive, and the client hides them.

What only the clients need is in the sealed settings: whether files are cleaned, when pictures load, whether search words may go to the server, and who counts as known. Hints such as *first contact* or *same name as somebody else*, and warnings about typical scams (`relay-client/src/people.rs`, `scam.rs`), are made on the device.

### Pictures of people

A profile picture is a photo of 256 × 256 points that the app makes itself, which also removes the place and time of the picture. Or it is a seed from which every app draws the same face. Both are visible to the server and to connected servers with common channels. Pictures are fetched from the own server only, never directly from another one.

### Groups and large numbers

A group is linked to a team or channel with a role. The database keeps for each member both the role that applies and the one given personally; joining or leaving a group recalculates the first and never touches the second.
So reading rights stays one simple query, however many groups there are.

The server never adds people to encrypted channels. It returns the missing ones with the link, and the client of a channel administrator adds them after a confirmation.

Clients get the full list of members only for encrypted channels, which are limited to 1000 people, and for small open ones. Open channels with more than 200 members arrive with a part of them and a number; lists, mentions and searches then ask the server
page by page. All lists for choosing people work this way and are tested with 5000 accounts.

### Settings and roles while people work

Settings in the database take precedence over the environment. A change of settings or roles wakes every waiting client through `LISTEN/NOTIFY`, so buttons appear or disappear at once. New people without an invitation can have the role *newcomer*:
they find only channels marked for them.

### Look and languages

`brand.rs` in `relay-proto` turns the one colour of an organisation into two that reach a contrast of 4.5 : 1, one for light and one for dark. Clients get only these two, never the original. The logo lies in the database, is limited to three picture formats and 128 KB, and has an address with its hash, so browsers can keep it.

Each language is one file with all texts and one with the names of the emojis. Browsers load only the one they need, the apps contain all.

## Notices and e-mail

While a client is open, it shows notices itself. The server knows only the choice (*at once, hourly, daily, weekly, off*), for the account and for each conversation.

Reactions and other events that nobody sees wake a client as well, so a stranger could find out with them when a device is on. If somebody sends many of them, the client asks the server for a while not to wake it for that channel (`slow` in the sync).

For e-mail a job looks every 30 seconds for unread messages that are due, and remembers what it has reported. The text comes from the same language files as the apps. E-mail goes through your own mail server; there is no other service.

## How a message travels

1. The client writes the message, signs it with the key of the device and encrypts both with the
   key of the channel ([details](security/cryptography.md)). In open channels it is sent as text.
2. The server checks membership and the epoch, gives the message the next number of the channel and
   stores it. If the membership has changed meanwhile, it answers `stale_epoch`; the client catches up
   and tries again. So nobody who has just been removed receives a message that was sent after that.
3. PostgreSQL notifies all server processes (`LISTEN/NOTIFY`), and waiting clients get the event.
4. Clients decrypt, check signature and sender, and show the message.

Clients wait for news with a long request (`GET /v1/sync?since=…&wait=…`) instead of a WebSocket. It
passes through every company proxy, works with the ordinary rate limits and sign-in, and a lost connection
needs no special case.

Every channel numbers its events without gaps. A client that was away asks for everything after the last
number it knows.

In encrypted channels, clients do not simply trust this order. Every message says, signed, what its sender had
seen, and every client [compares](security/cryptography.md#the-same-conversation-for-everybody). The code is in
`relay-crypto/src/log.rs` (the hash) and `relay-client/src/transcript.rs` (the comparison).

## Federation

Servers can exchange messages. Each channel has one **hub**, the server where it was created. The hub puts
events in order and passes copies to the servers of all members; these keep a copy and can be read even if
the hub is not reachable. Writing needs the hub.

```mermaid
sequenceDiagram
  participant K as Kim, b.example
  participant B as Server b.example
  participant A as Hub a.example
  participant L as Lee, a.example
  K->>B: message (encrypted)
  B->>A: act (signed, ECDSA P-384)
  A->>A: check member, give number
  A-->>L: sync
  A->>B: push (signed)
  B-->>K: sync
```

Matrix chose the opposite: all servers are equal and merge their histories. That survives the loss of any
server, but needs *state resolution*, the part of Matrix that is hardest to implement and has caused
security problems. With a hub there is one place that decides who is a member. The price is honest and easy
to explain: if the hub is down, its channels are read-only elsewhere.

In encrypted channels the hub cannot invent anything, because people sign. For *Postcards*, each server remembers checksums of what its people sent to other hubs (`sent_elsewhere`) and puts a note in place of whatever a hub claims beyond that. Requests that were seen are in the database as well (`peer_requests`), for ten minutes.

People find **public shared channels** of connected servers with the ordinary search. Their server asks the others at that moment and keeps no list. It gets name, topic and number of members, and no names of people. Joining goes through the hub.

Administrators connect servers explicitly and compare a fingerprint. There is no open federation with
strangers, and so no spam from it. The IETF works on a common standard,
[MIMI](https://datatracker.ietf.org/doc/draft-ietf-mimi-protocol), which also has a hub and MLS. Relay's
model is close to it on purpose, so that a later bridge does not need a new design.

## Files, pictures, videos, PDF

Files are encrypted in chunks on the device and uploaded separately; the key travels inside the message.
Pictures, videos and PDF files appear as thumbnails. A click opens a window that does not block the
conversation, can be moved, resized and closed, and leads through all media and pages of the conversation.

A PDF from somebody else is dangerous input. Relay does not use the browser's viewer, but a renderer written
in Rust without unsafe code. In browsers it runs in a separate worker that has no keys and is ended if it
takes too long. Only pictures and text come out. HTML and SVG files are never shown, only saved.

## Plugins and bots

* A **plugin** is a WebAssembly file on the server. It gets no functions from the host: no network, no
  files, no clock. It receives a command or message as JSON and answers with what it wants to do; the server
  checks that. Time and memory are limited. Plugins see open channels only, since the server cannot
  read the others.
* A **webhook** is a secret address with which a web service posts into an open channel.
* A **bot** is an account with a role of its own that runs `relay-client`. In a protected channel it is a visible
  member with its own keys. That is the honest way to have a bot in an encrypted channel.
* The **welcome bot** is a part of the server and has no account, so nobody can sign in as it. Each person has
  a private open channel with it. It looks for words in the user manual, which is built into the server in all
  nine languages, and has no model and no connection to anything else.
* **Cards** are rows of their own, and each published one is also a message in the open channel *Community*. Only
  the server writes there, in the name of the person. So apps learn of changes as of any other message, and the
  search finds cards. The server searches and filters the rows, not the messages.

See [plugins](plugins.md).

## Data

PostgreSQL holds accounts, channels, events and sealed keys; files are in a folder. Everything is kept until
somebody deletes it, unless a channel has a storage period. Deleting removes text, keys and files and leaves
only a marker, in encrypted channels with the SHA-256 of the ciphertext. Open channels are searched by the server, encrypted ones on the device.

A **backup** is one encrypted stream of all tables and files, made within one database transaction, so it is consistent while people write. Restoring happens in one transaction too: it succeeds completely or changes nothing.

The server process keeps no state, except for rate limits and the plugins it has loaded. The last entry of the audit log is also in the file `audit-head` of the data folder. Relay is
tested with one server process per database.

## Choices

| Choice | Instead of | Because |
|---|---|---|
| Rust everywhere except the React client | Go, Node | One implementation of cryptography and rules for server and all clients; no memory errors |
| MLS (RFC 9420) through OpenMLS | Signal sender keys, Olm/Megolm | A standard, scales to large groups, [recommended by the BSI](security/bsi.md) |
| PostgreSQL for search and notifications | Elasticsearch, Redis, Kafka | Three containers can be run by one person |
| Dioxus | Tauri, Flutter, native apps | The Rust client was required for all platforms; this has one source for all |
| Long polling | WebSocket | See above |
| Caddy | nginx | Gets and renews certificates by itself |
| E-mail address only if somebody wants it | Sign-up by e-mail | Not collected means not lost |
| Groups written into the member lists | Checking groups with each request | One simple rule for rights, fast with thousands of people |
