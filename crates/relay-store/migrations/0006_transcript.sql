-- What stays of an event when its content is erased. An encrypted message leaves the digest of what
-- was sent, so that everybody can still check that the conversation is complete. The digest covers
-- random numbers as well and says nothing about the text.
CREATE FUNCTION erased(id uuid, kind text, payload jsonb) RETURNS jsonb LANGUAGE sql IMMUTABLE AS $$
    SELECT jsonb_strip_nulls(jsonb_build_object('target', id, 'digest', CASE
        WHEN kind <> 'encrypted' THEN payload->>'digest'
        WHEN payload->>'epoch' ~ '^[0-9]{1,18}$' AND payload->>'ciphertext' ~ '^([A-Za-z0-9+/]{4})*([A-Za-z0-9+/]{2,3})?$' THEN
            rtrim(encode(sha256(int8send((payload->>'epoch')::bigint) || decode(rpad(payload->>'ciphertext', (length(payload->>'ciphertext') + 3) / 4 * 4, '='), 'base64')), 'base64'), '=')
    END))
$$;

-- Keys of this channel are not archived: only devices that were there can read a message.
ALTER TABLE channels ADD COLUMN keys_stay boolean NOT NULL DEFAULT false CHECK (NOT keys_stay OR level = 'confidential');
