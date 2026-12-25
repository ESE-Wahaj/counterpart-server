CREATE FUNCTION now_ms() RETURNS bigint LANGUAGE sql STABLE AS $$ SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint $$;

-- People and how they sign in
CREATE TABLE users (id text PRIMARY KEY, email text NOT NULL, name text NOT NULL, pass text NOT NULL, created bigint NOT NULL DEFAULT now_ms());
CREATE UNIQUE INDEX users_email ON users (lower(email));
CREATE TABLE sessions (id text PRIMARY KEY, hash text NOT NULL UNIQUE, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, agent text NOT NULL, created bigint NOT NULL DEFAULT now_ms(), seen bigint NOT NULL DEFAULT now_ms(), expires bigint NOT NULL);
CREATE INDEX sessions_user ON sessions (user_id);
CREATE TABLE reset_links (hash text PRIMARY KEY, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, expires bigint NOT NULL);
CREATE TABLE device_logins (device_hash text PRIMARY KEY, user_code text NOT NULL UNIQUE, name text NOT NULL, user_id text REFERENCES users ON DELETE CASCADE, denied boolean NOT NULL DEFAULT false, expires bigint NOT NULL);

-- Organisations and projects
CREATE TABLE orgs (id text PRIMARY KEY, slug text NOT NULL UNIQUE, name text NOT NULL, created bigint NOT NULL DEFAULT now_ms());
CREATE TABLE org_members (org_id text NOT NULL REFERENCES orgs ON DELETE CASCADE, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, role text NOT NULL CHECK (role IN ('owner','admin','member')), joined bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (org_id, user_id));
CREATE INDEX org_members_user ON org_members (user_id);
CREATE TABLE projects (id text PRIMARY KEY, org_id text NOT NULL REFERENCES orgs ON DELETE CASCADE, slug text NOT NULL, name text NOT NULL, about text NOT NULL DEFAULT '', head integer, next_request integer NOT NULL DEFAULT 1, next_note integer NOT NULL DEFAULT 1, bytes bigint NOT NULL DEFAULT 0, created bigint NOT NULL DEFAULT now_ms(), UNIQUE (org_id, slug));
CREATE TABLE project_members (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, role text NOT NULL CHECK (role IN ('admin','write','read')), area text NOT NULL DEFAULT '', joined bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, user_id));
CREATE INDEX project_members_user ON project_members (user_id);
CREATE TABLE invites (id text PRIMARY KEY, hash text NOT NULL UNIQUE, org_id text NOT NULL REFERENCES orgs ON DELETE CASCADE, org_role text NOT NULL, project_id text REFERENCES projects ON DELETE CASCADE, project_role text, email text, uses integer NOT NULL, created_by text NOT NULL, created bigint NOT NULL DEFAULT now_ms(), expires bigint NOT NULL);
CREATE INDEX invites_org ON invites (org_id);

-- Tokens: 'cli' belongs to a person, 'device' and 'access' reach one project only
CREATE TABLE tokens (id text PRIMARY KEY, hash text NOT NULL UNIQUE, kind text NOT NULL CHECK (kind IN ('cli','device','access')), user_id text NOT NULL REFERENCES users ON DELETE CASCADE, project_id text REFERENCES projects ON DELETE CASCADE, name text NOT NULL, scopes text[] NOT NULL, public_key text, agent text NOT NULL DEFAULT '', created bigint NOT NULL DEFAULT now_ms(), used bigint, expires bigint, CHECK ((kind = 'cli') = (project_id IS NULL)));
CREATE INDEX tokens_project ON tokens (project_id, user_id);
CREATE INDEX tokens_user ON tokens (user_id);
CREATE UNLOGGED TABLE presence (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, device_id text NOT NULL, seen bigint NOT NULL, status text NOT NULL, editing text[] NOT NULL, agent text NOT NULL DEFAULT '', PRIMARY KEY (project_id, device_id));

-- Code. Each version stores only what changed; tree is the newest state.
CREATE TABLE blobs (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, hash bytea NOT NULL, size integer NOT NULL, data bytea NOT NULL, PRIMARY KEY (project_id, hash));
ALTER TABLE blobs ALTER COLUMN data SET STORAGE EXTERNAL; -- already compressed
CREATE TABLE versions (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, number integer NOT NULL, author text NOT NULL REFERENCES users, at bigint NOT NULL DEFAULT now_ms(), message text NOT NULL, checks text NOT NULL, request integer, PRIMARY KEY (project_id, number));
CREATE TABLE changes (project_id text NOT NULL, path text NOT NULL, version integer NOT NULL, hash bytea, PRIMARY KEY (project_id, path, version), FOREIGN KEY (project_id, version) REFERENCES versions ON DELETE CASCADE);
CREATE INDEX changes_version ON changes (project_id, version);
CREATE TABLE tree (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, path text NOT NULL, hash bytea NOT NULL, author text NOT NULL REFERENCES users, version integer NOT NULL, PRIMARY KEY (project_id, path));
CREATE UNIQUE INDEX tree_case ON tree (project_id, lower(path));
CREATE TABLE symbols (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, path text NOT NULL, kind text NOT NULL, name text NOT NULL, line integer NOT NULL, snippet text NOT NULL, words tsvector NOT NULL);
CREATE INDEX symbols_path ON symbols (project_id, path);
CREATE INDEX symbols_words ON symbols USING gin (words);
CREATE TABLE imports (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, path text NOT NULL, spec text NOT NULL);
CREATE INDEX imports_path ON imports (project_id, path);

