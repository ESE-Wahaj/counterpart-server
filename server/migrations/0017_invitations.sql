-- One open invitation for each person and place. Sending it again makes a new link and ends the old one.
ALTER TABLE invites ADD COLUMN renewed bigint, ADD COLUMN mailed bigint, ADD COLUMN mails integer NOT NULL DEFAULT 0, ADD COLUMN declined bigint,
  -- Fingerprints of links that a newer one replaced, only to say so to whoever opens them.
  ADD COLUMN old text[] NOT NULL DEFAULT '{}';
-- An invitation for one address was always meant for one person. Of several to the same place, the newest stays.
UPDATE invites SET uses = 1 WHERE email IS NOT NULL AND uses > 1;
DELETE FROM invites a USING invites b WHERE a.email IS NOT NULL AND b.email IS NOT NULL AND a.org_id = b.org_id AND a.project_id IS NOT DISTINCT FROM b.project_id AND mailbox(a.email) = mailbox(b.email) AND (a.uses > 0, a.created, a.id) < (b.uses > 0, b.created, b.id);
CREATE UNIQUE INDEX invites_person ON invites (org_id, coalesce(project_id, ''), mailbox(email)) WHERE email IS NOT NULL;
CREATE INDEX invites_mailbox ON invites (mailbox(email)) WHERE email IS NOT NULL;
-- The one place that knows whether an invitation still counts. It ends when the person who made it could not make it any more.
CREATE FUNCTION invite_state(i invites) RETURNS text LANGUAGE sql STABLE AS $$ SELECT CASE
  WHEN i.uses < 1 THEN 'used' WHEN i.declined IS NOT NULL THEN 'declined' WHEN i.expires <= now_ms() THEN 'expired'
  WHEN NOT EXISTS (SELECT 1 FROM users u JOIN org_members m ON m.user_id = u.id AND m.org_id = i.org_id WHERE u.id = i.created_by AND u.paused IS NULL
    AND (m.role IN ('owner', 'admin') OR (i.project_id IS NOT NULL AND i.org_role = 'member' AND EXISTS (SELECT 1 FROM project_members p WHERE p.project_id = i.project_id AND p.user_id = u.id AND p.role = 'admin')))) THEN 'stopped'
  ELSE 'open' END $$;
