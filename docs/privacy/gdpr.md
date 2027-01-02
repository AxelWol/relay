# Data protection

For organisations that run Relay in the EU. It explains what Relay stores and what remains your task. It is **no legal advice**; have your data protection
officer check it.

You are the *controller*. Relay is software, not a service: the developers receive no data. There is no telemetry and nothing is loaded from other servers.

## What is stored

| Data | Purpose | Readable for the operator | Until |
|---|---|---|---|
| User name, displayed name, role | Account | yes | erasure |
| Choices under *Data protection*: who can write, who sees the picture, typing | The server has to keep to them | yes, without what only the apps need | erasure |
| People and servers that somebody has blocked | Protection | yes | removed by the person, or erasure |
| Requests from strangers, with their introduction; who has approached whom for the first time | Protection from nuisance and scams | **yes** | 30 days |
| Notes about changes to the account, at most 20 | Security | yes | closed by the person, 30 days |
| Attempts to sign in, by name and network | Security | no, only keyed hashes | 30 days |
| Profile picture, only if somebody chooses one | Recognising each other | yes, also on connected servers with common channels | removed by the person, or erasure |
| Favourites, categories, folded groups, archive, colours, language in the app | Same view on all devices | **no** | erasure |
| Sealed keys, ways to sign in | Sign-in, encryption | no | erasure |
| Devices with the name that the person chose, last use | Security | yes | signed out, unused for 30 days (adjustable) or erasure |
| Sessions | Sign-in | yes, without token | end or expiry |
| E-mail address, only if somebody enters one | Notices, new password | **no** in the database (sealed with the master key); yes for whoever controls the running server | removed by the person, or erasure |
| Choice of notifications, language | Notices, welcome bot | yes | erasure |
| Keys from before a new start | Open earlier messages | no | removed by the person, or erasure |
| Card about oneself, only if somebody writes one: work, place, languages, skills, interests, contacts | Finding and reaching each other | **yes**; published cards also for all members of this server, never for other servers | deletion by the person, erasure |
| Groups and their members | Access rights | yes | deletion |
| Teams, members, names and topics of channels | Organisation | yes | deletion |
| Messages and files in *Postcard* channels | Communication | **yes** | deletion or storage period |
| Questions to the welcome bot and its answers, only if you [switch it on](../admin-guide.md#welcome-new-people) | Help | **yes** | deletion by the person, erasure or storage period |
| Messages and files in *Letter* and *Sealed letter* channels | Communication | no; sender, time and size: yes | deletion or storage period |
| Keyed checksums of what somebody wrote in *Postcard* channels of other servers | Recognising messages that another server has invented | no | deletion of the message, or erasure |
| Reports: reason, person, the messages that were chosen for it | Moderation | **yes**, also those from encrypted channels | until you close them |
| Audit log | Proof | yes | 365 days, `RELAY_AUDIT_DAYS` |
| Network addresses | Limits against attacks | in memory only | minutes |

No phone numbers, no log of requests. An e-mail address is never required. Everybody sees what is stored about them, and how much, in *Settings → Data protection*.

**Notices by e-mail** go through your mail server and that of the receiver. They say that there is something new, and nothing else. Whoever chooses that gets the names of open channels and numbers, never a message, a sender or the name of an encrypted conversation. Name your mail provider among the recipients.

## Principles

| Article | Built in | Your task |
|---|---|---|
| 5 (1) c, data minimisation | See above | Do not put unnecessary data into names and topics |
| 5 (1) e, storage limitation | Storage period per channel, hourly cleanup | **Decide on periods.** "Forever" needs a reason |
| 6, legal basis | | Usually contract or legitimate interest; for employees see § 26 BDSG and your works council |
| 13, information | Links to imprint and privacy notice before signing in | Write the notice |
| 15, 20, access and portability | *Settings → Download my data*, `relay-admin privacy export` | Answer within a month |
| 16, rectification | Name and messages can be changed | |
| 17, erasure | *Settings → Erase account*, `relay-admin privacy erase` | Check whether you have a duty to keep something |
| 25, by design and default | Private and encrypted by default, federation off. Strangers have to ask; pictures only for people with a common team or channel; not to be found from other servers; place, time and device removed from files | Decide whether stricter defaults fit, under *Server settings → Data protection for everybody* |
| 28, processors | | Contract with your hosting company |
| 30, records | Template below | Keep it |
| 32, security | [Threat model](../security/threat-model.md) | Updates, backups, access to the machine |
| 33, 34, breaches | Audit log | Report within 72 hours; encrypted contents can lower the risk |
| 35, impact assessment | Template below | Decide if you need one |

## "Keep everything forever" and erasure

Relay keeps messages until somebody deletes them, as requested by many organisations. That is a technical default and not a legal basis. The European data protection authorities looked closely at erasure in
[their joint review of 2025](https://www.edpb.europa.eu/system/files/2026-02/edpb_cef-report_2025_right-to-erasure_en.pdf), including missing rules for periods and backups. We suggest a period for each kind of channel, in writing.

**What erasing does.** Text, keys and files are removed from database and disk, and a marker without content remains (in encrypted channels with a checksum of the ciphertext, from which nothing can be read) so that all devices and other servers erase their copies too. Erasing an account
removes the profile and keys, erases messages and files, and replaces the name everywhere. With `--keep-messages` the messages stay under a pseudonym, for example if the law requires you to keep them.

**What it cannot do.**

* *Backups* are encrypted and contain the data until they expire. Choose a period (we suggest 30 days, `backup.sh FOLDER 30`) and repeat erasures after a restore.
* *Other servers* get the order to delete, but you cannot check that they obey. Regulate it in a contract.
* *Files that people saved* are outside of Relay. That includes a conversation saved as a backup file, which is not encrypted.
* *The export* contains encrypted messages in encrypted form, because the server cannot read them. People see them in clear in the app.

## Federation

A copy of all messages of a shared channel is stored on the servers of all participants. Before you connect a server, clarify: who is responsible (joint controllers, Article 26, or separate ones), in which country the server is (chapter V), and what
happens at the end. The details of a channel show to everybody where copies are. If a channel is deleted, all connected servers are told to delete their copy.

People on connected servers can find channels that are public and shared, with name, topic and number of members.

## Employees

A chat can be used to monitor performance. In Germany the works council has a say (§ 87 (1) no. 6 BetrVG). Relay helps: no presence, no "last seen" for others, no statistics on persons, and administrators cannot read encrypted
channels. If you switch on recovery by the organisation, regulate who may use it and when; every use is in the audit log.

## Template: record of processing (Article 30)

| | |
|---|---|
| Name | Internal and external communication by chat (Relay) |
| Controller, data protection officer | … |
| Purposes | Communication, cooperation, documentation of decisions |
| Persons | Employees, guests, partners |
| Categories of data | See *What is stored*; contents may contain special categories (Article 9) |
| Recipients | Members of the channels; operators of connected servers: …; hosting: …; mail provider: … |
| Third countries | none / … |
| Erasure | Accounts: … after leaving. Channels: … Backups: 30 days. Audit log: 365 days |
| Measures | End-to-end encryption, TLS 1.3, roles, second factor, audit log, separate storage of the master key, encrypted disk |

## Template: impact assessment (Article 35)

| Risk | Without measures | Measures | Afterwards |
|---|---|---|---|
| Strangers read confidential messages | high | End-to-end encryption, safety numbers | low |
| Operator reads messages | medium | Letter and Sealed letter channels | low; web client: trust in the operator |
| Backup is stolen | high | Encrypted contents, master key kept separately, encrypted disk | low |
| Account is taken over | high | Second factor, passkeys, lockout, end sessions. By e-mail only the account, never earlier encrypted messages | medium |
| People are bothered or cheated by strangers | medium | Requests, blocking, warnings on the device, reports | low |
| Photos give away where somebody lives | medium | Place, time and device are removed before sending | low |
| Data are kept too long | medium | Storage periods | low, if they are set |
| Monitoring of employees | medium | No evaluation, rules with the works council | low |
| Access is lost | medium | Recovery code, key file, passkeys, e-mail, optional recovery | low |
| Too many people have access | medium | Groups: leaving one ends all access that came from it; overview per team and channel | low, if groups are kept up to date |
