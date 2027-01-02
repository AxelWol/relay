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
- [ ] Open *Administration* in Relay and enter the addresses of imprint and privacy notice.
- [ ] Decide who can sign up, and create [groups](#groups) if you have more than a few dozen people.
- [ ] Set up [e-mail](#e-mail), if people should get notices or a new password that way.
- [ ] Set up the daily backup and try a restore on another machine.
- [ ] Turn on a passkey or the second factor for your own account.
- [ ] Decide on storage periods ([data protection](privacy/gdpr.md)).

## Administration in the app

People with the role *administrator* find **Administration** on the left, in every client. The names of the areas are at the left of the window, and on phones behind the button ☰. In the overview, a number such as *New members waiting* leads to the people behind it. Everything there also works on the [command line](#the-command-line).

| Area | What you do there |
|---|---|
| Overview | Numbers, state of e-mail, age of the last backup |
| Accounts | Find, invite, block, sign out, change roles; also for hundreds of people at once |
| Groups | Create groups, put people in, see what each group opens |
| Teams | Members and groups of each team |
| Channels | Archive, open for new members, appoint an administrator, delete. **Never the contents** |
| Reports | What people have [reported](#reports-and-protection-of-people) |
| Server settings | Name, colour and logo, legal pages, who can sign up, welcome message, who creates teams and channels, storage period, largest file, data protection for everybody, e-mail |
| Log | Who changed what |

![Server settings in the administration.](images/settings.png)

What you set here applies at once, to all people who are signed in, and takes precedence over `.env`. `relay-admin settings reset KEY` gives the value from `.env` back.

### Name, colour and logo

Under *Server settings → Appearance* people see at a glance whose Relay this is: on the page where they sign in, above the list, in the title of the window and as the sender of e-mails.

* **Colour:** one is enough. Relay derives a shade for light and one for dark, and changes yours where text would be hard to read. A bright yellow, for example, becomes a dark one on white.
* **Logo:** PNG, JPEG or WebP; the app makes it smaller. It always stands on white, so it needs no version for dark. SVG files become PNG in the browser and in the app, because SVG can contain scripts. Everybody can see the logo without signing in.
* The colours and signs of *Postcard*, *Letter* and *Sealed letter* stay the same everywhere, so nobody can make a postcard look like a letter.
* People on connected servers keep the look of their own server.

The same on the command line, where a logo may have 128 KB:

```bash
relay-admin settings set display_name "Example Hospital"
relay-admin settings set brand_color "#b3123c"
docker compose -f /opt/relay/deploy/compose.yaml exec -T server relay-admin settings logo - < logo.png
relay-admin settings logo                    # without a file: removes the logo
```

### Welcome new people

Under *Server settings → Welcome* you switch on a bot that greets everybody who creates an account, at the first sign-in. It is off until you do.

* **Your message** may have up to 4000 characters and the [formats](user-guide.md#format-emojis-mentions-and-commands) of a postcard. `{name}` and `{server}` become the name of the person and of your server. Without a message of your own, the bot greets briefly in the language of the person. Yours is shown as you wrote it, so write it in the languages that your people need.
* ***Show it to me*** appears once everything is saved, and shows you the message as new people see it.
* After your message, the bot explains itself. It [answers questions](user-guide.md#the-welcome-bot) from the user manual, in the language of the person. The server contains the manual in all nine languages. The bot also helps people to write and publish [their card](#cards-and-community). It follows fixed rules, without artificial intelligence, and asks no other service.
* Each person has a conversation of their own with the bot. Like every postcard, it can be read in the database. The app shows administrators neither these conversations nor their number. The storage period of new channels applies, and the conversation goes when the person deletes it or their account.
* People who already have an account are not disturbed. They find *Ask the welcome bot* in their list and in the help.
* Accounts of bots are not greeted. The name `welcome-bot` is reserved. If somebody on your server already has it, the bot cannot be switched on.

```bash
relay-admin settings set welcome_bot true
relay-admin settings set welcome_message "Hello {name}, good to have you at {server}."
relay-admin settings reset welcome_message   # back to the short greeting
```

### Cards and Community

People can [write a card](user-guide.md#your-card) about themselves, with their work, their organisation and contacts, and publish it. All published cards are in the channel *Community*, where people search and filter them. Nobody has to have a card.

* It is on until you switch it off, under *Server settings → Community*. Then nobody sees *Community* or the cards any more. The server keeps them: switched on again, everything is back.
* Members and administrators of this server can see the cards. Guests and newcomers cannot, just as they get no list of people, but they may publish a card of their own. Other servers never get them.
* **An unsuitable card:** open the person by their picture or name and choose *Take out of Community*. The person keeps the card as a draft and can publish it again. The audit log notes who took it out.
* *Community* appears in the list of each person who opens it or publishes a card. Only the server writes there. It sends no notifications, unless somebody wants them.

```bash
relay-admin settings set cards false
```

## Who can sign up

| Choice | `registration` | Meaning |
|---|---|---|
| Only people with an invitation | `invite` | The default |
| Everybody, as a new member | `newcomer` | People create their account themselves. They find and enter only public channels in which *Open to new members* is on. They cannot search for people, write to somebody first, or create anything |
| Everybody, with all rights of a member | `member` | Only for closed networks |

A new member becomes a full member when an administrator changes the role, or by itself after the number of days you set. An invitation gives the role that it was made for, whatever is set here. To open a channel for new members, use its details or `relay-admin channel newcomers NAME on`. It has to be public and a *Postcard*.

## Reports and protection of people

**Requests:** nobody can write to a person, or add them to a channel, with whom they have no team or channel in common. They send a request first, and the other person accepts or declines. People decide themselves who needs to ask, in *Settings → Data protection*. Put people who should reach each other right away into a common team. A group that is linked to a team or open channel lets its people in without asking.

**Stricter for everybody:** under *Server settings → Data protection for everybody* you choose what applies to those who have not decided: no requests from strangers at all, no pictures on connected servers, no signs that somebody is typing. You can only make it stricter, and you cannot change what somebody has chosen.

**Reports:** people can report a message or a person. Under *Administration → Reports* you see the reason and the messages that they chose, and nothing else of the conversation. *Genuine, the signature was checked* means that the server has checked the signature, so nobody has invented the message. Otherwise it is only the word of whoever reported it. Relay itself adds a report when ten different people have declined somebody. Block the account if you have to, then close the report: what it quotes is deleted.

**Changes to an account:** if somebody changes their password, second factor, recovery or devices, all their devices and their e-mail address get a note. Somebody who says "that was not me" needs your help: end all sessions under *Accounts*.

## Groups

With 5000 people nobody assigns channels one by one. Put people into groups, such as *Nursing* or *Site Hamburg*, and give the **group** access to teams and channels.

* **Group to team:** an administrator of the team or the server, under *Teams*. The members of the group then see all channels that are open to the team.
* **Group to channel:** an administrator of the **channel**, in its details. Administrators of the server cannot do this, because it would let them into private channels.
* **Role:** each link has one: reader, member or administrator. If somebody has several, the highest applies. What you gave somebody personally stays when they leave the group.
* **Joining and leaving:** whoever joins the group gets access at once, and whoever leaves loses what came only from it. For the same reason you cannot remove somebody from a channel who is there through a group; take them out of the group.
* **New people:** choose groups that everybody joins, or choose a group for an invitation.

**Encrypted channels are different, on purpose.** The server must not be able to slip somebody in. So it only tells the administrators of the channel who is missing, and one of them confirms with a click. Removing works at once. An encrypted channel can have at most 1000 people.

All lists in which you choose or change people load page by page and have a search. We test them with 5000 accounts.

![Changing 111 accounts at once.](images/accounts.png)

```bash
relay-admin group create Nursing --description "All wards"
relay-admin group add Nursing --file names.txt                  # one user name per line
relay-admin group link Nursing Hospital --role member           # access to the team Hospital
relay-admin user change --search hamburg --join "Site Hamburg"  # everybody whom the search finds
```

## E-mail

Optional. Relay uses it for notices about new messages and for new passwords. The address of the mail server contains a password, so it goes into a file:

```bash
cd /opt/relay/deploy
sudo sh -c 'umask 077; echo "smtps://user:password@mail.example.org" > secrets/relay_smtp_url'
sudo nano .env                  # RELAY_MAIL_FROM=Relay <relay@example.org>
sudo ./setup.sh
relay-admin mail test you@example.org
```

`smtps://` is usual for port 465, `smtp://…:587` uses STARTTLS. Without encryption Relay sends only to a mail server on the same machine.

* An e-mail is in the language that the person uses in Relay.
* People enter their address themselves and confirm it with a code. Administrators do not see it.
* A notice says that there is something new. It contains neither names nor numbers. Whoever wants can have the names of open channels in it, with numbers; for encrypted ones there is never more than a number. **Never** a message or a sender.
* People also get an e-mail when their password, their devices or the ways to sign in change.
* Both uses can be switched off separately in the server settings.

## Forgotten passwords

You cannot set a password for somebody. What helps, in this order:

1. The recovery code, a key file or a passkey.
2. A device that is still signed in: *Settings → Sign-in and security → Change password*, with a code by e-mail.
3. If everything is lost and an e-mail address was confirmed: *Forgot your password?* → *New start with an e-mail*. The account goes on **with new keys**. Name, groups, teams and channels stay, but encrypted messages from before stay locked. In encrypted channels a member has to let the person in again; ask them to check by phone first. Whoever finds the old password, code or key file later can open the old messages in the settings.
4. [Recovery by the organisation](#recovery-by-the-organisation), if the person agreed to it earlier.

Whoever controls the mailbox can take over the **account**, but not the encrypted history. If that is too much for you, switch off *New password by e-mail*, or ask people to use a second factor, which is needed here too.

## Settings in the file

In `deploy/.env`. Apply with `docker compose up -d`. Those marked with * can be changed in the app.

| Setting | Default | Meaning |
|---|---|---|
| `RELAY_SERVER_NAME` | | Host name. Permanent |
| `RELAY_DISPLAY_NAME` * | | Name of your organisation, shown when signing in |
| `RELAY_CRYPTO_PROFILE` | `hybrid-pq` | Or `bsi-c1`. Permanent |
| `RELAY_TLS` | empty | Empty: Let's Encrypt. `internal`: own certificate authority, for closed networks |
| `RELAY_ACME` | empty | `email it@example.org`, for warnings about certificates |
| `RELAY_IMPRINT_URL`, `RELAY_PRIVACY_URL` * | empty | Legal pages |
| `RELAY_REGISTRATION` * | `invite` | `invite`, `newcomer` or `member`, see [above](#who-can-sign-up) |
| `RELAY_MAIL_FROM` | empty | Sender of e-mails |
| `RELAY_MAX_UPLOAD_MB` * | 200 | Largest file |
| `RELAY_AUDIT_DAYS` | 365 | How long the audit log is kept |
| `RELAY_REQUESTS_PER_MINUTE` | 2400 | Per person, all devices together. Faster ones are held back, and refused only if they go on |
| `RELAY_SIGN_UPS_PER_HOUR` | 120 | Per network address. Raise it while a whole office signs up |
| `RELAY_LIMITS` | empty | What one person can do, see [below](#limits) |
| `RELAY_BIND`, `RELAY_HTTP_PORT`, `RELAY_HTTPS_PORT` | all, 80, 443 | Where Relay listens |

The server also reads `RELAY_LOG` (for example `info`), and every setting can come from a file with `NAME_FILE`.

### Limits

They keep one account from disturbing everybody else. Ordinary use does not come near them. Name only what you want to change, separated by spaces: `RELAY_LIMITS=send=60/120 space=20480`. The first number is how much somebody can do at once, the second how much after that.

| Name | Default | What |
|---|---|---|
| `send` | `30/60` | Messages, reactions and changes, per minute |
| `create` | `5/20` | New channels and conversations, per hour |
| `add` | `50/200` | Adding people, per hour. Not for administrators of the server |
| `strangers` | `10/3` | People with whom the person has no team or channel in common, per day. The second number is for accounts in their first week, if everybody can sign up. Not for administrators of the server |
| `search` | `20/30` | Searching for messages, people and channels, per minute |
| `group` | `20/30` | Changes of the encryption, per minute |
| `group_mb` | `50` | Megabytes for these changes, per day |
| `upload` | `20/30` | Files, per minute |
| `space` | `5120` | Megabytes of files that one person can have on the server |

## The command line

`relay-admin` runs in the server container. An alias helps:

```bash
alias relay-admin='docker compose -f /opt/relay/deploy/compose.yaml exec server relay-admin'
```

It writes directly to the database, so it also works while the server is stopped. `--json` gives output for scripts and `--help` explains each command.

| Task | Command |
|---|---|
| Is everything all right? | `relay-admin doctor` |
| How much is stored? | `relay-admin stats` |
| Invite one person | `relay-admin invite` |
| Invite 30 people into team and group for 3 days | `relay-admin invite --team Sales --group Nursing --uses 30 --days 3` |
| Find people | `relay-admin user list kim`, with `--role`, `--group`, `--blocked` |
| Change the role | `relay-admin user role kim admin` |
| Change many at once | `relay-admin user change --in-group Interns --block`. Shows how many and asks |
| Settings, also the [welcome message](#welcome-new-people) | `settings show`, `settings set registration newcomer`, `settings reset registration`, `settings logo FILE` |
| Groups | `group list`, `group create`, `group add`, `group remove`, `group members`, `group link`, `group unlink`, `group delete` |
| Somebody leaves | `relay-admin user block kim` |
| Laptop stolen | `relay-admin user sign-out kim`. That is not enough: ask Kim to choose *Settings → Your devices → A device was stolen* on another device |
| Phone with the second factor lost | `relay-admin user reset-totp kim`. Check who is asking! |
| Teams | `relay-admin team create Sales`, `team add Sales kim --role admin`, `team remove Sales kim`, `team delete Sales` |
| Channels, without contents | `channel list`, `channel archive`, `channel restore`, `channel newcomers NAME on` |
| The last administrator of a channel left | `relay-admin channel admin NAME kim`; kim must be in it |
| Delete a channel for good | `relay-admin channel delete NAME` |
| Is e-mail working? | `relay-admin mail test you@example.org` |
| Backup | `backup create`, `backup verify`, `backup restore`, see [below](#backup-and-restore) |
| Reported messages | `relay-admin report list`, `report resolve ID` |
| Who changed what | `relay-admin audit show` |
| Was the log of that changed? | `relay-admin audit verify`, see [below](#watch) |
| Request for information | `relay-admin privacy export kim > kim.json` |
| Request for erasure | `relay-admin privacy erase kim`, optionally `--keep-messages` |

You cannot read encrypted channels, change a password or open an account. That is intended.

Some commands name a channel or group. If a name exists twice, use the ID that `list` shows.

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

prints five parts. Give each to a different person, on paper; Relay does not keep them. People are asked, may refuse, and can take their agreement back in the settings. Only for those who agreed can three of the five together run `relay-admin recovery recover kim`.

## Backup and restore

```bash
15 3 * * * /opt/relay/deploy/backup.sh /mnt/backup 30        # crontab: daily, keep the newest 30
```

This writes **one file with everything**: database, attachments and settings of the app. People can go on working. The file is encrypted with a key made from the master key, and the script reads it again completely before it says that all is well. Beside it lies a small `.env` file for setting up a new machine.

**The master key is not in the backup.** Keep a copy of `secrets/relay_master_key` somewhere else. Without it the backup is worthless, for thieves and for you.

*Administration → Overview* shows the age of the last backup, and `relay-admin doctor` warns when it is older than a week.

### Restore

```bash
cd /opt/relay/deploy
sudo ./restore.sh /mnt/backup/relay-chat.example.org-….relaybackup
```

On a new machine, clone the repository first, put `.env` and `secrets/relay_master_key` in place and run `setup.sh`.

The script checks the file, asks, stops the server and replaces everything that is stored. If something goes wrong, the old state remains. Then:

* Messages written after the backup are gone from the server. The clients notice the restore and adjust themselves.
* Repeat erasures that happened since the backup ([data protection](privacy/gdpr.md)).
* Connected servers may have newer messages of shared channels than you.

**Try it once a year on another machine.** A backup that was never restored is a hope.

## Update

```bash
cd /opt/relay && ./deploy/backup.sh && git pull && ./deploy/setup.sh
```

Changes to the database run by themselves. Going back to an older version needs the backup.

### From a version without groups

* **All together:** apps and connected servers with the older version cannot talk to the new one. Update connected servers on the same day and give people the new app. The web clients update themselves.
* `RELAY_OPEN_REGISTRATION=true` still works, but now lets people in as *new members* with few rights. For the old behaviour set `RELAY_REGISTRATION=member`.
* `relay-admin channels` is now `relay-admin channel list`.
* Backups have a new format. Make one right after the update; the old `.tar.gz` files can be restored only with the old version.

The images below Relay, also that of PostgreSQL, are named by their checksum, so that everybody gets the same. Their security updates come with `git pull`, so update once a month even if you need nothing new.

## Watch

`docker compose ps` shows the health of each container and `docker compose logs server` its messages. They contain no texts and no network addresses. For monitoring, call `relay-admin --json doctor` and check that each `ok` is true. Watch the free disk space, because everything is kept.

**The audit log** shows by itself if somebody changed it in the database. To find out as well if somebody who controls the whole machine has cut off its end or written it anew, keep its last value somewhere else, for example once a month on paper:

```bash
relay-admin audit head                        # prints something like 1234:9f2c…
relay-admin audit verify --head 1234:9f2c…    # later: is everything up to there still the same?
```

If you collect the logs of your servers on another machine, you have it already: once a day the server writes *last entry of the audit log*. Look out for two more lines: *AUDIT LOG: an entry was removed or changed*, and *this server sent messages in the name of people from here*. The second means that a connected server is lying or broken. Talk to its administrators, and disconnect it if they have no explanation.

## Problems

| Problem | Cause |
|---|---|
| No certificate | Host name does not point here, or port 80 is closed: `docker compose logs web` |
| *profile* error at start | `RELAY_CRYPTO_PROFILE` was changed. Change it back |
| *Too many attempts* in an office | All share one address. Raise `RELAY_SIGN_UPS_PER_HOUR` |
| Federation: signature refused | The clocks differ by more than 2 minutes. Use NTP |
| Somebody lost everything | See [forgotten passwords](#forgotten-passwords) |
| No e-mails arrive | `relay-admin mail test` shows the answer of the mail server. Look into the spam folder too |
| A group is linked, but people are missing in a channel | It is encrypted: an administrator of the channel has to confirm them in its details |
| Somebody cannot be removed | They are in through a group. Take them out of it |

## Behind your own proxy

Set `RELAY_BIND=127.0.0.1` and other ports, and let your proxy forward to the HTTPS port. Rate limits then see the address of the proxy, not of the people. It is better to let Relay stand at the edge.
