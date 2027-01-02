//! Sends e-mail: codes and notices.
//!
//! An e-mail is a postcard. It never contains a message, a sender or the name of an encrypted
//! conversation, and nothing in it is loaded from elsewhere or tracks who reads it.

use crate::{Shared, texts::text};
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor, message::{Mailbox, Message, header}};
use relay_proto::NoteKind;
use relay_store::{CODE_MINUTES, Config, DueNotice, Letter};
use std::time::Duration;

pub struct Mailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    server: String,
}

/// Codes must not travel readable, so encryption is not optional, except on the same computer.
fn secure_url(url: &str) -> Result<String, String> {
    let rest = match url.split_once("://") {
        Some(("smtps", _)) => return Ok(url.into()),
        Some(("smtp", rest)) => rest,
        _ => return Err("RELAY_SMTP_URL starts with smtps:// or smtp://".into()),
    };
    let host = rest.split(['/', '?']).next().unwrap_or("").rsplit('@').next().unwrap_or("");
    let here = ["localhost", "127.0.0.1", "[::1]"].iter().any(|h| host == *h || host.strip_prefix(h).is_some_and(|p| p.starts_with(':')));
    match url.split_once("tls=") {
        Some((_, "required")) => Ok(url.into()),
        Some(_) => Err("RELAY_SMTP_URL: only tls=required is possible".into()),
        None if here => Ok(url.into()),
        None => Ok(format!("{url}{}tls=required", if url.contains('?') { "&" } else { "?" })),
    }
}

impl Mailer {
    pub fn new(cfg: &Config) -> Result<Option<Self>, String> {
        let Some(m) = &cfg.mail else { return Ok(None) };
        // The address of the mail server may contain a password: keep it out of error messages.
        let transport = AsyncSmtpTransport::<Tokio1Executor>::from_url(&secure_url(&m.url)?).map_err(|_| "RELAY_SMTP_URL is not a valid address of a mail server")?.timeout(Some(Duration::from_secs(20))).build();
        Ok(Some(Self { transport, from: m.from.parse().map_err(|e| format!("RELAY_MAIL_FROM: {e}"))?, server: cfg.server.clone() }))
    }

    /// `name` is what the organisation calls the server. It stands as the sender, unless
    /// RELAY_MAIL_FROM names one.
    async fn send(&self, name: &str, to: &Letter, subject: String, body: String) -> Result<(), String> {
        let end = text(&to.language, "mail.end", &[("server", &self.server)]);
        let hello = text(&to.language, "mail.hello", &[("name", &to.name)]);
        let m = Message::builder().from(Mailbox::new(self.from.name.clone().or_else(|| Some(name.to_owned())), self.from.email.clone())).to(Mailbox::new(None, to.address.parse().map_err(|_| "invalid address")?)).subject(subject)
            // Keeps absence notes from answering.
            .raw_header(header::HeaderValue::new(header::HeaderName::new_from_ascii_str("Auto-Submitted"), "auto-generated".into()))
            .header(header::ContentType::TEXT_PLAIN)
            .body(format!("{hello}\n\n{body}\n\n-- \n{end}\n")).map_err(|e| e.to_string())?;
        self.transport.send(m).await.map(|_| ()).map_err(|e| e.to_string())
    }

    /// `kind` is `address` or `password`.
    pub async fn code(&self, name: &str, to: &Letter, kind: &str, code: &str) -> Result<(), String> {
        let t = |k: &str| text(&to.language, &format!("mail.{kind}{k}"), &[("server", &self.server), ("code", code), ("minutes", &CODE_MINUTES.to_string())]);
        self.send(name, to, t("_subject"), t("")).await
    }
    /// Tells the owner of an account that something about it has changed.
    pub async fn note(&self, name: &str, to: &Letter, kind: NoteKind, detail: &str) -> Result<(), String> {
        let l = &to.language;
        let what = text(l, &format!("note.{}", kind.as_str()), &[("detail", detail)]);
        let v = [("server", self.server.as_str()), ("what", &what)];
        self.send(name, to, text(l, "mail.note_subject", &v), text(l, "mail.note", &v)).await
    }
    pub async fn test(&self, name: &str, to: &Letter) -> Result<(), String> {
        let t = |k: &str| text(&to.language, k, &[("server", &self.server)]);
        self.send(name, to, t("mail.test_subject"), t("mail.test")).await
    }
    pub async fn notice(&self, name: &str, d: &DueNotice) -> Result<(), String> {
        let l = &d.to.language;
        let mut lines: Vec<String> = d.items.iter().filter_map(|(name, n)| Some(text(l, "mail.news_channel", &[("name", name.as_ref()?), ("count", &n.to_string())]))).collect();
        let hidden: Vec<i64> = d.items.iter().filter(|i| i.0.is_none()).map(|i| i.1).collect();
        if !hidden.is_empty() {
            lines.push(text(l, "mail.news_encrypted", &[("chats", &hidden.len().to_string()), ("count", &hidden.iter().sum::<i64>().to_string())]));
        }
        let body = if d.brief { text(l, "mail.news_brief", &[("server", &self.server)]) } else { text(l, "mail.news", &[("server", &self.server), ("list", &lines.join("\n"))]) };
        self.send(name, &d.to, text(l, "mail.news_subject", &[("server", &self.server)]), body).await
    }
}

/// Sends all notices that are due.
pub async fn send_notices(app: &Shared) {
    let Some(mail) = app.mail.as_ref().filter(|_| app.email_notices()) else { return };
    let due = match app.store.due_notices().await {
        Ok(d) => d,
        Err(e) => return tracing::error!(error = %e, "notices not prepared"),
    };
    for d in due {
        if let Err(e) = mail.notice(&app.name(), &d).await {
            tracing::warn!(error = %e, "notice not sent; will retry");
            if let Err(e) = app.store.undo_notice(&d).await {
                tracing::error!(error = %e, "notice lost");
            }
        }
    }
}

/// Writes down a change for the owner of the account, on all devices and by e-mail.
/// `to`: the address, if it is no longer the one in the account.
pub async fn tell_owner(app: &Shared, user: uuid::Uuid, kind: NoteKind, detail: &str, device: Option<relay_proto::DeviceId>, to: Option<Letter>) {
    if let Err(e) = app.store.note(user, kind, detail, device).await { return tracing::error!(error = %e, "note lost"); }
    let (app, detail) = (app.clone(), detail.to_owned());
    tokio::spawn(async move {
        let Some(mail) = app.mail.as_ref() else { return };
        let to = match to { Some(t) => Some(t), None => app.store.letter_to(user).await.unwrap_or_default() };
        if let Some(t) = to && let Err(e) = mail.note(&app.name(), &t, kind, &detail).await { tracing::warn!(error = %e, "note not sent") }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_servers_are_reached_encrypted() {
        assert_eq!(secure_url("smtp://u:p@mail.example.org:587").unwrap(), "smtp://u:p@mail.example.org:587?tls=required");
        assert_eq!(secure_url("smtps://mail.example.org").unwrap(), "smtps://mail.example.org");
        assert_eq!(secure_url("smtp://127.0.0.1:2525").unwrap(), "smtp://127.0.0.1:2525");
        assert!(secure_url("smtp://localhost.evil.org").unwrap().ends_with("tls=required"));
        assert!(secure_url("smtp://mail.example.org?tls=opportunistic").is_err());
        assert!(secure_url("http://mail.example.org").is_err());
    }
}
