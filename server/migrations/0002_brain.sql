-- Robots take part in a project like teammates do: one builds on a server, one brings in work from GitHub.
ALTER TABLE users ADD COLUMN robot boolean NOT NULL DEFAULT false;
CREATE TABLE agents (project_id text PRIMARY KEY REFERENCES projects ON DELETE CASCADE, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, uses text NOT NULL DEFAULT '', budget integer NOT NULL DEFAULT 3, minutes integer NOT NULL DEFAULT 20, allowed text, has text[] NOT NULL DEFAULT '{}', created bigint NOT NULL DEFAULT now_ms());
-- 'share' gives finished work to everyone at once, 'pull' opens a pull request on GitHub.
ALTER TABLE requests ADD COLUMN deliver text NOT NULL DEFAULT 'share' CHECK (deliver IN ('share','pull')), ADD COLUMN pull integer, ADD COLUMN pull_url text;
CREATE INDEX requests_proposed ON requests (project_id) WHERE state = 'proposed';

-- Apps that signed in through OAuth. The grant and its current token are one row, so ending it ends both.
CREATE TABLE oauth_clients (id text PRIMARY KEY, name text NOT NULL, redirects text[] NOT NULL, created bigint NOT NULL DEFAULT now_ms());
CREATE TABLE oauth_codes (hash text PRIMARY KEY, client text NOT NULL, client_name text NOT NULL, redirect text NOT NULL, challenge text NOT NULL, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, scopes text[] NOT NULL, expires bigint NOT NULL);
ALTER TABLE tokens ADD COLUMN client text, ADD COLUMN refresh text UNIQUE, ADD COLUMN refresh_until bigint;

-- GitHub. Everything secret is encrypted with SERVER_KEY, which is never in the database.
CREATE TABLE github_app (id integer PRIMARY KEY CHECK (id = 1), app_id bigint NOT NULL, slug text NOT NULL, name text NOT NULL, client_id text NOT NULL, sealed bytea NOT NULL, created bigint NOT NULL DEFAULT now_ms());
CREATE TABLE github_visits (hash text PRIMARY KEY, project_id text REFERENCES projects ON DELETE CASCADE, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, repos jsonb, expires bigint NOT NULL);
CREATE TABLE github (project_id text PRIMARY KEY REFERENCES projects ON DELETE CASCADE, repo text NOT NULL, branch text NOT NULL, installation bigint, sealed bytea, mode text NOT NULL CHECK (mode IN ('pull','push')), vault boolean NOT NULL DEFAULT false,
  main text, head integer, pull integer, pull_tree text, vault_seen text, state text NOT NULL DEFAULT 'starting', detail text NOT NULL DEFAULT '', conflicts jsonb NOT NULL DEFAULT '[]', skipped jsonb NOT NULL DEFAULT '[]', due bigint NOT NULL DEFAULT 0, checked bigint, created bigint NOT NULL DEFAULT now_ms(), CHECK ((installation IS NULL) <> (sealed IS NULL)));
CREATE INDEX github_due ON github (due);
CREATE INDEX github_repo ON github (lower(repo));
-- What each file was when GitHub and Counterpart last agreed. Without it, nobody could tell who changed what.
CREATE TABLE github_base (project_id text NOT NULL REFERENCES github ON DELETE CASCADE, path text NOT NULL, git text NOT NULL, PRIMARY KEY (project_id, path));
ALTER TABLE blobs ADD COLUMN git text;
CREATE INDEX blobs_git ON blobs (project_id, git);
CREATE TABLE commits (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, sha text NOT NULL, version integer NOT NULL, PRIMARY KEY (project_id, sha));
CREATE TABLE pulls (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, number integer NOT NULL, title text NOT NULL, author text NOT NULL, url text NOT NULL, head text NOT NULL, open boolean NOT NULL DEFAULT true, checks text NOT NULL, detail text NOT NULL DEFAULT '', base integer, changes jsonb, attempt text, lease bigint, updated bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, number));

-- Production
CREATE TABLE deploys (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, place text NOT NULL, sha text NOT NULL, version integer, state text NOT NULL, url text NOT NULL DEFAULT '', outside text, at bigint NOT NULL DEFAULT now_ms(), UNIQUE (project_id, outside));
CREATE INDEX deploys_project ON deploys (project_id, id DESC);
CREATE TABLE errors (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, id text NOT NULL, message text NOT NULL, stack text NOT NULL, place text NOT NULL, sha text NOT NULL DEFAULT '', files text[] NOT NULL DEFAULT '{}', count bigint NOT NULL DEFAULT 1, first bigint NOT NULL DEFAULT now_ms(), last bigint NOT NULL DEFAULT now_ms(), request integer, closed boolean NOT NULL DEFAULT false, PRIMARY KEY (project_id, id));
UPDATE tokens SET scopes = array_append(scopes, 'production') WHERE kind = 'device';
