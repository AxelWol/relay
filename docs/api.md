# API for client developers

This document is for people who build their own client for Relay: an app, a bot, a bridge, a command line tool. It describes everything a client exchanges with a server and everything it has to compute itself, so nobody needs to read the source code of Relay first.

It describes protocol version **2**. Relay is at version 0.1: the protocol can still change, and nobody outside the project has audited the encryption yet. [Compatibility](#compatibility) says what you can rely on.

Three things come with it:

* [api-vectors.json](api-vectors.json): input and expected output for every cryptographic step outside MLS. Check your code against them before you connect to a server.
* [examples/first-client.mjs](examples/first-client.mjs): a complete small client without any library. It signs up, signs in on a second device, finds a channel, writes, edits, reacts, sends a file and follows the news.
* [A throw-away server](#a-server-to-try-things-out) for your tests.

We checked the document with a second client that shares no code with Relay: it uses the MLS library ts-mls 2.1 in Node.js and exchanges messages with ours in both cipher suites.

If you write in Rust, you can skip most of this: the library [relay-client](../crates/relay-client) does all of it, and [plugins and bots](plugins.md) shows how to begin.

## Contents

1. [How it fits together](#how-it-fits-together)
2. [What your client can leave out](#what-your-client-can-leave-out)
3. [Basics](#basics): connection, formats, sign-in, errors, limits
4. [Accounts](#accounts): sign up, sign in, devices, second factor, e-mail, new password, profile
5. [Following the news](#following-the-news)
6. [People, teams and groups](#people-teams-and-groups)
7. [Channels](#channels): create, find, join, members, rights
8. [Events](#events): read, write, kinds of messages, delete
9. [Files](#files)
10. [Search, commands, webhooks, reports](#search-commands-webhooks-reports)
11. [Encryption](#encryption): keys, identities, groups, messages, the past, recovery
12. [Administration](#administration)
13. [Connected servers](#connected-servers)
14. [Duties of a client](#duties-of-a-client)
15. [Compatibility](#compatibility)
16. [A server to try things out](#a-server-to-try-things-out)
17. [All requests](#all-requests)

## How it fits together

* A **server** has a name, such as `chat.example.org`. A person has an account on exactly one server, and the client talks only to that one. It forwards what concerns other servers.
* A **channel** is a numbered list of **events**. Messages, changes of members and changes of keys are all events. A direct conversation is a channel of the kind `direct`.
* Each channel has a **level** that never changes:

  | Level | Name in the apps | Who can read |
  |---|---|---|
  | `open` | Postcard | Members and the server |
  | `protected` | Letter | Members only. New members can read what was written before |
  | `confidential` | Sealed letter | Members only. New members cannot read what was written before. No guests, no bots, no other servers |

* A **device** is one installation of a client, or one browser. Each has its own keys.
* The **account key** is a random key that only the person's devices know. The server keeps it locked with each sign-in method, and keeps other things locked with the account key. That is how a new device gets everything back.
* There is one way to hear about news: a request that waits ([sync](#following-the-news)). There are no WebSockets and no push services.

## What your client can leave out

Every client needs [accounts](#accounts) and with them the chapters [Notation](#notation), [Sign-in secrets](#sign-in-secrets) and [Identity and devices](#identity-and-devices). That takes Argon2id, HKDF, AES-256-GCM and Ed25519 (or ECDSA P-384), which most platforms have.

| You want | You also need |
|---|---|
| To post into one open channel | Nothing of this. Use a [webhook](#webhooks) |
| Open channels | Sync, channels, events |
| Protected and confidential channels | [Encryption](#encryption) with an MLS library that supports the cipher suite of the server |
| People to sign up in your client | A recovery code. They cannot be skipped |

A client that leaves encryption out must say so where people see it. It can list encrypted channels, but must not show them as empty. It must not upload key packages either, because others would then add a device that cannot read.

## Basics

### Connection

* Base address: `https://` and the name of the server, unless the person enters another one. Refuse `http://`, except for `localhost`, `127.0.0.1` and `[::1]`.
* `GET /.well-known/relay` needs no sign-in. Always begin with it, and stop if `protocol` is not `2`.
* Servers do not send CORS headers. A web client therefore has to come from the same address as the server, for example through a reverse proxy.
* Give up after 60 seconds without an answer. For files, add one second per 20 kB.
* No answer is cacheable (`cache-control: no-store`). Files and pictures with a fingerprint in their address never change, so a client can keep those itself, encrypted if they come from encrypted channels.

```json
{
  "server": "chat.example.org",
  "display_name": "Example",
  "protocol": 2,
  "crypto_profile": "hybrid-pq",
  "federation_key": "A8k…",
  "open_registration": true,
  "max_upload_bytes": 209715200,
  "imprint_url": null,
  "privacy_url": null,
  "org_recovery": null,
  "starts_as_newcomer": false,
  "email_notices": true,
  "email_reset": true,
  "teams_by_admins": false,
  "channels_by_admins": false,
  "retention_days": null,
  "welcome_bot": false,
  "cards": true,
  "colors": null,
  "logo": null
}
```

| Field | Meaning |
|---|---|
| `server` | Name of the server as it appears in addresses. It can differ from the host you connect to |
| `crypto_profile` | `hybrid-pq` or `bsi-c1`, see [Cipher suites](#cipher-suites) |
| `open_registration` | People can sign up without an invitation |
| `starts_as_newcomer` | Who does so begins with the role `newcomer` |
| `org_recovery` | `{"public_key", "threshold", "shares"}` if the organisation can recover accounts. **Show this to people before they sign up**, see [Recovery by the organisation](#recovery-by-the-organisation) |
| `email_notices`, `email_reset` | Notices about new messages, and a new password, by e-mail |
| `teams_by_admins`, `channels_by_admins` | Only administrators create teams or channels. Direct conversations are always possible |
| `retention_days` | Storage period that new channels start with |
| `welcome_bot` | A bot of the server greets new people and answers questions, see [The welcome bot](#the-welcome-bot) |
| `cards` | People can publish [cards](#cards-and-community) about themselves |
| `colors` | `{"light", "dark"}`: colour of the organisation for light and dark surfaces, for example `#0b5c6b` |
| `logo` | Fingerprint of a picture at `GET /v1/logo/{logo}`, without sign-in |

### Formats

| What | How |
|---|---|
| Bodies | JSON in UTF-8 with `content-type: application/json`, in both directions. Files are the exception |
| Binary data | Base64 with the standard alphabet and **without** `=` at the end (`=` is accepted). In the tables: *bytes* |
| Ids | UUID in lower case with hyphens. Whoever creates something chooses its id where this document says so. Use version 4, which is random: version 7 tells everybody when the id was made |
| People | `@name:server`, for example `@anna:chat.example.org`. Always lower case. The name has 2 to 32 characters: `a`–`z`, `0`–`9`, `.`, `_`, `-`; the first is a letter or digit. The server part can have a port |
| Time | RFC 3339 in UTC, for example `2027-01-01T12:00:00Z`. Fractions of a second are possible |
| Missing values | `null` and a missing field mean the same, except where `null` deletes something |
| Empty answer | Status 204 without a body |
| Names that people choose | The server removes control characters, invisible characters and characters that change the writing direction, and trims. 1 to 80 characters remain |

Ignore fields that you do not know, and keep working. Treat unknown values of enumerations (a new kind of event, a new role) as "something I cannot show". Escape everything that you put into a path or a query: `@` and `:` in addresses become `%40` and `%3A`.

Lists that can be long answer with `{"items": […], "total": 1234}` and take `offset` and `limit`.

### Staying signed in

Signing up or in gives a **token**. Send it with every request:

```http
Authorization: Bearer 6Zr0…
```

Browsers ask for a cookie instead, so that scripts never see the token: send `"cookie": true` when signing in. `token` is then `null`, the browser gets a cookie `__Host-relay` (HttpOnly, Secure, SameSite=Strict), and **every** request needs the header `x-relay-client` with any value. Without the header, the cookie does not count. Cookies need HTTPS or `localhost`.

A token ends after a time without use: 30 days by default, 1 to 365 days as administrators decide. Each use extends it. It ends at once if the person signs the device out, changes the password elsewhere or is blocked. An account can have 20 devices; signing in on another one is a `conflict` until somebody signs one out. A waiting [sync](#following-the-news) is then answered with `unauthorized` immediately.

Store the token like a password: in the credential store of the system, never in a log.

### Errors

Every error has a status of 400 or more and this body:

```json
{ "code": "not_found", "message": "not found" }
```

Decide by `code`; it is stable. `message` is English and meant for people who read logs. Show texts of your own.

| `code` | Status | Meaning | What to do |
|---|---|---|---|
| `bad_request` | 400 | Something in the request is not valid | A mistake in the client. Do not repeat |
| `unauthorized` | 401 | Not signed in, or a wrong password | Ask to sign in again |
| `totp_required` | 401 | The password was right; a code from the authenticator app is missing | Ask for it and repeat with `totp` |
| `forbidden` | 403 | Known, but not allowed | Say so |
| `wrong_code` | 403 | A code from an e-mail or app is wrong or too old | Ask again |
| `confirm_needed` | 403 | The person has to [prove again who they are](#proving-it-again) | Ask for the password, confirm, then repeat |
| `not_found` | 404 | Does not exist, **or you may not know that it exists** | Treat as gone |
| `conflict` | 409 | Does not fit the present state, for example a name that is taken | Load again, then decide |
| `by_group` | 409 | This access comes from a group and cannot be changed for one person | Say so |
| `stale_epoch` | 409 | The encryption moved on | [Catch up](#staying-up-to-date) and repeat |
| `too_large` | 413 | Too much data | Say so |
| `storage_full` | 413 | The person has used up the space for files | Say so. Deleting messages with files helps |
| `rate_limited` | 429 | Too many requests, or too many wrong passwords | Wait, then repeat with growing pauses |
| `too_many_people` | 429 | Too many people today whom the person has nothing in common with | Say so. Possible again tomorrow |
| `peer_unavailable` | 502 | Another server does not answer | Repeat later |
| `internal` | 500 | The server has a problem | Repeat later |

If the body is not this JSON, a proxy answered. With a status of 500 or more, treat it like a missing connection.

### Limits

| What | Limit |
|---|---|
| Text of a message | 32 KiB |
| Event with everything | 128 KiB |
| Body of a request | 1 MB; for `/v1/vault` and `/v1/keys` 4 MB, for commits 20 MB, for files `max_upload_bytes` |
| All requests, per person | 2400 per minute, 600 at once, all devices together |
| Messages, reactions and changes, per person | 60 per minute, 30 at once |
| Of these, what nobody gets a notice for: reactions, edits, links between keys; per person and channel | 30 per minute, 10 at once |
| New channels and conversations | 20 per hour, 5 at once |
| Adding people | 200 per hour, 50 at once. Not for administrators of the server |
| People with whom the person has nothing in common | 10 per day. 3 in the first week of an account, unless people need an invitation to sign up |
| Searching for messages, people, channels and cards | 30 per minute, 20 at once |
| Changing groups of the encryption | 30 per minute, 20 at once, 50 MB per day. Without adding or removing anybody, per channel: 10 and 5 |
| Uploads | 30 per minute, 20 at once, 5 GB altogether |
| Reports | 1 in two minutes, 10 at once |
| Signing in, per network | 10 per minute, 30 at once. `/v1/prelogin` 30 and 60 |
| Signing up, per network | 120 per hour, 20 at once |
| Code for a new password, per network | 1 per minute, 5 at once; using it 5 and 10 |
| Codes by e-mail, per account | 3 per hour, 6 per day |
| Confirming with the password, per person | 1 in two minutes, 10 at once |
| Claiming keys of others, per person | 60 per minute, 300 at once. [More limits](#key-packages) apply to each pair of people |

Administrators can change most of them, so read none of these numbers into your client. **Whoever is a little too fast is held back for a moment; only who goes on gets `rate_limited`.** Give requests 30 seconds before you count them as lost.

An IPv6 network counts as one sender (/64); ten times as much is allowed for a /48. After five wrong passwords for a name from one network, this network has to wait 30 seconds for that name, then twice as long each time, up to one hour. The answer is `rate_limited`, even if the password is right. Other networks are not affected until there were 100 wrong ones within an hour; then only networks get through from which the person has signed in before. Names that nobody has behave the same.

## Accounts

Everything secret is made on the device. The server never receives a password, a recovery code or the account key. The formulas are in [Sign-in secrets](#sign-in-secrets) and [Identity and devices](#identity-and-devices).

### Sign up

1. Get the server information. If `open_registration` is `false`, an invitation is needed.
2. Compute the address: `@` + name in lower case + `:` + `server` from the server information.
3. Generate the account key, the identity key pair, a device id and a device key pair. Issue the device certificate.
4. Generate a recovery code and **show it to the person**, who must write it down.
5. Build one `CredentialSetup` for the password (or passkey) and one for the recovery code.
6. Send everything.

`POST /v1/register`

```json
{
  "username": "anna",
  "display_name": "Anna Berger",
  "invite": null,
  "credentials": [
    {
      "kind": "password", "label": "",
      "salt": "…", "kdf": { "m_kib": 65536, "t": 3, "p": 1 },
      "auth_key": "…", "sealed_account_key": "…"
    },
    {
      "kind": "recovery_code", "label": "",
      "salt": "…", "kdf": { "m_kib": 65536, "t": 3, "p": 1 },
      "auth_key": "…", "sealed_account_key": "…"
    }
  ],
  "identity_key": "…",
  "sealed_identity": "…",
  "org_recovery": null,
  "language": "en",
  "device": {
    "id": "01941f29-7c00-7000-8000-000000000001",
    "name": "My client (Linux)",
    "certificate": {
      "user": "@anna:chat.example.org",
      "device": "01941f29-7c00-7000-8000-000000000001",
      "device_key": "…", "identity_key": "…", "signature": "…"
    }
  },
  "cookie": false
}
```

* `credentials`: 2 to 5, one of them a `recovery_code`. `salt` and `auth_key` have 32 bytes each, new for every method. `label` is empty, except for passkeys.
* `language`: that of your interface, such as `de`. The server uses it for e-mails and the welcome bot. May be missing.
* `invite`: what stands after `#invite=` in an invitation link, or the code that somebody passed on.

The answer is a **session**. The same one comes back from signing in and from a new password:

```json
{
  "user": { "user": "@anna:chat.example.org", "display_name": "Anna Berger", "role": "member", "deactivated": false },
  "token": "6Zr0…",
  "sealed_account_key": "…",
  "sealed_identity": "…",
  "identity_key": "…"
}
```

After signing up, the session already belongs to the device. Clients with encryption now [upload key packages](#key-packages).

Errors: `conflict` if the name is taken, `forbidden` if the invitation is missing, used up or too old.

Rules for a good password: the apps ask for at least 12 characters, at least 5 different ones, without the user name. The server cannot check this, because it never sees the password. So your client has to.

### Sign in

1. `POST /v1/prelogin` with `{"username": "anna"}`. The answer lists the methods of the account:

   ```json
   { "credentials": [ { "kind": "password", "label": "", "salt": "…", "kdf": { "m_kib": 65536, "t": 3, "p": 1 } } ] }
   ```

   Accounts that do not exist get an invented but constant answer. Do not tell people that a name is unknown, because you cannot know.
2. Check that `kdf` is acceptable (see [Sign-in secrets](#sign-in-secrets)) and compute the `auth_key` of the method that the person chose.
3. `POST /v1/login`

   ```json
   { "username": "anna", "kind": "password", "auth_key": "…", "totp": null, "device_name": "My client (Linux)", "cookie": false }
   ```

   Answers: a session; `totp_required`; `unauthorized`; `rate_limited`. Every code of the app works only once, so never repeat a request with the same one.
4. Open `sealed_account_key` and `sealed_identity` from the session. If that fails, stop: the server has changed something.
5. Generate a device id and a device key pair, issue the certificate and send `POST /v1/devices` with `{"id", "name", "certificate"}`. This works once per session. Before, the session has no device and cannot do everything.
6. With encryption: upload key packages, load the [vault](#the-vault), and join encrypted channels [on your own](#joining-on-your-own) when the person opens them.

If an account has several passkeys, all of them are in the list, each with its `label`, the credential id in base64url. Ask WebAuthn for any of them, then use the salt that belongs to the chosen one.

### Devices

| Request | |
|---|---|
| `GET /v1/devices` | `[{"id", "name", "created_at", "last_seen", "current"}]` |
| `PATCH /v1/devices/{id}` | `{"name": "Computer at work"}` |
| `DELETE /v1/devices/{id}` | Signs a device out at once. For all but this one, with [new proof](#proving-it-again) |
| `POST /v1/logout` | Signs this device out and removes it |

The server sees the name of a device. So suggest a plain one like *Computer* or *Phone*, not the browser and the system, and let people change it.

After removing a device, take it out of all encrypted channels too: [remove it from the groups](#changing-members). Otherwise it could still read if it gets hold of ciphertext. When signing out, delete all keys and messages on the device.

### The account itself

`GET /v1/me` → `{"user": UserInfo, "device": id or null, "totp": bool, "org_recovery": bool}`

`UserInfo` appears in many places:

| Field | |
|---|---|
| `user` | Address |
| `display_name` | |
| `role` | `guest`, `newcomer`, `bot`, `member`, `admin`, in this order |
| `deactivated` | Blocked by an administrator |
| `avatar` | Missing, or `drawn:SEED`, or `image:FINGERPRINT`, see [Pictures](#pictures) |

`PATCH /v1/me` with `{"display_name": "Anna B."}` changes the name, and with `{"language": "de"}` the language of e-mails and of the welcome bot. Send the language when somebody chooses another one: the server cannot read the settings in which it is stored for the other devices.

Some requests need the person's secret again. `confirm` always looks like this, computed as for signing in (call `/v1/prelogin` for the salt):

```json
{ "kind": "password", "auth_key": "…" }
```

| Request | Body | |
|---|---|---|
| `POST /v1/me/credentials` | `{"confirm": …, "credential": CredentialSetup}` | Replaces the method of this kind, or adds a passkey (at most 10 methods). **All other devices are signed out** |
| `DELETE /v1/me/passkeys/{label}` | | Only if the account has a password |
| `GET /v1/me/export` | | Everything the server stores about the person, as JSON |
| `POST /v1/me/erase` | `{"confirm": …, "keep_messages": false}` | Deletes the account for good |
| `PUT /v1/me/org-recovery` | `{"sealed": bytes or null}` | Agrees to [recovery by the organisation](#recovery-by-the-organisation), or ends it |

#### New keys after a theft

Whoever has a device of somebody has the account key, and that cannot be taken back. `POST /v1/me/new-identity` gives a signed-in person **new** keys without the detour by e-mail:

```json
{ "kind": "recovery_code", "auth_key": "…", "totp": "123456", "credentials": [], "identity_key": "…", "sealed_identity": "…", "device": {}, "cookie": false }
```

`kind` is `recovery_code` or `key_file`; a password is not enough here, because the thief may have it. `totp` only if there is a second factor. The rest are the same fields as for a [new password by e-mail](#a-new-password-without-the-old-one), with a new password and a new recovery code, and all under new keys. All devices, old ways to sign in and old sessions end, and the answer is a new session. A wrong proof gives `wrong_code`.

Before that, load the whole [vault](#the-vault), and afterwards store it again, sealed with the new account key. If that worked completely, delete the [earlier keys](#a-new-password-without-the-old-one). Write the settings again as well. In encrypted channels a member has to let the person in, as after a new start by e-mail.

#### Proving it again

Whoever finds a computer that is still signed in must not be able to take over the account. Some requests therefore answer `confirm_needed` unless somebody signed in or confirmed on this device within the last five minutes:

* removing a passkey, an e-mail address, another device or keys from before a new start,
* switching on the second factor,
* agreeing to recovery by the organisation, or ending it.

Ask for the password (or recovery code, key file, passkey), send it as a `confirm` object to `POST /v1/me/confirm`, and repeat the request. The requests in the table above that have a `confirm` of their own do not need this.

#### Notes about the account

Everything that changes how somebody signs in leaves a note for the owner, also on all other devices and by e-mail, if there is an address. They are in `notes` of the [sync](#following-the-news):

```json
{ "id": "0194…", "kind": "device_added", "detail": "Phone", "device": "0194…", "at": "2027-01-02T09:00:00Z" }
```

`kind` is `password`, `recovery_code`, `key_file`, `passkey_added`, `passkey_removed`, `totp_on`, `totp_off`, `email`, `email_removed`, `org_recovery_on`, `org_recovery_off`, `device_added`, `device_removed`, `code_sent` (somebody asked for a code for a new password) or `attempts` (many wrong passwords). `device` is where it was done; leave out those of your own device. Ask "Was that you?", and if not, lead to the password and the devices. `DELETE /v1/me/notes/{id}` when the person has answered.

If somebody forgot the password but is signed in, `confirm` can be `{"email_code": "XXXXX-XXXXX"}` for a new `password`, if `email_reset` is on. `POST /v1/me/password-code` sends the code.

### Second factor

Codes from an authenticator app: RFC 6238 with SHA-1, 6 digits, 30 seconds.

| Request | |
|---|---|
| `GET /v1/me/totp` | Suggests a secret: `{"secret": bytes, "text": base32, "uri": "otpauth://…"}`. Nothing is stored |
| `POST /v1/me/totp` | `{"secret": bytes, "code": "123456"}` switches it on. `conflict` if it is on already |
| `DELETE /v1/me/totp` | Body: a `confirm` object. Switches it off |

### E-mail

An address is optional. The server uses it only for notices and a new password.

| Request | |
|---|---|
| `GET /v1/me/mail` | `{"address", "waiting", "language", "notify": {"app", "mail"}}`. `waiting`: a code was sent and not used yet |
| `POST /v1/me/mail` | `{"confirm": …, "address": "anna@example.org", "language": "en"}` sends a code. `conflict` within a minute of the last one |
| `POST /v1/me/mail/confirm` | `{"code": "XXXXX-XXXXX"}` |
| `DELETE /v1/me/mail` | |

Codes are valid for 30 minutes and allow five attempts. `language` is the language of the e-mails.

### A new password without the old one

Whoever still has the recovery code or a key file signs in with it (`kind: "recovery_code"` or `"key_file"`) and then sets a new password. Nothing is lost. Always offer this first.

Without both, and with `email_reset` and a stored address:

1. `POST /v1/password-code` with `{"username": "anna"}`. The answer is always 204.
2. `POST /v1/reset`: the same fields as for signing up, but without `display_name` and `invite`, and with `code` and, if asked for, `totp`. The answer is a session.

Nobody could open the old account key, so the account begins with **new keys**. All devices are signed out. In encrypted channels an event `membership` with `new_keys` appears, and a member has to let the person in again. Warn people before.

The old keys stay locked on the server. If somebody finds the old password or code later:

| Request | |
|---|---|
| `GET /v1/me/retired` | `[{"id", "at", "methods": [{"kind", "label", "salt", "kdf"}]}]` |
| `POST /v1/me/retired/{id}` | `{"kind", "auth_key"}` → `{"sealed_account_key", "identity_key", "sealed_identity", "vault": [{"channel", "epoch", "sealed"}]}`. Open the vault with the old account key and store its entries again with the new one |
| `DELETE /v1/me/retired/{id}` | Forgets them |

### Pictures

`avatar` is a text:

* **Missing:** show the initials. The apps take the first letter or digit of the first and of the last word.
* **`drawn:SEED`:** a face that every app draws the same way from the seed. The recipe is one file, [avatar.rs](../crates/relay-client/src/avatar.rs), with nothing secret in it. Showing initials instead is fine.
* **`image:FINGERPRINT`:** `GET /v1/avatars/{user}/{fingerprint}` gives a PNG, JPEG or WebP picture. This works for people of other servers, too.

`PUT /v1/me/avatar` takes `{"kind": "none"}`, `{"kind": "drawn", "seed": "aB3x"}` (1 to 32 letters and digits) or `{"kind": "image", "data": bytes}` (at most 128 KB; remove the place and other details from photos first).

### What others may do and see

The server enforces these choices. `GET /v1/me/privacy` gives what applies, and so does `privacy` in the [sync](#following-the-news):

| Field | Values | Usual | |
|---|---|---|---|
| `write_first` | `everybody`, `shared`, `nobody` | `shared` | Who can start a conversation. Others send a [request](#requests-from-strangers); with `nobody`, not even that arrives |
| `add_me` | the same | `nobody` | Who can add the person to channels. Everybody else has to ask |
| `found_elsewhere` | `true`, `false` | `false` | People of connected servers who know the address see the name before they write |
| `profile` | `everybody`, `shared` | `shared` | Who sees the picture, and that somebody is an administrator |
| `picture_elsewhere` | `true`, `false` | `true` | Connected servers with a common channel get the picture |
| `typing` | `true`, `false` | `true` | Others see that the person is typing |
| `mail_names` | `true`, `false` | `false` | E-mails about news name the channels that are not encrypted |

`shared` means: a common team, or a common channel that is not `public`. People of other servers never count as `everybody`.

`PATCH /v1/me/privacy` with any of the fields changes them and answers with all of them. What somebody never chose follows the defaults of the administrators, so send only what changed.

`PUT /v1/me/blocks` with `{"who": "@eve:other.example.org", "blocked": true}` blocks a person, or a whole server with its name. Somebody who is blocked cannot start a conversation or add the person anywhere, and does not learn why. The list is `blocked` in the sync. What they write in common channels still arrives: hide it behind a line that people can open.

`GET /v1/privacy` says where the data is: `{"connected": ["other.example.org"], "audit_days": 365, "session_days": 30, "used_bytes": 52428800, "max_bytes": 5368709120}`. `connected` are the other servers, `used_bytes` the space for files that the person uses.

### Settings that follow the person

`GET /v1/me/preferences` → `{"version": 7, "sealed": bytes or null}`

`PUT /v1/me/preferences` with `{"version": 8, "sealed": bytes}`. The version must be exactly one more than the stored one. If the answer is `conflict`, load again, repeat the change and store again. At most 700 KiB.

The server cannot read them. They are sealed with the account key and this context: `"preferences"`, address, version as 8 bytes (see [Notation](#notation)). Inside is JSON:

```json
{
  "favourites": ["channel id"],
  "categories": [{ "id": "uuid", "name": "Work", "channels": ["channel id"] }],
  "archived": ["channel id"],
  "theme": "auto",
  "language": "en",
  "newest": false,
  "strip": true,
  "media": "contacts",
  "server_search": true,
  "contacts": ["@ben:chat.example.org"],
  "folded": ["…"],
  "verified": { "@ben:chat.example.org": "identity key, base64" },
  "channels": { "channel id": { "level": "protected", "hub": "chat.example.org", "direct": false, "keys_stay": false } },
  "met": { "@ben:chat.example.org": { "key": "fingerprint", "old": ["fingerprint"], "since": "2027-01-02T10:00:00Z" } }
}
```

`strip`: remove place, time and device from files. `media`: when pictures load on their own: `always`, `wifi`, `contacts` or `tap`. `server_search`: send search words for open channels to the server. `contacts`: people whose request was accepted, or to whom the person wrote first. All four can be missing; the values here are the usual ones.

`verified` holds the people whose [safety number](#safety-number) was compared. `met` holds which identity key belongs to whom (`key`), which ones were replaced (`old`) and since when (`since`), as the first 16 bytes of `SHA-384(encode("relay known key v1", identity key))`. **A key in `old` never counts again**, whoever presents it: it may be in the hands of a thief. So do not offer to confirm it. At most 2000 people. `channels` holds what never changes about each encrypted channel, so that a server cannot tell something else to the next device of the same person: [compare it](#who-belongs-in-a-group), and add channels that are missing. Of two different entries, the higher `level` and `"keys_stay": true` count. **Keep every field that you do not know**, or you delete settings of other clients. At most 50 categories with names of up to 60 characters.

## Following the news

`GET /v1/sync?since={cursor}&wait={seconds}&open={true or false}&slow={channels}`

Without `since`, or with `wait=0`, the answer comes at once. Otherwise the server waits until something differs from the state that `cursor` stands for, at most `wait` seconds (default 25, at most 30). Then call it again with the new `cursor`, forever.

`open=false` says that nobody is looking at the app. Then nobody's typing wakes it up. `slow` names up to 50 channels, separated by commas, whose news do not end the waiting. Our apps use it for a minute when somebody keeps sending [events that nobody sees](#write), such as reactions: otherwise a stranger could find out with them when a device is switched on, and empty its battery.

```json
{
  "cursor": "k3Jd…",
  "me": { "user": "@anna:chat.example.org", "display_name": "Anna Berger", "role": "member", "deactivated": false },
  "server": { "…": "the same as /.well-known/relay" },
  "channels": [
    {
      "id": "0194…", "last_seq": 120, "message_seq": 118, "read_seq": 100, "version": 4,
      "notify": { "app": null, "mail": null }, "restored_epoch": null
    }
  ],
  "notify": { "app": "direct", "mail": "off" },
  "preferences": 7,
  "typing": [ { "channel": "0194…", "user": "@ben:chat.example.org" } ],
  "restored": null,
  "privacy": { "write_first": "shared", "…": "see What others may do and see" },
  "requests": [], "blocked": [], "notes": [],
  "needs_keys": false
}
```

The answer is always the **complete** state, not a list of changes. Compare it with what you have:

| If | then |
|---|---|
| a channel is missing | the person left it or was removed, or it was deleted. Delete what you stored about it |
| a channel is new, or its `version` changed | load `GET /v1/channels/{id}` |
| `last_seq` is higher than your last event | load the [events](#read) after it |
| `message_seq` > `read_seq` | the channel has unread messages. Count them in the events after `read_seq` |
| `preferences` changed | load the settings |
| `requests` has entries | show [who wants to write](#requests-from-strangers) |
| `notes` has entries | show [what changed about the account](#notes-about-the-account) |
| `needs_keys` is `true` | upload new [key packages](#key-packages), at most once a minute |
| `restored` differs from last time | see [After a restored backup](#after-a-restored-backup) |
| the answer is `unauthorized` | the device was signed out. Delete its data |

After an error, wait 1, 2, 4, … up to 32 seconds. Only one sync per device at a time makes sense.

`GET /v1/channels` lists all own channels with details. That is useful for the first start.

### Read, typing, notices

| Request | Body | |
|---|---|---|
| `PUT /v1/channels/{id}/read` | `{"seq": 118}` | Read up to here. Applies to all devices of the person |
| `POST /v1/channels/{id}/typing` | | Shows others for 6 seconds that the person is writing. Repeat every few seconds while that is true, and let people switch it off |
| `PUT /v1/me/notify` | `{"app": "direct", "mail": "daily"}` | How often to tell the person about news |
| `PUT /v1/channels/{id}/notify` | `{"app": "off", "mail": null}` | For one channel; `null` follows the setting for all |

Values are `off`, `direct`, `hourly`, `daily`, `weekly`. The server sends the e-mails. What `app` asks for is up to the client: it shows the notices, and at most one in the given time.

## People, teams and groups

`GET /v1/users?q=ann` → up to 50 `UserInfo` whose name or address contains the text. Guests and newcomers may not search.

The list shows `avatar`, and the role `admin`, only for people who have a team or channel in common with the person or allow everybody to see them. Others look like members without a picture.

People of other servers are not in the list. Somebody can enter their full address.

`GET /v1/users/{address}` → `{"user": UserInfo, "since": "2026-05-01T00:00:00Z"}` shows one person, with the day the account was created (not for people elsewhere). `not_found` for people of other servers can also mean that they do not want to be found. Writing to them still works, so do not say that they do not exist.

### Requests from strangers

If somebody may not write to a person, or not add them to a channel, creating or adding succeeds all the same. But the person is **not** in `members`; they are in `invited` of the channel, and nothing tells whether they have seen it or declined. They find the request in their sync:

```json
{
  "channel": "0194…", "hub": "other.example.org",
  "by": { "user": "@eve:other.example.org", "display_name": "Eve", "role": "member", "deactivated": false },
  "since": "2026-12-31T00:00:00Z", "kind": "direct", "name": "", "level": "protected",
  "intro": "We met at the garden show", "at": "2027-01-02T09:00:00Z"
}
```

`intro` comes from [creating the conversation](#create) and is the only text that arrives. **The servers can read it**, because there are no keys between the two yet. Tell people where they write it.

| Request | |
|---|---|
| `POST /v1/requests/{channel}/accept` | Joins. → `{"channel", "waiting"}`. `waiting: true`: the other server cannot be reached now and hears of it later |
| `DELETE /v1/requests/{channel}` | Declines. Asking again for the same channel changes nothing |

Then a device of somebody in the conversation adds the keys, see [Tidying up](#tidying-up). What was written before can be read through the [history](#the-past).

Requests end after 30 days. When you show one: no pictures, and links in the text stay text. Say what is known, for example that the account is two days old, that the person is from another server, or that they have the same name as somebody else the person knows. Offer to decline, to [block](#what-others-may-do-and-see) and to [report](#search-commands-webhooks-reports).

`POST /v1/invites` with `{"role": "member", "team": null, "group": null, "uses": 1, "days": 7}` creates an invitation (1 to 1000 uses, 1 to 90 days) → `{"token", "expires_at"}`. Only for administrators of the server. The link for people is the address of the server with `#invite=` and the token at the end. Everything after `#` never reaches a server log.

### Teams

A team is a folder for channels with members of its own.

| Request | |
|---|---|
| `GET /v1/teams` | `[{"id", "name", "description", "my_role"}]` |
| `POST /v1/teams` | `{"name", "description"}` |
| `GET /v1/teams/{id}/members?q=&offset=&limit=` | List of `Member` |
| `PUT /v1/teams/{id}/members` | `{"username": "ben", "role": "member"}`; `null` as role removes |
| `GET /v1/teams/{id}/groups`, `PUT /v1/teams/{id}/groups` | Groups with access, see below |

### Groups

Groups collect people so that they get access together. Administrators manage them.

`GET /v1/groups?q=&offset=&limit=` → list of `{"id", "name", "description", "members"}`

`PUT /v1/channels/{id}/groups` or `/v1/teams/{id}/groups` with `{"group": id, "role": "member"}` gives a group access, `null` takes it away. `GET` lists them:

```json
[ { "group": "0194…", "name": "Office", "role": "member", "missing": [], "members": 12 } ]
```

In encrypted channels the server cannot let anybody in. `missing` then names the people of the group who are not in the channel yet. An administrator's client [adds them](#changing-members).

## Channels

`ChannelInfo`, the answer of most requests about a channel:

| Field | |
|---|---|
| `id` | |
| `hub` | The server that manages the channel. For your requests this makes no difference |
| `team` | Id or `null` |
| `kind` | `channel` or `direct` |
| `name`, `topic` | |
| `visibility` | `private`: only added people. `team`: members of the team find and join it. `public`: everybody except guests does |
| `level` | `open`, `protected`, `confidential` |
| `federated` | People of other servers can take part |
| `created_by`, `created_at` | |
| `retention_days` | Messages are deleted after this time; `null`: never |
| `archived` | Nobody can write |
| `newcomers` | Newcomers can find and join it |
| `keys_stay` | Only `confidential`: devices [do not put the keys into the vault](#the-vault). Fixed when the channel is created |
| `last_seq` | Number of the last event |
| `epoch` | Of the encryption; `null` until it was set up |
| `members` | `[{"user", "display_name", "role", "bot", "guest", "avatar"}]` with the roles `reader`, `member`, `admin` |
| `invited` | `[{"user", "display_name", "at"}]`: people who were [asked](#requests-from-strangers) and have not joined. May be missing |
| `member_count` | If it is more than the number of `members`, the list is only a part: in open channels with more than 200 people it has the person and the administrators. The list of an encrypted channel is always complete |

### Create

`POST /v1/channels`

```json
{
  "team": null, "kind": "channel", "name": "garden", "topic": "",
  "visibility": "private", "level": "protected",
  "federated": false, "newcomers": false, "keys_stay": false, "members": [],
  "intro": ""
}
```

The creator becomes its administrator. Rules:

* Encrypted channels are `private`.
* `visibility: "team"` needs a `team` and excludes `federated`.
* `confidential` excludes `federated`.
* `newcomers` only for `public` and `open`.
* `keys_stay` only for `confidential`. An older server ignores the field, so check it in the answer.
* `kind: "direct"`: `private`, encrypted, no team, 1 to 9 others in `members` (without the person). Look for an existing conversation with the same people first and use that. Everybody in it has the role `member`.
* `intro`: up to 200 characters for people who have to be [asked first](#requests-from-strangers).
* Only members and administrators of the server create channels. Guests and newcomers cannot; bots cannot either.

An encrypted channel then needs [its encryption](#creating-a-group). Until then nobody can write.

### Change, archive, delete

`PATCH /v1/channels/{id}` with any of `name`, `topic` (up to 500 characters), `archived`, `newcomers`, `federated`, `retention_days` (1 to 36500; `null` keeps messages forever). Fields that are missing do not change.

`DELETE /v1/channels/{id}` deletes an **archived** channel with everything in it. Otherwise the answer is `conflict`.

Both need the role `admin` in the channel.

### Find and join

| Request | |
|---|---|
| `GET /v1/channels/discover?q=` | Up to 100 channels of this server that the person can join |
| `GET /v1/channels/discover/elsewhere?q=` | `{"channels": […], "silent": ["other.example.org"]}`: open public channels of connected servers, and servers that did not answer |
| `POST /v1/channels/{id}/join` | `{"hub": "chat.example.org"}`, as in the channel that was found |

People can read public open channels before they join.

### Members

`GET /v1/channels/{id}/members?q=&offset=&limit=` lists them page by page (at most 200, default 50). `users=@a:x,@b:x` asks for certain people instead, for example to show the names of writers in a large channel.

`PUT /v1/channels/{id}/members` with `{"user": "@ben:chat.example.org", "role": "member"}` adds somebody or changes the role; `null` removes, and takes back a [request](#requests-from-strangers) that is still open. People who did not allow it are asked first and appear in `invited`, not in `members`. To leave, remove yourself. The answer is the new `ChannelInfo`.

In encrypted channels, adding takes more than this request, because the person needs the keys: see [Changing members](#changing-members).

`conflict`: the last administrator cannot leave or lose the role. `by_group`: the access comes from a group.

### Rights

| Who | can |
|---|---|
| Everybody except guests | read `public` and `open` channels; newcomers only those with `newcomers` |
| `reader` | read |
| `member` | read, write, delete own messages, add people. Guests and newcomers of the server cannot add people. In confidential channels only administrators can |
| `admin` in the channel | also remove people, change roles and settings, delete messages of others, manage webhooks. In direct conversations nobody has these rights |

Confidential channels accept no guests, newcomers, bots or people of other servers. Administrators of the server have no special access to messages, not even in open channels.

Use these rules to hide what will not work, but expect refusals: the server decides.

## Events

```json
{
  "id": "0194…", "channel": "0194…", "seq": 118,
  "kind": "message",
  "sender": "@anna:chat.example.org", "device": "0194…",
  "at": "2027-01-01T12:00:00Z",
  "payload": { "type": "text", "body": "Hello" }
}
```

`seq` counts from 1 in each channel, without gaps. Sort by it, never by `at`.

| `kind` | `payload` |
|---|---|
| `message` | [Content](#content), only in open channels. `via` names the web service or plugin that wrote it, so show that instead of the sender. `{"type": "forged"}`: another server claimed that somebody from your server wrote this, and your server knows better. Say so in its place |
| `encrypted` | `{"epoch", "ciphertext"}`, see [Messages](#messages) |
| `commit` | `{"epoch", "commit", "welcome", "welcome_for"}`, see [Groups](#groups-with-mls). Not shown to people |
| `epoch_link` | `{"epoch", "sealed"}`, see [The past](#the-past). Not shown to people |
| `membership` | See below |
| `channel_update` | `{"name", "topic", "retention_days", "archived", "newcomers", "federated"}`: the settings after the change |
| `deleted` | `{"target": event id, "digest", "proof"}`, see [Delete](#delete) |

`membership` has an `action`:

| `action` | More fields | |
|---|---|---|
| `added` | `user`, `role` | |
| `removed` | `user` | If `user` is the sender, they left |
| `role` | `user`, `role` | |
| `several` | `added`, `removed` (numbers), `group` | Many at once |
| `new_keys` | `user` | The person started with new keys. Show this as a warning |
| `renewed` | | The encryption was [set up anew](#setting-up-the-encryption-anew) |

### Read

`GET /v1/channels/{id}/events?after=100&limit=100` gives the events after a number, `before=` those right before one. At most 500 at once, always in ascending order. Without both, the newest ones come.

`commits=true` leaves out everything except `commit` events. A client that was away for long uses it to follow the keys quickly without loading every message.

Typical use: at the start, load the newest page. When the person scrolls up, load `before` the oldest event you have. When sync reports news, load `after` the newest.

### Write

`POST /v1/channels/{id}/events`. The client chooses the `id` of the event.

Open channel:

```json
{ "kind": "message", "id": "0194…", "content": { "type": "text", "body": "Hello" } }
```

Encrypted channel; `blobs` lists the ids of all files in the message, so that the server can delete them together:

```json
{ "kind": "encrypted", "id": "0194…", "epoch": 3, "ciphertext": "…", "blobs": [] }
```

The answer is the stored event with its `seq`. **Repeating a request with the same id is safe**: the server returns the event that it already has. So after a lost connection, send the same again and never use a new id.

### Content

The same in open channels and inside the encryption. `type` says what it is:

| `type` | Fields | |
|---|---|---|
| `text` | `body`, `reply_to`, `mentions`, `attachments` | A message. The last three can be missing |
| `edit` | `target`, `body` | New text for an own message |
| `reaction` | `target`, `emoji`, `remove` | Adds a reaction, or takes it away with `remove: true` |
| `invite` | `user` | Only encrypted: [asks members to add somebody](#changing-members) |

Limits: `body` up to 32 KiB and not empty, unless there are attachments; 20 attachments; 200 mentions; `emoji` 1 to 32 bytes.

* **Replies:** `reply_to` is the id of a message. A conversation consists of all messages that lead to the same first one. The message may be missing on the device or deleted, so be ready for that.
* **Mentions:** list the addresses in `mentions`. `@name` in the text alone tells nobody.
* **Edits:** accept them only if the sender is the sender of the message, and never for deleted messages. The newest one counts. In open channels the server has already changed the text of the message; the `edit` event is there as well. Show that a message was edited.
* **Reactions:** one person can give several different ones. Per person and emoji, the newest event counts.

An attachment:

```json
{
  "blob": "0194…", "server": "chat.example.org",
  "name": "plan.png", "mime": "image/png", "size": 48213,
  "key": "only in encrypted channels",
  "sha256": "…",
  "alt": "Plan of the garden with a pond"
}
```

`name` up to 255, `mime` up to 127, `alt` up to 2000 bytes. `size` is that of the original file, and so is `sha256`, its checksum of 32 bytes. Everybody in a channel knows the key of a file, so only the checksum in the signed message proves which file was meant. Compare it after loading, and do not hand out a file that differs. Older clients send none.

#### Formatting

`body` is plain text with a few marks. **Never treat it as HTML.** The apps understand:

| Text | |
|---|---|
| `**bold**`, `*italic*` or `_italic_`, `***both***` | On one line |
| `` `code` `` | On one line |
| ```` ``` ```` | Before and after a block of code |
| `# `, `## `, `### ` | Headings |
| `- ` or `* `, `1. ` | Lists |
| `https://…`, `http://…` | Links. Always show the real address |
| `@name`, `@name:server` | |

A client that shows the text as it is loses nothing.

### Delete

`DELETE /v1/channels/{id}/events/{event}` deletes an own message, or any as an administrator of the channel. The content disappears from the server for good, with its files.

Two things happen. The message itself stays in its place with `kind: "deleted"` and its own id as `target`. And a new event `deleted` at the end names the message in `target`, so that clients that already have it notice. Remove the text from the device then. When the storage period is over, only the first of the two happens.

In encrypted channels, two more fields keep the [conversation checkable](#the-same-conversation-for-everybody):

* The erased message has a `digest`: `SHA-256(u64(epoch) ‖ ciphertext)` of what was there. Older servers leave none.
* Whoever deletes signs for it. Send the body `{"proof": {"epoch", "ciphertext"}}` with the request. The server puts the `proof` into the event `deleted` at the end. It is made like a [message](#messages), with the `target` in place of the event id and another purpose:

```text
content   = {"target": event id, "digest": bytes} as JSON text
signature = sign(device_private, "deletion", "deletion", channel_id, u64(epoch), target, content)
ciphertext = seal(epoch_key, ["deletion", channel_id, u64(epoch), target], envelope)
```

Say why a message is gone: deleted by its author; deleted by somebody else, with the name; expired, if it is older than the `retention_days` the channel has or had; or removed without a signature. The last one comes from older clients, or from a server that deletes on its own.

## Files

Before that, take out of the file what the person does not want to send: place, time and device of photos and films, author and program of PDF files. Ours is in [scrub.rs](../crates/relay-client/src/scrub.rs). Say so if it did not work, and let people send the original.

1. In encrypted channels, [encrypt the file](#files-in-encrypted-channels) with a new key.
2. `POST /v1/channels/{id}/files` with the bytes as the body and a `content-length`. The answer is `{"blob": "0194…"}`. `too_large` above `max_upload_bytes`.
3. Send a message with the attachment. In encrypted channels, name the file in `blobs` as well. **Files that no message names are deleted after a while.**

`GET /v1/files/{blob}?channel={id}&server={server}` loads a file, with the `server` from the attachment. `Range` works, so a video can start before it is complete.

The answer is always `application/octet-stream`. `mime`, `name` and `size` come from the sender: do not trust them. Show only these types inside your client, and offer everything else as a download:

`image/png`, `image/jpeg`, `image/gif`, `image/webp`, `image/avif`, `video/mp4`, `video/webm`, `video/ogg`, `audio/mpeg`, `audio/ogg`, `audio/mp4`, `audio/webm`, `audio/wav`, `audio/flac`

SVG and HTML are missing on purpose: they can contain scripts.

Load files of strangers only when the person asks for it. Loading tells the server of the sender that somebody is there, and a picture of a few kilobytes can need gigabytes of memory: check width and height before you open it.

## Search, commands, webhooks, reports

`GET /v1/search?q=pond&channel={id}` → `[{"event", "channel_name"}]`, the 100 newest hits. Only open channels, because the server cannot read the others. Search in those on the device. `"exact words"`, `or` and `-without` work.

`GET /v1/commands?channel={id}` → `[{"name", "help", "plugin"}]`: the commands that work in this channel. In the conversation with the welcome bot these are its own, otherwise those of the plugins, also without `channel`. People use them by writing a message that begins with `/name` in an open channel. Suggest them while somebody types. `/help` belongs to the client.

`POST /v1/reports` with `{"channel", "event", "reason", "excerpt"}` tells the administrators about a message. `excerpt` is the decrypted text. Send it only if the person agrees, and show what will be sent.

A report can also be about a person: `accused` with the address. `channel`, `event` and `excerpt` can then be missing. Add up to 20 messages that the person has chosen: in open channels their ids in `events`; in encrypted channels `evidence`, which lets the server check who wrote them without getting a key:

```json
{ "event": "0194…", "epoch": 7, "content": "the JSON text exactly as signed", "certificate": { "…": "of the device" }, "signature": "…" }
```

These are fields of the [opened message](#messages). The server checks certificate and signature, and administrators see whether a text is proven.

### The welcome bot

Only if `welcome_bot` is `true` in the [answer about the server](#connection). When somebody signs up, the server creates a private open channel for them. Its only other member is `@welcome-bot:SERVER`, which has no account, and the bot writes its first messages at once. Open this channel after the sign-up. It is the one whose `created_by` is this address, on your own server.

`POST /v1/welcome` → `{"channel"}` gives the channel, and creates it if there is none yet.

| Field | |
|---|---|
| `language` | May be missing. Language of the bot from now on, like in `PATCH /v1/me` |
| `again` | `true`: the bot repeats its first messages |

The answer is `404` if the server has no welcome bot, and `403` for accounts of bots. People write in the channel as in any other, and every text is a question or a command. Plugins do not see it. Nobody can be added to it, and it is erased when the person leaves it or erases the account. Treat it like a conversation with a person: under the same heading, with *Delete* in place of *Leave*. The bot has no keys and no safety number.

Its own commands are `/start`, `/guide`, `/ask`, `/card`, `/cards` and `/welcome`. The two about cards are missing if `cards` is `false`.

### Cards and Community

Only if `cards` is `true` in the [answer about the server](#connection); otherwise all of this answers `404`. People can write a card about themselves and publish it. Cards are readable for the server, so say that before somebody publishes.

| Request | |
|---|---|
| `GET /v1/me/card` | `{"card", "published", "updated_at"}`, or `null` |
| `PUT /v1/me/card` | `{"card": …, "published": true}` → the same answer. `published: false` stores a draft, and takes a published card back. Bots get `403` |
| `DELETE /v1/me/card` | Deletes it for good |
| `GET /v1/cards?q=&offset=0&limit=50` | Published cards by name: `{"items": [CardEntry], "total"}`. Filters: `organization`, `place` (a city or country), `skill` (or an interest), `language`, `open_to`. All of them, and all words of `q`, have to fit |
| `GET /v1/cards/filters` | What can be filtered by, the most frequent first: `organizations`, `places`, `skills`, `languages`, `open_to`, each a list of `{"value", "count"}` |
| `GET /v1/cards/{user}` | The published card of a person, or `null`. Show it with what else you show about them |
| `DELETE /v1/cards/{user}` | A server administrator takes the card out. It becomes a draft again |
| `POST /v1/community` | `{"channel"}`: joins the channel with the cards, and creates it if needed |

Guests, newcomers and bots get `403` from the lists and `null` instead of a card of others. Guests and newcomers can still publish their own.

A `CardEntry` has `user`, `display_name`, `avatar`, `card` and `updated_at`. The card:

```json
{
  "headline": "Ask me about bridges", "pronouns": "she/her", "about": "I build bridges.\nAnd I like tea.",
  "position": "Engineer", "unit": "Civil engineering", "organization": "City of Bonn", "city": "Bonn", "country": "Germany",
  "skills": ["Statics", "CAD"], "interests": ["Chess"], "languages": ["de", "en", "sgn"], "open_to": ["questions", "mentoring"],
  "contacts": [{"kind": "email", "value": "anna@example.org", "private": false}]
}
```

| Field | |
|---|---|
| `headline`, `organization`, `unit`, `position` | Up to 120 characters |
| `pronouns` | Up to 40 |
| `city`, `country` | Up to 80 |
| `about` | Up to 1000, the only text with several lines |
| `skills`, `interests` | Up to 20 each, with up to 60 characters |
| `languages` | Codes of ISO 639, `sgn` for sign language: `ar bg bs cs da de el en es et fa fi fr ga he hi hr hu is it ja ko lt lv mk mt nb nl pl pt ro ru sgn sk sl sq sr sv tr uk ur zh` |
| `open_to` | `questions`, `projects`, `mentoring`, `exchange` |
| `contacts` | Up to 10. `kind`: `email`, `phone`, `web`. `private`: not for work; others see it all the same. Web addresses begin with `https://` or `http://` |

Everything is optional, and empty fields are missing in answers. The server removes what is empty, double or invisible, so show what it returns. It refuses wrong entries with `bad_request`, and an empty card cannot be published.

*Community* is a public open channel whose `created_by` is `@relay.integration:SERVER`. Nobody can write in it. Each published card is a message there in the name of its owner, which is edited or deleted with the card. Use these messages to notice changes, and show the cards from `/v1/cards` instead. Who wants to see them opens the channel with `POST /v1/community`.

The fields are those of a vCard 4.0 (RFC 6350, with RFC 6715 for `skills` and `interests` and RFC 9554 for `pronouns`), so that you can offer a file for address books.

### Webhooks

A web service can post into an open channel without an account:

```bash
curl -X POST https://chat.example.org/hooks/TOKEN -H 'content-type: application/json' -d '{"text":"Build finished"}'
```

| Request | |
|---|---|
| `GET /v1/channels/{id}/webhooks` | `[{"id", "name", "created_by", "created_at"}]` |
| `POST /v1/channels/{id}/webhooks` | `{"name": "Build server"}` → `{"path": "/hooks/…"}`. The server shows it only once |
| `DELETE /v1/channels/{id}/webhooks/{hook}` | |

## Encryption

Protected and confidential channels are encrypted from device to device. This chapter describes every byte. [The design and its limits](security/cryptography.md) explains why it is like this.

In short:

1. Each account has an **identity key**. It signs a **certificate** for every device of the person.
2. The devices in a channel form a group with MLS (RFC 9420). MLS gives all of them the same secret, the **epoch key**. Every change of members begins a new epoch with a new key.
3. Messages are encrypted with the epoch key, not with MLS itself, and signed by the device.
4. Every device stores the epoch keys it learns in the **vault** on the server, locked with the account key. So a new device can read the past.

### Notation

* `a ‖ b`: bytes one after the other. Texts are UTF-8. Ids are the 16 bytes of the UUID.
* `u32(n)`, `u64(n)`: big-endian, 4 or 8 bytes.
* `encode(f1, f2, …)` = for each field: `u32(length) ‖ field`.
* `hkdf(salt, secret, info, n)` = HKDF with SHA-384 (RFC 5869), extract and expand, `n` bytes.
* `derive(key, purpose)` = `hkdf("", key, purpose, 32)`. An empty salt is the same as 48 zero bytes.

**`seal(key, context, plaintext)`** encrypts everything except files. `context` is a list of fields:

```text
salt                         = 32 random bytes
okm                          = hkdf(salt, key, "relay seal v1", 76)
aes_key ‖ nonce ‖ commitment = okm        (32, 12 and 32 bytes)
result = salt ‖ commitment ‖ AES-256-GCM(aes_key, nonce, aad = encode(context), plaintext)
```

The tag of 16 bytes stands at the end, as most libraries do it. To **open**, compute the same from the salt, compare `commitment` first and in constant time, then decrypt. If anything does not fit, give up. The result is 80 bytes longer than the plaintext.

### Cipher suites

`crypto_profile` in the server information decides for everything on this server. It never changes.

| | `hybrid-pq` | `bsi-c1` |
|---|---|---|
| MLS cipher suite | `MLS_128_MLKEM768X25519_AES256GCM_SHA384_Ed25519`, number **`0x0011`** | `MLS_256_DHKEMP384_AES256GCM_SHA384_P384`, number `0x0007` (RFC 9420) |
| Key exchange | X-Wing: ML-KEM-768 with X25519 (draft-connolly-cfrg-xwing-kem-06), HPKE KEM `0x647a` | ECDH P-384, HPKE KEM `0x0011` |
| KDF, AEAD for HPKE | HKDF-SHA384 (`0x0002`), AES-256-GCM (`0x0002`) | the same |
| Hash in MLS | SHA-384 | SHA-384 |
| Signatures | Ed25519 (`0x0807`) | ECDSA P-384 with SHA-384 (`0x0503`) |
| Public signature key | 32 bytes | 97 bytes, uncompressed point (`04 ‖ x ‖ y`) |
| Private signature key | 32 bytes, the seed | 48 bytes, the scalar |
| Signature | 64 bytes | ASN.1 DER |

`hybrid-pq` comes from the draft *ML-KEM and Hybrid Cipher Suites for MLS*. Its number is not final in the IETF; Relay will raise the protocol version if it changes. If your MLS library uses another number for the same algorithms, it has to be told `0x0011`, because the number is part of what gets signed.

**X-Wing key pairs from a seed:** MLS derives most of its keys with `DeriveKeyPair`. Relay follows *draft-ietf-hpke-pq-05*, like OpenMLS does. Some HPKE libraries still use an older draft without the label. Then your client can encrypt, but reports that a derived public key does not match the ratchet tree, or finds no secret for itself. The right way:

```text
seed = SHAKE256(ikm ‖ "HPKE-v1" ‖ "KEM" ‖ 64 7a ‖ 00 0d ‖ "DeriveKeyPair" ‖ 00 20, 32 bytes)
```

`seed` is the private key of X-Wing. The older way is `SHAKE256(ikm, 32 bytes)`; so with such a library, pass the longer input as `ikm`.

### Sign-in secrets

Every method leads from a secret to the same account key.

```text
password:       master = Argon2id(NFKC(password), salt, m = m_kib, t, p, version 0x13, 32 bytes)
everything else: master = hkdf(salt, secret, "relay high-entropy secret v1", 32)

auth_key = hkdf(user, master, "relay auth v1", 32)     → goes to the server
wrap     = hkdf(user, master, "relay wrap v1", 32)     → never leaves the device

sealed_account_key = seal(wrap, ["account key", user], account_key)
```

`user` is the full address in lower case, such as `@anna:chat.example.org`. `account_key` has 32 random bytes. `salt` has 32 random bytes, new for each method.

* **New passwords** use `m_kib` 65536, `t` 3, `p` 1.
* **When signing in**, the server says which values apply. Refuse values outside `m_kib` 32768 to 1048576, `t` 2 to 20 and `p` 1 to 4. A dishonest server could otherwise ask for a hash that is easy to guess.

| `kind` | `secret` |
|---|---|
| `password` | The password in Unicode form NFKC |
| `recovery_code` | 28 bytes, see below |
| `passkey` | 32 bytes: output of the WebAuthn extension `prf`, evaluated with the `salt` of this method. The server never checks the WebAuthn signature itself; opening the account key is the proof |
| `key_file` | 32 bytes from the [key file](#key-file) |

#### Recovery code

28 characters from the alphabet `0123456789ABCDEFGHJKMNPQRSTVWXYZ`, shown in groups of four with hyphens. Each character stands for its position, 0 to 31.

* The first 25 are random.
* The last three are a check: the first three bytes of SHA-256(`"relay recovery check v1"` ‖ the 25 positions as bytes), each modulo 32.
* `secret` = all 28 positions as bytes.

When reading it, ignore spaces and hyphens and the case, and read `O` as `0`, `I` and `L` as `1`, `U` as `V`. Use the check to find typing mistakes before you ask the server.

#### Key file

A file that people can keep instead of a written code:

```json
{ "format": "relay-key-1", "user": "@anna:chat.example.org", "created": "2027-01-01", "secret": "32 bytes" }
```

With a passphrase, `protected` stands there instead of `secret`:

```json
{ "salt": "…", "kdf": { "m_kib": 65536, "t": 3, "p": 1 }, "sealed": "…" }
```

`sealed` is made like `sealed_account_key` of a password, with the passphrase as the password and the secret of the file in place of the account key.

### Identity and devices

```text
signed(purpose, f1, f2, …) = encode("relay signature v1", purpose) ‖ encode(f1, f2, …)
sign(key, purpose, f1, …)  = signature of these bytes, with the algorithm of the cipher suite

sealed_identity = seal(account_key, ["identity", user, identity_public], identity_private)

certificate.signature = sign(identity_private, "device", encode(user, device_id, device_public))
```

The innermost `encode` is **one** field of the signature.

A certificate is JSON with the fields in exactly this order. Inside MLS its bytes matter, so write it without spaces:

```json
{"user":"@anna:chat.example.org","device":"0194…","device_key":"…","identity_key":"…","signature":"…"}
```

Whenever you see a certificate, check the signature, and then whether `identity_key` is the one you know for this person:

* **The first time**, remember it (*pin*).
* **Later**, a different key means: the person started again with a new account key, or somebody is pretending to be them. Warn, show the message as not trustworthy, and do not add the person to anything until somebody decided that it is all right.

Take identity keys from certificates in a group you already share rather than from the server.

#### Safety number

Two people compare it to be sure that nobody sits between them. It is the same on both sides.

```text
half(user, key):
  h = SHA-512(encode("relay safety number v1", user, key))
  repeat 5200 times: h = SHA-512(h ‖ key)
  for each of the first 6 groups of 5 bytes of h:
      number (big-endian) modulo 100000, as 5 digits with leading zeros

safety number = both halves, sorted as texts, one after the other
```

60 digits, shown in groups of five. `key` is the identity key.

### Groups with MLS

Each encrypted channel has one MLS group with these settings:

| | |
|---|---|
| Group id | The 16 bytes of the channel id |
| Credential | `basic`; its identity is the certificate as JSON |
| Signature key of a leaf | The device key from the certificate |
| Capabilities | version `mls10`, only the cipher suite of the server, extension `last_resort` (`0x000a`), no more proposals, credential `basic` |
| Commits | As `PublicMessage`. All proposals are inside the commit, never on their own. Always with a path (a new key for the sender) |
| Ratchet tree | As an extension in Welcome and GroupInfo |
| GroupInfo | With the extension `external_pub`, so that devices can join on their own |
| Application messages | Not used |
| Encoding | Commit, Welcome and GroupInfo as `MLSMessage`, a key package as bare `KeyPackage` |

The key for messages of an epoch is

```text
epoch_key = MLS-Exporter("relay epoch key v1", channel_id, 32)
```

**Check every leaf** of a group that you join, and everyone who is added: the certificate is valid, its `device_key` is the signature key of the leaf, and the identity key is the one you know. In a commit by a member, the leaf of the sender must keep its certificate. If a check fails, do not apply the commit.

#### Key packages

They let others add a device while it is offline.

| Request | |
|---|---|
| `POST /v1/keys` | `{"packages": [bytes], "last_resort": bytes or null, "replace": false}` → `{"count": 50}`. At most 100 packages with 16 KiB each |
| `GET /v1/keys/count` | `{"count": 42}`: single-use ones that will not expire soon |
| `POST /v1/keys/claim` | `{"user": "@ben:chat.example.org", "channel": id}` → `{"user", "identity_key", "devices": [{"device", "key_package"}]}`. Uses them up |

* Upload 50 single-use ones and one marked with the extension `last_resort`, which the server hands out when the others are gone.
* **`channel` is where the person is to be added, and both must be in it already.** If not, `devices` is empty, just as for names that nobody has. Without `channel`, keys come only for people with a common team or channel. So a stranger learns nothing, and cannot use the keys up.
* One person gets single-use ones of another person 10 times an hour, everybody together 60 times. After that, only the `last_resort` comes.
* Ask for `count` at every start and once a day, and when `needs_keys` in the sync is `true`. Below 25, fill up, and always send a new `last_resort` along. The server asks for a new one after it was used.
* They are valid for **84 days** at most, beginning one hour before now because of clocks that differ. Many MLS libraries refuse longer ones. `count` leaves out those older than 60 days and is 0 if the `last_resort` is older. Nobody gets one older than 83 days.
* **Store the private halves before you upload.** Otherwise somebody may add you with a key that you no longer have.
* `replace: true` removes all earlier ones, for a device that lost its private halves.

From claimed packages, leave out devices whose package is damaged, expired or for another cipher suite; they can join on their own later. But if a *valid* package has a certificate for another person, another device or another identity key than the answer says, stop: the server is not honest.

#### Creating a group

After creating the channel, its creator makes the group with only the own device in it (epoch 0) and sends:

`POST /v1/channels/{id}/commits`

```json
{ "base_epoch": null, "epoch": 0, "commit": "", "welcome_for": [], "group_info": "…" }
```

The first one wins. If the answer is `stale_epoch`, another device of the same person was faster. Forget the group and [join it](#joining-on-your-own). Then add the own other devices and the members in a commit.

#### Changing members

1. [Catch up](#staying-up-to-date), so that you know the newest epoch.
2. Claim keys for everybody who is added, and check them.
3. Make a commit that adds their devices. In the same one, remove everybody who [does not belong there any more](#tidying-up).
4. Send it, with the change of the member list:

   ```json
   {
     "base_epoch": 3, "epoch": 4,
     "commit": "…", "welcome": "…", "welcome_for": ["device id"],
     "group_info": "GroupInfo of epoch 4",
     "link": "epoch link, only in protected channels",
     "members": [ { "user": "@ben:chat.example.org", "role": "member" } ]
   }
   ```

5. **Only when the server answers `{"epoch": 4}`**, apply your own commit. With `stale_epoch`, throw it away, catch up and start again at 1.

The server checks the commit with the public part of the group and answers `bad_request` or `forbidden` if

* others could not follow it, `group_info` or `epoch` do not fit, or a device in it is not from the person who sends it,
* somebody is added who is not in the list of members (after `members`), whose identity key is not that of the account, or whom the sender may not add,
* somebody is removed who stays a member, and the sender may not remove people. Single devices that are not signed in any more may go as long as the person keeps another one, and old devices of somebody who is added again in the same commit,
* `welcome_for` does not name exactly the added devices, or `welcome` is missing or needless.

Do not rely on it: check every commit yourself, as if the server did not.

The server applies the change of members and the commit together or not at all. In the list of events, `membership` comes first, then `commit`, then `epoch_link`.

To **remove** somebody, do the same with a commit that removes all their devices and `"role": null`. Removing only the person from the list would leave them with the key.

At most 1000 people fit into an encrypted channel. Many people at once cost no more than one; put up to about 50 into one commit.

**People without a device** (no claimed package) cannot be added to the group yet. Add them with `PUT /v1/channels/{id}/members`, and then write the encrypted content `{"type": "invite", "user": "@carla:…"}`. As soon as they have keys, any member's client adds them.

#### Tidying up

The server cannot change a group. So whenever a client with an open channel sees a difference, it makes a commit:

* **Remove** devices of people who are no longer in the member list, and own devices that are no longer in `GET /v1/devices`. Everybody in the group does this, before writing at the latest.
* **Never add** somebody only because the server lists them. That would let a dishonest server put a listener into the group. Add only people whom the own user added, or for whom a member wrote an `invite`. It counts only if it came as `encrypted`, from a member who may add people, and in an epoch that is not older than the last time this person came or went.
* **Remember** the [people of each group](#who-belongs-in-a-group), and add nobody while a stranger is in it.

* **Renew** the key before writing, if the epoch is older than 7 days or 500 events: an empty commit, without adding or removing anybody. If that fails, write all the same.

Several clients may try at the same time. One wins; the others get `stale_epoch`, catch up and usually find nothing left to do. A short random pause before tidying saves work.

#### Joining on your own

A new device of somebody who is in the group already does not have to wait for anybody:

1. `GET /v1/channels/{id}/group-info` → `{"epoch": 4, "group_info": "…"}`
2. Make an external commit (RFC 9420, 12.4.3.2) with the own certificate.
3. Send it as in [Changing members](#changing-members), with `base_epoch` 4, without `welcome` and `members`.

Others accept an external commit only if a device **with the same user and the same identity key** is in the group already. Your client must check the same when it applies one. This is what keeps a dishonest server from joining.

**Do not be too early.** People become members a moment before somebody adds their keys. If your device has no state for this group, is listed in `group_info`, and the `epoch` there is higher than the one you last read in the channel, its `welcome` is among the events that come next. Wait for it. If you join on your own, you lack the key for what was written in between.

When you join, members may have key packages that have expired since. Do not refuse a group for that: nobody has to renew their key while they are in it.

#### Who belongs in a group

The server hands out the group, so it could hand out another one. Keep on the device, for each encrypted channel: its `level`, `hub`, `kind` and `keys_stay`, its people with their identity keys, and the newest epoch you saw. Keep them after a restart and [after a restored backup](#after-a-restored-backup).

* When you apply a commit, its author decides: people added by somebody you know become known. People who are removed are forgotten.
* When you join with `group_info`, the device that signed it vouches for the others, if you know its person and the epoch is not older than the newest you saw. Otherwise, everybody you do not know is a **stranger**.
* When you join the very first time, take the people as they are, and show who can read.
* If you have a group, a `welcome` may replace it only if you know everybody in the new one.
* While there is a stranger, or somebody with [another identity key](#identity-and-devices) than the one you know, **send nothing**: no message, no file, no link. Say who it is, and let your user decide.
* If the channel has another `level` or `hub` than you remember, send nothing either, and keep treating it as encrypted.
* If people can read who are not in the list of members, show them.

#### Setting up the encryption anew

If nobody can follow a group any more, somebody with the right to change the settings (in a direct chat, anybody) can replace it. Make a new group of the same channel, count its epoch up until it is higher than the one of the server (by 1000 at most), add everybody you know, and send the result as in [Changing members](#changing-members), with `"renew": true`, an empty `commit`, the `base_epoch` of the server and without `members` and `link`. An event `membership` with `renewed` follows. Keep all earlier keys.

If that is not the case, because the person is new or started with new keys, the device has to wait until a member adds it.

#### Staying up to date

Go through the events of a channel in the order of `seq`. For each `commit`:

| If | then |
|---|---|
| you have no group and your device is in `welcome_for` | join with `welcome` |
| `epoch` is one more than yours | check and apply it |
| `epoch` is not higher than yours | skip it |
| `commit` is empty, or `epoch` is further ahead | with your device in `welcome_for`, the encryption was set up anew: join with `welcome`, if you [know everybody](#who-belongs-in-a-group). Otherwise you missed something: [join on your own](#joining-on-your-own) |
| it cannot be applied | the same. If `group_info` is damaged, too, keep your group and your keys, say that the encryption is damaged, and send nothing |

After every new epoch, compute the epoch key, store it on the device and put it into the vault. The server empties commits after 90 days. Who was away for longer joins on their own.

If you are not in the group and nobody can add you at the moment, show the channel as locked and try again when something changes.

### Messages

`plaintext`, `channel_id`, `epoch` and `event_id` belong together so that the server cannot move a message:

```text
context   = ["message", channel_id, u64(epoch), event_id]
content   = the content as JSON text, with the field "log"
signature = sign(device_private, "message", "message", channel_id, u64(epoch), event_id, content)
envelope  = {"content": content, "certificate": certificate, "signature": signature}
            as JSON, then spaces until the length is a multiple of 1024. Above 16 KiB
            in steps of a sixteenth of the next power of two. Readers accept any length
ciphertext = seal(epoch_key, context, envelope)
```

`content` in the envelope is a **text** that contains JSON, because its exact bytes are signed. `"message"` appears twice in the signature: as the purpose and as the first field.

To write: [tidy up](#tidying-up), use the key of the present epoch, and send. With `stale_epoch`, catch up, encrypt again with the new key and keep the same event id.

To read, check in this order, and show the message as not trustworthy if something is wrong:

1. It opens with the key of `epoch`.
2. The certificate is valid and the signature was made with its `device_key`.
3. `certificate.user` is the `sender` of the event. If the event names a `device`, it is `certificate.device`. Be ready for events without it: a later server will not send it any more.
4. The identity key is the one you know.
5. The content is within the [limits](#content).

In an encrypted channel, an event of the kind `message` is **never genuine**, whatever it contains. Show it as not trustworthy, and let edits and reactions in it have no effect.

If the key is missing, show that the message cannot be read (yet), not an empty one. Look for the key in the vault and in the [links](#the-past), and try again after every new epoch.

### The same conversation for everybody

The server numbers the messages and hands them out. So that it cannot leave some out, move them or show different ones to different people, every encrypted message says what its sender had seen. Next to the fields of the [content](#content) there is a `log`, covered by the signature:

```json
{
  "type": "text", "body": "Hello",
  "log": { "n": 17, "at": "2027-01-02T12:00:00Z", "seen": { "from": 40, "seq": 118, "hash": "…" } }
}
```

| Field | |
|---|---|
| `n` | Counts the messages of this device in this channel, without gaps. Raise it only when the server has accepted one. 1 begins anew, for example after a restored backup |
| `at` | Time of the device |
| `seen` | The running `hash` over all events after `from`, up to and including `seq`, the newest event the device has |

Each step of the hash takes in one event:

```text
start(from) = SHA-256(encode("relay log v1", channel_id, u64(from)))
step        = SHA-256(encode(hash before, u64(seq), event_id, kind, what))
```

| Event | `kind` | `what` |
|---|---|---|
| `encrypted`, also after it was erased | `encrypted` | the [digest](#delete), 32 bytes |
| `deleted` at the end, for another event | `deleted` | id of the target, 16 bytes |
| everything else | its kind | empty |
| a position without an event | `missing` | empty. `event_id` is 16 zero bytes |

The payload of other events is left out because the server may change it later: it empties old commits, for example. Groups are [checked on their own](#who-belongs-in-a-group).

**To write,** continue the hash that you began. If you have none, begin with `from` = `seq` = the newest event. Calculate `log` again for each try.

**To read,** compare:

* `seq` of the events has no gaps, and no id comes twice. Count the second one of a pair for nothing.
* `n` of each device goes up by one. If numbers are missing and there are not as many erased or unreadable messages of the same person between, something is missing. If one comes later than a higher one, the order was changed.
* `seen.seq` is lower than the `seq` of the message.
* `seen.hash` is the one you get for the same events. If you did not see them from the beginning, take the first statement as it is and continue from there. Never put the hash of somebody else in the place of your own, also not after a gap: then you would sign for something that you do not have. Different values of `from` are different hashes.
* Your own hash from before still fits. Keep it after a restart, for the newest event you have.
* `at` and the time of the server differ by less than 5 minutes. Otherwise show both.

An edit that comes after a newer one of the same device, by `n` and `at`, does not count.

If something does not fit, tell your user where and whose message shows it. Keep that until they have looked into it, and do not block anything. Messages without `log` are from older clients and say nothing. If an erased message has no `digest`, begin again after it.

**A number to compare by phone** covers the newest 100 events you have:

```text
hash   = start(0), then a step for each of these events
okm    = hkdf(salt = "", hash, "relay conversation number v1", 20)
number = four groups: 5 bytes each as a big-endian number, modulo 100000, with 5 digits
```

What cannot be noticed: a server that holds back the newest messages, until somebody writes again.

### The past

In **protected** channels new members can read what was written before. Each commit therefore brings a *link* that leads from the new key to the one before:

```text
link of epoch n = seal(epoch_key(n), ["link", channel_id, u64(n)], epoch_key(n − 1))
```

Put it into `link` of the commit. `GET /v1/channels/{id}/links` → `[{"epoch", "sealed"}]` gives all of them. Go back from the oldest key you have, link by link.

Somebody who joins on their own does not know the previous key and sends no link. Any member who has both keys adds it later with the event `{"kind": "epoch_link", "id": "…", "epoch": 4, "sealed": "…"}`. The server takes one for each person and epoch and five in all, and answers `conflict` after that.

**A link can be wrong**, since any member can write one. Keep all links of an epoch, and keep the keys from them apart from those you computed yourself. Try them, but believe one, and put it into the vault, only once a genuine message opens with it. If you have both keys and no link is right, add a right one.

In **confidential** channels, never create links and ignore existing ones.

### The vault

Epoch keys for the person's own other devices:

```text
archive_key = derive(account_key, "relay epoch archive v1")
sealed      = seal(archive_key, [channel_id, u64(epoch)], epoch_key)
```

| Request | |
|---|---|
| `GET /v1/vault` | `[{"channel", "epoch", "sealed"}]`, everything |
| `PUT /v1/vault` | The same form, up to 1000 entries. Existing entries stay as they are |

If the channel has `keys_stay`, put nothing into the vault. New devices of the person then read only what is written after they came in. Remember the field like the level: a server must not be able to switch it off.

Entries that do not open belong to an account key from before. Skip them. If messages of an epoch do not open with the key from the vault, try the links as well.

### Files in encrypted channels

Each file has its own random key of 32 bytes. Never use one twice. The key goes into `key` of the [attachment](#content).

```text
k     = derive(file_key, "relay file v1")
chunk i (from 0) of 1 MiB (1048576 bytes), the last one may be shorter:
nonce = u64(i) ‖ 00 00 00 ‖ (01 for the last chunk, otherwise 00)
out   = AES-256-GCM(k, nonce, no aad, chunk)       → 16 bytes longer
```

The encrypted chunks follow one another. An empty file is one empty chunk. For a part of a file, load whole chunks: number *i* begins at `i × 1048592`. `size` in the attachment tells you which chunk is the last one.

### Recovery by the organisation

Off by default. If `org_recovery` in the server information is set, a person can agree that `threshold` of `shares` administrators together can open their account key. **Tell people what this means, and let them decide.**

```text
(kem_output, ciphertext) = HPKE-Seal(public_key, info = encode("relay org recovery v1", user),
                                     aad = "", account_key)
org_recovery = encode(kem_output, ciphertext)
```

HPKE (RFC 9180) in base mode with the algorithms of the cipher suite. The result goes into `org_recovery` when signing up, or later to `PUT /v1/me/org-recovery` as `{"sealed": …}`. `{"sealed": null}` ends it.

### After a restored backup

If `restored` in the [sync](#following-the-news) is not what it was, the server went back to an earlier state. It may not know the newest messages and epochs any more. Then:

1. Forget all MLS groups and all events. Keep the levels, the people and their identity keys: a dishonest server can claim that it was restored.
2. Begin a new [running hash](#the-same-conversation-for-everybody) and count your messages from 1 again. Keep what you noted as not fitting.
3. Keep all epoch keys. Epochs after `restored_epoch` will be created again with other keys, so an epoch can have several. Try each of them.
4. Load the vault again and store missing keys in it.
5. Upload new key packages with `replace: true`.
6. Join the groups on your own.

For a device that just signed in, the first value is only something to remember.

### Test vectors

[api-vectors.json](api-vectors.json) has examples for all formulas outside MLS, with both cipher suites where that matters. For MLS itself, use the [test vectors of the working group](https://github.com/mlswg/mls-implementations). Binary data is in base64 without `=`. `log` has the running hash with its steps, the number for the phone, a message with a `log` and a signed deletion. Results with random parts cannot be compared, only opened: if your code opens them and gets the plaintext, sealing with the same code will fit, too.

A test of Relay reads the same file, so it always matches the code.

## Administration

All of these need the role `admin`; others get `forbidden`. Administrators manage accounts and channels, but never see messages through these requests.

| Request | |
|---|---|
| `GET /v1/admin/overview` | Version, counts of people, channels and files, newcomers, open `reports`, state of e-mail and backup |
| `GET /v1/admin/settings` | `{"settings", "effective"}`: what administrators have set, and what applies |
| `PUT /v1/admin/settings` | All settings at once; `null` means the default. Send back what you got with your change. Unknown fields are refused here, so that a typing mistake does not go unnoticed |
| `GET /v1/admin/accounts` | List of `UserInfo` with `created_at`, `last_seen`, `totp`, `groups`. Filters: `q`, `role`, `blocked`, `group`, `offset`, `limit` (at most 500) |
| `POST /v1/admin/accounts` | `{"whom", "action", "confirm"}` → `{"changed": 3}` |
| `POST /v1/admin/groups` | `{"name", "description"}` |
| `PATCH`, `DELETE /v1/admin/groups/{id}` | Changes or deletes a group. Access that people had only through it ends |
| `GET /v1/admin/reports` | Open reports: `[{"id", "reporter", "channel", "event", "accused", "reason", "excerpt", "messages": [{"event", "text", "proven"}], "created_at"}]`. `proven`: the signature was checked, or the server stores the message itself. Reports by `@system:SERVER` come from the server, for example when many people declined somebody |
| `DELETE /v1/admin/reports/{id}` | Done. What the report quotes is deleted |
| `GET /v1/admin/teams` | List with the numbers of `members` and `channels` |
| `PATCH`, `DELETE /v1/admin/teams/{id}` | |
| `GET /v1/admin/channels` | List without contents. `q`, `offset`, `limit` |
| `PATCH /v1/admin/channels/{id}` | `{"archived", "newcomers", "admin": address}`. `admin` makes a member the administrator of a channel that has none left |
| `POST /v1/admin/channels/{id}/delete` | `{"confirm": …}` |
| `GET /v1/admin/audit?before={id}` | The record of administrative actions, 50 at a time: `[{"id", "at", "actor", "action", "target", "detail"}]` |
| `PUT /v1/admin/logo` | `{"data": bytes or null}`: PNG, JPEG or WebP up to 128 KB |
| `POST /v1/admin/mail-test` | `{"address", "language"}` sends a test e-mail |

`whom` is `{"users": ["@ben:…"]}` or `{"all": filter}` with the filters from above. `action` is one of:

```json
{ "do": "role", "role": "member" }
{ "do": "block" }
{ "do": "unblock" }
{ "do": "sign_out" }
{ "do": "reset_totp" }
{ "do": "join", "group": "group id" }
{ "do": "leave", "group": "group id" }
```

Making somebody an administrator needs `confirm`.

The settings:

| Field | Values |
|---|---|
| `display_name` | Up to 80 characters |
| `brand_color` | `#0b5c6b` |
| `registration` | `invite`, `newcomer`, `member`: who can sign up, and as what |
| `newcomer_days` | 1 to 3650: newcomers become members after this time. `null`: an administrator decides |
| `default_groups` | Ids of groups that everybody joins |
| `teams_by_admins`, `channels_by_admins` | `true`, `false` |
| `retention_days` | 1 to 36500, for new channels |
| `max_upload_mb` | 1 to 10000 |
| `session_days` | 1 to 365 |
| `imprint_url`, `privacy_url` | Web addresses |
| `email_notices`, `email_reset` | `true`, `false` |
| `welcome_bot` | `true`, `false`: greet new people. `409` if an account already has the name `welcome-bot` |
| `welcome_message` | 1 to 4000 characters, with `{name}` and `{server}`. `null`: a short greeting in the language of the person |
| `cards` | `true`, `false`: people can publish [cards](#cards-and-community). `null`: `true` |
| `privacy` | Some of the fields of [What others may do and see](#what-others-may-do-and-see): defaults for people who have not chosen. Only stricter than usual; the choices of people stay as they are |

## Connected servers

Clients talk only to their own server, also about channels and people elsewhere. What your client notices of it:

* People have another server in their address. Show it, at least where somebody could mistake them for a colleague.
* `hub` of a channel is not the own server. Requests stay the same. They can take longer, and fail with `peer_unavailable`.
* `discover/elsewhere` takes a few seconds.
* `server` in an attachment says where the file is. Pass it on when loading.

Between each other, servers use requests under `/fed/v1/` that are signed with the `federation_key`. Clients cannot use them, and administrators have to connect two servers first. This protocol is not meant for third parties yet; its source is [relay-federation](../crates/relay-federation).

## Duties of a client

People trust the words *end-to-end encrypted* because every client keeps its part. If yours takes part in encrypted channels, please check this list:

1. The account key, private keys and epoch keys stay on the device. They are stored encrypted, with the key in the credential store of the system. They never appear in logs, crash reports or backups in clear.
2. Random numbers come from the operating system.
3. All checks in [Groups with MLS](#groups-with-mls) and [Messages](#messages) are done. A failed check is visible for the person and never ignored.
4. Nobody is added to a group because the server says so.
5. A changed identity key leads to a warning that people cannot overlook.
6. People who were removed are removed from the group before the next message.
7. The level of a channel is visible where people write. A postcard never looks like a letter.
8. Message text is never treated as HTML. File types outside the [list](#files) are not opened inside the client. Names of files are not used as paths.
9. Links show their real address, and no preview is loaded without being asked: that would tell others who reads what.
10. Deleted messages disappear from the device. When signing out, everything does.
11. Recovery by the organisation is shown before somebody signs up.
12. The [conversation is compared](#the-same-conversation-for-everybody), and what does not fit is shown.
13. People from outside are marked, and what is known about strangers is shown before somebody answers. Nothing of theirs loads on its own.
14. Words that are typed into the search go to the server only for open channels, and people can switch that off.
15. Bots have the role `bot`, and say what they do with messages.

Found a weakness in Relay? Please tell us [confidentially](../SECURITY.md).

## Compatibility

* `protocol` in the server information rises when something changes in a way that older clients cannot handle. A client that does not know the number should say that it needs an update, and not try.
* Without a new number, we may add requests, fields in answers, optional fields in requests, and values of enumerations. Clients ignore what they do not know.
* Labels such as `relay seal v1` have versions of their own. A new one always comes with a new protocol number.
* Until version 1.0, a new protocol number can come with any release. The [releases](https://github.com/AxelWol/relay/releases) say so.

Questions and mistakes in this document are welcome as [issues](https://github.com/AxelWol/relay/issues).

## A server to try things out

With Rust and PostgreSQL ([Development](development.md) has the details), this starts a server on your computer that forgets everything when it stops:

```bash
cargo run -p relay-server --features testing --example dev
```

It listens on `http://127.0.0.1:8080`, is called `relay.test`, and everybody can sign up. `RELAY_CRYPTO_PROFILE=bsi-c1` chooses the other cipher suite, `RELAY_LISTEN=127.0.0.1:9000` another port.

Then run the small client, with Node.js 24.7 or newer:

```bash
node docs/examples/first-client.mjs http://127.0.0.1:8080
```

`cargo run -p relay-client --example demo` starts a server that already has people and conversations of all levels, which helps with reading. Use two clients to check encryption: yours and one of ours.

## All requests

Everything except the lines marked with ○ needs a session.

**Server and accounts**

| | Address | | |
|---|---|---|---|
| `GET` | `/.well-known/relay` | ○ | [What the server is and can do](#connection) |
| `GET` | `/healthz` | ○ | For monitoring: `ok` if the server and its database work. In our setup, only reachable on the server itself |
| `GET` | `/v1/logo/{hash}` | ○ | Logo of the organisation |
| `POST` | `/v1/register` | ○ | [Sign up](#sign-up) |
| `POST` | `/v1/prelogin` | ○ | [What is needed to sign in](#sign-in) |
| `POST` | `/v1/login` | ○ | [Sign in](#sign-in) |
| `POST` | `/v1/logout` |  | Sign out and remove the device |
| `POST` | `/v1/password-code` | ○ | [Ask for a code by e-mail](#a-new-password-without-the-old-one) |
| `POST` | `/v1/reset` | ○ | [A new password with this code](#a-new-password-without-the-old-one) |
| `POST` | `/v1/invites` |  | [Invitation](#sign-up), only for server administrators |

**Me**

| | Address | | |
|---|---|---|---|
| `GET` | `/v1/me` |  | [My account](#the-account-itself) |
| `PATCH` | `/v1/me` |  | Display name, language |
| `POST` | `/v1/me/credentials` |  | New password, recovery code, key file or passkey |
| `DELETE` | `/v1/me/passkeys/{label}` |  | Remove a passkey |
| `GET` | `/v1/me/totp` |  | [Second factor](#second-factor): a new secret |
| `POST` | `/v1/me/totp` |  | Turn it on |
| `DELETE` | `/v1/me/totp` |  | Turn it off |
| `GET` | `/v1/me/mail` |  | [E-mail address](#e-mail) and news by e-mail |
| `POST` | `/v1/me/mail` |  | New address |
| `DELETE` | `/v1/me/mail` |  | Remove the address |
| `POST` | `/v1/me/mail/confirm` |  | Confirm the address with the code |
| `PUT` | `/v1/me/notify` |  | When to send e-mails |
| `PUT` | `/v1/me/avatar` |  | [Picture](#pictures) |
| `GET` | `/v1/avatars/{user}/{hash}` |  | Picture of a person |
| `GET` | `/v1/me/card` |  | [My card](#cards-and-community) |
| `PUT` | `/v1/me/card` |  | Write, publish or take back my card |
| `DELETE` | `/v1/me/card` |  | Delete my card |
| `POST` | `/v1/me/confirm` |  | [Prove again who I am](#proving-it-again) |
| `DELETE` | `/v1/me/notes/{id}` |  | [A note about the account](#notes-about-the-account) was seen |
| `GET` | `/v1/me/privacy` |  | [What others may do and see](#what-others-may-do-and-see) |
| `PATCH` | `/v1/me/privacy` |  | Change it |
| `PUT` | `/v1/me/blocks` |  | Block a person or a server, or end it |
| `GET` | `/v1/privacy` |  | Where data is stored, and for how long |
| `GET` | `/v1/me/preferences` |  | [Settings that follow the person](#settings-that-follow-the-person) |
| `PUT` | `/v1/me/preferences` |  | Store them |
| `POST` | `/v1/me/password-code` |  | A code for a new password to the own address |
| `POST` | `/v1/me/new-identity` |  | [New keys after a theft](#new-keys-after-a-theft) |
| `GET` | `/v1/me/retired` |  | Keys from before a new start |
| `POST` | `/v1/me/retired/{id}` |  | Open them |
| `DELETE` | `/v1/me/retired/{id}` |  | Forget them |
| `PUT` | `/v1/me/org-recovery` |  | [Agree to recovery by the organisation](#recovery-by-the-organisation), or end it |
| `GET` | `/v1/me/export` |  | Everything the server knows about me |
| `POST` | `/v1/me/erase` |  | Delete my account |
| `GET` | `/v1/devices` |  | [My devices](#devices) |
| `POST` | `/v1/devices` |  | Register this device |
| `PATCH` | `/v1/devices/{id}` |  | Rename a device |
| `DELETE` | `/v1/devices/{id}` |  | Sign a device out |

**News, people, teams**

| | Address | | |
|---|---|---|---|
| `GET` | `/v1/sync` |  | [What is new](#following-the-news) |
| `GET` | `/v1/users` |  | [Find people](#people-teams-and-groups) |
| `GET` | `/v1/users/{user}` |  | One person |
| `POST` | `/v1/requests/{channel}/accept` |  | [Accept a request](#requests-from-strangers) |
| `DELETE` | `/v1/requests/{channel}` |  | Decline it |
| `GET` | `/v1/cards` |  | [Search the cards](#cards-and-community) of people |
| `GET` | `/v1/cards/filters` |  | What the cards can be filtered by |
| `GET` | `/v1/cards/{user}` |  | The card of a person |
| `DELETE` | `/v1/cards/{user}` |  | Take a card out, only for server administrators |
| `POST` | `/v1/community` |  | Open the channel with the cards |
| `GET` | `/v1/groups` |  | [Groups](#groups) |
| `GET` | `/v1/teams` |  | [Teams](#teams) |
| `POST` | `/v1/teams` |  | Create a team |
| `GET` | `/v1/teams/{id}/members` |  | Members of a team |
| `PUT` | `/v1/teams/{id}/members` |  | Add, change or remove one |
| `GET` | `/v1/teams/{id}/groups` |  | Groups of a team |
| `PUT` | `/v1/teams/{id}/groups` |  | Link a group, or unlink it |

**Channels**

| | Address | | |
|---|---|---|---|
| `GET` | `/v1/channels` |  | [My channels](#channels) |
| `POST` | `/v1/channels` |  | [Create one](#create) |
| `GET` | `/v1/channels/discover` |  | [Public channels](#find-and-join) |
| `GET` | `/v1/channels/discover/elsewhere` |  | Public channels of connected servers |
| `POST` | `/v1/channels/{id}/join` |  | Join |
| `GET` | `/v1/channels/{id}` |  | One channel |
| `PATCH` | `/v1/channels/{id}` |  | [Change or archive](#change-archive-delete) |
| `DELETE` | `/v1/channels/{id}` |  | Delete |
| `GET` | `/v1/channels/{id}/members` |  | [Members](#members) |
| `PUT` | `/v1/channels/{id}/members` |  | Add, change or remove one (open channels) |
| `GET` | `/v1/channels/{id}/groups` |  | Groups of a channel |
| `PUT` | `/v1/channels/{id}/groups` |  | Link a group, or unlink it |
| `PUT` | `/v1/channels/{id}/notify` |  | [What to notify about](#read-typing-notices) |
| `PUT` | `/v1/channels/{id}/read` |  | Read up to here |
| `POST` | `/v1/channels/{id}/typing` |  | Somebody is writing |
| `GET` | `/v1/channels/{id}/webhooks` |  | [Webhooks](#webhooks) |
| `POST` | `/v1/channels/{id}/webhooks` |  | Create one |
| `DELETE` | `/v1/channels/{id}/webhooks/{hook}` |  | Remove one |
| `POST` | `/hooks/{token}` | ○ | Write a message through a webhook |

**Messages and files**

| | Address | | |
|---|---|---|---|
| `GET` | `/v1/channels/{id}/events` |  | [Read](#read) |
| `POST` | `/v1/channels/{id}/events` |  | [Write](#write) |
| `DELETE` | `/v1/channels/{id}/events/{event}` |  | [Delete](#delete) |
| `POST` | `/v1/channels/{id}/files` |  | [Upload a file](#files) |
| `GET` | `/v1/files/{id}` |  | Download a file |
| `GET` | `/v1/search` |  | [Search](#search-commands-webhooks-reports) in open channels |
| `GET` | `/v1/commands` |  | Commands that work in a channel |
| `POST` | `/v1/welcome` |  | [Open the conversation with the welcome bot](#the-welcome-bot) |
| `POST` | `/v1/reports` |  | Report a message or a person |

**Encryption**

| | Address | | |
|---|---|---|---|
| `POST` | `/v1/keys` |  | [Upload key packages](#key-packages) |
| `GET` | `/v1/keys/count` |  | How many are left |
| `POST` | `/v1/keys/claim` |  | Key packages of a person who is to be added |
| `POST` | `/v1/channels/{id}/commits` |  | [Create or change a group](#changing-members) |
| `GET` | `/v1/channels/{id}/group-info` |  | [For joining alone](#joining-on-your-own) |
| `GET` | `/v1/channels/{id}/links` |  | [Keys of earlier epochs](#the-past) |
| `GET` | `/v1/vault` |  | [The vault](#the-vault) |
| `PUT` | `/v1/vault` |  | Store epoch keys |

**Administration**

| | Address | | |
|---|---|---|---|
| `GET` | `/v1/admin/overview` |  | [Numbers](#administration) |
| `GET` | `/v1/admin/settings` |  | Settings of the server |
| `PUT` | `/v1/admin/settings` |  | Change them |
| `GET` | `/v1/admin/accounts` |  | All accounts |
| `POST` | `/v1/admin/accounts` |  | Act on accounts |
| `POST` | `/v1/admin/groups` |  | Create a group |
| `PATCH` | `/v1/admin/groups/{id}` |  | Change a group |
| `DELETE` | `/v1/admin/groups/{id}` |  | Delete a group |
| `GET` | `/v1/admin/teams` |  | All teams |
| `PATCH` | `/v1/admin/teams/{id}` |  | Change a team |
| `DELETE` | `/v1/admin/teams/{id}` |  | Delete a team |
| `GET` | `/v1/admin/channels` |  | All channels, without their contents |
| `PATCH` | `/v1/admin/channels/{id}` |  | Manage a channel |
| `POST` | `/v1/admin/channels/{id}/delete` |  | Delete a channel |
| `GET` | `/v1/admin/reports` |  | Open reports |
| `DELETE` | `/v1/admin/reports/{id}` |  | Close one |
| `GET` | `/v1/admin/audit` |  | The log |
| `PUT` | `/v1/admin/logo` |  | Logo |
| `POST` | `/v1/admin/mail-test` |  | Send a test e-mail |

Addresses below `/fed/v1/` are only for [other servers](#connected-servers).

