-- Relay database schema.
-- Data minimisation: no e-mail addresses, no phone numbers, no IP addresses in permanent tables.

CREATE TABLE users (
    id              uuid PRIMARY KEY,
    username        text NOT NULL UNIQUE,
    display_name    text NOT NULL,
    role            text NOT NULL CHECK (role IN ('guest','bot','member','admin')),
    identity_key    bytea NOT NULL,
    sealed_identity bytea NOT NULL,
    org_recovery    bytea,
    totp_secret     bytea,          -- sealed with the server key
    totp_last_step  bigint NOT NULL DEFAULT 0,
    failed_logins   int NOT NULL DEFAULT 0,
    locked_until    timestamptz,
    deactivated     boolean NOT NULL DEFAULT false,
    erased          boolean NOT NULL DEFAULT false,
    created_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE credentials (
    id          uuid PRIMARY KEY,
    user_id     uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    kind        text NOT NULL CHECK (kind IN ('password','passkey','recovery_code')),
    label       text NOT NULL,
    salt        bytea NOT NULL,
    kdf         jsonb NOT NULL,
    auth_mac    bytea NOT NULL,     -- HMAC of the auth key under the server key (BSI TR-02102-1, B.1.2)
    sealed_key  bytea NOT NULL,     -- account key: sealed by the client, sealed again by the server
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ON credentials (user_id);
CREATE UNIQUE INDEX ON credentials (user_id) WHERE kind = 'password';
CREATE UNIQUE INDEX ON credentials (user_id) WHERE kind = 'recovery_code';

CREATE TABLE invites (
    token_hash  bytea PRIMARY KEY,
    role        text NOT NULL,
    team_id     uuid,
    created_by  text NOT NULL,
    uses_left   int NOT NULL,
    expires_at  timestamptz NOT NULL
);

CREATE TABLE devices (
    id          uuid PRIMARY KEY,
    user_id     uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    name        text NOT NULL,
    certificate jsonb NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    last_seen   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ON devices (user_id);

CREATE TABLE sessions (
    token_hash  bytea PRIMARY KEY,
    user_id     uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    device_id   uuid REFERENCES devices ON DELETE CASCADE,
    label       text NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    last_used   timestamptz NOT NULL DEFAULT now(),
    expires_at  timestamptz NOT NULL
);
CREATE INDEX ON sessions (user_id);

CREATE TABLE key_packages (
    id          uuid PRIMARY KEY,
    device_id   uuid NOT NULL REFERENCES devices ON DELETE CASCADE,
    package     bytea NOT NULL,
    last_resort boolean NOT NULL DEFAULT false,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ON key_packages (device_id, last_resort, created_at);

CREATE TABLE teams (
    id          uuid PRIMARY KEY,
    name        text NOT NULL UNIQUE,
    description text NOT NULL DEFAULT '',
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE team_members (
    team_id     uuid NOT NULL REFERENCES teams ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    role        text NOT NULL CHECK (role IN ('reader','member','admin')),
    PRIMARY KEY (team_id, user_id)
);

CREATE TABLE channels (
    id          uuid PRIMARY KEY,
    hub         text NOT NULL,
    team_id     uuid REFERENCES teams ON DELETE CASCADE,
    kind        text NOT NULL,
    name        text NOT NULL,
    topic       text NOT NULL DEFAULT '',
    visibility  text NOT NULL,
    level       text NOT NULL,
    federated   boolean NOT NULL DEFAULT false,
    created_by  text NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    retention_days int CHECK (retention_days > 0),
    archived    boolean NOT NULL DEFAULT false,
    last_seq    bigint NOT NULL DEFAULT 0,
    message_seq bigint NOT NULL DEFAULT 0,
    version     bigint NOT NULL DEFAULT 0,
    epoch       bigint,
    group_info  bytea,
    -- The promises made by the security levels hold even if application code has a bug.
    CHECK (level = 'open' OR visibility = 'private'),
    CHECK (level <> 'confidential' OR NOT federated),
    CHECK (kind <> 'direct' OR level <> 'open')
);

-- Members are addresses, because they may live on another server.
CREATE TABLE channel_members (
    channel_id   uuid NOT NULL REFERENCES channels ON DELETE CASCADE,
    member       text NOT NULL,
    server       text NOT NULL,
    display_name text NOT NULL,
    role         text NOT NULL CHECK (role IN ('reader','member','admin')),
    bot          boolean NOT NULL DEFAULT false,
    guest        boolean NOT NULL DEFAULT false,
    read_seq     bigint NOT NULL DEFAULT 0,
    joined_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (channel_id, member)
);
CREATE INDEX ON channel_members (member);
CREATE INDEX ON channel_members (server);

CREATE TABLE events (
    channel_id  uuid NOT NULL REFERENCES channels ON DELETE CASCADE,
    seq         bigint NOT NULL,
    id          uuid NOT NULL,
    kind        text NOT NULL,
    sender      text NOT NULL,
    device_id   uuid,
    at          timestamptz NOT NULL,
    payload     jsonb NOT NULL,
    search      tsvector,           -- open channels only
    PRIMARY KEY (channel_id, seq),
    UNIQUE (channel_id, id),
    CHECK (search IS NULL OR kind = 'message')
);
CREATE INDEX ON events USING gin (search);
CREATE INDEX ON events (sender);
CREATE INDEX ON events (at);
CREATE INDEX ON events (channel_id, seq) WHERE kind IN ('commit', 'epoch_link');

-- Refuses readable text in encrypted channels, whatever the application does.
CREATE FUNCTION refuse_plaintext() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.kind = 'message' AND (SELECT level FROM channels WHERE id = NEW.channel_id) <> 'open' THEN
        RAISE EXCEPTION 'readable message in an encrypted channel' USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER events_refuse_plaintext BEFORE INSERT OR UPDATE ON events
    FOR EACH ROW EXECUTE FUNCTION refuse_plaintext();

CREATE TABLE blobs (
    id          uuid PRIMARY KEY,
    channel_id  uuid NOT NULL REFERENCES channels ON DELETE CASCADE,
    uploader    text NOT NULL,
    size        bigint NOT NULL,
    event_id    uuid,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ON blobs (channel_id);
-- Files to delete from disk; filled in the same transaction that deletes the row.
CREATE TABLE blob_trash (id uuid PRIMARY KEY, at timestamptz NOT NULL DEFAULT now());
CREATE FUNCTION trash_blob() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO blob_trash (id) VALUES (OLD.id) ON CONFLICT DO NOTHING;
    RETURN OLD;
END $$;
CREATE TRIGGER blobs_trash AFTER DELETE ON blobs FOR EACH ROW EXECUTE FUNCTION trash_blob();

-- Epoch keys, sealed with the user's account key.
CREATE TABLE vault (
    user_id     uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    channel_id  uuid NOT NULL,
    epoch       bigint NOT NULL,
    sealed      bytea NOT NULL,
    PRIMARY KEY (user_id, channel_id, epoch)
);

CREATE TABLE peers (
    server      text PRIMARY KEY,
    url         text NOT NULL,
    public_key  bytea NOT NULL,
    enabled     boolean NOT NULL DEFAULT true,
    added_at    timestamptz NOT NULL DEFAULT now(),
    last_ok     timestamptz,
    last_error  text
);
-- How far each other server has received each shared channel.
CREATE TABLE peer_cursors (
    server      text NOT NULL REFERENCES peers ON DELETE CASCADE,
    channel_id  uuid NOT NULL REFERENCES channels ON DELETE CASCADE,
    seq         bigint NOT NULL DEFAULT 0,
    version     bigint NOT NULL DEFAULT -1,
    PRIMARY KEY (server, channel_id)
);

CREATE TABLE plugins (
    name        text PRIMARY KEY,
    manifest    jsonb NOT NULL,
    module      bytea NOT NULL,
    sha256      bytea NOT NULL,
    enabled     boolean NOT NULL DEFAULT false,
    installed_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE plugin_data (
    plugin      text NOT NULL REFERENCES plugins ON DELETE CASCADE,
    key         text NOT NULL,
    value       jsonb NOT NULL,
    PRIMARY KEY (plugin, key)
);
CREATE TABLE webhooks (
    token_hash  bytea PRIMARY KEY,
    channel_id  uuid NOT NULL REFERENCES channels ON DELETE CASCADE,
    name        text NOT NULL,
    created_by  text NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE reports (
    id          uuid PRIMARY KEY,
    channel_id  uuid NOT NULL,
    event_id    uuid NOT NULL,
    reporter    text NOT NULL,
    reason      text NOT NULL,
    excerpt     text,
    created_at  timestamptz NOT NULL DEFAULT now(),
    resolved_at timestamptz
);

-- Each entry contains the hash of the one before it, so gaps and edits become visible.
CREATE TABLE audit (
    id          bigint PRIMARY KEY,
    at          timestamptz NOT NULL,
    actor       text NOT NULL,
    action      text NOT NULL,
    target      text NOT NULL,
    detail      jsonb NOT NULL,
    hash        bytea NOT NULL
);
-- Deleting is possible only for the retention job, which says so explicitly.
CREATE FUNCTION audit_is_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' AND current_setting('relay.audit_retention', true) = 'on' THEN RETURN OLD; END IF;
    RAISE EXCEPTION 'the audit log cannot be changed';
END $$;
CREATE TRIGGER audit_no_change BEFORE UPDATE OR DELETE ON audit
    FOR EACH ROW EXECUTE FUNCTION audit_is_append_only();

CREATE TABLE settings (key text PRIMARY KEY, value jsonb NOT NULL);
