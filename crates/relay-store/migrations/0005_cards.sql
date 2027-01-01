-- What people publish about themselves. An unpublished card is a draft that only its owner sees.
CREATE TABLE cards (
    user_id    uuid PRIMARY KEY REFERENCES users ON DELETE CASCADE,
    data       jsonb NOT NULL,
    -- Everything on the card as text, for the search.
    words      text NOT NULL,
    published  boolean NOT NULL DEFAULT false,
    -- The same card as a message in the channel "Community".
    event_id   uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK (published = (event_id IS NOT NULL))
);
CREATE INDEX cards_event ON cards (event_id) WHERE event_id IS NOT NULL;
