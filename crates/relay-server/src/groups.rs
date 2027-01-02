//! Checks changes of encryption groups before everybody gets them.
//!
//! The server knows no keys, but the public part of MLS is enough to see whether the others can
//! follow a change and what it does. Without this, a single member, even one who may only read,
//! could make a channel unusable for everybody. Clients do not rely on it: they check for themselves.

use crate::{Shared, error::{Answer, fail}};
use relay_crypto::{CryptoError, group::{Applied, check_change, check_group}};
use relay_proto::{policy::{Action, allowed}, *};
use relay_store::{Actor, StoreError};
use std::collections::BTreeSet;
use tokio::sync::Semaphore;

/// Groups may have a thousand devices. Checking several of those at once must not slow down the rest.
static AT_ONCE: Semaphore = Semaphore::const_new(4);

pub async fn check(app: &Shared, a: &Actor, channel: ChannelId, p: &PostCommit) -> Answer<()> {
    let ch = app.store.channel(channel).await?;
    let role = ch.role_of(&a.addr);
    if role.is_none() {
        return Err(StoreError::NotFound.into());
    }
    if !allowed(&ch, a.role, role, Action::Commit) {
        return Err(StoreError::Forbidden("this channel is not encrypted").into());
    }
    if ch.epoch != p.base_epoch {
        return Err(StoreError::StaleEpoch(ch.epoch).into());
    }
    let wrong = |m: &str| fail(ErrorCode::BadRequest, m);
    // A group that starts has only its description, and that of the one before does not matter.
    let old = match p.base_epoch {
        Some(b) if !p.renew => {
            let g = app.store.group_info(channel).await?;
            if g.epoch != b { return Err(StoreError::StaleEpoch(Some(g.epoch)).into()) }
            Some(g.group_info)
        }
        _ if !p.payload.commit.0.is_empty() => return Err(wrong("a new group starts without a change")),
        _ => None,
    };
    let (commit, new, epoch) = (p.payload.commit.clone(), p.group_info.clone(), p.payload.epoch);
    let permit = AT_ONCE.acquire().await.map_err(crate::error::internal)?;
    let checked = tokio::task::spawn_blocking(move || -> Result<(Applied, Vec<DeviceCertificate>), CryptoError> {
        match old {
            Some(old) => check_change(channel, &old, &commit, &new),
            None => check_group(channel, epoch, &new).map(|(by, all)| (Applied { epoch, added: all.iter().filter(|c| **c != by).cloned().collect(), by: Some(by), ..Default::default() }, all)),
        }
    }).await.map_err(crate::error::internal)?;
    drop(permit);
    let (did, group) = checked.map_err(|e| wrong(&format!("this group change is not valid: {e}")))?;

    let by = did.by.as_ref().ok_or_else(|| wrong("nobody made this group change"))?;
    if by.user != a.addr || a.device.is_some_and(|d| d != by.device) || did.epoch != epoch {
        return Err(wrong("this group change is from somebody else"));
    }
    let mut members: BTreeSet<&UserAddr> = ch.members.iter().map(|m| &m.user).collect();
    for m in &p.members {
        if m.role.is_some() { members.insert(&m.user); } else { members.remove(&m.user); }
    }
    let direct = ch.kind == ChannelKind::Direct;
    if p.base_epoch.is_none() && group.len() != 1 {
        return Err(wrong("a new group starts with one device"));
    }
    if !did.joined_by_itself {
        let may_add = direct || allowed(&ch, a.role, role, Action::AddMember) || (p.renew && allowed(&ch, a.role, role, Action::ChangeSettings));
        for c in &did.added {
            if !members.contains(&c.user) { return Err(wrong("somebody in the group is not a member")) }
            if c.user != a.addr && !may_add { return Err(StoreError::Forbidden("you cannot add people to this channel").into()) }
        }
        let (added, told): (BTreeSet<_>, BTreeSet<_>) = (did.added.iter().map(|c| c.device).collect(), p.payload.welcome_for.iter().copied().collect());
        if added != told || added.is_empty() != p.payload.welcome.is_none() {
            return Err(wrong("the welcome does not fit the group change"));
        }
        let may_remove = allowed(&ch, a.role, role, Action::RemoveMember);
        let active = app.store.signed_in(&did.removed.iter().map(|c| c.device).collect::<Vec<_>>()).await?;
        for c in &did.removed {
            // Devices that were signed out may go, as long as the person stays; and old keys of
            // somebody who started with new ones, in the same step that adds those.
            let stays = group.iter().any(|g| g.user == c.user && g.identity_key == c.identity_key) && role > Some(Role::Reader) && !active.contains(&c.device);
            let renewed = may_add && did.added.iter().any(|g| g.user == c.user);
            if members.contains(&c.user) && c.user != a.addr && !may_remove && !stays && !renewed {
                return Err(StoreError::Forbidden("you cannot remove people from this channel").into());
            }
        }
    }
    // A device counts only with the key of the account it says it belongs to.
    let who: Vec<UserAddr> = did.added.iter().chain([by]).map(|c| c.user.clone()).collect();
    let keys = app.store.identity_keys(&who).await?;
    if did.added.iter().chain([by]).any(|c| keys.iter().any(|(u, k)| *u == c.user && *k != c.identity_key)) {
        return Err(wrong("a device in this group change has the key of another account"));
    }
    Ok(())
}
