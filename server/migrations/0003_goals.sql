-- A goal is something too big for one change. An AI plans its parts, a person approves the plan, and the parts are built in order.
CREATE TABLE goals (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, number integer NOT NULL, title text NOT NULL, need text NOT NULL, creator text NOT NULL REFERENCES users, state text NOT NULL CHECK (state IN ('asked','planning','ready','running','done','failed','cancelled')), plan jsonb, deliver text NOT NULL DEFAULT 'share', detail text NOT NULL DEFAULT '', attempt text, lease bigint, spent real NOT NULL DEFAULT 0, created bigint NOT NULL DEFAULT now_ms(), updated bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, number));
CREATE INDEX goals_lease ON goals (lease) WHERE state = 'planning';
ALTER TABLE projects ADD COLUMN next_goal integer NOT NULL DEFAULT 1;
-- A part waits until the requests in `after` are finished.
ALTER TABLE requests ADD COLUMN goal integer, ADD COLUMN part integer, ADD COLUMN after integer[] NOT NULL DEFAULT '{}', ADD COLUMN spent real NOT NULL DEFAULT 0;
CREATE INDEX requests_goal ON requests (project_id, goal) WHERE goal IS NOT NULL;
-- What the agent learned while building. It becomes notes once the work is in the project.
ALTER TABLE drafts ADD COLUMN learned jsonb NOT NULL DEFAULT '[]';
-- What an agent is doing right now. Only interesting while it happens, so it may be lost in a crash.
CREATE UNLOGGED TABLE live (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, kind text NOT NULL, number integer NOT NULL, steps jsonb NOT NULL, at bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, kind, number));
-- The newest version when someone last said this note is right. Later changes to files it links to may have made it wrong.
ALTER TABLE notes ADD COLUMN fresh integer NOT NULL DEFAULT 0;
UPDATE notes n SET fresh = coalesce((SELECT head FROM projects p WHERE p.id = n.project_id), 0);
ALTER TABLE agents ADD COLUMN parallel integer NOT NULL DEFAULT 2, ADD COLUMN box text NOT NULL DEFAULT '';
