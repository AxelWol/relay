//! `relay-admin`: everything an administrator does, from a terminal on the server.
//!
//! It works directly on the database with the settings of the server (`RELAY_*`), so there is no
//! administration interface that somebody could attack over the network. It cannot read encrypted
//! messages, because the server cannot either.

use base64::{Engine, engine::general_purpose::STANDARD};
use clap::{Parser, Subcommand};
use relay_crypto::{Key, recovery, suite::Suite, vault::{self, RecoveryCode}};
use relay_federation::{ServerKey, fingerprint};
use relay_proto::*;
use relay_store::{Config, Store, User};
use serde::Serialize;
use serde_json::{Value, json};
use std::{error::Error, io::{BufRead, IsTerminal, Write}, path::PathBuf, process::ExitCode};

type Res<T = ()> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Parser)]
#[command(name = "relay-admin", version, about = "Administers a Relay server. Uses the same RELAY_* settings as the server.")]
struct Cli {
    /// Print results as JSON for scripts.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Print a new random master key (needs no database). Keep a copy in a safe place.
    MasterKey,
    /// Check settings, database, encryption profile and audit log.
    Doctor,
    /// Show how much is stored.
    Stats,
    /// Create an invitation. The first administrator starts with: invite --role admin
    Invite {
        #[arg(long, default_value = "member")]
        role: ServerRole,
        /// Team to join, by name.
        #[arg(long)]
        team: Option<String>,
        #[arg(long, default_value_t = 1)]
        uses: i32,
        #[arg(long, default_value_t = 7)]
        days: i32,
    },
    /// People and bots.
    #[command(subcommand)]
    User(UserCmd),
    /// Teams.
    #[command(subcommand)]
    Team(TeamCmd),
    /// List channels: names, levels and sizes. Contents are never shown.
    Channels,
    /// Connections to other Relay servers.
    #[command(subcommand)]
    Peer(PeerCmd),
    /// Plugins (WebAssembly files).
    #[command(subcommand)]
    Plugin(PluginCmd),
    /// Messages that people reported.
    #[command(subcommand)]
    Report(ReportCmd),
    /// The tamper-evident record of administrative actions.
    #[command(subcommand)]
    Audit(AuditCmd),
    /// Data protection requests (GDPR articles 15, 17 and 20).
    #[command(subcommand)]
    Privacy(PrivacyCmd),
    /// Optional recovery of accounts by the organisation. Off by default.
    #[command(subcommand)]
    Recovery(RecoveryCmd),
    /// Delete what has expired. The server also does this every hour.
    Cleanup,
}
#[derive(Subcommand)]
enum UserCmd {
    List { #[arg(default_value = "")] search: String },
    /// Change the role: member, admin, guest or bot.
    Role { username: String, role: ServerRole },
    /// Block an account and end all its sessions.
    Block { username: String },
    Unblock { username: String },
    /// End all sessions, for example after a laptop was stolen.
    SignOut { username: String },
    /// Remove the second factor of somebody who lost their phone. Check who is asking first!
    ResetTotp { username: String },
}
#[derive(Subcommand)]
enum TeamCmd {
    List,
    Create { name: String, #[arg(long, default_value = "")] description: String },
    Members { team: String },
    /// Add somebody or change the role (reader, member, admin).
    Add { team: String, username: String, #[arg(long, default_value = "member")] role: Role },
    /// Remove somebody from the team and all its channels.
    Remove { team: String, username: String },
}
#[derive(Subcommand)]
enum PeerCmd {
    /// Show this server's fingerprint for the administrators of other servers.
    Identity,
    List,
    /// Connect to another server. Compare the fingerprint with its administrator by phone.
    Add {
        /// Address, for example https://chat.example.org
        url: String,
        /// Fingerprint you were told; without it you are asked.
        #[arg(long)]
        fingerprint: Option<String>,
    },
    /// Stop exchanging messages with a server.
    Disable { server: String },
    Enable { server: String },
}
#[derive(Subcommand)]
enum PluginCmd {
    List,
    /// Check and install a plugin. It stays off until you enable it.
    Install { file: PathBuf },
    Enable { name: String },
    Disable { name: String },
    Remove { name: String },
}
#[derive(Subcommand)]
enum ReportCmd {
    List,
    Resolve { id: uuid::Uuid },
}
#[derive(Subcommand)]
enum AuditCmd {
    Show { #[arg(long, default_value_t = 50)] limit: i64 },
    /// Check that no entry was changed or removed.
    Verify,
}
#[derive(Subcommand)]
enum PrivacyCmd {
    /// Everything stored about somebody, as JSON.
    Export { username: String },
    /// Erase an account for good.
    Erase {
        username: String,
        /// Keep the messages under a pseudonym instead of erasing them.
        #[arg(long)]
        keep_messages: bool,
        /// Do not ask.
        #[arg(long)]
        yes: bool,
    },
}
#[derive(Subcommand)]
enum RecoveryCmd {
    Status,
    /// Create the recovery key and print one part per administrator. Nobody can recover alone.
    Setup {
        #[arg(long, default_value_t = 3)]
        shares: u8,
        #[arg(long, default_value_t = 2)]
        threshold: u8,
        #[arg(long)]
        yes: bool,
    },
    /// Give somebody access again. Asks the administrators for their parts.
    Recover { username: String },
    /// Switch recovery off and delete the sealed copies of all account keys.
    Disable { #[arg(long)] yes: bool },
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::FAILURE
        }
    }
}

struct Out(bool);
impl Out {
    /// `lines` for people, `v` for scripts.
    fn show(&self, v: &impl Serialize, lines: impl FnOnce() -> String) -> Res {
        if self.0 {
            println!("{}", serde_json::to_string_pretty(v)?);
        } else {
            println!("{}", lines().trim_end());
        }
        Ok(())
    }
    fn done(&self, text: &str) -> Res {
        self.show(&json!({ "ok": true }), || text.into())
    }
}

/// Stored text may come from other people. Control characters could forge terminal output.
fn clean(s: &str) -> String {
    s.chars().map(|c| if c.is_control() || matches!(c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2066..=0x2069) { '\u{FFFD}' } else { c }).collect()
}
fn table(head: &[&str], rows: Vec<Vec<String>>) -> String {
    if rows.is_empty() {
        return "Nothing found.".into();
    }
    let rows: Vec<Vec<String>> = std::iter::once(head.iter().map(|h| (*h).to_owned()).collect()).chain(rows.into_iter().map(|r| r.iter().map(|c| clean(c)).collect())).collect();
    let width: Vec<usize> = (0..head.len()).map(|i| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0)).collect();
    rows.iter().map(|r| r.iter().zip(&width).map(|(c, w)| format!("{c}{}", " ".repeat(w - c.chars().count()))).collect::<Vec<_>>().join("  ").trim_end().to_owned() + "\n").collect()
}
fn yes_no(b: bool) -> String {
    if b { "yes" } else { "no" }.into()
}

/// Reads a line, without showing it when it is secret.
fn ask(prompt: &str, secret: bool) -> Res<String> {
    let s = if std::io::stdin().is_terminal() {
        if secret {
            rpassword::prompt_password(prompt)?
        } else {
            eprint!("{prompt}");
            std::io::stderr().flush()?;
            read_line()?
        }
    } else {
        read_line()?
    };
    Ok(s.trim().to_owned())
}
fn read_line() -> Res<String> {
    let mut s = String::new();
    if std::io::stdin().lock().read_line(&mut s)? == 0 {
        return Err("an answer is needed".into());
    }
    Ok(s)
}
fn confirm(question: &str, expected: &str, yes: bool) -> Res {
    if yes || ask(&format!("{question}\nType '{expected}' to continue: "), false)? == expected {
        return Ok(());
    }
    Err("nothing was changed".into())
}

/// The operating system account that ran the command, for the audit log.
fn actor() -> String {
    let who = ["RELAY_ADMIN_NAME", "SUDO_USER", "USER", "USERNAME"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()));
    format!("cli:{}", who.map_or("unknown".into(), |w| clean(&w).chars().take(60).collect::<String>()))
}

struct Ctx {
    s: Store,
    cfg: Config,
    out: Out,
    who: String,
}
impl Ctx {
    async fn log(&self, action: &str, target: &str, detail: Value) -> Res {
        Ok(self.s.audit(&self.who, action, target, detail).await?)
    }
    /// Accepts `anna` as well as `@anna:example.org`.
    async fn user(&self, name: &str) -> Res<User> {
        let name = name.trim_start_matches('@');
        let name = name.strip_suffix(&format!(":{}", self.s.server)).unwrap_or(name);
        self.s.user(name).await.map_err(|_| format!("there is no account '{}' on this server", clean(name)).into())
    }
    async fn team(&self, name: &str) -> Res<TeamInfo> {
        self.s.all_teams().await?.into_iter().map(|t| t.0).find(|t| t.name == name || t.id.to_string() == name)
            .ok_or_else(|| format!("there is no team '{}'", clean(name)).into())
    }
}

async fn run(cli: Cli) -> Res {
    let out = Out(cli.json);
    if matches!(cli.cmd, Cmd::MasterKey) {
        let k = STANDARD.encode(Key::generate().as_bytes());
        return out.show(&json!({ "master_key": k }), || k.clone());
    }
    let cfg = Config::from_env()?;
    let s = Store::connect(&cfg.database_url, &cfg.master_key, &cfg.server).await.map_err(|e| format!("cannot open the database: {e}"))?;
    cfg.check_profile(&s).await?;
    let c = Ctx { s, cfg, out, who: actor() };
    match cli.cmd {
        Cmd::MasterKey => unreachable!("handled above"),
        Cmd::Doctor => doctor(&c).await,
        Cmd::Stats => {
            let s = c.s.stats().await?;
            c.out.show(&s, || format!("People: {}\nTeams: {}\nChannels: {} ({} encrypted)\nEvents: {}\nFiles: {} ({} MB)\nConnected servers: {}", s.users, s.teams, s.channels, s.encrypted_channels, s.events, s.files, s.file_bytes / 1_000_000, s.peers))
        }
        Cmd::Invite { role, team, uses, days } => {
            let team = match team { Some(t) => Some(c.team(&t).await?), None => None };
            let (token, until) = c.s.create_invite(&c.who, role, team.as_ref().map(|t| t.id), uses, days).await?;
            c.log("invite.create", role.as_str(), json!({ "uses": uses, "days": days, "team": team.as_ref().map(|t| t.id) })).await?;
            // After '#', so that the code never reaches a web server log.
            let link = format!("https://{}/#invite={token}", c.cfg.server);
            c.out.show(&json!({ "invite": token, "link": link, "expires_at": until }), || format!("{link}\n\nCode: {token}\nValid until {}, {uses} use(s). Whoever has it can create an account with the role {}.", until.format("%Y-%m-%d %H:%M UTC"), role.as_str()))
        }
        Cmd::User(u) => user(&c, u).await,
        Cmd::Team(t) => team(&c, t).await,
        Cmd::Channels => {
            let v = c.s.all_channels().await?;
            c.out.show(&v, || table(&["NAME", "KIND", "TEAM", "VISIBILITY", "LEVEL", "HUB", "MEMBERS", "EVENTS"], v.iter().map(|r| vec![if r.name.is_empty() { "-".into() } else { r.name.clone() }, r.kind.clone(), r.team.clone().unwrap_or("-".into()), r.visibility.clone(), r.level.clone(), r.hub.clone(), r.members.to_string(), r.events.to_string()]).collect()))
        }
        Cmd::Peer(p) => peer(&c, p).await,
        Cmd::Plugin(p) => plugin(&c, p).await,
        Cmd::Report(ReportCmd::List) => {
            let v = c.s.open_reports().await?;
            c.out.show(&v, || table(&["ID", "WHEN", "BY", "REASON", "TEXT"], v.iter().map(|r| vec![r.id.to_string(), r.created_at.format("%Y-%m-%d %H:%M").to_string(), r.reporter.clone(), r.reason.clone(), r.excerpt.clone().unwrap_or("(not shared)".into())]).collect()))
        }
        Cmd::Report(ReportCmd::Resolve { id }) => {
            c.s.resolve_report(id).await?;
            c.log("report.resolve", &id.to_string(), json!({})).await?;
            c.out.done("The report is closed.")
        }
        Cmd::Audit(AuditCmd::Show { limit }) => {
            let v = c.s.audit_log(limit).await?;
            c.out.show(&v, || table(&["#", "WHEN (UTC)", "WHO", "ACTION", "TARGET", "DETAIL"], v.iter().map(|e| vec![e.id.to_string(), e.at.format("%Y-%m-%d %H:%M:%S").to_string(), e.actor.clone(), e.action.clone(), e.target.clone(), e.detail.to_string()]).collect()))
        }
        Cmd::Audit(AuditCmd::Verify) => match c.s.verify_audit().await? {
            Ok(n) => c.out.show(&json!({ "ok": true, "entries": n }), || format!("All {n} entries are intact.")),
            Err(id) => Err(format!("the audit log was changed at or before entry {id}").into()),
        },
        Cmd::Privacy(p) => privacy(&c, p).await,
        Cmd::Recovery(r) => org_recovery(&c, r).await,
        Cmd::Cleanup => {
            let r = c.s.cleanup(c.cfg.audit_days).await?;
            c.out.show(&r, || format!("Removed: {} expired messages, {} old key changes, {} unused files, {} sessions, {} audit entries.", r.expired_messages, r.old_commits, r.orphan_files, r.sessions, r.audit_entries))
        }
    }
}

async fn doctor(c: &Ctx) -> Res {
    let mut checks: Vec<(&str, bool, String)> = vec![("Database", c.s.ping().await.is_ok(), "reachable, tables up to date".into())];
    checks.push(("Encryption profile", true, c.cfg.profile.as_str().into()));
    let audit = c.s.verify_audit().await?;
    checks.push(("Audit log", audit.is_ok(), match audit { Ok(n) => format!("{n} entries, intact"), Err(n) => format!("changed at entry {n}") }));
    let admins = c.s.users("", 100_000).await?.iter().filter(|u| u.info.role == ServerRole::Admin && !u.info.deactivated).count();
    checks.push(("Administrators", admins > 0, if admins == 0 { "none yet; run: relay-admin invite --role admin".into() } else { admins.to_string() }));
    checks.push(("Imprint and privacy notice", c.cfg.imprint_url.is_some() && c.cfg.privacy_url.is_some(), if c.cfg.imprint_url.is_some() && c.cfg.privacy_url.is_some() { "set" } else { "set RELAY_IMPRINT_URL and RELAY_PRIVACY_URL" }.into()));
    checks.push(("Registration", true, if c.cfg.open_registration { "OPEN to everybody" } else { "by invitation" }.into()));
    let bad: Vec<_> = c.s.peers().await?.into_iter().filter(|p| p.enabled && p.last_error.is_some()).map(|p| p.server).collect();
    checks.push(("Connected servers", bad.is_empty(), if bad.is_empty() { "no problems".into() } else { format!("problems with {}", bad.join(", ")) }));
    let v: Vec<_> = checks.iter().map(|(n, ok, t)| json!({ "check": n, "ok": ok, "detail": t })).collect();
    c.out.show(&v, || checks.iter().map(|(n, ok, t)| format!("[{}] {n}: {t}\n", if *ok { "ok" } else { "!!" })).collect())
}

async fn user(c: &Ctx, cmd: UserCmd) -> Res {
    match cmd {
        UserCmd::List { search } => {
            let v: Vec<UserInfo> = c.s.users(&search, 100_000).await?.into_iter().map(|u| u.info).collect();
            c.out.show(&v, || table(&["USER", "NAME", "ROLE", "BLOCKED"], v.iter().map(|u| vec![u.user.to_string(), u.display_name.clone(), u.role.as_str().into(), yes_no(u.deactivated)]).collect()))
        }
        UserCmd::Role { username, role } => {
            let u = c.user(&username).await?;
            c.s.set_role(u.info.user.name(), role).await?;
            c.log("user.role", &u.id.to_string(), json!({ "from": u.info.role, "to": role })).await?;
            c.out.done(&format!("{} is now {}.", u.info.user, role.as_str()))
        }
        UserCmd::Block { username } => {
            let u = c.user(&username).await?;
            c.s.set_deactivated(u.info.user.name(), true).await?;
            c.log("user.block", &u.id.to_string(), json!({})).await?;
            c.out.done(&format!("{} is blocked and signed out everywhere.", u.info.user))
        }
        UserCmd::Unblock { username } => {
            let u = c.user(&username).await?;
            c.s.set_deactivated(u.info.user.name(), false).await?;
            c.log("user.unblock", &u.id.to_string(), json!({})).await?;
            c.out.done(&format!("{} can sign in again.", u.info.user))
        }
        UserCmd::SignOut { username } => {
            let u = c.user(&username).await?;
            let n = c.s.end_all_sessions(u.id).await?;
            c.log("user.sign_out", &u.id.to_string(), json!({ "sessions": n })).await?;
            c.out.done(&format!("Ended {n} session(s) of {}.", u.info.user))
        }
        UserCmd::ResetTotp { username } => {
            let u = c.user(&username).await?;
            c.s.disable_totp(u.id).await?;
            c.log("user.reset_totp", &u.id.to_string(), json!({})).await?;
            c.out.done(&format!("{} can sign in without the second factor. The password is still needed.", u.info.user))
        }
    }
}

async fn team(c: &Ctx, cmd: TeamCmd) -> Res {
    match cmd {
        TeamCmd::List => {
            let v = c.s.all_teams().await?;
            let j: Vec<_> = v.iter().map(|(t, n)| json!({ "id": t.id, "name": t.name, "description": t.description, "members": n })).collect();
            c.out.show(&j, || table(&["NAME", "MEMBERS", "DESCRIPTION"], v.iter().map(|(t, n)| vec![t.name.clone(), n.to_string(), t.description.clone()]).collect()))
        }
        TeamCmd::Create { name, description } => {
            let t = c.s.create_team(&CreateTeam { name, description }, None).await?;
            c.log("team.create", &t.id.to_string(), json!({ "name": t.name })).await?;
            c.out.show(&t, || format!("Created the team {}.", clean(&t.name)))
        }
        TeamCmd::Members { team } => {
            let v = c.s.team_members(c.team(&team).await?.id).await?;
            c.out.show(&v, || table(&["USER", "NAME", "ROLE"], v.iter().map(|m| vec![m.user.to_string(), m.display_name.clone(), m.role.as_str().into()]).collect()))
        }
        TeamCmd::Add { team, username, role } => {
            let (t, u) = (c.team(&team).await?, c.user(&username).await?);
            c.s.set_team_member(t.id, u.info.user.name(), Some(role)).await?;
            c.log("team.member", &t.id.to_string(), json!({ "user": u.id, "role": role })).await?;
            c.out.done(&format!("{} is {} in {}.", u.info.user, role.as_str(), clean(&t.name)))
        }
        TeamCmd::Remove { team, username } => {
            let (t, u) = (c.team(&team).await?, c.user(&username).await?);
            c.s.set_team_member(t.id, u.info.user.name(), None).await?;
            c.log("team.member", &t.id.to_string(), json!({ "user": u.id, "role": null })).await?;
            c.out.done(&format!("{} left {} and its channels.", u.info.user, clean(&t.name)))
        }
    }
}

async fn peer(c: &Ctx, cmd: PeerCmd) -> Res {
    let key = ServerKey::derive(&c.cfg.master_key);
    match cmd {
        PeerCmd::Identity => {
            let f = fingerprint(&key.public());
            c.out.show(&json!({ "server": c.s.server, "fingerprint": f }), || format!("Server: {}\nFingerprint: {f}", c.s.server))
        }
        PeerCmd::List => {
            let v = c.s.peers().await?;
            let j: Vec<_> = v.iter().map(|p| json!({ "server": p.server, "url": p.url, "enabled": p.enabled, "fingerprint": fingerprint(&p.public_key), "last_ok": p.last_ok, "last_error": p.last_error })).collect();
            c.out.show(&j, || table(&["SERVER", "ADDRESS", "ON", "LAST CONTACT", "PROBLEM", "FINGERPRINT"], v.iter().map(|p| vec![p.server.clone(), p.url.clone(), yes_no(p.enabled), p.last_ok.map_or("never".into(), |t| t.format("%Y-%m-%d %H:%M").to_string()), p.last_error.clone().unwrap_or("-".into()), fingerprint(&p.public_key)]).collect()))
        }
        PeerCmd::Add { url, fingerprint: told } => {
            let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"].iter().any(|l| url.strip_prefix(l).is_some_and(|r| r.is_empty() || r.starts_with(':')));
            if !url.starts_with("https://") && !local {
                return Err("the address must start with https://".into());
            }
            let mine = fingerprint(&key.public());
            let i = relay_federation::Client::new(key, &c.s.server).info(&url).await?;
            let f = fingerprint(&i.federation_key.0);
            let plain = |s: &str| s.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_lowercase();
            if i.crypto_profile != c.cfg.profile {
                eprintln!("Warning: {} uses the encryption profile {}, this server {}. Encrypted channels between the two will not work.", clean(&i.server), i.crypto_profile.as_str(), c.cfg.profile.as_str());
            }
            match told {
                Some(t) if plain(&t) == plain(&f) => {}
                Some(_) => return Err(format!("the fingerprint does not match; {} shows {f}. Do not connect.", clean(&i.server)).into()),
                None => {
                    eprintln!("Server: {}\nIts fingerprint:  {f}\nOur fingerprint:  {mine}\n\nCall the other administrator and compare both.", clean(&i.server));
                    confirm("Are both fingerprints the same?", "yes", false)?;
                }
            }
            c.s.add_peer(&i.server, &url, &i.federation_key.0).await?;
            c.log("peer.add", &i.server, json!({ "url": url, "fingerprint": f })).await?;
            c.out.done(&format!("Connected to {}. The other administrator has to add this server, too.", i.server))
        }
        PeerCmd::Disable { server } => {
            c.s.set_peer_enabled(&server, false).await?;
            c.log("peer.disable", &server, json!({})).await?;
            c.out.done("Messages are no longer exchanged. Copies that were sent before stay there.")
        }
        PeerCmd::Enable { server } => {
            c.s.set_peer_enabled(&server, true).await?;
            c.log("peer.enable", &server, json!({})).await?;
            c.out.done("Messages are exchanged again.")
        }
    }
}

async fn plugin(c: &Ctx, cmd: PluginCmd) -> Res {
    match cmd {
        PluginCmd::List => {
            let v = c.s.plugins().await?;
            let j: Vec<_> = v.iter().map(|p| json!({ "manifest": p.manifest, "enabled": p.enabled })).collect();
            let get = |p: &Value, k: &str| p[k].as_str().unwrap_or_default().to_owned();
            c.out.show(&j, || table(&["NAME", "VERSION", "ON", "READS OPEN CHANNELS", "DESCRIPTION"], v.iter().map(|p| vec![p.name.clone(), get(&p.manifest, "version"), yes_no(p.enabled), yes_no(p.manifest["reads_messages"] == true), get(&p.manifest, "description")]).collect()))
        }
        PluginCmd::Install { file } => {
            let wasm = tokio::fs::read(&file).await.map_err(|e| format!("cannot read {}: {e}", file.display()))?;
            let p = relay_plugin_host::Plugin::load(&wasm)?;
            let m = serde_json::to_value(&p.manifest)?;
            c.s.put_plugin(&p.manifest.name, &m, &wasm).await?;
            c.log("plugin.install", &p.manifest.name, json!({ "version": p.manifest.version })).await?;
            c.out.show(&m, || format!("Installed {} {}. It is off.\n{}\nCommands: {}\n{}\nTurn it on with: relay-admin plugin enable {}",
                clean(&p.manifest.name), clean(&p.manifest.version), clean(&p.manifest.description),
                p.manifest.commands.iter().map(|x| format!("/{}", clean(&x.name))).collect::<Vec<_>>().join(", "),
                if p.manifest.reads_messages { "It receives ALL messages of open channels." } else { "It receives only its own commands." }, clean(&p.manifest.name)))
        }
        PluginCmd::Enable { name } => {
            c.s.set_plugin_enabled(&name, true).await?;
            c.log("plugin.enable", &name, json!({})).await?;
            c.out.done(&format!("{name} is on."))
        }
        PluginCmd::Disable { name } => {
            c.s.set_plugin_enabled(&name, false).await?;
            c.log("plugin.disable", &name, json!({})).await?;
            c.out.done(&format!("{name} is off."))
        }
        PluginCmd::Remove { name } => {
            c.s.remove_plugin(&name).await?;
            c.log("plugin.remove", &name, json!({})).await?;
            c.out.done(&format!("{name} and its data were removed."))
        }
    }
}

async fn privacy(c: &Ctx, cmd: PrivacyCmd) -> Res {
    match cmd {
        PrivacyCmd::Export { username } => {
            let u = c.user(&username).await?;
            let v = c.s.export_user(&u).await?;
            c.log("privacy.export", &u.id.to_string(), json!({})).await?;
            println!("{}", serde_json::to_string_pretty(&v)?);
            Ok(())
        }
        PrivacyCmd::Erase { username, keep_messages, yes } => {
            let u = c.user(&username).await?;
            let what = if keep_messages { "The messages stay under a pseudonym." } else { "All messages and files of this person are erased, too." };
            confirm(&format!("Erase {} for good? {what} This cannot be undone.", u.info.user), u.info.user.name(), yes)?;
            c.s.erase_user(u.info.user.name(), !keep_messages).await?;
            c.log("privacy.erase", &u.id.to_string(), json!({ "messages": !keep_messages })).await?;
            c.out.done("The account was erased. Backups still contain it until they expire.")
        }
    }
}

async fn org_recovery(c: &Ctx, cmd: RecoveryCmd) -> Res {
    let suite = Suite(c.cfg.profile);
    let have: Option<OrgRecoveryInfo> = c.s.setting("org_recovery").await?;
    match cmd {
        RecoveryCmd::Status => c.out.show(&have, || match &have {
            None => "Off. Nobody can recover accounts for others.".into(),
            Some(i) => format!("On. {} of {} administrators are needed. Everybody who agreed sees a permanent notice.", i.threshold, i.shares),
        }),
        RecoveryCmd::Setup { shares, threshold, yes } => {
            if have.is_some() {
                return Err("recovery is on already; a new key needs: relay-admin recovery disable".into());
            }
            confirm("With this, administrators can together open the accounts and read the messages of everybody who agrees. Involve the works council and your data protection officer first.", "yes", yes)?;
            let (public_key, parts) = recovery::setup(suite, threshold, shares)?;
            c.s.set_setting("org_recovery", Some(&OrgRecoveryInfo { public_key, threshold, shares })).await?;
            c.log("recovery.setup", "", json!({ "threshold": threshold, "shares": shares })).await?;
            let parts: Vec<String> = parts.iter().map(ToString::to_string).collect();
            c.out.show(&json!({ "shares": parts }), || format!("Give each part to a different person. They are shown only once and stored nowhere.\n\n{}\n\nAny {threshold} of them are enough. People are asked for their consent the next time they use Relay.", parts.join("\n\n")))
        }
        RecoveryCmd::Recover { username } => {
            let info = have.ok_or("recovery is off")?;
            let u = c.user(&username).await?;
            let sealed = c.s.org_recovery_blob(u.id).await?.ok_or_else(|| format!("{} did not agree to recovery; only their own recovery code helps", u.info.user))?;
            let mut parts = vec![];
            for i in 1..=info.threshold {
                parts.push(ask(&format!("Part of administrator {i} (not shown): "), true)?.parse::<recovery::Share>()?);
            }
            let key = recovery::open_with_shares(suite, &parts, &u.info.user, &sealed)?;
            let code = RecoveryCode::generate();
            let cred = vault::new_credential(&u.info.user, &key, CredentialKind::RecoveryCode, "", code.secret(), None)?;
            c.s.replace_recovery_code(u.id, &cred).await?;
            let used: Vec<u8> = parts.iter().map(|p| p.index).collect();
            c.log("recovery.recover", &u.id.to_string(), json!({ "shares": used })).await?;
            let code = code.to_string();
            c.out.show(&json!({ "recovery_code": code }), || format!("New recovery code for {}:\n\n    {code}\n\nHand it over in person. All devices were signed out and the second factor is off. They sign in with this code and then choose a new password.", u.info.user))
        }
        RecoveryCmd::Disable { yes } => {
            confirm("Without recovery, people who lose their password and recovery code lose their messages.", "yes", yes)?;
            c.s.set_setting::<OrgRecoveryInfo>("org_recovery", None).await?;
            c.s.clear_org_recovery().await?;
            c.log("recovery.disable", "", json!({})).await?;
            c.out.done("Recovery is off and the sealed keys are deleted.")
        }
    }
}
