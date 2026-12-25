-- Every person has one place of their own, and its address is their username.
ALTER TABLE orgs ADD COLUMN person text UNIQUE REFERENCES users ON DELETE CASCADE, ADD COLUMN about text NOT NULL DEFAULT '', ADD COLUMN link text NOT NULL DEFAULT '', ADD COLUMN open boolean NOT NULL DEFAULT false, ADD COLUMN support_until bigint;
-- Someone the server's admin role let in, not a member the team invited. They do not use up a place.
ALTER TABLE org_members ADD COLUMN visitor boolean NOT NULL DEFAULT false;
-- Old addresses keep working after a rename, and nobody else can take them.
CREATE TABLE org_names (slug text PRIMARY KEY, org_id text NOT NULL REFERENCES orgs ON DELETE CASCADE);
WITH n AS (SELECT u.id, u.name, coalesce(nullif(left(trim(both '-' from regexp_replace(lower(u.name), '[^a-z0-9]+', '-', 'g')), 30), ''), 'person') s FROM users u WHERE NOT u.robot),
     made AS (INSERT INTO orgs (id, slug, name, person) SELECT 'p' || substr(md5(n.id || 'space'), 1, 19), CASE WHEN EXISTS (SELECT 1 FROM orgs o WHERE o.slug = n.s) OR (SELECT count(*) FROM n x WHERE x.s = n.s) > 1 OR n.s IN ('org','account','control','login','signup','reset','invite','connect','oauth','mcp','api','assets','about','docs','github','health','get','person') THEN n.s || '-' || substr(md5(n.id), 1, 4) ELSE n.s END, n.name, n.id FROM n RETURNING id, person)
INSERT INTO org_members (org_id, user_id, role) SELECT id, person, 'owner' FROM made;

-- A team of two is free. More people need a licence. The key is signed, so a server can check it without asking anybody.
CREATE TABLE licences (id text PRIMARY KEY, org_id text REFERENCES orgs ON DELETE SET NULL, holder text NOT NULL, seats integer NOT NULL CHECK (seats > 0), issued bigint NOT NULL, expires bigint, key text NOT NULL, ended bigint, price numeric(10,2) NOT NULL DEFAULT 0, note text NOT NULL DEFAULT '', added_by text NOT NULL DEFAULT '');
CREATE INDEX licences_org ON licences (org_id);
-- Asked for in the app, and answered by whoever sells it.
CREATE TABLE licence_orders (id text PRIMARY KEY, org_id text NOT NULL REFERENCES orgs ON DELETE CASCADE, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, seats integer NOT NULL, note text NOT NULL DEFAULT '', at bigint NOT NULL DEFAULT now_ms(), state text NOT NULL DEFAULT 'open' CHECK (state IN ('open','done','declined')), licence text);
CREATE UNIQUE INDEX licence_orders_open ON licence_orders (org_id) WHERE state = 'open';
-- What buyers read about paying, for example a link to a payment page.
ALTER TABLE server_settings ADD COLUMN pay text NOT NULL DEFAULT '';
