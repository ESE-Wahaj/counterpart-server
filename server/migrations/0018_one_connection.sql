-- One connection for all projects of a person, beside the ones made for a single project, and the first steps of each member.
ALTER TABLE tokens DROP CONSTRAINT tokens_kind_check, DROP CONSTRAINT tokens_check,
  ADD CONSTRAINT tokens_kind_check CHECK (kind IN ('cli','device','access','machine','account')),
  ADD CONSTRAINT tokens_check CHECK ((kind IN ('cli','account')) = (project_id IS NULL)),
  -- True: every project of its owner, also later ones. Otherwise only those in token_projects.
  ADD COLUMN every boolean NOT NULL DEFAULT false;
-- For one of these connections: the projects it was given, those it was taken out of, and the tools it may use there.
CREATE TABLE token_projects (token text NOT NULL REFERENCES tokens ON DELETE CASCADE, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, off boolean NOT NULL DEFAULT false, tools text[], PRIMARY KEY (token, project_id));
CREATE INDEX token_projects_project ON token_projects (project_id);
-- Without a project: all of them when projects is empty too, else the ones listed.
ALTER TABLE oauth_codes ALTER COLUMN project_id DROP NOT NULL, ADD COLUMN projects text[];

-- The same rule as base.rs enter(): in the team, and either running it or added to the project.
-- A server admin who was let in to help for a day comes as a person. Their agents stay outside.
CREATE FUNCTION in_project(p text, u text) RETURNS boolean LANGUAGE sql STABLE AS $$
  SELECT EXISTS (SELECT 1 FROM projects x JOIN org_members o ON o.org_id = x.org_id AND o.user_id = u AND NOT o.visitor LEFT JOIN project_members m ON m.project_id = x.id AND m.user_id = u WHERE x.id = p AND (o.role IN ('owner', 'admin') OR m.role IS NOT NULL)) $$;
-- Whether a connection for many projects may be used in this one. An admin can keep them out with mcp.apart.
CREATE FUNCTION token_reaches(t tokens, p text) RETURNS boolean LANGUAGE sql STABLE AS $$
  SELECT t.kind = 'account' AND in_project(p, t.user_id) AND NOT EXISTS (SELECT 1 FROM projects x WHERE x.id = p AND x.mcp->'apart' = 'true')
    AND CASE WHEN t.every THEN NOT EXISTS (SELECT 1 FROM token_projects q WHERE q.token = t.id AND q.project_id = p AND q.off) ELSE EXISTS (SELECT 1 FROM token_projects q WHERE q.token = t.id AND q.project_id = p AND NOT q.off) END $$;

-- When somebody's agent first worked in a project. mcp_calls keeps a week only.
CREATE TABLE first_uses (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, at bigint NOT NULL DEFAULT now_ms(), PRIMARY KEY (project_id, user_id));
INSERT INTO first_uses (project_id, user_id, at) SELECT project_id, user_id, min(at) FROM mcp_calls WHERE ok GROUP BY 1, 2;
INSERT INTO first_uses (project_id, user_id, at) SELECT project_id, user_id, min(coalesce(used, created)) FROM tokens WHERE kind = 'access' AND used IS NOT NULL GROUP BY 1, 2 ON CONFLICT DO NOTHING;

-- An agent wanted a tool that is switched off. The admins see it, and what it wanted to ask is not lost.
CREATE TABLE tool_wishes (id text PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, tool text NOT NULL, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, app text NOT NULL DEFAULT '', args jsonb, at bigint NOT NULL DEFAULT now_ms());
CREATE INDEX tool_wishes_project ON tool_wishes (project_id, at);
