# Administration

## What you need

* A Linux machine, for example Ubuntu 24.04 or newer, with 2 processors, 4 GB of memory and space for files. Building the images needs about 8 GB of memory and 20 GB of disk.
* A host name that points to it, such as `chat.example.org`. Ports 80 and 443 must be reachable for automatic certificates.
* **An encrypted disk (LUKS).** Relay encrypts protected channels itself; open channels, names and times are readable on the disk.

## Install

```bash
sudo apt install docker.io docker-compose-v2 docker-buildx git
git clone https://github.com/axelwol/relay.git /opt/relay
cd /opt/relay/deploy
sudo ./setup.sh
```

The script asks for host name and title, creates keys, builds and starts three containers, and prints a link. With it you create the first administrator.

**Decide before the first start**, because it cannot be changed later:

1. `RELAY_SERVER_NAME`. It is part of every address, as in `@kim:chat.example.org`.
2. `RELAY_CRYPTO_PROFILE`. `hybrid-pq` also protects against future quantum computers. `bsi-c1` uses a suite listed by the BSI. See [BSI](security/bsi.md). To decide first, copy `.env.example` to `.env`, edit it and then run `setup.sh`.

### Afterwards

- [ ] Copy `deploy/secrets/relay_master_key` to a safe place, away from the backups.
- [ ] Set `RELAY_IMPRINT_URL` and `RELAY_PRIVACY_URL` in `.env`, then `docker compose up -d`.
- [ ] Set up the daily backup and try a restore on another machine.
- [ ] Turn on a passkey or the second factor for your own account.
- [ ] Decide on storage periods ([data protection](privacy/gdpr.md)).

## Settings

In `deploy/.env`. Apply with `docker compose up -d`.

| Setting | Default | Meaning |
|---|---|---|
| `RELAY_SERVER_NAME` | | Host name. Permanent |
| `RELAY_DISPLAY_NAME` | | Name of your organisation, shown when signing in |
| `RELAY_CRYPTO_PROFILE` | `hybrid-pq` | Or `bsi-c1`. Permanent |
| `RELAY_TLS` | empty | Empty: Let's Encrypt. `internal`: own certificate authority, for closed networks |
| `RELAY_ACME` | empty | `email it@example.org`, for warnings about certificates |
| `RELAY_IMPRINT_URL`, `RELAY_PRIVACY_URL` | empty | Legal pages |
| `RELAY_OPEN_REGISTRATION` | `false` | `true`: anybody may create an account |
| `RELAY_MAX_UPLOAD_MB` | 200 | Largest file |
| `RELAY_AUDIT_DAYS` | 365 | How long the audit log is kept |
| `RELAY_REQUESTS_PER_MINUTE` | 2400 | Per person |
| `RELAY_SIGN_UPS_PER_HOUR` | 120 | Per network address. Raise it while a whole office signs up |
| `RELAY_BIND`, `RELAY_HTTP_PORT`, `RELAY_HTTPS_PORT` | all, 80, 443 | Where Relay listens |

The server also reads `RELAY_LOG` (for example `info`), and every setting can come from a file with `NAME_FILE`.

## The command line

`relay-admin` runs in the server container. An alias helps:

```bash
alias relay-admin='docker compose -f /opt/relay/deploy/compose.yaml exec server relay-admin'
```

`--json` gives output for scripts and `--help` explains each command.

| Task | Command |
|---|---|
| Is everything all right? | `relay-admin doctor` |
| How much is stored? | `relay-admin stats` |
| Invite one person | `relay-admin invite` |
| Invite a team of 30 for 3 days | `relay-admin invite --team Sales --uses 30 --days 3` |
| Find people | `relay-admin user list kim` |
| Make somebody administrator, guest or bot | `relay-admin user role kim admin` |
| Somebody leaves | `relay-admin user block kim` |
| Laptop stolen | `relay-admin user sign-out kim` |
| Phone with the second factor lost | `relay-admin user reset-totp kim`. Check who is asking! |
| Teams | `relay-admin team create Sales`, `team add Sales kim --role admin`, `team remove Sales kim` |
| Channels, without contents | `relay-admin channels` |
| Reported messages | `relay-admin report list`, `report resolve ID` |
| Who changed what | `relay-admin audit show`, `audit verify` |
| Request for information | `relay-admin privacy export kim > kim.json` |
| Request for erasure | `relay-admin privacy erase kim`, optionally `--keep-messages` |

You cannot read encrypted channels, change a password or open an account. That is intended.

When somebody leaves: *block* first, which ends all sessions. *Erase* when no duty to keep data is left.

## Connect other servers

1. Both administrators run `relay-admin peer identity`.
2. Both run `relay-admin peer add https://chat.partner.example` and **compare the fingerprint by phone**.
3. From then on people can write to `@name:chat.partner.example` and create channels with *People from connected servers may take part*.

Both servers need the same encryption profile. `relay-admin peer list` shows problems and `peer disable` cuts a server off at once. What was sent before stays there. Think of the [legal side](privacy/gdpr.md#federation).

## Plugins

```bash
relay-admin plugin install /plugins/poll.wasm
relay-admin plugin enable poll
```

Put your own files into `deploy/plugins`; the container sees them under `/plugins/own`. Plugins cannot reach network or files and see open channels only. `install` shows whether a plugin wants to read all messages. [Write a plugin](plugins.md).

## Recovery by the organisation

Off by default. Decide about it with your data protection officer and works council.

```bash
relay-admin recovery setup --shares 5 --threshold 3
```

prints five parts. Give each to a different person, on paper; Relay does not keep them. People are asked and may refuse. Only for those who agreed can three of the five together run `relay-admin recovery recover kim`.

## Backup and restore

```bash
15 3 * * * /opt/relay/deploy/backup.sh /mnt/backup        # crontab
```

The archive has the database, files and settings, **not the master key**. Messages of protected channels are encrypted in it; those of open channels are not, so protect it. Delete old archives after a fixed time.

On a new machine: clone the repository, put `.env` and `secrets/relay_master_key` in place, run `setup.sh`, then `./restore.sh relay-….tar.gz`. Afterwards repeat erasures that happened since the backup.

Without the master key nobody can sign in. It cannot be replaced.

## Update

```bash
cd /opt/relay && ./deploy/backup.sh && git pull && ./deploy/setup.sh
```

Changes to the database run by themselves. Going back to an older version needs the backup.

Base images get security updates too: `docker compose build --pull && docker compose up -d`, once a month.

## Watch

`docker compose ps` shows the health of each container and `docker compose logs server` its messages. They contain no texts and no network addresses. For monitoring, call `relay-admin --json doctor` and check that each `ok` is true. Watch the free disk space, because everything is kept.

## Problems

| Problem | Cause |
|---|---|
| No certificate | Host name does not point here, or port 80 is closed: `docker compose logs web` |
| *profile* error at start | `RELAY_CRYPTO_PROFILE` was changed. Change it back |
| *Too many attempts* in an office | All share one address. Raise `RELAY_SIGN_UPS_PER_HOUR` |
| Federation: signature refused | The clocks differ by more than 2 minutes. Use NTP |
| Somebody lost everything | Without recovery there is only a new account |

## Behind your own proxy

Set `RELAY_BIND=127.0.0.1` and other ports, and let your proxy forward to the HTTPS port. Rate limits then see the address of the proxy, not of the people. It is better to let Relay stand at the edge.
