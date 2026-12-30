# Relay

Messages for your team, sealed like a letter: a chat server you run yourself, with end-to-end encryption that asks nothing difficult of the people who use it.

* **Sign in, and everything is there.** The history opens with your password or passkey on each device. No key files, no verification between devices.
* **Three levels, in plain words.** *Postcard*, *Letter* and *Sealed letter* say who can read a channel.
* **Teams, channels, direct chats, files.** Pictures, videos and PDF files open in a window beside the conversation.
* **Connected servers.** Organisations write to each other, each on its own server.
* **Two web clients and one app** for Windows, macOS, Linux, Android, iPhone and iPad.
* **Plugins, webhooks and bots**, German and English, built for WCAG 2.2 AA.

> **State: 0.1, a first version.** The encryption has not been audited by outsiders. Calls, live streams, push notifications and single sign-on are missing. Read [what it does not give you](docs/security/cryptography.md#what-this-does-not-give-you) before you rely on it.

## Start

On Ubuntu with Docker:

```bash
sudo ./deploy/setup.sh
```

[Administration](docs/admin-guide.md) explains the rest.

## Read

| For | |
|---|---|
| People who chat | [Using Relay](docs/user-guide.md), [Relay benutzen](docs/de/benutzerhandbuch.md) |
| Administrators | [Administration](docs/admin-guide.md), [Data protection](docs/privacy/gdpr.md), [Accessibility](docs/accessibility.md) |
| Security | [Threat model](docs/security/threat-model.md), [Cryptography](docs/security/cryptography.md), [BSI](docs/security/bsi.md), [Report a weakness](SECURITY.md) |
| Developers | [Architecture](docs/architecture.md), [Critique](docs/critique.md), [Features](docs/features.md), [Development](docs/development.md), [Plugins](docs/plugins.md) |

## Licence

[AGPL-3.0-or-later](LICENSE). Whoever offers a changed version as a service must publish the changes.
