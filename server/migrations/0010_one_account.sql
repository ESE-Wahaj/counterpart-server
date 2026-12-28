-- One inbox, one account. Gmail ignores dots and treats googlemail.com as gmail.com, so both spellings are the same person.
CREATE FUNCTION mailbox(e text) RETURNS text LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$ SELECT CASE WHEN lower(e) ~ '@(gmail|googlemail)\.com$' THEN replace(split_part(lower(e), '@', 1), '.', '') || '@gmail.com' ELSE lower(e) END $$;
CREATE INDEX users_mailbox ON users (mailbox(email));
-- How this person can sign in: password, google, github. Empty means that nobody has looked yet.
ALTER TABLE users ADD COLUMN ways text[];
-- The same person under another spelling of their address, which Supabase counts as somebody else.
CREATE TABLE other_logins (auth_id text PRIMARY KEY, user_id text NOT NULL REFERENCES users ON DELETE CASCADE);
CREATE INDEX other_logins_user ON other_logins (user_id);
