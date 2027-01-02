# Cryptography

The code is in `crates/relay-crypto`. It uses [OpenMLS](https://openmls.tech) and the RustCrypto libraries and
invents no algorithms, but the way they are combined is our own and has **not been audited by outsiders**. That should
happen before Relay protects anything on which lives or a company depend.

## In one minute

* Each account has a random **account key**. It is locked separately with each way to sign in, so signing in on any device
  opens everything.
* Each encrypted channel is an **MLS group** (RFC 9420). It gives exactly the present members a common secret, and a new one with
  each change of members.
* Messages are encrypted with a key from that secret, the **epoch key**, and signed by the device.
* Epoch keys are archived, locked with the account key. That is why a new device can read the past without help.

## Two profiles

Chosen at the first start and fixed from then on:

| | `hybrid-pq` (default) | `bsi-c1` |
|---|---|---|
| MLS suite | MLS_128_MLKEM768X25519_AES256GCM_SHA384_Ed25519 | MLS_256_DHKEMP384_AES256GCM_SHA384_P384 |
| Key agreement | ML-KEM-768 and X25519 together | ECDH, P-384 |
| Signatures | Ed25519 | ECDSA, P-384 |
| Recorded today, decrypted by a quantum computer later | protected | not protected |
| Suite listed by the BSI | no | yes, table C.1 |
| Standard | IETF draft | RFC 9420 |

The same in both: AES-256-GCM, HKDF with SHA-384 or SHA-256, HMAC, Argon2id. Encrypted channels between servers need the same profile
on both. [Details on the BSI's recommendations](bsi.md).

## Signing in

```mermaid
flowchart TD
  pw[Password] -- Argon2id, 64 MiB, 3 passes --> s1[secret]
  pk[Passkey, PRF] --> s2[secret]
  rc[Recovery code, 125 random bits] --> s3[secret]
  kf[Key file, 256 random bits] --> s4[secret]
  s1 & s2 & s3 & s4 -- HKDF --> auth[auth key<br>sent to the server] & wrap[wrap key<br>never leaves the device]
  wrap -- opens --> ak[account key]
  ak -- opens --> id[identity key] & arch[archive of epoch keys]
```

The server never sees the password. It stores an HMAC of the auth key and the sealed account key, both made with the master key, which is not in the
database. A stolen database alone does not allow anybody to try passwords.

Changing the password locks the same account key again and signs out all other devices. It does not replace the account key: somebody who had opened
the account before keeps what they saw.

### Key file

The file has a random secret of its own, not the account key, and optionally locks it with a passphrase (Argon2id, AES-256-GCM). A new file therefore ends the use of the old one, like a new recovery code.

### When everything is lost

The server never had the account key, so nobody can hand it out. A code sent by e-mail proves only that somebody controls the mailbox. With it, a client creates a **new** account key and a new identity key. Then:

1. The old sealed keys are set aside. Whoever knows an old password, code or key file can still open them on their device and read earlier messages.
2. All devices are signed out and removed from all groups.
3. Everybody sees that the identity key has changed. In each encrypted conversation a member has to let the person in, as if they were new.

A signed-in device still has the account key. There the code only permits a new password, and nothing is lost.

### When a device was stolen

Signing it out ends its session. But it holds the account key and the private identity key, and with them somebody could certify further devices. So the person can give the account **new** keys on a device that is left (*Your devices → A device was stolen*). That needs the recovery code or a key file, which are not on the stolen device; the password is not enough. Everything from the archive is sealed again with the new account key.

Other clients remember the replaced key, and share that in their sealed settings with their own devices. It never counts again, whatever a server says: no device with a certificate from it gets into a group, and it cannot be confirmed. Confirming the new key once is enough for all conversations in common; the devices with the old key are then removed there.

Certificates have no date of expiry. That would not help: whoever has the identity key can issue new ones. What ends by itself are sessions (30 days without use) and the keys for invitations (12 weeks).

## Devices and people

Each account has an identity key. It signs a certificate for each device. A client accepts a device in a group only with a valid certificate.
Clients remember the first identity key they see for a person. If it changes, each message shows a warning, and this client neither adds the person anywhere
nor writes in encrypted conversations that the person can read, until its user confirms the new key. Another member may have added the person with the new key before. Two people can compare a safety number of 60 digits to rule out a false first key.

### Strangers

A device hands out single-use keys so that others can add it while it is offline. If anybody could fetch them, a stranger could use them up and count the devices. So the server gives them only to somebody in a channel **in which the person already is**. First contact works without any key:

1. The sender creates the conversation alone, and the server passes a request on to the other person, with a short introduction. **The servers can read the introduction.**
2. If the person accepts, they become a member. Only then a device of the sender fetches the keys and adds them to the group.
3. What was written before can be read through the history link, as for everybody who joins later.

When somebody fetches keys very often, they get only the reusable one, and the device replaces it afterwards.

## Groups

A change of members and the change of keys are one step. The server accepts it only for the current epoch, otherwise it answers `stale_epoch`. It knows no key, but checks with the
public part of the group that others can follow the change, who made it, and whether that person had the right to. Clients do not rely on this.

* **Add:** only if a member with the right asked for it, in an encrypted request or by their own device. A new entry in the server's member list alone
  has no effect, nor has a request that is readable or older than the last time that person came or went.
* **Remember:** each device keeps, for each encrypted channel, the level and the people with their identity keys. Who comes in through a change that a known person made is known, too.
  Everybody else is a stranger: clients name them and send nothing until somebody confirms. This memory survives restarts and a server that says it was restored.
* **Set up anew:** if a group is damaged, an administrator of the channel (in direct chats, anybody) makes a new one. Its epochs go on counting, and clients move there only if they know everybody in it.
* **Groups of the server** (such as *Nursing*) are only a proposal: the server says who is missing, and an administrator of the channel confirms on their device.
* **Remove:** clients follow the server's list at once. This direction is safe.
* **Join without being added:** MLS allows it (*external commit*). Clients accept it only from a device whose owner is in the group already. That is how a second device gets
  in while nobody else is online.

### The past

In *protected* channels each change of epoch stores the previous epoch key encrypted with the new one (an *epoch link*), so new members can go back link by link. In
*confidential* channels clients neither create nor use links.

## Messages

`plaintext = certificate + signature + content + padding to a multiple of 1 KiB`

So reactions, corrections and all ordinary messages have one or two lengths. Above 16 KiB the steps grow with the length, to at most an eighth of it.

`stored = salt (32) | commitment (32) | AES-256-GCM ciphertext`

For each message, key and nonce are derived from the epoch key and a new random salt, so no nonce can repeat. The commitment binds the ciphertext to one key; plain GCM would
let a sender craft one message that reads differently for different people. Channel, message id, sender and epoch are authenticated, so the server cannot move a message elsewhere.

The signature is inside, so the server does not see it. Every member can check who wrote something. A member cannot write in the name of another. In encrypted channels, clients
do not show messages that came without encryption.

### The same conversation for everybody

The server puts messages in order and hands them out. So that it cannot leave out, move or swap any without being noticed, each message also contains, under the signature:

| Field | Shows |
|---|---|
| Number of the message, counted by the device | Missing and moved messages of a device |
| A running hash over all events the device had | Whether two people have the same events in the same order |
| Time of the device | Another time than the server says, from 5 minutes on |
| SHA-256 of each file | Files that somebody else in the channel, together with the server, has replaced |

Clients calculate the same hash and compare it with every statement of the others and with what they saw themselves, also after a restart. They mark the place, warn, and block nothing. Two people can also compare a number of 20 digits for the newest 100 events by phone.

* **Deleted and expired** messages leave the SHA-256 of their ciphertext behind, so the hash stays complete. Whoever deletes signs for it. Clients say if nobody has signed, and if a message is gone that has not expired.
* **Who comes in later** takes the first statement of a member as it is and compares from there on.
* **Group changes** are part of the hash by position and id. Their content is checked by MLS and by comparing the people.
* **Not noticed:** the newest messages are held back, until somebody writes again. If the server keeps two halves of a channel apart for good, only the number by phone shows it.
* **Not covered:** messages of older clients, and *postcards*: nothing in them is signed, so the operator could change the comparison as well.

### New keys

Each change of the group brings a new key. Without one, the next device that writes renews the key after 7 days or 500 events. Who steals the keys of a device can then read no longer than that, unless they also have its private keys or the account key.

## Files

Each file has its own random key, which is part of the message. It is encrypted in chunks; number and end mark are part of each nonce, so
missing, swapped or cut chunks are noticed. The message also has a checksum of the whole file.

Before that, the client takes out what the file says about place, time, device and author (`relay-client/src/scrub.rs`). The picture itself does not change. This covers JPEG, PNG, WebP, HEIC and AVIF, MP4 and MOV, and PDF. It does **not** cover GIF, WebM, raw photos, Office files, and PDF files that are signed or locked; the app says so for the ones it recognises. What can be seen in a picture stays, of course.

## On the device

| Where | How the state is protected |
|---|---|
| Browser | AES-GCM with a WebCrypto key that scripts can use but not export, in IndexedDB |
| Windows, macOS, iOS, Linux | Encrypted file; key in the Credential Manager, the Keychain or the Secret Service |
| Android | Encrypted file; key locked by a key in the Android Keystore |

The **app lock** is something else. Its code is not part of any of these keys: it only keeps people out of the open app who pick up the device. The app stores a slow hash of it (Argon2id) and waits longer after each wrong attempt. Somebody who can read the memory or the storage of the device gets around it.

## Between servers

Requests are signed with ECDSA P-384 over receiver, time, random number and body. A request is refused if it is older than 120 seconds or was seen before, also after a restart.

Messages in *Postcard* channels carry no signature of a person. So each server writes down keyed checksums of what its own people send to channels of another server, and compares them with what comes back. What they never wrote is replaced by a note. Other servers cannot check that: for them the word of the hub counts.

## Backups

The backup is a stream in chunks of AES-256-GCM. Its key comes from the master key by HKDF with a random salt; number and end mark are part of each nonce, so missing, swapped or cut chunks are noticed.

If the server goes back to an earlier state, group keys on the devices are ahead of it. The restored server says so with a new mark; clients then drop the epochs that no longer exist and join the group again.

## Recovery by the organisation

Off by default. `relay-admin recovery setup` creates a key pair, splits the private key with Shamir's scheme and forgets it. A person who agrees locks a copy of the
account key with the public key, and can withdraw this at any time: then the server deletes the copy. To use it, the agreed number of administrators must enter their parts.

## What this does not give you

1. **No forward secrecy for the archive.** Whoever gets the account key can read all that the person can read.
   For a *Sealed letter*, whoever creates it can choose that keys stay on the devices. Then nothing of it is in the archive. Clients from before this choice do not know it and archive all the same.
   After a new start by e-mail, a member who lets the person in gives them the past of *Letter* conversations again. So check by phone before.
2. **Weak passwords can be guessed** by somebody who has the database and the master key, such as the operator.
3. **A dishonest server can deliver a changed web client.** Installed apps do not have this problem. `deploy/web-package.sh compare` shows whether a server hands out the published files, but only to whoever runs it.
4. **The first key of a person is trusted** until safety numbers are compared. There is no key transparency.
5. **Metadata is visible** to the server: who, where, when, how much, names of channels.
6. **Signatures remain provable** within the group. Relay offers no deniability.
7. **The server can hold back messages.** Clients notice it once a later message arrives. It cannot alter them or change the author.
