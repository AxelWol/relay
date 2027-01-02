//! Names and profile pictures, here and on connected servers.

use crate::*;
use relay_proto::*;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use uuid::Uuid;

/// Apps send small squares; this leaves room for a detailed one.
const MAX_BYTES: usize = 128 * 1024;

pub(crate) fn hash(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}
/// Browsers must never take a profile picture for a page or a script, so only pictures get in.
pub fn image_type(data: &[u8]) -> Option<&'static str> {
    match data {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

impl Store {
    pub async fn set_display_name(&self, user: &User, name: &str) -> Result<()> {
        let name = clean_name(name).ok_or_else(|| StoreError::invalid("the name is empty or too long"))?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("UPDATE users SET display_name = $2 WHERE id = $1").bind(user.id).bind(&name).execute(&mut *tx).await?;
        self.spread_profile(&mut tx, user).await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn set_avatar(&self, user: &User, a: &SetAvatar) -> Result<()> {
        let member = user.info.user.to_string();
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM avatars WHERE member = $1").bind(&member).execute(&mut *tx).await?;
        let avatar = match a {
            SetAvatar::None => None,
            SetAvatar::Drawn { seed } => Some(Avatar::Drawn(seed.clone())),
            SetAvatar::Image { data } => {
                if data.0.len() > MAX_BYTES || image_type(&data.0).is_none() {
                    return Err(StoreError::invalid("a profile picture is a PNG, JPEG or WebP image of at most 128 KB"));
                }
                let hash = hash(&data.0);
                sqlx::query("INSERT INTO avatars (member,hash,data) VALUES ($1,$2,$3)").bind(&member).bind(&hash).bind(&data.0).execute(&mut *tx).await?;
                Some(Avatar::Image(hash))
            }
        };
        let avatar = avatar.map(|a| a.to_string());
        // Reading it again also checks a seed that somebody made up.
        if avatar.as_ref().is_some_and(|a| a.parse::<Avatar>().is_err()) {
            return Err(StoreError::invalid("invalid profile picture"));
        }
        sqlx::query("UPDATE users SET avatar = $2 WHERE id = $1").bind(user.id).bind(&avatar).execute(&mut *tx).await?;
        self.spread_profile(&mut tx, user).await?;
        tx.commit().await?;
        Ok(())
    }
    /// Carries name and picture into the channels of the person, and notes which other servers have
    /// to hear about it.
    pub(crate) async fn spread_profile(&self, c: &mut PgConnection, user: &User) -> Result<()> {
        let member = user.info.user.to_string();
        let ch: Vec<Uuid> = sqlx::query_scalar("UPDATE channel_members m SET display_name = u.display_name, avatar = u.avatar FROM users u WHERE u.id = $1 AND m.member = $2 RETURNING m.channel_id")
            .bind(user.id).bind(&member).fetch_all(&mut *c).await?;
        sqlx::query("INSERT INTO profile_news (server,user_id) SELECT DISTINCT c.hub, $1::uuid FROM channels c JOIN peers p ON p.server = c.hub WHERE c.id = ANY($2) ON CONFLICT DO NOTHING")
            .bind(user.id).bind(&ch).execute(&mut *c).await?;
        for id in ch {
            bump(c, ChannelId(id)).await?;
        }
        notify_person(c, &user.info.user).await
    }

    /// People whose new name or picture a server has to hear about.
    pub async fn profile_news(&self, server: &str) -> Result<Vec<User>> {
        sqlx::query("SELECT u.* FROM profile_news n JOIN users u ON u.id = n.user_id WHERE n.server = $1 LIMIT 100").bind(server).fetch_all(&self.pool).await?
            .iter().map(|r| self.user_row(r)).collect()
    }
    /// Done, unless name or picture have changed once more in the meantime.
    /// `picture`: whether the picture was part of it, or stays here.
    pub async fn profile_told(&self, server: &str, u: &User, picture: bool) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        // Waits for a change that is just being stored. It would find its note still here, write no
        // new one, and be forgotten with it.
        sqlx::query("SELECT id FROM users WHERE id = $1 FOR UPDATE").bind(u.id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM profile_news n USING users u WHERE n.server = $1 AND n.user_id = $2 AND u.id = n.user_id AND u.display_name = $3 AND u.avatar IS NOT DISTINCT FROM $4 AND (u.avatar IS NULL OR coalesce((u.privacy->>'picture_elsewhere')::boolean, $5) = $6)")
            .bind(server).bind(u.id).bind(&u.info.display_name).bind(u.info.avatar.as_ref().map(Avatar::to_string)).bind(self.usual_privacy().picture_elsewhere).bind(picture).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    /// Some of the people on other servers whose name is not known here, in channels managed here.
    pub async fn nameless(&self) -> Result<Vec<UserAddr>> {
        sqlx::query_scalar::<_, String>("SELECT member FROM (SELECT DISTINCT m.member FROM channel_members m JOIN channels c ON c.id = m.channel_id JOIN peers p ON p.server = m.server
                WHERE p.enabled AND c.hub = $1 AND m.display_name = split_part(substr(m.member, 2), ':', 1)) x ORDER BY random() LIMIT 100").bind(&self.server).fetch_all(&self.pool).await?.iter().map(|m| parse(m)).collect()
    }
    /// Name, picture and labels of somebody on another server, as that server states them, for all
    /// channels managed here.
    pub async fn set_remote_profile(&self, u: &UserInfo) -> Result<()> {
        if self.local(&u.user).is_some() {
            return Ok(());
        }
        let mut tx = self.pool.begin().await?;
        let ch: Vec<Uuid> = sqlx::query_scalar("UPDATE channel_members m SET display_name = $3, bot = $4, guest = $5, avatar = $6 FROM channels c
                WHERE c.id = m.channel_id AND c.hub = $1 AND m.member = $2 AND (m.display_name, m.bot, m.guest, m.avatar) IS DISTINCT FROM ($3, $4, $5, $6) RETURNING c.id")
            .bind(&self.server).bind(u.user.to_string()).bind(clean_name(&u.display_name).unwrap_or_else(|| u.user.name().into()))
            .bind(u.role == ServerRole::Bot).bind(u.role == ServerRole::Guest).bind(u.avatar.as_ref().map(Avatar::to_string)).fetch_all(&mut *tx).await?;
        for id in ch {
            bump(&mut tx, ChannelId(id)).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// The picture, if it is stored here.
    pub async fn avatar(&self, u: &UserAddr, hash: &str) -> Result<Option<Vec<u8>>> {
        Ok(sqlx::query_scalar("SELECT data FROM avatars WHERE member = $1 AND hash = $2").bind(u.to_string()).bind(hash).fetch_optional(&self.pool).await?)
    }
    /// Whether somebody with this picture is in a channel here. Nobody else gets asked for.
    pub async fn avatar_in_use(&self, u: &UserAddr, hash: &str) -> Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM channel_members WHERE member = $1 AND avatar = 'image:' || $2)").bind(u.to_string()).bind(hash).fetch_one(&self.pool).await?)
    }
    /// Whether people of a server share a channel with this person.
    pub async fn shares_channel(&self, server: &str, u: &UserAddr) -> Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM channel_members a JOIN channel_members b USING (channel_id) WHERE a.member = $1 AND b.server = $2)").bind(u.to_string()).bind(server).fetch_one(&self.pool).await?)
    }
    /// Keeps a copy of a picture from another server.
    pub async fn keep_avatar(&self, u: &UserAddr, wanted: &str, data: &[u8]) -> Result<()> {
        if data.len() > MAX_BYTES || image_type(data).is_none() || hash(data) != wanted {
            return Err(StoreError::invalid("this is not the picture that was asked for"));
        }
        sqlx::query("INSERT INTO avatars (member,hash,data) VALUES ($1,$2,$3) ON CONFLICT (member) DO UPDATE SET hash = EXCLUDED.hash, data = EXCLUDED.data")
            .bind(u.to_string()).bind(wanted).bind(data).execute(&self.pool).await?;
        Ok(())
    }
    /// Copies nobody shows any more, for example because the person has erased their account.
    pub(crate) async fn drop_old_avatars(c: &mut PgConnection, own: &str) -> Result<()> {
        sqlx::query("DELETE FROM avatars a WHERE split_part(a.member, ':', 2) <> split_part($1, ':', 1) AND NOT EXISTS (SELECT 1 FROM channel_members m WHERE m.member = a.member AND m.avatar = 'image:' || a.hash)").bind(own).execute(c).await?;
        Ok(())
    }
}
