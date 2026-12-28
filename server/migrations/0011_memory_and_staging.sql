-- A decision is followed by every agent, so one that an agent writes waits for a person.
ALTER TABLE notes ADD COLUMN state text NOT NULL DEFAULT 'accepted' CHECK (state IN ('proposed','accepted','retired')), ADD COLUMN review_by bigint, ADD COLUMN pinned boolean NOT NULL DEFAULT false, ADD COLUMN app text;
ALTER TABLE note_editions ADD COLUMN app text;
-- A change an agent wants to make to a decision in force. The decision stays as it is until a person says yes.
CREATE TABLE note_proposals (project_id text NOT NULL, note integer NOT NULL, title text NOT NULL, body text NOT NULL, kind text NOT NULL, author text NOT NULL REFERENCES users ON DELETE CASCADE, app text, edition integer NOT NULL, at bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, note), FOREIGN KEY (project_id, note) REFERENCES notes ON DELETE CASCADE);

-- Promises for an API that already exists. Nobody asked for them to be built, so they are not counted as work.
ALTER TABLE requests ADD COLUMN imported boolean NOT NULL DEFAULT false;
ALTER TABLE promises ADD COLUMN staging boolean NOT NULL DEFAULT false, ADD COLUMN works boolean, ADD COLUMN checked bigint, ADD COLUMN detail text NOT NULL DEFAULT '';
CREATE TABLE staging (project_id text PRIMARY KEY REFERENCES projects ON DELETE CASCADE, url text NOT NULL, header text, sealed bytea, writes boolean NOT NULL DEFAULT false, busy bigint, checked bigint, by_whom text NOT NULL DEFAULT '');
-- Where news about decisions goes. The address of a chat channel is itself a key, so it is encrypted.
CREATE TABLE alerts (project_id text PRIMARY KEY REFERENCES projects ON DELETE CASCADE, sealed bytea, host text, mail boolean NOT NULL DEFAULT false, problem text);

-- A refresh token works once. One that comes back later was copied, and ends the whole connection.
CREATE TABLE spent_refresh (hash text PRIMARY KEY, token text NOT NULL REFERENCES tokens ON DELETE CASCADE, at bigint NOT NULL DEFAULT now_ms());
CREATE INDEX spent_refresh_token ON spent_refresh (token);
