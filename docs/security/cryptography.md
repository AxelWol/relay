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
  s1 & s2 & s3 -- HKDF --> auth[auth key<br>sent to the server] & wrap[wrap key<br>never leaves the device]
  wrap -- opens --> ak[account key]
  ak -- opens --> id[identity key] & arch[archive of epoch keys]
```

The server never sees the password. It stores an HMAC of the auth key and the sealed account key, both made with the master key, which is not in the
database. A stolen database alone does not allow anybody to try passwords.

Changing the password locks the same account key again and signs out all other devices. It does not replace the account key: somebody who had opened
the account before keeps what they saw.

## Devices and people

Each account has an identity key. It signs a certificate for each device. A client accepts a device in a group only with a valid certificate.
Clients remember the first identity key they see for a person. If it changes, each message shows a warning, and the person cannot be added
anywhere until somebody confirms the new key. Two people can compare a safety number of 60 digits to rule out a false first key.

## Groups

A change of members and the change of keys are one step. The server accepts it only for the current epoch, otherwise it answers `stale_epoch`.

* **Add:** only if a member with the right asked for it, in an encrypted request or by their own device. A new entry in the server's member list alone
  has no effect.
* **Remove:** clients follow the server's list at once. This direction is safe.
* **Join without being added:** MLS allows it (*external commit*). Clients accept it only from a device whose owner is in the group already. That is how a second device gets
  in while nobody else is online.

### The past

In *protected* channels each change of epoch stores the previous epoch key encrypted with the new one (an *epoch link*), so new members can go back link by link. In
*confidential* channels clients neither create nor use links.

## Messages

`plaintext = signature + content + padding to a multiple of 256 bytes`

`stored = salt (32) | commitment (32) | AES-256-GCM ciphertext`

For each message, key and nonce are derived from the epoch key and a new random salt, so no nonce can repeat. The commitment binds the ciphertext to one key; plain GCM would
let a sender craft one message that reads differently for different people. Channel, message id, sender and epoch are authenticated, so the server cannot move a message elsewhere.

The signature is inside, so the server does not see it. Every member can check who wrote something. A member cannot write in the name of another.

## Files

Each file has its own random key, which is part of the message. It is encrypted in chunks; number and end mark are part of each nonce, so
missing, swapped or cut chunks are noticed.

## On the device

| Where | How the state is protected |
|---|---|
| Browser | AES-GCM with a WebCrypto key that scripts can use but not export, in IndexedDB |
| Windows, macOS, iOS, Linux | Encrypted file; key in the Credential Manager, the Keychain or the Secret Service |
| Android | Encrypted file; key locked by a key in the Android Keystore |

## Between servers

Requests are signed with ECDSA P-384 over receiver, time, random number and body. A request is refused if it is older than 120 seconds or was seen before.

## Recovery by the organisation

Off by default. `relay-admin recovery setup` creates a key pair, splits the private key with Shamir's scheme and forgets it. A person who agrees locks a copy of the
account key with the public key. To use it, the agreed number of administrators must enter their parts.

## What this does not give you

1. **No forward secrecy for the archive.** Whoever gets the account key can read all that the person can read.
2. **Weak passwords can be guessed** by somebody who has the database and the master key, such as the operator.
3. **A dishonest server can deliver a changed web client.** Installed apps do not have this problem.
4. **The first key of a person is trusted** until safety numbers are compared. There is no key transparency.
5. **Metadata is visible** to the server: who, where, when, how much, names of channels.
6. **Signatures remain provable** within the group. Relay offers no deniability.
7. **The server can hold back messages**, but not alter them or change the author.
