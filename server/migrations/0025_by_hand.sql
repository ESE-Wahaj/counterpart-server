-- A request can be finished by a person, without a build. Then nothing was checked by a computer, and it says so.
ALTER TABLE requests ADD COLUMN by_hand boolean NOT NULL DEFAULT false;

-- Sign-ins of an environment: how a key is sent. The keys themselves stay among its hidden values.
ALTER TABLE envs ADD COLUMN auths jsonb NOT NULL DEFAULT '[]', ADD COLUMN checked jsonb NOT NULL DEFAULT '{}';
-- Which sign-in a call uses: nothing for the usual one, "none", or a name. And where a call came from, so that it can be brought up to date.
ALTER TABLE calls ADD COLUMN auth text NOT NULL DEFAULT '', ADD COLUMN source text, ADD COLUMN source_edition integer;
CREATE UNIQUE INDEX calls_source ON calls (project_id, source) WHERE source IS NOT NULL;
-- Places that whole collections come from.
CREATE TABLE api_sources (id text PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, kind text NOT NULL CHECK (kind IN ('postman', 'address')), name text NOT NULL, address text NOT NULL DEFAULT '', sealed bytea,
  auto boolean NOT NULL DEFAULT false, by_whom text NOT NULL REFERENCES users ON DELETE CASCADE, synced bigint, result jsonb NOT NULL DEFAULT '{}', problem text, created bigint NOT NULL DEFAULT now_ms());
CREATE INDEX api_sources_project ON api_sources (project_id);
