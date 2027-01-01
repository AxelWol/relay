//! The cards people publish about themselves.

use crate::{Shared, admin::List, auth::{Auth, Input}, error::{Answer, fail}, routes::{DONE, Done}};
use axum::{Json, extract::{Path, Query, State}};
use relay_proto::*;
use relay_store::User;
use serde_json::{Value, json};

type S = State<Shared>;

/// Newcomers and guests can show themselves, but they do not get to browse the others. The same
/// goes for the list of people.
pub fn may_browse(u: &User) -> bool {
    !u.info.role.is_limited() && u.info.role != ServerRole::Bot
}
fn browsing(a: &Auth) -> Answer<()> {
    if may_browse(&a.0.user) { Ok(()) } else { Err(fail(ErrorCode::Forbidden, "guests and new members cannot see the cards of others")) }
}

pub async fn mine(State(app): S, Auth(s): Auth) -> Answer<Json<Option<MyCard>>> {
    Ok(Json(app.store.my_card(s.user.id).await?))
}
pub async fn save(State(app): S, Auth(s): Auth, Input(c): Input<SaveCard>) -> Answer<Json<MyCard>> {
    Ok(Json(app.store.save_card(&s.user, &c.card, c.published).await?))
}
pub async fn remove(State(app): S, Auth(s): Auth) -> Done {
    app.store.delete_card(s.user.id).await?;
    DONE
}
pub async fn list(State(app): S, a: Auth, Query(f): Query<CardFilter>, Query(p): Query<List>) -> Answer<Json<Page<CardEntry>>> {
    browsing(&a)?;
    Ok(Json(app.store.cards(&f, p.offset, p.limit()).await?))
}
pub async fn filters(State(app): S, a: Auth) -> Answer<Json<CardFilters>> {
    browsing(&a)?;
    Ok(Json(app.store.card_filters().await?))
}
/// Nothing for people without a card, so that apps can ask for everybody.
pub async fn one(State(app): S, a: Auth, Path(u): Path<UserAddr>) -> Answer<Json<Option<CardEntry>>> {
    let own = u == a.0.user.info.user;
    let Some(name) = app.store.local(&u).filter(|_| own || may_browse(&a.0.user)) else { return Ok(Json(None)) };
    Ok(Json(app.store.card_of(name).await?))
}
pub async fn hide(State(app): S, a: crate::admin::Admin, Path(u): Path<UserAddr>) -> Done {
    let name = app.store.local(&u).ok_or_else(|| fail(ErrorCode::NotFound, "this person is not on this server"))?;
    app.store.hide_card(name).await?;
    a.log(&app, "card.hidden", &u, json!({})).await?;
    DONE
}
pub async fn community(State(app): S, Auth(s): Auth) -> Answer<Json<Value>> {
    Ok(Json(json!({ "channel": app.store.join_community(&s.user).await? })))
}
