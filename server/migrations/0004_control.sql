-- The control room: whoever runs the server sees and steers all of it.
ALTER TABLE users ADD COLUMN super boolean NOT NULL DEFAULT false, ADD COLUMN paused bigint;
-- The first account belongs to the person who set the server up.
UPDATE users SET super = true WHERE id = (SELECT id FROM users WHERE NOT robot ORDER BY created, id LIMIT 1);
-- A paused project can be read, but nothing in it changes. The text says why, to its people.
ALTER TABLE projects ADD COLUMN paused text;
-- Empty means: use what the server was started with.
CREATE TABLE server_settings (id integer PRIMARY KEY CHECK (id = 1), open_signup boolean, project_mb integer, building boolean NOT NULL DEFAULT true, message text NOT NULL DEFAULT '');
INSERT INTO server_settings (id) VALUES (1);
CREATE TABLE admin_log (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, at bigint NOT NULL DEFAULT now_ms(), actor text NOT NULL, action text NOT NULL, detail text NOT NULL);
CREATE INDEX versions_at ON versions (at);
CREATE INDEX requests_created ON requests (created);
