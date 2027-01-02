-- A team's own AI agents: keys for language models, agents with a role, and what they did. The keys are locked with SERVER_KEY.
ALTER TABLE tokens DROP CONSTRAINT tokens_kind_check, ADD CONSTRAINT tokens_kind_check CHECK (kind IN ('cli','device','access','machine','account','browser','crew'));
CREATE TABLE llm_keys (id text PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, name text NOT NULL, provider text NOT NULL, url text NOT NULL, sealed bytea NOT NULL, tail text NOT NULL DEFAULT '', by_whom text REFERENCES users ON DELETE SET NULL, created bigint NOT NULL DEFAULT now_ms(), UNIQUE (project_id, name));
CREATE TABLE crew (id text PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, name text NOT NULL, job text NOT NULL, prompt text NOT NULL DEFAULT '', key_id text REFERENCES llm_keys ON DELETE SET NULL, model text NOT NULL, effort text NOT NULL DEFAULT '', tools text[] NOT NULL DEFAULT '{}',
  leads boolean NOT NULL DEFAULT false, helpers text[] NOT NULL DEFAULT '{}', steps integer NOT NULL DEFAULT 30, budget bigint NOT NULL DEFAULT 400000, open boolean NOT NULL DEFAULT false, by_whom text REFERENCES users ON DELETE SET NULL, updated bigint NOT NULL DEFAULT now_ms());
CREATE UNIQUE INDEX crew_name ON crew (project_id, lower(name));
-- messages is the conversation as the model's maker wants it back. It is emptied after a month.
CREATE TABLE crew_runs (id bigserial PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, crew_id text REFERENCES crew ON DELETE SET NULL, name text NOT NULL, root bigint REFERENCES crew_runs ON DELETE CASCADE, by_whom text NOT NULL REFERENCES users ON DELETE CASCADE, app text NOT NULL DEFAULT '', task text NOT NULL,
  state text NOT NULL DEFAULT 'running' CHECK (state IN ('running','waiting','done','failed','stopped')), answer text NOT NULL DEFAULT '', error text NOT NULL DEFAULT '', question text NOT NULL DEFAULT '', format text NOT NULL, model text NOT NULL, system text NOT NULL, messages text NOT NULL DEFAULT '[]', pending text NOT NULL DEFAULT '',
  tokens_in bigint NOT NULL DEFAULT 0, tokens_out bigint NOT NULL DEFAULT 0, spent bigint NOT NULL DEFAULT 0, turn integer NOT NULL DEFAULT 1, beat bigint NOT NULL DEFAULT now_ms(), at bigint NOT NULL DEFAULT now_ms(), ended bigint);
CREATE INDEX crew_runs_new ON crew_runs (project_id, id DESC);
CREATE INDEX crew_runs_root ON crew_runs (root);
CREATE INDEX crew_runs_going ON crew_runs (beat) WHERE state = 'running';
CREATE TABLE crew_steps (id bigserial PRIMARY KEY, run bigint NOT NULL REFERENCES crew_runs ON DELETE CASCADE, kind text NOT NULL, what text NOT NULL, detail text NOT NULL DEFAULT '', ok boolean NOT NULL DEFAULT true, child bigint, at bigint NOT NULL DEFAULT now_ms());
CREATE INDEX crew_steps_run ON crew_steps (run, id);
