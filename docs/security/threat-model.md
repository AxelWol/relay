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
| **Scammer** | An account here or on a connected server, or many | Money, codes, trust; find out who exists and when they are online |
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
| Guessing passwords | Argon2id on the client; after 5 failures, signing in to this name **from this network** waits for a growing time, at most an hour; second factor. So a stranger cannot lock somebody out. After 100 failures in an hour from everywhere, only networks get through from which the person has signed in during the last 30 days. Devices that are signed in are not affected, and the person is told |
| Finding out who has an account | Sign-in answers for unknown names look like those of an account with password and code, with a made-up but stable salt, take the same work and lock in the same way. Accounts with a passkey can be recognised. Sign-up also says when a name is taken. Somebody who is signed in gets the profile of a person only with a common channel or team, after a request was accepted, or if the person allows it |
| Stolen session | Cookie `__Host-`, `HttpOnly`, `Secure`, `SameSite`; only a hash of the token is stored; devices can be signed out, which also ends requests that are still waiting |
| Stolen device | New keys for the account with the recovery code or a key file. The replaced key never counts again for anybody who has seen the new one. What is already on the device is lost |
| Open device in the wrong hands, stolen session | Second factor off, passkeys, devices, recovery and the e-mail address can be changed only within 5 minutes after proving who one is. All devices and the e-mail address get a note. An app lock with a code of its own |
| Requests from other sites (CSRF) | Required header that other sites cannot set |
| Injected script (XSS) | Messages are data, never HTML; `Content-Security-Policy` without inline scripts, with Trusted Types; HTML and SVG files are only saved |
| Clickjacking | `frame-ancestors 'none'` |
| SQL injection | Parameters everywhere; no text of users in SQL |
| Overload | Limits per person for all devices together, per address and per larger network (IPv6), before the database is asked; for request sizes, uploads, files in total, new channels, invitations, searches and changes of the encryption; 20 devices per person; slow connections are closed |
| Mass registration | Invitation needed by default; limit per network. With open registration, people start as new members who cannot search for people or write to them first |
| Taking over an account by e-mail | Code with 50 random bits, 30 minutes, 5 tries, only to a confirmed address; second factor still needed. The attacker gets the account with **new** keys, so no earlier encrypted message, and other members have to let the new key in. All devices are signed out. Can be switched off |
| Finding out addresses through *Forgot your password?* | The answer is always the same. At most 3 codes an hour and 6 a day, so nobody can fill a mailbox with them |
| Reading along in e-mails | Notices say only that there is something new. With the choice of the person, also numbers and the names of open conversations. Never a message, a sender or the name of an encrypted conversation |
| Stolen key file | Optional passphrase with Argon2id; a new file ends the old one |

### 2. and 3. Containers and database

Not root, read-only file system, no capabilities, no new privileges. The server image has no shell. The database has no way out and cannot be reached from outside; Relay's
database user is no superuser. A trigger in the database refuses readable text in encrypted channels even if the server has a bug. The entries
of the audit log are linked with a key that is not in the database, so nobody who has only the database can change, remove or add any. The last entry is also written to a file outside the database and once a day to the log of the server; otherwise it would not be noticed if the end was cut off. Whoever controls the whole server can still do all of that, unless you keep the value from `relay-admin audit head` somewhere else.

### 4. Federation

