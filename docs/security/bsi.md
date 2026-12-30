# Recommendations of the BSI

Compared with [BSI TR-02102-1, version 2026-01](https://www.bsi.bund.de/SharedDocs/Downloads/EN/BSI/Publications/TechGuidelines/TG02102/BSI-TR-02102-1.pdf?__blob=publicationFile).
This is our own comparison, **no certificate**.

## The conflict, and the two profiles

The guideline wants two things that no MLS suite offers together today:

* Hybrid, quantum-safe key agreement is recommended; classical agreement alone is accepted only until the end of 2031, and until the end of 2030 for very high protection (section 2.1).
* For MLS it names three suites (table C.1), all classical and with NIST curves.

| Requirement | `hybrid-pq` | `bsi-c1` |
|---|---|---|
| Hybrid key agreement | **yes** | no; accepted until the end of 2031 |
| MLS suite from table C.1 | **no** | **yes** |
| Curves named in the guideline | **no** (Curve25519, Ed25519) | **yes** (P-384) |
| ML-KEM-768 | yes | does not apply |
| Classical signatures, accepted until the end of 2035 | yes, but Ed25519 is not named | yes |

**If you have to prove conformity with TR-02102-1, choose `bsi-c1` before the first start.** Plan a change of profile before the end of 2031.
Otherwise we recommend `hybrid-pq`: whoever records messages today could decrypt those of `bsi-c1` later.

## Both profiles

| Topic | In Relay | State |
|---|---|---|
| Symmetric encryption | AES-256-GCM, 96-bit nonce, never repeated because each message has its own key | met |
| Hash, MAC | SHA-256, SHA-384, HMAC | met |
| Key derivation | HKDF | met |
| Passwords | Argon2id, 64 MiB, 3 passes; keyed HMAC on the server | met |
| Secret sharing | Shamir (chapter 7) | met |
| Backups | AES-256-GCM in chunks, key from the master key by HKDF | met |
| Random numbers | Generator of the operating system | met on usual systems |
| Signatures between servers | ECDSA P-384 | met |
| TLS | 1.3 only | met. Caddy also offers ChaCha20 and X25519, which TR-02102-2 does not list. Restrict them in the `Caddyfile` if you need to prove it. |

## IT-Grundschutz, a start

These modules concern the operation and remain your task. What Relay contributes:

| Module | Contribution |
|---|---|
| ORP.4 Identities and access | Roles, groups, few rights for new people, second factor, passkeys, lockout, ending sessions |
| CON.1 Cryptography | [Concept](cryptography.md), two profiles, keys separate from data |
| CON.2 Data protection | [Data protection](../privacy/gdpr.md) |
| CON.3 Backup | One encrypted file, checked after writing, key kept separately; restoring is tested automatically; warning if the last one is old |
| OPS.1.1.5 Logging | Audit log with hash chain |
| APP.3.1, APP.3.2 Web applications and servers | Headers, TLS, input checks, see [threat model](threat-model.md) |
| APP.4.3 Databases | Own user without special rights, isolated network |
| SYS.1.6 Containers | No root, read-only, minimal images |
