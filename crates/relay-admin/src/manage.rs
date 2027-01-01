//! Groups, channels, settings, e-mail and backups.

use crate::{Ctx, Res, clean, confirm, table, yes_no};
use clap::{Args, Subcommand};
use relay_proto::*;
use relay_store::{Config, Effective, Letter, ManageChannel, Store, TeamRow, backup::{self, Summary}};
use serde_json::{Value, json};
use std::{io::{IsTerminal, Read}, path::{Path, PathBuf}};

/// For lists that people read in a terminal or scripts read completely.
pub const ALL: i64 = 1_000_000;

/// The people a command is for.
#[derive(Args)]
pub struct People {
    /// User names, separated by spaces.
    pub users: Vec<String>,
    /// File with one user name per line.
    #[arg(long)]
    pub file: Option<PathBuf>,
}
impl People {
    pub async fn read(&self, c: &Ctx) -> Res<Vec<UserAddr>> {
        let mut v = self.users.clone();
        if let Some(f) = &self.file {
            let text = tokio::fs::read_to_string(f).await.map_err(|e| format!("cannot read {}: {e}", f.display()))?;
            v.extend(text.lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty() && !l.starts_with('#')));
        }
        let mut out = vec![];
        for name in v {
            out.push(c.user(&name).await?.info.user);
        }
        out.sort();
        out.dedup();
        if out.is_empty() { Err("nobody was named; give user names or --file".into()) } else { Ok(out) }
    }
}

