-- A computer that tests the project is a member of its own: a robot that may read the memory, and write notes and test results.
ALTER TABLE users ADD COLUMN tester boolean NOT NULL DEFAULT false;
ALTER TABLE tokens DROP CONSTRAINT tokens_kind_check, ADD CONSTRAINT tokens_kind_check CHECK (kind IN ('cli','device','access','machine'));
-- hours: how long it may be silent before the team hears of it, 0 for never. wrote: its last note or result. quiet: when the team was told.
CREATE TABLE testers (id text PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, user_id text NOT NULL UNIQUE REFERENCES users ON DELETE CASCADE, hours integer NOT NULL DEFAULT 26 CHECK (hours BETWEEN 0 AND 720), mail boolean NOT NULL DEFAULT true, agents_ask boolean NOT NULL DEFAULT false, created_by text NOT NULL REFERENCES users, created bigint NOT NULL DEFAULT now_ms(), wrote bigint, quiet bigint);
CREATE INDEX testers_project ON testers (project_id);
ALTER TABLE projects ADD COLUMN next_run integer NOT NULL DEFAULT 1;
-- lane: '' is the main branch, then a branch by its name, or a pull request as #12. Only runs of one lane are compared.
-- partial: only a part of the app was tested, so it says nothing about the rest.
CREATE TABLE test_runs (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, number integer NOT NULL, state text NOT NULL CHECK (state IN ('waiting','asked','running','done','lost','cancelled')), computer text NOT NULL REFERENCES users, app text NOT NULL DEFAULT '',
  branch text NOT NULL DEFAULT '', pull integer, sha text NOT NULL DEFAULT '', lane text NOT NULL DEFAULT '', partial boolean NOT NULL DEFAULT false, what text NOT NULL DEFAULT '', asked_by text REFERENCES users, asked_with text, approved_by text REFERENCES users,
  passed integer NOT NULL DEFAULT 0, failed integer NOT NULL DEFAULT 0, blocked integer NOT NULL DEFAULT 0, summary text NOT NULL DEFAULT '', url text NOT NULL DEFAULT '', said text NOT NULL DEFAULT '',
  created bigint NOT NULL DEFAULT now_ms(), started bigint, finished bigint, due bigint, PRIMARY KEY (project_id, number));
CREATE INDEX test_runs_lane ON test_runs (project_id, lane, finished DESC) WHERE state = 'done';
CREATE INDEX test_runs_open ON test_runs (computer, state) WHERE state IN ('waiting','asked','running');
CREATE TABLE test_problems (project_id text NOT NULL, run integer NOT NULL, place integer NOT NULL, key text NOT NULL, title text NOT NULL, detail text NOT NULL DEFAULT '', area text NOT NULL DEFAULT '', files text[] NOT NULL DEFAULT '{}', blocked boolean NOT NULL DEFAULT false, link text NOT NULL DEFAULT '', note integer, solved bigint, solved_by text REFERENCES users,
  PRIMARY KEY (project_id, run, place), FOREIGN KEY (project_id, run) REFERENCES test_runs ON DELETE CASCADE);
CREATE INDEX test_problems_key ON test_problems (project_id, key);