-- Requests and promises
CREATE TABLE requests (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, number integer NOT NULL, title text NOT NULL, need text NOT NULL, contract jsonb NOT NULL, requester text NOT NULL REFERENCES users, assignee text REFERENCES users, state text NOT NULL, attempt text, builder text, lease bigint, version integer, replaces integer[] NOT NULL DEFAULT '{}', created bigint NOT NULL DEFAULT now_ms(), updated bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, number));
CREATE INDEX requests_state ON requests (project_id, state);
CREATE INDEX requests_lease ON requests (lease) WHERE state = 'building';
CREATE TABLE request_events (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, project_id text NOT NULL, request integer NOT NULL, at bigint NOT NULL DEFAULT now_ms(), actor text NOT NULL, kind text NOT NULL, text text NOT NULL, FOREIGN KEY (project_id, request) REFERENCES requests ON DELETE CASCADE);
CREATE INDEX request_events_request ON request_events (project_id, request, id);
-- What an AI built, before anyone else receives it. A person reviews it first when it touches scripts, tests or packages.
CREATE TABLE drafts (project_id text NOT NULL, request integer NOT NULL, base integer NOT NULL, changes jsonb NOT NULL, summary text NOT NULL, risks text[] NOT NULL, reviewed text, at bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, request), FOREIGN KEY (project_id, request) REFERENCES requests ON DELETE CASCADE);
CREATE UNLOGGED TABLE turns (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, device_id text NOT NULL, since bigint NOT NULL DEFAULT now_ms(), until bigint NOT NULL, PRIMARY KEY (project_id, device_id));
CREATE UNLOGGED TABLE intents (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, device_id text NOT NULL, what text NOT NULL, files text[] NOT NULL, at bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, device_id));
CREATE TABLE promises (project_id text NOT NULL, request integer NOT NULL, state text NOT NULL, asked boolean NOT NULL DEFAULT false, at bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, request), FOREIGN KEY (project_id, request) REFERENCES requests ON DELETE CASCADE);
CREATE TABLE catches (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, at bigint NOT NULL DEFAULT now_ms(), user_id text NOT NULL, kind text NOT NULL, detail text NOT NULL);
CREATE INDEX catches_project ON catches (project_id, at);

-- Shared memory
CREATE TABLE notes (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, number integer NOT NULL, kind text NOT NULL CHECK (kind IN ('note','decision','handoff')), title text NOT NULL, body text NOT NULL, author text NOT NULL REFERENCES users, edition integer NOT NULL DEFAULT 1, created bigint NOT NULL DEFAULT now_ms(), updated bigint NOT NULL DEFAULT now_ms(), words tsvector GENERATED ALWAYS AS (to_tsvector('simple', title || ' ' || body)) STORED, PRIMARY KEY (project_id, number));
CREATE UNIQUE INDEX notes_title ON notes (project_id, lower(title));
CREATE INDEX notes_words ON notes USING gin (words);
CREATE TABLE note_links (project_id text NOT NULL, note integer NOT NULL, target text NOT NULL, PRIMARY KEY (project_id, note, target), FOREIGN KEY (project_id, note) REFERENCES notes ON DELETE CASCADE);
CREATE TABLE note_editions (project_id text NOT NULL, note integer NOT NULL, edition integer NOT NULL, title text NOT NULL, body text NOT NULL, author text NOT NULL, at bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, note, edition), FOREIGN KEY (project_id, note) REFERENCES notes ON DELETE CASCADE);

-- Secrets: only values sealed for one computer are ever stored
CREATE TABLE secrets (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, name text NOT NULL, owner text NOT NULL REFERENCES users, updated bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, name));
CREATE TABLE grants (project_id text NOT NULL, name text NOT NULL, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, state text NOT NULL CHECK (state IN ('asked','granted')), PRIMARY KEY (project_id, name, user_id), FOREIGN KEY (project_id, name) REFERENCES secrets ON DELETE CASCADE);
CREATE TABLE sealed (project_id text NOT NULL, name text NOT NULL, device_id text NOT NULL REFERENCES tokens ON DELETE CASCADE, value text NOT NULL, PRIMARY KEY (project_id, name, device_id), FOREIGN KEY (project_id, name) REFERENCES secrets ON DELETE CASCADE);

CREATE TABLE audit (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, org_id text NOT NULL REFERENCES orgs ON DELETE CASCADE, project_id text, at bigint NOT NULL DEFAULT now_ms(), actor text NOT NULL, action text NOT NULL, detail text NOT NULL);
CREATE INDEX audit_org ON audit (org_id, id DESC);