#[derive(Subcommand)]
pub enum GroupCmd {
    List { #[arg(default_value = "")] search: String },
    Create { name: String, #[arg(long, default_value = "")] description: String },
    /// Change name or description.
    Edit { group: String, #[arg(long)] name: Option<String>, #[arg(long)] description: Option<String> },
    /// Delete a group. Its members lose the access that they had only through it.
    Delete { group: String, #[arg(long)] yes: bool },
    Members { group: String },
    /// Put people into a group.
    Add { group: String, #[command(flatten)] people: People },
    /// Take people out of a group.
    Remove { group: String, #[command(flatten)] people: People },
    /// Give a group access to a team. Channels are linked by their own administrators, in the client.
    Link { group: String, team: String, #[arg(long, default_value = "member")] role: Role },
    Unlink { group: String, team: String },
}
#[derive(Subcommand)]
pub enum ChannelCmd {
    /// Names, levels and sizes. Contents are never shown.
    List { #[arg(default_value = "")] search: String },
    /// Make a channel read-only and hide it from the search.
    Archive { channel: String },
    Restore { channel: String },
    /// Open a public channel for new members, or close it for them.
    Newcomers { channel: String, #[arg(value_parser = ["on", "off"])] state: String },
    /// Make somebody who is in the channel its administrator, for example when the last one left.
    Admin { channel: String, username: String },
    /// Delete a channel with all messages and files. This cannot be undone.
    Delete { channel: String, #[arg(long)] yes: bool },
}
#[derive(Subcommand)]
pub enum SettingsCmd {
    /// What applies now, and where it comes from.
    Show,
    /// For example: settings set registration newcomer
    Set { key: String, value: String },
    /// Back to the value from the environment, or the default.
    Reset { key: String },
    /// Show this picture (PNG, JPEG or WebP, at most 128 KB) as the logo; "-" reads it from the
    /// standard input. Without a file: remove the logo.
    Logo { file: Option<PathBuf> },
}
#[derive(Subcommand)]
pub enum MailCmd {
    /// Send a test message to this address.
    Test { address: String, #[arg(long, default_value = "en")] language: String },
}
#[derive(Subcommand)]
pub enum BackupCmd {
    /// Write database and attachments into one encrypted file. People can go on working.
    Create {
        /// Folder for the file, or "-" to write it to the standard output.
        #[arg(default_value = "backups")]
        to: PathBuf,
        /// Afterwards, delete all but this many of the newest backups in the folder.
        #[arg(long)]
        keep: Option<usize>,
    },
    /// Read a backup completely and check every byte of it.
    Verify { file: PathBuf },
    /// Bring back a backup. The server has to be stopped.
    Restore {
        /// The file, or "-" for the standard input (then with --yes).
        file: PathBuf,
        /// Throw away everything that is stored now.
        #[arg(long)]
        replace: bool,
        #[arg(long)]
        yes: bool,
    },
}

impl Ctx {
    pub async fn group(&self, name: &str) -> Res<GroupInfo> {
        match name.parse::<GroupId>() {
            Ok(id) => self.s.group(id).await,
            Err(_) => self.s.group_by_name(name).await,
        }.map_err(|_| format!("there is no group '{}'", clean(name)).into())
    }
    async fn channel(&self, name: &str) -> Res<relay_store::ChannelRow> {
        // Names need not be unique; ids are.
        let id = name.parse::<ChannelId>().ok();
        let mut v: Vec<_> = self.s.all_channels(if id.is_some() { "" } else { name }, 0, ALL).await?.items.into_iter().filter(|c| id.map_or(c.name == name, |i| c.id == i)).collect();
        match v.len() {
            1 => Ok(v.remove(0)),
            0 => Err(format!("there is no channel '{}'", clean(name)).into()),
            _ => Err(format!("there are several channels '{}'; use the id: {}", clean(name), v.iter().map(|c| c.id.to_string()).collect::<Vec<_>>().join(", ")).into()),
        }
    }
    /// The same change for many people, with one entry in the audit log.
    pub async fn change(&self, whom: &Whom, action: &AccountAction) -> Res<u64> {
        let n = self.s.act_on_accounts(whom, action, &self.s.system()?).await?;
        let target = match whom {
            Whom::Users(u) if u.len() <= 20 => u.iter().map(ToString::to_string).collect::<Vec<_>>().join(" "),
            _ => format!("{n} accounts"),
        };
        self.log("accounts.changed", &target, json!({ "action": action, "count": n })).await?;
        Ok(n)
    }
}

pub async fn group(c: &Ctx, cmd: GroupCmd) -> Res {
    match cmd {
        GroupCmd::List { search } => {
            let v = c.s.groups(&search, 0, ALL).await?.items;
            c.out.show(&v, || table(&["NAME", "MEMBERS", "DESCRIPTION"], v.iter().map(|g| vec![g.name.clone(), g.members.to_string(), g.description.clone()]).collect()))
        }
        GroupCmd::Create { name, description } => {
            let g = c.s.create_group(&name, &description).await?;
            c.log("group.created", &g.name, json!({})).await?;
            c.out.show(&g, || format!("Created the group {}.", clean(&g.name)))
        }
        GroupCmd::Edit { group, name, description } => {
            let g = c.group(&group).await?;
            let name = name.unwrap_or(g.name);
            c.s.update_group(g.id, &name, &description.unwrap_or(g.description)).await?;
            c.log("group.changed", &name, json!({ "id": g.id })).await?;
            c.out.done("The group was changed.")
        }
        GroupCmd::Delete { group, yes } => {
            let g = c.group(&group).await?;
            confirm(&format!("Delete the group {} with {} member(s)? They lose the access to teams and channels that they have only through it.", clean(&g.name), g.members), "yes", yes)?;
            c.s.delete_group(g.id, &c.s.system()?).await?;
            c.log("group.deleted", &g.name, json!({ "members": g.members })).await?;
            c.out.done("The group was deleted.")
        }
        GroupCmd::Members { group } => {
            let g = c.group(&group).await?;
            super::accounts(c, Filter { group: Some(g.id), ..Default::default() }).await
        }
        GroupCmd::Add { group, people } => {
            let g = c.group(&group).await?;
            let n = c.change(&Whom::Users(people.read(c).await?), &AccountAction::Join { group: g.id }).await?;
            c.out.done(&format!("{n} account(s) are in the group {}.", clean(&g.name)))
        }
        GroupCmd::Remove { group, people } => {
            let g = c.group(&group).await?;
            let n = c.change(&Whom::Users(people.read(c).await?), &AccountAction::Leave { group: g.id }).await?;
            c.out.done(&format!("{n} account(s) are no longer in the group {}.", clean(&g.name)))
        }
        GroupCmd::Link { group, team, role } => {
            let (g, t) = (c.group(&group).await?, c.team(&team).await?);
            c.s.link_team(t.id, g.id, Some(role), &c.s.system()?).await?;
            c.log("team.group", &t.id.to_string(), json!({ "group": g.name, "role": role })).await?;
            c.out.done(&format!("Everybody in {} is now {} in {}, also those who join later.", clean(&g.name), role.as_str(), clean(&t.name)))
        }
        GroupCmd::Unlink { group, team } => {
            let (g, t) = (c.group(&group).await?, c.team(&team).await?);
            c.s.link_team(t.id, g.id, None, &c.s.system()?).await?;
            c.log("team.group", &t.id.to_string(), json!({ "group": g.name, "role": null })).await?;
            c.out.done(&format!("{} no longer gives access to {}.", clean(&g.name), clean(&t.name)))
        }
    }
}

pub async fn channel(c: &Ctx, cmd: ChannelCmd) -> Res {
    let (name, m) = match cmd {
        ChannelCmd::List { search } => {
            let v = c.s.all_channels(&search, 0, ALL).await?.items;
            return c.out.show(&v, || table(&["NAME", "TEAM", "VISIBILITY", "LEVEL", "SERVER", "MEMBERS", "ADMINS", "EVENTS", "NEW MEMBERS", "ARCHIVED"], v.iter().map(|r| vec![r.name.clone(), r.team.clone().unwrap_or("-".into()), r.visibility.clone(), r.level.clone(), r.hub.clone(), r.members.to_string(), r.admins.to_string(), r.events.to_string(), yes_no(r.newcomers), yes_no(r.archived)]).collect()));
        }
        ChannelCmd::Delete { channel, yes } => {
            let r = c.channel(&channel).await?;
            confirm(&format!("Delete the channel {} with {} member(s) and all messages and files? This cannot be undone.", clean(&r.name), r.members), &clean(&r.name), yes)?;
            c.s.delete_channel(r.id).await?;
            c.log("channel.deleted", &r.id.to_string(), json!({ "name": r.name })).await?;
            return c.out.done("The channel was deleted. Its files follow within an hour. Backups still contain it until they expire.");
        }
        ChannelCmd::Archive { channel } => (channel, ManageChannel { archived: Some(true), ..Default::default() }),
        ChannelCmd::Restore { channel } => (channel, ManageChannel { archived: Some(false), ..Default::default() }),
        ChannelCmd::Newcomers { channel, state } => (channel, ManageChannel { newcomers: Some(state == "on"), ..Default::default() }),
        ChannelCmd::Admin { channel, username } => (channel, ManageChannel { admin: Some(c.user(&username).await?.info.user), ..Default::default() }),
    };
    let r = c.channel(&name).await?;
    c.s.manage_channel(r.id, &m, &c.s.system()?).await?;
    c.log("channel.managed", &r.id.to_string(), json!({ "archived": m.archived, "newcomers": m.newcomers, "admin": m.admin })).await?;
    c.out.done("The channel was changed.")
}

/// The value as JSON. Text needs no quotes, and groups can be named.
async fn value(c: &Ctx, key: &str, text: &str) -> Res<Value> {
    Ok(match key {
        "default_groups" => {
            let mut ids = vec![];
            for g in text.split(',').map(str::trim).filter(|g| !g.is_empty()) {
                ids.push(c.group(g).await?.id);
            }
            json!(ids)
        }
        "display_name" | "brand_color" | "registration" | "imprint_url" | "privacy_url" | "welcome_message" => text.into(),
        _ => serde_json::from_str(match text { "yes" | "on" => "true", "no" | "off" => "false", t => t }).unwrap_or(Value::String(text.into())),
    })
}

pub async fn settings(c: &Ctx, cmd: SettingsCmd) -> Res {
    let now = serde_json::to_value(&*c.s.settings())?;
    let keys: Vec<String> = now.as_object().into_iter().flatten().map(|(k, _)| k.clone()).collect();
    let (key, new) = match cmd {
        SettingsCmd::Logo { file } => {
            let read = |f: PathBuf| {
                let mut data = Vec::new();
                // One byte more than allowed is enough to see that it is too large.
                let from: Box<dyn Read> = if f.as_os_str() == "-" { Box::new(std::io::stdin()) } else { Box::new(std::fs::File::open(&f).map_err(|e| format!("{}: {e}", f.display()))?) };
                from.take(128 * 1024 + 1).read_to_end(&mut data).map_err(|e| format!("{}: {e}", f.display()))?;
                Ok::<_, String>(data)
            };
            let data = file.map(read).transpose()?;
            c.s.set_logo(data).await?;
            c.log("settings.changed", "server", json!({ "logo": c.s.logo().map(|l| l.hash.clone()) })).await?;
            return c.out.done("Saved. It applies at once.");
        }
        SettingsCmd::Show => {
            let effective = serde_json::to_value(c.s.settings().with(&c.cfg))?;
            let mut names = std::collections::HashMap::new();
            for g in c.s.settings().default_groups.iter() {
                names.insert(g.to_string(), c.s.group(*g).await.map_or("?".into(), |g| g.name));
            }
            let plain = |v: &Value| match v {
                Value::Null => "-".into(),
                Value::String(s) => s.clone(),
                Value::Bool(b) => yes_no(*b),
                Value::Array(a) if a.is_empty() => "-".into(),
                Value::Array(a) => a.iter().filter_map(|g| names.get(g.as_str()?).cloned()).collect::<Vec<_>>().join(", "),
                v => v.to_string(),
            };
            let own = |k: &str| !now[k].is_null() && now[k] != json!([]);
            return c.out.show(&json!({ "settings": now, "effective": effective }), || table(&["SETTING", "VALUE", "SET HERE"], keys.iter().map(|k| vec![k.clone(), plain(&effective[k]), yes_no(own(k))]).collect()));
        }
        SettingsCmd::Set { key, value: v } => { let v = value(c, &key, &v).await?; (key, v) }
        SettingsCmd::Reset { key } => { let v = if key == "default_groups" { json!([]) } else { Value::Null }; (key, v) }
    };
    if !keys.contains(&key) {
        return Err(format!("there is no setting '{}'; these exist: {}", clean(&key), keys.join(", ")).into());
    }
    let mut all = now;
    all[&key] = new.clone();
    let s: ServerSettings = serde_json::from_value(all).map_err(|e| format!("this value does not fit {key}: {e}"))?;
    c.s.change_settings(&s).await?;
    c.log("settings.changed", "server", json!({ key: new })).await?;
    c.out.done("Saved. It applies at once.")
}

pub async fn mail(c: &Ctx, cmd: MailCmd) -> Res {
    let MailCmd::Test { address, language } = cmd;
    let m = relay_server::mail::Mailer::new(&c.cfg)?.ok_or("no mail server is set up; set RELAY_SMTP_URL and RELAY_MAIL_FROM")?;
    m.test(&c.s.settings().with(&c.cfg).display_name.unwrap_or_default(), &Letter { address, language, name: "Admin".into() }).await.map_err(|e| format!("not sent: {e}"))?;
    c.out.done("The mail server accepted the message. Look whether it arrives.")
}

const ENDING: &str = "relaybackup";

fn sizes(s: &Summary) -> String {
    format!("{} rows and {} file(s), {:.1} MB, from {}", s.rows, s.files, s.bytes as f64 / 1e6, s.at.format("%Y-%m-%d %H:%M UTC"))
}
/// Only we may read it: metadata of everybody is in it, although encrypted.
async fn create_private(p: &Path) -> std::io::Result<tokio::fs::File> {
    let mut o = tokio::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    o.mode(0o600);
    o.open(p).await
}

pub async fn create_backup(c: &Ctx, to: PathBuf, keep: Option<usize>) -> Res {
    let stdout = to.as_os_str() == "-";
    let made;
    let mut path = None;
    if stdout {
        if std::io::stdout().is_terminal() {
            return Err("this would fill the screen with binary data; redirect the output into a file".into());
        }
        made = c.s.backup(&c.cfg.master_key, &c.cfg.data_dir, tokio::io::stdout()).await?;
    } else {
        tokio::fs::create_dir_all(&to).await?;
        let name = format!("relay-{}-{}.{ENDING}", c.cfg.server, chrono::Utc::now().format("%Y%m%dT%H%M%SZ"));
        let (part, done) = (to.join(format!("{name}.part")), to.join(name));
        let f = create_private(&part).await?;
        let r = async {
            let made = c.s.backup(&c.cfg.master_key, &c.cfg.data_dir, tokio::io::BufWriter::new(f)).await?;
            // Read it again: a backup that cannot be read is found now, not when it is needed.
            backup::verify(&c.cfg.master_key, tokio::fs::File::open(&part).await?).await?;
            tokio::fs::rename(&part, &done).await?;
            Ok::<_, relay_store::StoreError>(made)
        }.await;
        if r.is_err() {
            let _ = tokio::fs::remove_file(&part).await;
        }
        made = r?;
        path = Some(done);
    }
    c.s.set_setting("last_backup", Some(&json!({ "at": made.at, "bytes": made.bytes, "files": made.files }))).await?;
    c.log("backup.create", "", json!({ "rows": made.rows, "files": made.files, "bytes": made.bytes })).await?;
    if made.missing_files > 0 {
        eprintln!("Warning: {} attachment(s) are in the database but not on the disk.", made.missing_files);
    }
    let mut gone = 0;
    if let (Some(n), false) = (keep, stdout) {
        gone = remove_old(&to, &format!("relay-{}-", c.cfg.server), n.max(1)).await?;
    }
    if stdout {
        eprintln!("Backup: {}.", sizes(&made));
        return Ok(());
    }
    let file = path.map(|p| p.display().to_string()).unwrap_or_default();
    c.out.show(&json!({ "file": file, "summary": made, "removed": gone }), || format!("{file}\n{}. Checked by reading it again.{}\nThe master key is not in it. Keep that one somewhere else: without it, nobody can read this file.", sizes(&made), if gone > 0 { format!(" Removed {gone} old backup(s).") } else { String::new() }))
}
/// Touches only files with the names this program gives.
async fn remove_old(dir: &Path, start: &str, keep: usize) -> Res<usize> {
    let mut v = vec![];
    let mut d = tokio::fs::read_dir(dir).await?;
    while let Some(e) = d.next_entry().await? {
        let n = e.file_name().to_string_lossy().into_owned();
        let time = n.strip_prefix(start).and_then(|r| r.strip_suffix(&format!(".{ENDING}")));
        if time.is_some_and(|t| t.len() == 16 && t.chars().all(|c| c.is_ascii_digit() || c == 'T' || c == 'Z')) {
            v.push((n, e.path()));
        }
    }
    v.sort();
    let old = v.len().saturating_sub(keep);
    for (_, p) in v.drain(..old) {
        tokio::fs::remove_file(p).await?;
    }
    Ok(old)
}

async fn open(file: &Path) -> Res<Box<dyn tokio::io::AsyncRead + Unpin + Send>> {
    if file.as_os_str() == "-" {
        return Ok(Box::new(tokio::io::stdin()));
    }
    Ok(Box::new(tokio::fs::File::open(file).await.map_err(|e| format!("cannot open {}: {e}", file.display()))?))
}
/// These two run before the database is opened: it may not exist yet, or be in use.
pub async fn read_backup(out: &crate::Out, cfg: &Config, cmd: BackupCmd) -> Res {
    match cmd {
        BackupCmd::Create { .. } => unreachable!("needs the database"),
        BackupCmd::Verify { file } => {
            let s = backup::verify(&cfg.master_key, open(&file).await?).await?;
            out.show(&s, || format!("The backup of {} is complete and intact: {}.", clean(&s.server), sizes(&s)))
        }
        BackupCmd::Restore { file, replace, yes } => {
            if file.as_os_str() != "-" {
                let s = backup::verify(&cfg.master_key, open(&file).await?).await?;
                eprintln!("Backup of {}: {}.", clean(&s.server), sizes(&s));
            } else if !yes {
                return Err("reading from the standard input needs --yes".into());
            }
            confirm(&if replace { format!("Throw away everything that {} stores now and bring back this backup?", cfg.server) } else { "Bring back this backup?".into() }, "yes", yes)?;
            let s = backup::restore(&cfg.database_url, &cfg.master_key, &cfg.server, &cfg.data_dir, replace, open(&file).await?).await?;
            let store = Store::connect(&cfg.database_url, &cfg.master_key, &cfg.server).await?;
            store.audit(&crate::actor(), "backup.restore", "", json!({ "from": s.at, "rows": s.rows, "files": s.files })).await?;
            out.show(&s, || format!("Restored: {}. Start the server now.\nMessages sent after the backup are gone. Devices notice it and adapt on their own.", sizes(&s)))
        }
    }
}

pub async fn team_named(c: &Ctx, name: &str) -> Res<TeamRow> {
    c.s.all_teams("", 0, ALL).await?.items.into_iter().find(|t| t.name == name || t.id.to_string() == name).ok_or_else(|| format!("there is no team '{}'", clean(name)).into())
}
