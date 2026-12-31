# What a federated chat needs

What we learned from Slack, Mattermost and Matrix, and what follows for Relay. Researched in December 2026.

## The others

**Slack** sets the standard for comfort: search, integrations, a setup that needs no explanation. Channels can be shared
with other organisations, but only inside Slack. It has no end-to-end encryption. *Enterprise Key Management* lets a company
control the keys that [Slack uses on its servers](https://slack.com/intl/en-gb/enterprise-key-management); Slack still processes the messages.

**Mattermost** runs on your own server. [Connected workspaces](https://docs.mattermost.com/administration-guide/onboard/connected-workspaces)
share channels between servers, in [paid editions](https://mattermost.com/pricing/features/). We found no end-to-end encryption in
its documentation.

**Matrix** is an open standard with real federation and end-to-end encryption.
[Matrix 2.0](https://www.matrix.org/blog/2024/10/29/matrix-2.0-is-here) made it much faster, and
[its own year-end review](https://matrix.org/blog/2025/12/24/matrix-holiday-special/) describes the work on encryption. Its difficulty is
the handling of keys, see [critique](critique.md#3-isnt-this-just-matrix-again).

## Comparison

| | Slack | Mattermost | Matrix | Relay |
|---|---|---|---|---|
| End-to-end encryption | no | none found | yes | yes, by level |
| Own server | no | yes | yes | yes |
| Federation | inside Slack | connected workspaces | open | between chosen servers |
| New device reads the history | yes | yes | with key backup and verification | yes, after signing in |
| Server searches encrypted messages | does not apply | does not apply | no, the device does | no, the device does |
| Calls | yes | yes | yes | **no** |
| Notifications on computers and by e-mail | yes | yes | yes | yes |
| Push notifications on phones | yes | yes | yes | **no** |
| Groups that give access | yes | paid | no | yes |
| Single sign-on | yes | paid | yes | **no** |

## What matters to whom

**People who chat**

| Need | In Relay |
|---|---|
| Know what is new | A line before the first new message, a mark at each; notices on the computer or by e-mail, per conversation |
| Start without instruction | Name, password, one code to write down |
| Be sure who can read this | Three levels with plain names, always visible beside the title |
| Everything on every device | Signing in opens the whole history |
| Write to people elsewhere | Same dialog, address `@kim:chat.example.org` |
| Find things again | One search for everything |
| Files, pictures, videos, PDF | Thumbnails and a preview window; descriptions for blind people |
| Not be locked out | Recovery code; key file; passkeys; new password by e-mail; optional recovery by the organisation |
| Write clearly | Buttons for bold, italic, headings and lists; emojis with a search in German and English; mentions; `/help` |
| Undo mistakes | Edit, delete for everybody |

**Members and leaders of teams**

| Need | In Relay |
|---|---|
| Bring people together | Teams, channels for a team, groups that open teams and channels, invitation links that add to a team or group |
| Work with other organisations | Shared channels; guests; the details show on which servers copies are kept |
| Roles | Reader, member, administrator, per channel and team |
| People who leave | Removing changes the keys at once |
| Automate | Commands from plugins, webhooks, bots |

**Administrators**

| Need | In Relay |
|---|---|
| Set up and keep running | Three containers, one script, automatic certificates, `relay-admin doctor` |
| Control over federation | Each server is connected by hand, with a fingerprint; can be cut off at once |
| Thousands of accounts | Groups, changes for many at once, lists that load page by page |
| Accounts | Invitations, sign-up with few rights, roles, blocking, ending sessions |
| Work without a command line | The same in the app under *Administration* |
| Survive a broken disk | One encrypted backup file, checked after writing; a warning if it is old |
| Proof | Audit log in which changes become visible |
| Data protection | Export, erasure, storage periods, records and templates |
| No liability for contents | Administrators cannot read encrypted channels, and get no access to private open ones in the apps |

**Special to federation**

1. *One name everywhere.* The address contains the server, as in e-mail.
2. *Clear responsibility.* One hub decides on members and order.
3. *Visible copies.* People see which organisations hold their messages.
4. *Deletion that travels.* Deleting sends a marker to all servers; an honest server erases its copy. A dishonest one cannot be forced.
5. *Common security.* Encrypted channels between servers need the same encryption profile on both.
6. *Cutting off.* One command stops the exchange with a server.

## What is still missing

Found by comparing Relay with the lists of features of Slack, [Mattermost](https://docs.mattermost.com/product-overview/plans.html), its
[changelog](https://docs.mattermost.com/product-overview/mattermost-v10-changelog) and [Element X](https://www.matrix.org/ecosystem/clients/element-x/). *Size* is our estimate of the work: S, M or L.
*Encryption* names what makes a feature harder here than elsewhere.

### First: what people miss every day

| Feature | Size | Encryption |
|---|---|---|
| **Push notifications on phones** | L | Needs the services of Apple and Google. They may learn only *something is new*; the app then fetches it itself |
| **Threads** as a view of their own | M | None, replies already carry the reference |
| **Drafts** that stay when changing the conversation, on all devices | S | Sealed with the account key |
| **Favourites, muted and sorted conversations** | S | None |
| **Pinned messages** in a channel | S | Only the reference is stored |
| **Saved messages** and reminders | S | Sealed with the account key |
| **Do not disturb** and working hours for notifications | S | None |
| **Status** such as *on holiday* | S | Visible to the server. No automatic presence, see [data protection](privacy/gdpr.md#employees) |
| **Announcement channels**, in which only some write | S | Works today with the role *reader*; a setting for everybody who joins is missing |
| **Voice messages** | M | Like files |

### Then: what organisations need

| Feature | Size | Encryption |
|---|---|---|
| **Single sign-on** (OpenID Connect, SAML) | L | The provider must never be able to open messages, so the key needs a second way |
| **Accounts and groups from a directory** (LDAP, SCIM) | M | None. Groups are ready for it |
| **Rules for sign-in**: second factor required for all or for administrators | S | None |
| **Several kinds of administrators**, for example only for accounts | M | None |
| **Numbers for monitoring** (Prometheus) | S | None |
| **More than one server process**, for high availability | M | None; the design allows it, it is not tested |
| **Files in object storage** (S3) | M | None, files are encrypted already |
| **Legal hold and export for audits** | M | Possible only for *Postcard* channels |
| **Scanning files for malware** | M | Only on the device, or in *Postcard* channels |
| **Import** from Slack, Mattermost and Matrix | L | Imported messages get no signature, and must say so |

### Later

| Feature | Size | Encryption |
|---|---|---|
| **Voice and video calls, screen sharing** | L | Keys from the group (SFrame) and a relay for media |
| **Scheduled messages** | M | [Elsewhere the server sends them](https://mattermost.com/blog/introducing-scheduled-messages/). Here a device has to be on, or the message is encrypted for a group that may have changed |
| **Read receipts** | S | Sensitive at work, so off by default |
| **Polls** in encrypted channels | M | The plugin works in *Postcard* channels only |
| **Own emojis, skin tones, stickers, GIFs** | S | No requests to outside services |
| **Commands of bots** in the suggestions, also in encrypted channels | S | The bot tells its commands to the members, not to the server |
| **Tables, quotes and nested lists** in messages | S | None |
| **Shared notes and task lists** | L | Encrypted documents that several people change |
| **Directory of plugins** | M | Signatures of the authors |
| **Bridges** to Matrix, Slack, e-mail | L | End the encryption at the bridge. Must be visible |
| **Translation and summaries** | M | Only with a model on the device |

**Our suggestion for the next version:** drafts, favourites and mute, pinned and saved messages, do not disturb, and a required second factor. They are small and help every day. After that push notifications and single sign-on, one at a time, because both touch the encryption.
