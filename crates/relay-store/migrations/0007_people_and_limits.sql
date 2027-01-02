-- Who may reach whom, and protection of sign-in.

-- Only what somebody has chosen. For everything else the defaults of the server apply, also later ones.
ALTER TABLE users ADD privacy jsonb NOT NULL DEFAULT '{}';

-- Address of a person, or name of a whole server.
CREATE TABLE blocks (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    who     text NOT NULL,
    PRIMARY KEY (user_id, who)
);

-- Somebody wants to write to a person here or to add them to a channel. The channel may be on
-- another server and unknown here.
CREATE TABLE requests (
    user_id     uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    channel_id  uuid NOT NULL,
    hub         text NOT NULL,
    by_addr     text NOT NULL,
    data        jsonb NOT NULL,         -- what the person gets to see
    state       text NOT NULL DEFAULT 'open' CHECK (state IN ('open','accepted','declined')),
    at          timestamptz NOT NULL DEFAULT now(),
    -- False until the server that manages the channel knows that the person has accepted.
    told        boolean NOT NULL DEFAULT true,
    -- The other server, an older one, counts the person as a member already.
    listed      boolean NOT NULL DEFAULT false,
    PRIMARY KEY (user_id, channel_id)
);

-- Who has approached whom without knowing them. Limits how many strangers somebody can write to, and
-- shows who gets turned down by many. Kept for 30 days.
CREATE TABLE first_contacts (
    by_addr  text NOT NULL,
    to_addr  text NOT NULL,
    at       timestamptz NOT NULL DEFAULT now(),
    declined boolean NOT NULL DEFAULT false,
    PRIMARY KEY (by_addr, to_addr)
);

-- The other side: people who were asked and are not in the channel yet.
CREATE TABLE invited (
    channel_id   uuid NOT NULL REFERENCES channels ON DELETE CASCADE,
    member       text NOT NULL,
    display_name text NOT NULL,
    role         text NOT NULL CHECK (role IN ('reader','member','admin')),
    by_addr      text NOT NULL,
    intro        text NOT NULL DEFAULT '',
    at           timestamptz NOT NULL DEFAULT now(),
    -- False until the server of the person knows about it.
    told         boolean NOT NULL DEFAULT true,
    PRIMARY KEY (channel_id, member)
);

-- A conversation with somebody who is blocked stands still at this position.
ALTER TABLE channel_members ADD frozen_seq bigint;

-- Attempts to sign in, by name and network. Both are keyed hashes: the key is not in the database,
-- so nobody can read addresses or names from a copy of it. Kept for 30 days at most.
CREATE TABLE sign_in_tries (
    name_mac     bytea NOT NULL,
    net_mac      bytea NOT NULL,        -- empty: all networks together
    failed       int NOT NULL DEFAULT 0,
    locked_until timestamptz,
    -- The last time somebody signed in from there.
    good_at      timestamptz,
    at           timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (name_mac, net_mac)
);
ALTER TABLE users DROP COLUMN failed_logins, DROP COLUMN locked_until;

-- When somebody last proved who they are. Changes to the sign-in need a recent proof.
ALTER TABLE sessions ADD confirmed_at timestamptz NOT NULL DEFAULT '-infinity';

-- What the owner of an account should know about changes to it. Shown until they close it.
CREATE TABLE security_notes (
    id      uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    kind    text NOT NULL,
    detail  text NOT NULL DEFAULT '',
    device  uuid,                       -- where it was done; no need to tell that one
    at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ON security_notes (user_id, at);

CREATE TABLE codes_sent (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ON codes_sent (user_id, at);

-- A reusable key that was handed out is replaced soon.
ALTER TABLE key_packages ADD used_at timestamptz;

-- Reports about a person, and messages whose signature the server has checked.
ALTER TABLE reports ALTER event_id DROP NOT NULL, ALTER channel_id DROP NOT NULL;
ALTER TABLE reports
    ADD accused  text NOT NULL DEFAULT '',
    ADD messages jsonb NOT NULL DEFAULT '[]';

CREATE INDEX ON blobs (uploader);
