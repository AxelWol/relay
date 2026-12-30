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
| Push notifications | yes | yes | yes | **no** |
| Single sign-on | yes | paid | yes | **no** |

## What matters to whom

**People who chat**

| Need | In Relay |
|---|---|
| Start without instruction | Name, password, one code to write down |
| Be sure who can read this | Three levels with plain names, always visible beside the title |
| Everything on every device | Signing in opens the whole history |
| Write to people elsewhere | Same dialog, address `@kim:chat.example.org` |
| Find things again | One search for everything |
| Files, pictures, videos, PDF | Thumbnails and a preview window; descriptions for blind people |
| Not be locked out | Recovery code; passkeys; optional recovery by the organisation |
| Undo mistakes | Edit, delete for everybody |

**Members and leaders of teams**

| Need | In Relay |
|---|---|
| Bring people together | Teams, channels for a team, invitation links that add to a team |
| Work with other organisations | Shared channels; guests; the details show on which servers copies are kept |
| Roles | Reader, member, administrator, per channel and team |
| People who leave | Removing changes the keys at once |
| Automate | Commands from plugins, webhooks, bots |

**Administrators**

| Need | In Relay |
|---|---|
| Set up and keep running | Three containers, one script, automatic certificates, `relay-admin doctor` |
| Control over federation | Each server is connected by hand, with a fingerprint; can be cut off at once |
| Accounts | Invitations, roles, blocking, ending sessions |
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
