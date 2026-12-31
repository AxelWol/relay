# Using Relay

[Deutsch](de/benutzerhandbuch.md)

Relay is for writing to colleagues and partners. You need the address of your server, and usually an invitation from your administrator.

## Create your account

1. Open the invitation link. Some servers let you create an account without one.
2. Enter your name, a user name and a password with at least 12 characters. Four random words are strong and easy to remember.
3. **Write down the recovery code.** If you forget your password, this code opens your messages again. Keep it like a spare key, on paper and not as a photo.
4. Choose *Start chatting*.

**Without an invitation** you may start as a *new member*. You then find only the channels that are open to new people, until an administrator gives you more.

Your organisation may ask whether it may restore your account. You can say no. If you say yes, several administrators together could read your messages, and a notice reminds you of that.

## Sign in

The installed app can remember the server and your name, and if you want also the password. It keeps the password in the safe place of your system, such as the Windows Credential Manager. In a browser, the browser itself offers to remember it. Do not use this on a computer that you share.

Usually you stay signed in, so you rarely see this page.

## Write

* **To somebody:** *New message*, type a name, *Start conversation*. For people on another server type the full address, such as `@kim:chat.example.org`.
* **In a channel:** choose it on the left, or *Find channels*. There you find the channels you are in and those you can join. Other private channels do not appear; ask a member to add you.
* Enter sends, Shift+Enter starts a new line. On a phone, Enter starts a new line and the button sends.
* At each message you can reply, react, edit and delete. Deleting erases it for everybody.

When you open a conversation, a line with **New messages** shows where you stopped reading, and each new message has a mark. Relay begins there, not at the end.

### Format, emojis, mentions and commands

The buttons below the message field do all of this for you. Or type the signs yourself:

| You want | Button | Or type |
|---|---|---|
| **Bold** | B | `**text**`, or Ctrl+B |
| *Italic* | I | `*text*`, or Ctrl+I |
| Heading, subheading | large H, small H | `# text`, `## text` |
| Bulleted list | • | `- text`. Shift+Enter begins the next entry, twice ends the list |
| Numbered list | 1. | `1. text` |
| Code | | `` `text` ``, or three such signs around several lines |
| Emoji | the face | `:` and the beginning of a word, such as `:heart` |
| Mention somebody | @ | `@` and the beginning of a name |
| Help | ? | `/help` |

On a Mac, use ⌘ instead of Ctrl. The Tab key takes the first suggestion.

* **A mention** such as `@anna` works for members of the conversation. Anna sees the message marked, and an @ beside the number of new messages.
* **React** to a message with •••. The **+** there offers all emojis.
* **Commands** begin with `/` at the start of a message. `/help` works everywhere and is not sent. Others come from plugins, for example `/poll`. They work only in postcards, because the server cannot read letters. `/help` shows which ones your server has.
* **Bots** are members with the sign *Bot*. Write to them as to a person: mention them, or start a conversation.

If a message could not be sent, it says *Not sent* with a button to try again. Keep Relay open until everything is sent.

## Who can read this?

The sign beside the title tells you:

| Sign | Meaning | Good for |
|---|---|---|
| **Postcard** | The operator of the server can read it | Announcements, everything that may be public in your organisation |
| **Letter** | Only members can read it. New members see earlier messages | Daily work |
| **Sealed letter** | Only members. No guests, bots or other servers, and new members see nothing from before | Personnel, contracts, health |

Messages between people are always letters. The level of a channel can never be changed.

## Pictures, videos and PDF files

*Add file*, or paste a picture. Please describe pictures for people who cannot see them.

Pictures, videos and PDF files appear small in the message. **Click one to see it large.** You can go on writing while the window is open.

* **Move** it by its title bar, **resize** it at each edge and corner. The buttons **−**, **+**, **⇄** (other side) and **⤢** (whole screen) do the same without dragging.
* **Scroll**, or use the arrow keys, to go to the next picture, video or page. It leads through everything in the conversation that is loaded.
* **Escape** closes it.

Large files are loaded only when you open them.

## Channels and teams

*New channel* asks how private it is and who can find it. As administrator of a channel you can add and remove people and decide how long messages are kept. When somebody is removed, the keys change at once.

If *People from connected servers may take part* is on, copies of the messages are also kept on their servers. The details show which ones.

**Groups:** if your organisation uses them, you can let a whole group into your channel, in its details. Whoever joins the group later comes in too. In encrypted channels Relay asks you to confirm new people first, so that nobody gets in unnoticed.

## Notifications

*Settings → Notifications* decides for all conversations, and the details of a conversation for this one alone.

* **On your devices:** at once, every hour, day or week, or never. This works while Relay is open, also in the background. Your browser asks for permission first.
* **By e-mail:** the same choices. First enter your address under *E-mail address* and confirm it with a code. You get an e-mail only about messages you have not read.

A notification says where something is new and how much, never what was written.

On phones and tablets the app cannot notify you yet. Use e-mail there.

## Search

The search looks through all your conversations. Encrypted messages are searched on your device, so the first time can take a while.

## Another device

Open Relay there and sign in. Your conversations and history appear by themselves. In *Settings → Your devices* you can sign out a device that you lost.

## Never lose access

Your messages are locked with your password. We cannot open them for you, so keep **at least two** of these:

| Key | Good to know |
|---|---|
| **Recovery code** | On paper. A new one replaces the old one |
| **Key file** | *Settings → Sign-in and security → Save key file.* Put it on a USB stick in a safe place, not in the same place as your computer. A passphrase protects it if somebody finds it. A new file replaces the old one |
| **Passkey** | Only in the browser |
| **A device that is signed in** | Lets you choose a new password with a code by e-mail |

**To bring a key back** after a problem, open Relay, choose *Forgot your password?* and then *Use recovery code* or *Use key file*. Everything is there again.

**If all of them are lost** and you have confirmed an e-mail address, choose *New start with an e-mail*. You keep your account and channels, but start with new keys: earlier encrypted messages stay locked. Other members see that your key has changed and have to let you in again. If you find the old password, code or key file later, *Settings → Messages from before your new start* opens them.

## More security

In *Settings → Sign-in and security*:

* **Passkey:** sign in with fingerprint, face or a security key. Some browsers and devices do not support it for encrypted accounts, and the installed apps do not yet.
* **Second factor:** a code from an app on your phone, in addition to the password.

**Is it really you?** Open a person and compare the safety number by phone. If the numbers are the same, nobody is listening in between. If Relay warns that a key has changed, ask the person by phone before you go on.

The web page comes from your server. If you must protect yourself from the operator of the server, use the installed app.

## Accessibility

Relay works with keyboard and screen readers, in light and dark colours and with text at 200 percent. Tab leads from area to area, and the first Tab offers *Skip to messages*. In lists use the arrow keys. New messages are read out. Text size, contrast and reduced motion follow your device. Please tell your administrator about barriers.

## Help

| Problem | What to do |
|---|---|
| Forgot the password | [Never lose access](#never-lose-access) |
| Everything lost, and no e-mail address | Nobody can open your messages. Ask for a new account |
| I cannot find a person or channel | You may be a *new member*. Ask your administrator |
| *This device still needs the key* | Wait until another member is online. It works by itself |
| *Written before you joined* | You cannot read this; that is intended |
| *Relay is open in another tab* | Only one tab can use the keys. Choose *Use here* |
| Phone with the second factor lost | Your administrator can remove it |
| No news when Relay is closed | Switch on notifications by e-mail |

## Your data

In *Settings → Your data* you can download everything the server stores about you, and erase your account. Erasing cannot be undone.
