-- Standing answers to "may this person's AI have something built?", so not every request has to wait for a click.
-- owner '' is the project's rule, set by its admins. Otherwise it is one person's rule for what reaches their own computer.
-- who '' covers everyone without a rule of their own.
CREATE TABLE rules (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, owner text NOT NULL, who text NOT NULL, mode text NOT NULL CHECK (mode IN ('auto','ask','never')), reading text NOT NULL DEFAULT 'risky' CHECK (reading IN ('risky','all')), paths text[] NOT NULL DEFAULT '{}', per_day integer NOT NULL DEFAULT 10, until bigint, set_by text NOT NULL, at bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, owner, who));
-- Every time a rule said yes instead of a person.
CREATE TABLE rule_uses (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, who text NOT NULL, at bigint NOT NULL DEFAULT now_ms());
CREATE INDEX rule_uses_who ON rule_uses (project_id, who, at);
ALTER TABLE requests ADD COLUMN auto boolean NOT NULL DEFAULT false;
-- What a person has read in a draft, by path, so it is not asked twice.
ALTER TABLE drafts ADD COLUMN seen jsonb NOT NULL DEFAULT '{}';
-- An invitation can carry what the person works on, and the rule for their AI.
ALTER TABLE invites ADD COLUMN area text NOT NULL DEFAULT '', ADD COLUMN rule jsonb;
-- Which tools agents may use here, and what every agent should know. A connection can be narrowed further.
ALTER TABLE projects ADD COLUMN mcp jsonb NOT NULL DEFAULT '{}', ADD COLUMN created_by text;
ALTER TABLE tokens ADD COLUMN tools text[];
CREATE UNLOGGED TABLE mcp_calls (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, app text NOT NULL, tool text NOT NULL, ok boolean NOT NULL, ms integer NOT NULL, at bigint NOT NULL DEFAULT now_ms());
CREATE INDEX mcp_calls_project ON mcp_calls (project_id, id DESC);
-- With open accounts, one person must not be able to fill the server.
ALTER TABLE server_settings ADD COLUMN projects_each integer;
