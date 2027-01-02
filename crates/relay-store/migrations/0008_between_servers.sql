-- What people from here have sent to channels of other servers. When it comes back from there, it must
-- be the same. Keyed hashes: nobody can read or guess the text from a copy of the database.
CREATE TABLE sent_elsewhere (
    channel_id uuid NOT NULL,
    event_id   uuid NOT NULL,
    sender     text NOT NULL,
    target     uuid,                    -- of a correction
    rest       bytea NOT NULL,          -- everything except the text
    body       bytea NOT NULL,
    PRIMARY KEY (channel_id, event_id, sender)
);
CREATE INDEX sent_elsewhere_target ON sent_elsewhere (channel_id, target) WHERE target IS NOT NULL;
CREATE INDEX sent_elsewhere_sender ON sent_elsewhere (sender);

-- Requests of other servers that were carried out. Nobody can repeat one, not even after a restart.
-- Kept for a few minutes: older ones are refused because of their time.
CREATE TABLE peer_requests (
    origin text NOT NULL,
    nonce  text NOT NULL,
    at     timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (origin, nonce)
);

-- From now on, entries are linked with a key that is not in the database.
ALTER TABLE audit ADD keyed boolean NOT NULL DEFAULT false;
