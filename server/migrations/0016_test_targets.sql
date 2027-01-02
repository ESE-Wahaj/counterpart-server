-- Where a run tested and which version was live there. place: '' if nobody said. Runs are compared within one lane and one place.
-- cause: why things could not be tested. only_keys: the problems a run was asked to look at again. worked: what it saw working. missed: the team was told that a planned run did not happen.
ALTER TABLE test_runs ADD COLUMN place text NOT NULL DEFAULT '' CHECK (place IN ('','staging','production','preview')), ADD COLUMN target_url text NOT NULL DEFAULT '', ADD COLUMN target_version text NOT NULL DEFAULT '', ADD COLUMN deploy bigint,
  ADD COLUMN cause text NOT NULL DEFAULT '', ADD COLUMN cause_said text NOT NULL DEFAULT '', ADD COLUMN only_keys text[] NOT NULL DEFAULT '{}', ADD COLUMN worked text[] NOT NULL DEFAULT '{}',
  ADD COLUMN also text[] NOT NULL DEFAULT '{}', ADD COLUMN plan text, ADD COLUMN missed boolean NOT NULL DEFAULT false, ADD COLUMN doing jsonb, ADD COLUMN kit integer;
ALTER TABLE test_problems ADD COLUMN cause text NOT NULL DEFAULT '';
-- agents: where agents may start a run without a person. 'code' is a branch or pull request. ready: what the computer said it can do.
ALTER TABLE testers ADD COLUMN agents text[] NOT NULL DEFAULT '{}', ADD COLUMN ready jsonb, ADD COLUMN ready_at bigint;
UPDATE testers SET agents = '{code,staging,preview}' WHERE agents_ask;
-- Which parts of the app a run went through, and as which role.
CREATE TABLE test_areas (project_id text NOT NULL, run integer NOT NULL, area text NOT NULL, role text NOT NULL DEFAULT '', passed integer NOT NULL DEFAULT 0, failed integer NOT NULL DEFAULT 0, blocked integer NOT NULL DEFAULT 0, PRIMARY KEY (project_id, run, area, role), FOREIGN KEY (project_id, run) REFERENCES test_runs ON DELETE CASCADE);
-- Pictures and logs of failures. Kept for 30 days.
CREATE TABLE test_files (id text PRIMARY KEY, project_id text NOT NULL, run integer NOT NULL, problem integer NOT NULL, name text NOT NULL, kind text NOT NULL, size integer NOT NULL, data bytea NOT NULL, at bigint NOT NULL DEFAULT now_ms(), FOREIGN KEY (project_id, run) REFERENCES test_runs ON DELETE CASCADE);
CREATE INDEX test_files_run ON test_files (project_id, run);
CREATE INDEX test_files_at ON test_files (at);
-- Runs that start by themselves: at a time, or after something went live. ask: they still wait for a person.
CREATE TABLE test_plans (id text PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, tester text NOT NULL REFERENCES testers ON DELETE CASCADE, kind text NOT NULL CHECK (kind IN ('time','deploy')), cron text NOT NULL DEFAULT '', tz text NOT NULL DEFAULT 'UTC', place text NOT NULL DEFAULT '', what text NOT NULL DEFAULT '', ask boolean NOT NULL DEFAULT false, next bigint, created_by text NOT NULL REFERENCES users, created bigint NOT NULL DEFAULT now_ms());
CREATE INDEX test_plans_next ON test_plans (next) WHERE next IS NOT NULL;
CREATE INDEX test_plans_project ON test_plans (project_id);
-- Logins for test accounts, locked for one test computer. This server cannot open them.
CREATE TABLE tester_secrets (tester text NOT NULL REFERENCES testers ON DELETE CASCADE, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, name text NOT NULL, value text NOT NULL, set_by text NOT NULL REFERENCES users, at bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (tester, name));
-- The scripts that test computers run. Only a person can switch a version on.
CREATE TABLE test_kits (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, version integer NOT NULL, state text NOT NULL CHECK (state IN ('waiting','on','old','refused')), files jsonb NOT NULL, size integer NOT NULL, data bytea NOT NULL, by_user text NOT NULL REFERENCES users, with_app text, decided_by text REFERENCES users, created bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, version));
CREATE UNIQUE INDEX test_kits_on ON test_kits (project_id) WHERE state = 'on';
-- One GitHub issue for each problem.
CREATE TABLE test_issues (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, place text NOT NULL, key text NOT NULL, issue integer NOT NULL, url text NOT NULL, open boolean NOT NULL DEFAULT true, PRIMARY KEY (project_id, place, key));
-- tests: { files: false, issues: true }. freezes: times when nothing may be released.
ALTER TABLE projects ADD COLUMN tests jsonb NOT NULL DEFAULT '{}', ADD COLUMN freezes jsonb NOT NULL DEFAULT '[]';

-- events: { on, areas, targets, mail, digest: { hour, tz } }
ALTER TABLE alerts ADD COLUMN events jsonb NOT NULL DEFAULT '{}', ADD COLUMN digest_next bigint, ADD COLUMN spiked bigint;
CREATE UNLOGGED TABLE error_minutes (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, minute bigint NOT NULL, n integer NOT NULL DEFAULT 1, PRIMARY KEY (project_id, minute));

-- Numbers that two people must not both take, such as the next migration.
CREATE TABLE reservations (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, kind text NOT NULL, scope text NOT NULL DEFAULT '', n integer NOT NULL, what text NOT NULL DEFAULT '', user_id text NOT NULL REFERENCES users, app text, request integer, at bigint NOT NULL DEFAULT now_ms(), released bigint, PRIMARY KEY (project_id, kind, scope, n));
-- What a piece of work touches besides files: calls such as POST /orders.
ALTER TABLE intents ADD COLUMN routes text[] NOT NULL DEFAULT '{}';
-- after_place: for each request in after, '' for merged, or the place where it must be live. go_to: the state it takes when the waiting ends.
ALTER TABLE requests ADD COLUMN after_place text[] NOT NULL DEFAULT '{}', ADD COLUMN go_to text NOT NULL DEFAULT 'approved';