| Attack | Measure |
|---|---|
| Forged or repeated request | Signature with receiver, time, random number, body; seen requests are stored, so a restart forgets none |
| Dishonest hub | In *Postcard* channels it can hold back messages, and forge and change those of its own people and, for readers on a third server, also those of others. In the name of **people from your server** it cannot: your server compares with what they sent, shows a note instead and records it. Who is a member, it alone decides. In encrypted channels it can neither read, change nor invent messages. If it leaves some out, deletes or moves them, or gives them another time, [clients notice](cryptography.md#the-same-conversation-for-everybody). Create important shared channels as *Letter* |
| Unknown server | Refused; administrators connect servers with a fingerprint |
| Server speaks for people of others | The address must belong to the signing server |
| Server asks for foreign channels | It gets only channels in which its people are members |
| Huge answers | Limited size and time |
| Strangers from there write to people here | They send a request like everybody else. People can block a person or the whole server |
| Collecting names, pictures and roles | Found only by people who want that, off by default. Pictures go only to servers with a common channel, and can be held back |
| Requests into the internal network (SSRF) | Only addresses that an administrator has entered |

### 5. Plugins

No functions of the host, a new instance per call, limited time and memory, at most 10 waiting calls per person and 100 per plugin, open channels only, off until enabled. A plugin can answer nonsense, but not
reach anything.

### 6. Content from others

| Attack | Measure |
|---|---|
| Deceptive links | The real address is always shown |
| Dangerous PDF | Own renderer without unsafe code; in browsers in a worker without keys, ended after 30 seconds; limits for pages and size |
| Picture or video with an exploit | Left to the decoder of the browser, which has its own sandbox; only known types |
| Tracking by external pictures | Nothing is loaded from other servers; no link previews |
| Tracking by files: when is this fetched? | Files of people who are not known load only after a tap |
| A small file that becomes huge | Limits for width, height and duration before it is shown |
| Place, time and device in one's own photos | Removed before sending, see [cryptography](cryptography.md#files) for the formats |
| Forged sender | Signature; a message that fails is not shown |

### 7. Installed apps

| Attack | Measure |
|---|---|
| Foreign program in the window | The policy of the page allows no scripts at all once the app has started, and connections only to the app itself |
| Server sends the app elsewhere, to get the token | Redirects are not followed |
| Connection without encryption | Only to the same computer |
| Endless or huge answers | Limits for each answer |
| Changed installer | Checksums and a signed statement by GitHub about where a file comes from, see [supply chain](#supply-chain). The installers carry **no signature of their own yet**, so the system does not check them by itself |

### 8. Administrators

Can block accounts, end sessions, change settings, groups and teams, archive and delete channels, install plugins, connect servers. Cannot read encrypted channels, and cannot give
themselves access to a private channel in the app. A group that opens an encrypted channel only *proposes* people; an administrator of the channel confirms them on their own device. All this is recorded. Deleting a
channel asks for the password again. Somebody with root rights on the machine can
read open channels, and change the server or the web client.

## The operator as an attacker

| Attempt | Result |
|---|---|
| Read the database | Encrypted channels stay closed. Open channels, names and times are readable. |
| Write readable messages into an encrypted channel | Clients mark them as not genuine and do not show them. |
| Add a silent listener | Clients add only people whom a member with the right to do so added or invited in an encrypted message. They compare everybody in the group with what they remember. If there is somebody whom nobody they know has added, they name that person and send nothing until somebody confirms. |
| Replace the whole group by another one | The same: the people in it are compared. Keys and messages from before stay. |
| Say that the server was restored from a backup | Clients join again, but forget neither levels, people nor keys. |
| Turn a protected channel into an open one | Clients remember the level, also after a restart, and stop with a warning. A device that just signed in knows it from the settings of the person, which the server cannot read. |
| Show a wrong list of members, or a wrong line about who was added | Clients show who can really read, if that is more than the list says. |
| Trick a device that just signed in | **Partly works.** It remembers nothing yet, so it takes the people in the group as they are. It does show who can read. |
| Present a false key for somebody new | **Works** until safety numbers are compared. |
| Guess passwords | **Works for weak passwords**, slowly. |
| Deliver a changed web client | **Works.** Use installed apps if that is a risk for you. |
| Hold back or delete messages, change their order or time, show one twice | Clients notice, mark the place and warn. What is written in them cannot be altered. **Works** for the newest messages, until somebody writes again. |
| Show different people different conversations | Clients notice as soon as somebody from the other part writes. A number compared by phone shows it at once. |
| Replace a file, together with somebody in the channel who knows its key | The checksum in the message does not fit, and the file does not open. |
| Hide from a new device that there are settings | **Works**: it looks like an account without settings. Keys in the archive still prove that a channel is encrypted. |
| Lock people out | **Works.** No encryption can force a server to deliver. |

## A member as an attacker

| Attempt | Result |
|---|---|
| Send a broken change of the group, so that nobody can read any more | The server checks each change without knowing a key, and refuses what others could not follow. |
| Add or remove people without the right to do so | The server compares the change of the group with the rights and the list of members. |
| Send a wrong link to earlier keys | Clients try all links they have, and believe only keys that open genuine messages. The right link is added again. One link per person and change, five in all. |
| Pass on what they can read | **Works.** No program can prevent that. |

## A stranger or scammer as an attacker

| Attempt | Result |
|---|---|
| Write to people, or add them to channels | They see a request with a short introduction, in which links do not work. At most 10 new people a day; 3 in the first week of an account if everybody can sign up. Requests end after 30 days |
| Find out whether somebody exists, has declined or blocked them | Between servers the answer is the same. On the same server, members can find each other |
| Tell from the length what an encrypted message is | Lengths are rounded up to whole KiB, so reactions, corrections and ordinary messages look alike. Long messages and files still show roughly how long they are |
| Use up somebody's keys, or count their devices | Keys are given out only after the person is in the channel, and seldom enough |
| Silent pings: find out with invisible reactions when a device is on | The server cannot tell which encrypted events are reactions. It allows one person 30 events at once, then 60 a minute; in a *Postcard* only 10 and 30 of this kind. After 10 that show nothing, the client lets itself be woken for this channel only once a minute. Typing is shown only to people who have the conversation open, and can be switched off. **Works** to some degree for members of the same channel: whoever answers is online |
| Pretend to be somebody else | Requests and first messages say *other server*, *new account* and *same or similar name as …* |
| Ask for money, a code or another app | The device warns, in nine languages. It knows only typical wording, so **many scams are not noticed** |
| Many accounts at once | Invitation by default; limit per network; ten refusals cause a report to the administrators. **Works** partly with many networks |
| Invent a report about somebody | The signature of a reported message is checked. Without one it is marked as not checked |

If a group gets damaged all the same, an administrator of the channel can set up its encryption anew. Earlier messages stay readable.

## Backups

A backup is one file, encrypted with a key derived from the master key. It is useless without that key, and changed, missing or swapped parts are noticed. **Keep the master key elsewhere.** After a restore, clients
join the groups again. They keep their keys, and for each message only the one that opens it counts, so an old state cannot be mixed with a newer one unnoticed.

## Remembered passwords

The installed apps store a password only if somebody asks for it, in the Credential Manager, the Keychain, the Secret Service or locked by the Android Keystore. Whoever can use the unlocked device can also open Relay with it. That
is the same risk as staying signed in.

## Supply chain

Versions are fixed in `Cargo.lock` and `package-lock.json`; downloaded build tools are checked with SHA-256; actions of GitHub are fixed to a commit. `cargo audit` and `npm audit` run
with each change and each week. Known notices without a fix concern abandoned or outdated packages below the window library of the desktop app
(`glib`, `tao`, `rand` 0.7 as a build tool, and others). The server and the web clients do not contain them. `.cargo/audit.toml` explains each exception. Base images are named by their checksum.

A release comes with `SHA256SUMS`, a list of all parts (CycloneDX) and GitHub's signed statement that the files were built from this repository. `gh attestation verify FILE --repo AxelWol/relay` checks it. The files of the web clients can be built again with the same result: `deploy/web-package.sh`.

Each week, CodeQL searches the sources for typical mistakes, and everything that reads data from others gets hours of made-up data (`crates/relay-fuzz`). A short version of that runs with every change.

## Remaining risks, by importance

1. No external audit.
2. The web client depends on an honest server.
3. First contact without key transparency.
4. No forward secrecy in the archive, except for a *Sealed letter* whose keys stay on the devices.
5. Metadata on the server: who talks to whom and when, requests and their introduction, and which events get an answer at once.
6. Hybrid suite from a draft.
7. No protection against a compromised device. No program can offer that.

Please report weaknesses as described in [SECURITY.md](../../SECURITY.md).
