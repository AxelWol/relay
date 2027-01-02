//! Who may do what. Pure functions, so the server enforces exactly the rules that clients show.

use crate::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Read,
    Post,
    /// Remove somebody else's message.
    Moderate,
    AddMember,
    RemoveMember,
    ChangeSettings,
    /// Change the encryption group (needed whenever membership changes).
    Commit,
}

/// Decides an action for somebody with `role` in a channel (`None` = not a member).
///
/// Server administrators get no special access: running the server is not a reason to read chats.
pub fn allowed(channel: &ChannelInfo, server_role: ServerRole, role: Option<Role>, action: Action) -> bool {
    let Some(role) = role else {
        // Open public channels can be read before joining.
        return action == Action::Read
            && channel.visibility == Visibility::Public
            && channel.level == SecurityLevel::Open
            && server_role != ServerRole::Guest
            && (channel.newcomers || server_role != ServerRole::Newcomer);
    };
    let writable = !channel.archived;
    match action {
        Action::Read => true,
        // Even readers must be able to update their own device keys.
        Action::Commit => channel.level.is_e2ee(),
        Action::Post => writable && role >= Role::Member,
        Action::AddMember => {
            writable
                && !channel.is_welcome(&channel.hub)
                && match channel.level {
                    SecurityLevel::Confidential => role == Role::Admin,
                    _ => role >= Role::Member && !server_role.is_limited(),
                }
        }
        Action::RemoveMember | Action::ChangeSettings | Action::Moderate => {
            channel.kind == ChannelKind::Channel && role == Role::Admin
        }
    }
}

/// Whether an account may be added to a channel at all.
pub fn may_be_member(channel: &ChannelInfo, user: &UserAddr, server_role: ServerRole) -> Result<(), &'static str> {
    if user.server() != channel.hub && !channel.federated {
        return Err("this channel is not shared with other servers");
    }
    if channel.level == SecurityLevel::Confidential && (server_role.is_limited() || server_role == ServerRole::Bot) {
        return Err("guests, new members and bots cannot join confidential channels");
    }
    Ok(())
}

/// Rejects combinations of settings that would promise more than they deliver.
pub fn validate_channel(
    kind: ChannelKind,
    team: Option<TeamId>,
    visibility: Visibility,
    level: SecurityLevel,
    federated: bool,
) -> Result<(), &'static str> {
    if kind == ChannelKind::Direct
        && (team.is_some() || visibility != Visibility::Private || !level.is_e2ee())
    {
        return Err("direct conversations are always private and end-to-end encrypted");
    }
    if visibility == Visibility::Team && team.is_none() {
        return Err("a team channel needs a team");
    }
    if level.is_e2ee() && visibility != Visibility::Private {
        return Err("encrypted channels must be private: a channel anyone can join has no secrets");
    }
    if level == SecurityLevel::Confidential && federated {
        return Err("confidential channels stay on one server");
    }
    if federated && visibility == Visibility::Team {
        return Err("team channels cannot be shared with other servers; use a private or public channel");
    }
    Ok(())
}

/// Encrypting for each device of each member costs the devices time, so there is an end.
pub const MAX_ENCRYPTED_MEMBERS: usize = 1000;
/// Whoever wants to talk with more people creates a channel, which has a name and administrators.
pub const MAX_DIRECT_MEMBERS: usize = 10;

