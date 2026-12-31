-- Personal settings that follow somebody to all their devices: favourites, categories, theme and
-- so on. Sealed with the account key, so the server cannot read them.
ALTER TABLE users
    ADD preferences         bytea,
    ADD preferences_version bigint NOT NULL DEFAULT 0,
    -- `drawn:SEED` or `image:HASH`; without it, the apps show the initials.
    ADD avatar              text;
ALTER TABLE channel_members ADD avatar text;

-- Profile pictures of people here, and of people on other servers who share a channel with us.
CREATE TABLE avatars (
    member text PRIMARY KEY,
    hash   text NOT NULL,
    data   bytea NOT NULL
);
-- New names and pictures that servers managing our people's channels have not heard of yet.
CREATE TABLE profile_news (
    server  text NOT NULL REFERENCES peers ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    PRIMARY KEY (server, user_id)
);
-- Channels that were deleted for good, until every server that had a copy has deleted it as well.
CREATE TABLE deleted_channels (
    server     text NOT NULL REFERENCES peers ON DELETE CASCADE,
    channel_id uuid NOT NULL,
    PRIMARY KEY (server, channel_id)
);
