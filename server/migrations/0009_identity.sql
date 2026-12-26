-- Who this person is in Supabase, on servers that use it for signing in. Empty everywhere else.
ALTER TABLE users ADD COLUMN auth_id text UNIQUE;
