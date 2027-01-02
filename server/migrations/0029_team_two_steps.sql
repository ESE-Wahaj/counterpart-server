-- A team can ask everyone in it for two-step sign-in. Who has it off is kept out of the team, with their computers, until it is on.
ALTER TABLE orgs ADD COLUMN two_steps boolean NOT NULL DEFAULT false;
CREATE FUNCTION held_out(org text, who text) RETURNS boolean LANGUAGE sql STABLE AS $$
  SELECT EXISTS (SELECT 1 FROM orgs o WHERE o.id = org AND o.two_steps) AND NOT EXISTS (SELECT 1 FROM second_steps s WHERE s.user_id = who AND s.since IS NOT NULL) AND NOT EXISTS (SELECT 1 FROM users u WHERE u.id = who AND u.robot) $$;
CREATE OR REPLACE FUNCTION in_project(p text, u text) RETURNS boolean LANGUAGE sql STABLE AS $$
  SELECT EXISTS (SELECT 1 FROM projects x JOIN org_members o ON o.org_id = x.org_id AND o.user_id = u AND NOT o.visitor LEFT JOIN project_members m ON m.project_id = x.id AND m.user_id = u WHERE x.id = p AND (o.role IN ('owner', 'admin') OR m.role IS NOT NULL) AND NOT held_out(x.org_id, u)) $$;
