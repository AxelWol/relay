-- Whoever is signed out must not get an answer to a request that is still waiting. Every way out
-- deletes the session: sign-out, a removed device, a new password, an administrator, the command
-- line. So this is the one place that can tell all server processes. The hash tells them which
-- request it is, and cannot be used to sign in.
CREATE FUNCTION session_ended() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('relay_changes', '-' || encode(OLD.token_hash, 'hex'));
    RETURN NULL;
END $$;
CREATE TRIGGER sessions_ended AFTER DELETE ON sessions
    FOR EACH ROW EXECUTE FUNCTION session_ended();
