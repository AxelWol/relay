//! The own card and those of others.

use crate::*;
use relay_proto::*;
use reqwest::Method;
use serde_json::{Value, json};

impl From<CardProblem> for Error {
    fn from(p: CardProblem) -> Self { Self::Card(p.0, p.1) }
}

/// Text as part of an address.
fn part(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

impl Client {
    pub async fn my_card(&self) -> Result<Option<MyCard>> { self.http.get("/v1/me/card").await }
    /// Checks the card first, so that people read in their language which entry is wrong.
    pub async fn save_card(&self, card: &Card, published: bool) -> Result<MyCard> {
        let card = card.tidy()?;
        if published && card.is_empty() { return Err(CardProblem("card_empty", String::new()).into()); }
        self.http.call(Method::PUT, "/v1/me/card", &SaveCard { card, published }).await
    }
    pub async fn delete_card(&self) -> Result<()> { self.http.call::<_, Value>(Method::DELETE, "/v1/me/card", &Value::Null).await.map(|_| ()) }

    pub async fn cards(&self, f: &CardFilter, offset: i64) -> Result<Page<CardEntry>> {
        let all = [("q", &f.q), ("organization", &f.organization), ("place", &f.place), ("skill", &f.skill), ("language", &f.language), ("open_to", &f.open_to)];
        let q: String = all.iter().filter(|(_, v)| !v.trim().is_empty()).map(|(k, v)| format!("&{k}={}", part(v))).collect();
        self.http.get(&format!("/v1/cards?offset={offset}{q}")).await
    }
    pub async fn card_filters(&self) -> Result<CardFilters> { self.http.get("/v1/cards/filters").await }
    /// The card of somebody, if there is one that this person may see.
    pub async fn card_of(&self, u: &UserAddr) -> Result<Option<CardEntry>> {
        {
            let st = self.st.lock().await;
            if !st.server.cards || u.server() != st.server.server || u.name() == WELCOME_BOT { return Ok(None); }
        }
        self.http.get(&format!("/v1/cards/{}", part(&u.to_string()))).await
    }
    /// The channel with all cards. Whoever opens it joins it.
    pub async fn community(&self) -> Result<ChannelId> {
        #[derive(serde::Deserialize)]
        struct Opened { channel: ChannelId }
        let Opened { channel: id } = self.http.call(Method::POST, "/v1/community", &json!({})).await?;
        let st = &mut *self.st.lock().await;
        self.info(st, id).await?;
        self.catch_up(st, id).await?;
        Ok(id)
    }
}