pub fn may_create_channel(role: ServerRole) -> bool {
    matches!(role, ServerRole::Member | ServerRole::Admin)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chan(vis: Visibility, level: SecurityLevel) -> ChannelInfo {
        let owner = UserAddr::new("owner", "a.org").unwrap();
        ChannelInfo {
            id: ChannelId::new(), hub: "a.org".into(), team: None, kind: ChannelKind::Channel, name: "x".into(),
            topic: String::new(), visibility: vis, level, federated: false, created_by: owner,
            created_at: chrono::Utc::now(), retention_days: None, archived: false, invited: vec![], newcomers: false, keys_stay: false, last_seq: 0, epoch: None,
            members: vec![], member_count: 0,
        }
    }

    #[test]
    fn server_admins_cannot_read_private_channels() {
        for level in SecurityLevel::ALL {
            let c = chan(Visibility::Private, *level);
            for a in [Action::Read, Action::Post, Action::AddMember, Action::Moderate, Action::Commit] {
                assert!(!allowed(&c, ServerRole::Admin, None, a), "{a:?} at {level}");
            }
        }
    }

    #[test]
    fn non_members_only_read_open_public_channels() {
        let c = chan(Visibility::Public, SecurityLevel::Open);
        assert!(allowed(&c, ServerRole::Member, None, Action::Read));
        assert!(!allowed(&c, ServerRole::Guest, None, Action::Read));
        assert!(!allowed(&c, ServerRole::Member, None, Action::Post));
        assert!(!allowed(&chan(Visibility::Team, SecurityLevel::Open), ServerRole::Member, None, Action::Read));
    }

    #[test]
    fn newcomers_only_see_what_is_open_to_them() {
        let mut c = chan(Visibility::Public, SecurityLevel::Open);
        assert!(!allowed(&c, ServerRole::Newcomer, None, Action::Read));
        c.newcomers = true;
        assert!(allowed(&c, ServerRole::Newcomer, None, Action::Read));
        assert!(!allowed(&c, ServerRole::Guest, None, Action::Read));
        assert!(allowed(&c, ServerRole::Newcomer, Some(Role::Member), Action::Post));
        assert!(!allowed(&c, ServerRole::Newcomer, Some(Role::Member), Action::AddMember));
        assert!(!may_create_channel(ServerRole::Newcomer));
        assert!(may_be_member(&chan(Visibility::Private, SecurityLevel::Confidential), &UserAddr::new("bob", "a.org").unwrap(), ServerRole::Newcomer).is_err());
    }

    #[test]
    fn channel_roles_are_enforced() {
        let c = chan(Visibility::Private, SecurityLevel::Protected);
        assert!(!allowed(&c, ServerRole::Member, Some(Role::Reader), Action::Post));
        assert!(allowed(&c, ServerRole::Member, Some(Role::Reader), Action::Commit));
        assert!(allowed(&c, ServerRole::Member, Some(Role::Member), Action::AddMember));
        assert!(!allowed(&c, ServerRole::Guest, Some(Role::Member), Action::AddMember));
        assert!(!allowed(&c, ServerRole::Member, Some(Role::Member), Action::RemoveMember));
        let conf = chan(Visibility::Private, SecurityLevel::Confidential);
        assert!(!allowed(&conf, ServerRole::Member, Some(Role::Member), Action::AddMember));
        let mut arch = c.clone();
        arch.archived = true;
        assert!(!allowed(&arch, ServerRole::Member, Some(Role::Admin), Action::Post));
        assert!(allowed(&arch, ServerRole::Member, Some(Role::Reader), Action::Read));
    }

    #[test]
    fn private_conversations_can_grow_but_nobody_gets_removed() {
        let c = ChannelInfo { kind: ChannelKind::Direct, ..chan(Visibility::Private, SecurityLevel::Protected) };
        assert!(allowed(&c, ServerRole::Member, Some(Role::Member), Action::AddMember));
        assert!(!allowed(&c, ServerRole::Guest, Some(Role::Member), Action::AddMember));
        assert!(!allowed(&c, ServerRole::Admin, None, Action::AddMember));
        for a in [Action::RemoveMember, Action::ChangeSettings, Action::Moderate] {
            assert!(!allowed(&c, ServerRole::Admin, Some(Role::Member), a));
        }
    }

    #[test]
    fn misleading_channel_settings_are_rejected() {
        use {ChannelKind::*, SecurityLevel::*, Visibility::*};
        let t = Some(TeamId::new());
        assert!(validate_channel(Direct, None, Private, Open, false).is_err());
        assert!(validate_channel(Direct, None, Private, Protected, true).is_ok());
        assert!(validate_channel(Channel, None, Public, Protected, false).is_err());
        assert!(validate_channel(Channel, None, Team, Open, false).is_err());
        assert!(validate_channel(Channel, t, Team, Open, false).is_ok());
        assert!(validate_channel(Channel, t, Private, Confidential, true).is_err());
        assert!(validate_channel(Channel, None, Public, Open, true).is_ok());
    }

    #[test]
    fn confidential_and_local_channels_refuse_outsiders() {
        let conf = chan(Visibility::Private, SecurityLevel::Confidential);
        let local = UserAddr::new("bob", "a.org").unwrap();
        let remote = UserAddr::new("bob", "b.org").unwrap();
        assert!(may_be_member(&conf, &local, ServerRole::Bot).is_err());
        assert!(may_be_member(&conf, &local, ServerRole::Guest).is_err());
        assert!(may_be_member(&conf, &local, ServerRole::Member).is_ok());
        assert!(may_be_member(&chan(Visibility::Private, SecurityLevel::Protected), &remote, ServerRole::Member).is_err());
    }
}
