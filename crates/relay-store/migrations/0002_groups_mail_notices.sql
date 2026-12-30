-- Groups, newcomers, notices, e-mail and key files.

-- 'newcomer': signed up without an invitation and sees only channels open to newcomers.
ALTER TABLE users DROP CONSTRAINT users_role_check;
ALTER TABLE users ADD CONSTRAINT users_role_check CHECK (role IN ('guest','newcomer','bot','member','admin'));

-- E-mail is optional. The address is sealed with the server key, so a stolen dump does not contain it.
ALTER TABLE users
    ADD email          bytea,
    ADD email_since    timestamptz,
    ADD language       text NOT NULL DEFAULT 'en' CHECK (length(language) <= 10),
    ADD notify_app     text NOT NULL DEFAULT 'direct' CHECK (notify_app IN ('off','direct','hourly','daily','weekly')),
    ADD notify_mail    text NOT NULL DEFAULT 'off' CHECK (notify_mail IN ('off','direct','hourly','daily','weekly'));

-- Codes sent by e-mail: to confirm an address, to approve a new password, or to start again.
CREATE TABLE email_codes (
    user_id     uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    purpose     text NOT NULL CHECK (purpose IN ('address','password')),
    code_mac    bytea NOT NULL,
    address     bytea,              -- sealed; the address that is being confirmed
    tries_left  int NOT NULL DEFAULT 5,
    expires_at  timestamptz NOT NULL,
    PRIMARY KEY (user_id, purpose)
);

ALTER TABLE credentials DROP CONSTRAINT credentials_kind_check;
ALTER TABLE credentials ADD CONSTRAINT credentials_kind_check CHECK (kind IN ('password','passkey','recovery_code','key_file'));
CREATE UNIQUE INDEX ON credentials (user_id) WHERE kind = 'key_file';

-- What belonged to an account key that was replaced after everything was lost. Whoever finds the
-- old password, recovery code or key file later can still open the earlier messages with it.
CREATE TABLE retired_keys (
    id          uuid PRIMARY KEY,
    user_id     uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    retired_at  timestamptz NOT NULL DEFAULT now(),
    identity_key    bytea NOT NULL,
    sealed_identity bytea NOT NULL
);
CREATE INDEX ON retired_keys (user_id);
CREATE TABLE retired_credentials (
    retired     uuid NOT NULL REFERENCES retired_keys ON DELETE CASCADE,
    kind        text NOT NULL,
    salt        bytea NOT NULL,
    kdf         jsonb NOT NULL,
    auth_mac    bytea NOT NULL,
    sealed_key  bytea NOT NULL
);
CREATE INDEX ON retired_credentials (retired);
CREATE TABLE retired_vault (
    retired     uuid NOT NULL REFERENCES retired_keys ON DELETE CASCADE,
    channel_id  uuid NOT NULL,
    epoch       bigint NOT NULL,
    sealed      bytea NOT NULL,
    PRIMARY KEY (retired, channel_id, epoch)
);

-- After restoring a backup: the epoch the channel had in it. Keys of later epochs are void.
ALTER TABLE channels ADD restored_epoch bigint;

CREATE TABLE groups (
    id          uuid PRIMARY KEY,
    name        text NOT NULL,
    description text NOT NULL DEFAULT '',
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX ON groups (lower(name));
CREATE TABLE group_members (
    group_id    uuid NOT NULL REFERENCES groups ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    PRIMARY KEY (group_id, user_id)
);
CREATE INDEX ON group_members (user_id);
CREATE TABLE team_groups (
    team_id     uuid NOT NULL REFERENCES teams ON DELETE CASCADE,
    group_id    uuid NOT NULL REFERENCES groups ON DELETE CASCADE,
    role        text NOT NULL CHECK (role IN ('reader','member','admin')),
    PRIMARY KEY (team_id, group_id)
);
CREATE INDEX ON team_groups (group_id);
CREATE TABLE channel_groups (
    channel_id  uuid NOT NULL REFERENCES channels ON DELETE CASCADE,
    group_id    uuid NOT NULL REFERENCES groups ON DELETE CASCADE,
    role        text NOT NULL CHECK (role IN ('reader','member','admin')),
    PRIMARY KEY (channel_id, group_id)
);
CREATE INDEX ON channel_groups (group_id);
ALTER TABLE invites ADD group_id uuid REFERENCES groups ON DELETE CASCADE;

-- `role` is what applies. `own_role` is what somebody was given personally; empty means that the
-- membership comes from a group alone and ends with it.
ALTER TABLE team_members ADD own_role text CHECK (own_role IN ('reader','member','admin'));
UPDATE team_members SET own_role = role;
CREATE INDEX ON team_members (user_id);
ALTER TABLE channel_members
    ADD own_role    text CHECK (own_role IN ('reader','member','admin')),
    ADD notify_app  text CHECK (notify_app IN ('off','direct','hourly','daily','weekly')),
    ADD notify_mail text CHECK (notify_mail IN ('off','direct','hourly','daily','weekly')),
    ADD mailed_seq  bigint NOT NULL DEFAULT 0,
    ADD mailed_at   timestamptz;
UPDATE channel_members SET own_role = role;

CREATE FUNCTION role_rank(r text) RETURNS int LANGUAGE sql IMMUTABLE AS
    $$ SELECT coalesce(array_position(ARRAY['reader','member','admin'], r), 0) $$;
CREATE FUNCTION rank_role(n int) RETURNS text LANGUAGE sql IMMUTABLE AS
    $$ SELECT (ARRAY['reader','member','admin'])[n] $$;
CREATE VIEW team_group_roles AS
    SELECT l.team_id, g.user_id, max(role_rank(l.role)) AS rank
    FROM team_groups l JOIN group_members g USING (group_id) GROUP BY 1, 2;
CREATE VIEW channel_group_roles AS
    SELECT l.channel_id, g.user_id, max(role_rank(l.role)) AS rank
    FROM channel_groups l JOIN group_members g USING (group_id) GROUP BY 1, 2;

ALTER TABLE channels ADD newcomers boolean NOT NULL DEFAULT false;
ALTER TABLE channels ADD CHECK (NOT newcomers OR (visibility = 'public' AND level = 'open'));
