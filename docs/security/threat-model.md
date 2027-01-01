# Attack surface and threat model

## What we protect

1. Contents of protected and confidential channels, also from the operator.
2. Accounts and keys.
3. Contents of open channels, from everybody without access.
4. Who talks to whom, from everybody except the operator.
5. Availability and the traceability of administrative actions.

## Who might attack

| | Can | Wants |
|---|---|---|
| **Stranger** | Reach the web address | Get in, disturb |
| **Listener** | Record network traffic, perhaps for decades | Read |
| **Member** | Everything their account allows | See more, pretend to be someone else |
| **Thief of a device** | Unlocked or locked device | Read |
| **Thief of a backup** | A copy of database and files, without master key | Read, guess passwords |
| **Operator or intruder on the server** | All of the server | Read, slip into groups, change code |
| **Other server** | Speak the federation protocol | Read more than it should, forge |
| **Author of a plugin** | Run code on the server | Reach data, network |
| **Supplier** | Change a library | Anything |

## Trust boundaries

```mermaid
flowchart LR
  A[Client] ---|1 public HTTPS| B[Caddy]
  B ---|2| C[Server]
  C ---|3| D[(Database)]
  C ---|4 federation| E[Other server]
  C ---|5 WebAssembly| F[Plugin]
  A ---|6 content of others| G[Message, picture, PDF]
  H[Administrator] ---|7 command line| C
```

## Attack surface and measures

### 1. Public HTTPS

| Attack | Measure |
|---|---|
| Listening, downgrade | TLS 1.3 only, HSTS |
| Guessing passwords | Argon2id on the client; limits per network; sign-in to the account locks for a growing time, at most an hour, after 5 failures; second factor. A stranger can use this to delay the sign-in of somebody; devices that are signed in are not affected |
| Finding out who has an account | Sign-in answers for unknown names look like those of an account with password and code, with a made-up but stable salt. Accounts with a passkey can be recognised, and so can an account that is locked after failures. Sign-up also says when a name is taken |
| Stolen session | Cookie `__Host-`, `HttpOnly`, `Secure`, `SameSite`; only a hash of the token is stored; devices can be signed out, which also ends requests that are still waiting |
| Requests from other sites (CSRF) | Required header that other sites cannot set |
| Injected script (XSS) | Messages are data, never HTML; `Content-Security-Policy` without inline scripts, with Trusted Types; HTML and SVG files are only saved |
| Clickjacking | `frame-ancestors 'none'` |
| SQL injection | Parameters everywhere; no text of users in SQL |
| Overload | Limits per person and network, for request sizes and uploads |
| Mass registration | Invitation needed by default; limit per network. With open registration, people start as new members who cannot search for people or write to them first |
| Taking over an account by e-mail | Code with 50 random bits, 30 minutes, 5 tries, only to a confirmed address; second factor still needed. The attacker gets the account with **new** keys, so no earlier encrypted message, and other members have to let the new key in. All devices are signed out. Can be switched off |
| Finding out addresses through *Forgot your password?* | The answer is always the same |
| Reading along in e-mails | Notices contain no message, no sender and no name of encrypted conversations |
| Stolen key file | Optional passphrase with Argon2id; a new file ends the old one |

### 2. and 3. Containers and database

Not root, read-only file system, no capabilities, no new privileges. The server image has no shell. The database has no way out and cannot be reached from outside; Relay's
database user is no superuser. A trigger in the database refuses readable text in encrypted channels even if the server has a bug. The audit log is
chained with hashes and protected against changes.

### 4. Federation

| Attack | Measure |
|---|---|
| Forged or repeated request | Signature with receiver, time, random number, body; memory of seen requests |
| Dishonest hub | In *Postcard* channels it can forge, change and hold back messages, also in the name of people from other servers. In encrypted channels only hold back. Create important shared channels as *Letter* |
| Unknown server | Refused; administrators connect servers with a fingerprint |
| Server speaks for people of others | The address must belong to the signing server |
| Server asks for foreign channels | It gets only channels in which its people are members |
| Huge answers | Limited size and time |
| Requests into the internal network (SSRF) | Only addresses that an administrator has entered |

### 5. Plugins

No functions of the host, a new instance per call, limited time and memory, open channels only, off until enabled. A plugin can answer nonsense, but not
reach anything.

### 6. Content from others

| Attack | Measure |
|---|---|
| Deceptive links | The real address is always shown |
| Dangerous PDF | Own renderer without unsafe code; in browsers in a worker without keys, ended after 30 seconds; limits for pages and size |
| Picture or video with an exploit | Left to the decoder of the browser, which has its own sandbox; only known types |
| Tracking by external pictures | Nothing is loaded from other servers; no link previews |
| Forged sender | Signature; a message that fails is not shown |

### 7. Administrators

Can block accounts, end sessions, change settings, groups and teams, archive and delete channels, install plugins, connect servers. Cannot read encrypted channels, and cannot give
themselves access to a private channel in the app. A group that opens an encrypted channel only *proposes* people; an administrator of the channel confirms them on their own device. All this is recorded. Deleting a
channel asks for the password again. Somebody with root rights on the machine can
read open channels, and change the server or the web client.

## The operator as an attacker

| Attempt | Result |
|---|---|
| Read the database | Encrypted channels stay closed. Open channels, names and times are readable. |
| Add a silent listener | Clients refuse devices without certificate and people nobody asked for. |
| Turn a protected channel into an open one | Clients remember the level and stop with a warning. |
| Present a false key for somebody new | **Works** until safety numbers are compared. |
| Guess passwords | **Works for weak passwords**, slowly. |
| Deliver a changed web client | **Works.** Use installed apps if that is a risk for you. |
| Hold back messages | **Works**, and clients do not warn. They cannot be altered. |

## Backups

A backup is one file, encrypted with a key derived from the master key. It is useless without that key, and changed, missing or swapped parts are noticed. **Keep the master key elsewhere.** After a restore, clients
discard keys that belong to the lost time, so an old state cannot be mixed with a newer one unnoticed.

## Remembered passwords

The installed apps store a password only if somebody asks for it, in the Credential Manager, the Keychain, the Secret Service or locked by the Android Keystore. Whoever can use the unlocked device can also open Relay with it. That
is the same risk as staying signed in.

## Supply chain

Versions are fixed in `Cargo.lock` and `package-lock.json`; downloaded build tools are checked with SHA-256; actions of GitHub are fixed to a commit. `cargo audit` and `npm audit` run
with each change and each week. Known notices without a fix concern abandoned or outdated packages below the window library of the desktop app
(`glib`, `tao`, `rand` 0.7 as a build tool, and others). The server and the web clients do not contain them. `.cargo/audit.toml` explains each exception.

## Remaining risks, by importance

1. No external audit.
2. The web client depends on an honest server.
3. First contact without key transparency.
4. No forward secrecy in the archive.
5. Metadata on the server.
6. Hybrid suite from a draft.
7. No protection against a compromised device. No program can offer that.

Please report weaknesses as described in [SECURITY.md](../../SECURITY.md).
