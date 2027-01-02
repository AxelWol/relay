# Critique of our own design

This is a rubber-duck review: each decision explained aloud, attacked, and either defended, changed or listed as
an open weakness.

## 1. "End-to-end encrypted" and "everything is kept and searchable" contradict each other

They do, a little. A messenger such as Signal throws keys away, so that a stolen phone does not open the
past. An archive has to keep them. Relay keeps the key of each membership period in an archive that is encrypted with
the account key. Whoever gets the account key can read everything the person could read.

**Decision:** keep it, and say so. A team chat whose history vanishes with a phone is not used, and people then
fall back to e-mail. Those who need more use a storage period or the level *Sealed letter*, where
at least new members get no past.

**Changed after the security review:** whoever creates a *Sealed letter* can choose that its keys stay on the devices. Nothing of it is in the archive then. *Remaining weakness:* no forward secrecy for everything else.

## 2. The password protects everything. People choose bad passwords

The server stores the account key sealed with a key from the password. Somebody who steals the database *and*
the master key can try passwords. Argon2id with 64 MiB makes each attempt expensive, but does not save `Sommer2026!`.

**Changed after this review:** at least 12 characters and a check for easy patterns; sealed keys are encrypted a second time
with the master key, which is not in the database, so that a stolen backup is not enough; passkeys as the
better way. *Remaining weakness:* a malicious operator can attack weak passwords.

## 3. Isn't this just Matrix again?

In Matrix people meet: verify session, security key, security phrase, key backup, cross-signing, *Unable to
decrypt*. ([Example](https://github.com/element-hq/element-web/issues/15416),
[another](https://github.com/element-hq/element-meta/issues/2338).) The cause is not careless design. Matrix treats
the keys of devices as the basis, and the history belongs to devices.

Relay turns this around: **the account owns the history, and signing in opens the account.** A person learns three
things: a password or passkey, a code on paper, and, if they want, a number to compare by phone. New devices need no
other device. The words "key", "session" and "verify" do not appear while signing in.

*What we lose:* in Matrix, a new device that nobody confirmed does not get keys. With Relay, whoever knows the password is
the person. The second factor protects the sign-in, not the encryption.

## 4. The web client comes from the server it does not trust

True for every web messenger. An operator who becomes evil can deliver a changed page that sends the password
home. Strict headers prevent injected code, not a dishonest server.

**Decision:** say so in the user guide, and offer installed apps for people with that risk. *Open:* signed,
reproducible web packages.

## 5. "Hybrid quantum-safe" or "exactly what the BSI lists"?

The BSI recommends hybrid key agreement and will accept classical agreement alone only until the end of 2031. Its table of MLS suites
contains only classical ones, all with NIST curves. So today no MLS suite meets both.

**Decision:** two profiles, chosen at installation. `hybrid-pq` is the default, because recorded messages can be decrypted later
but algorithms can be updated only for new ones. `bsi-c1` is for those who must prove conformity with the table.
See [BSI](security/bsi.md). *Weakness:* the hybrid suite is still an IETF draft; a later change needs a new profile.

## 6. The hub is a single point of failure

Yes, for writing in its channels. Compared with Matrix we trade availability for one clear answer to "who is a
member". For organisations that run their servers this is the better deal. *Not solved:* moving a channel to
another hub.

## 7. Why would the server not simply add itself to a group?

It is the classic attack on encrypted groups. Here devices need a certificate from the account; clients add people only when a
member asked for it, never because the server says so; everybody sees who is in the group; and a person whose
identity key has changed is marked at each message and cannot be added anywhere until somebody checks. *Remaining weakness:* the first contact. A server could present a false key for a person nobody
knows yet. Comparing safety numbers reveals it. *Open:* key transparency.

## 8. Metadata

The server knows who writes to whom, when and how much. We do not pretend otherwise. It has no
phone numbers, knows an e-mail address only if somebody enters it, stores no network addresses, and messages are padded. Hiding metadata from the server would
exclude team lists, moderation and federation. *Decision:* minimise it, do not hide it.

## 9. Moderation in rooms nobody can look into

People can report a message and decide whether the administrators see its text. The administrators cannot look
by themselves. An organisation that must be able to read everything should use *Postcard* channels, or not use Relay.

## 10. Recovery by the organisation is a back door

If it were on by default, it would be. It is off. If an organisation sets it up, several administrators must act together,
each person is asked, may refuse, and sees a permanent notice after agreeing. Whoever refused stays unreachable for it.

## 11. Two web clients? Really?

It was a requirement, and it costs time with every change. It is bearable because encryption, sync, search, texts
and styles are shared and the same tests run against both. If one has to go, it should be the React client in the long run; today it is
the better one for browsers, because it starts faster and supports passkeys.

## 12. "Kept forever" and the GDPR

"Forever" is a default, not a right. Article 5 requires a purpose and an end. Relay offers periods per channel, real deletion
and erasure of an account; the organisation has to decide on them. See [data protection](privacy/gdpr.md).

## 13. What is missing compared with Slack

Calls and live streams, notifications on phones, sign-in through a company directory, threads as a separate view, scheduled messages, a
directory of ready-made apps. The [whole list](features.md#what-is-still-missing) is longer. These are gaps, not principles. The most important for daily use are notifications on phones and calls;
the most important for companies is single sign-on. With single sign-on the identity provider must never become able to open messages, which
needs a design of its own.

## 14. A new password by e-mail, in an encrypted chat?

It sounds like a back door: who owns the mailbox owns the account. If it opened messages, it would be one. It cannot, because the server never had the key.

**Decision:** e-mail gives back the *account*, not the *history*. Old keys are set aside and open with an old secret. Others see the changed key and decide. The person reads a clear warning before. *Remaining weakness:* a careless member
lets the wrong person in, who then sees the past of *Letter* conversations. The text there says: ask by phone first. Those who find this too much switch it off.

## 15. Groups give access. Do they not also give it to the operator?

For *Postcard* channels yes, but the operator can read those anyway. For encrypted channels a group that adds people by itself would let the server add anybody. **Decision:** there the group only proposes, and a person confirms.
It costs a click, and administrators of large encrypted channels will find that tedious. The honest answer for 5000 people is a *Postcard*: a secret among 5000 is none.

## 16. Remembering the password

Convenient, and a risk on shared computers. **Decision:** off by default, stored only where the system keeps other passwords, and never by the web client itself, which leaves it to the browser.

## What this review changed

* Passwords: longer, checked, and sealed a second time by the server.
* Levels cannot be changed. Clients remember them, also after a restart, and refuse if the server claims another one.
* Encrypted channels are always private.
* Clients no longer obey the server's member list when adding, only when removing.
* PDF files are drawn by our own isolated renderer.
* Team channels cannot be federated: "everybody in the team" has no meaning on another server.
