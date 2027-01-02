-- The team talks in the project: messages, news for each person, one timeline. And a key can be handed to a person.

CREATE TABLE messages (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, author text NOT NULL REFERENCES users, app text NOT NULL DEFAULT '', body text NOT NULL,
  -- thread: the message it answers. about: what it is about, such as n:4 or r:12. made: what it was turned into.
  thread bigint REFERENCES messages ON DELETE CASCADE, about text, made text, at bigint NOT NULL DEFAULT now_ms(), edited bigint, gone boolean NOT NULL DEFAULT false, words tsvector GENERATED ALWAYS AS (to_tsvector('simple', left(body, 20000))) STORED);
CREATE INDEX messages_project ON messages (project_id, id DESC);
CREATE INDEX messages_thread ON messages (thread, id);
CREATE INDEX messages_about ON messages (project_id, about) WHERE about IS NOT NULL;
CREATE INDEX messages_words ON messages USING gin (words);

-- What somebody said they do. intents keeps only the newest for each computer.
CREATE TABLE doings (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, app text NOT NULL DEFAULT '', ended boolean NOT NULL, what text NOT NULL, at bigint NOT NULL DEFAULT now_ms());
CREATE INDEX doings_project ON doings (project_id, at DESC);
CREATE TABLE looks (project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, place text NOT NULL, at bigint NOT NULL, PRIMARY KEY (project_id, user_id, place));
CREATE INDEX request_events_at ON request_events (project_id, at DESC);
CREATE INDEX audit_project ON audit (project_id, at DESC) WHERE project_id IS NOT NULL;

CREATE TABLE news (id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, project_id text NOT NULL REFERENCES projects ON DELETE CASCADE, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, kind text NOT NULL, about text NOT NULL, title text NOT NULL, actor text, app text NOT NULL DEFAULT '', at bigint NOT NULL DEFAULT now_ms(), seen bigint, mailed bigint, pushed bigint);
CREATE INDEX news_user ON news (user_id, id DESC);
CREATE INDEX news_open ON news (at) WHERE seen IS NULL;
ALTER TABLE users ADD COLUMN news jsonb NOT NULL DEFAULT '{}';
CREATE TABLE push_devices (endpoint text PRIMARY KEY, user_id text NOT NULL REFERENCES users ON DELETE CASCADE, name text NOT NULL DEFAULT '', created bigint NOT NULL DEFAULT now_ms());
CREATE INDEX push_devices_user ON push_devices (user_id);
ALTER TABLE server_settings ADD COLUMN push bytea, ADD COLUMN push_public text;

-- Kinds of requests, and rules that approve only some kinds.
ALTER TABLE requests ADD COLUMN kind text NOT NULL DEFAULT '';
ALTER TABLE rules ADD COLUMN kinds text[] NOT NULL DEFAULT '{}';

-- One piece of news for one person. Asked twice, it is one.
CREATE FUNCTION tell(p text, u text, k text, a text, t text, who text, with_app text) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
  IF u IS NULL OR NOT in_project(p, u) OR EXISTS (SELECT 1 FROM users WHERE id = u AND robot) THEN RETURN; END IF;
  DELETE FROM news WHERE project_id = p AND user_id = u AND kind = k AND about = a AND seen IS NULL AND k NOT IN ('mention', 'reply');
  INSERT INTO news (project_id, user_id, kind, about, title, actor, app) VALUES (p, u, k, a, left(t, 200), who, coalesce(with_app, ''));
  PERFORM pg_notify('counterpart', p || ' news');
END $$;
-- Everybody who can build here, apart from one.
CREATE FUNCTION tell_builders(p text, but text, k text, a text, t text, who text, with_app text) RETURNS void LANGUAGE sql AS $$
  SELECT tell(p, m.user_id, k, a, t, who, with_app) FROM project_members m WHERE m.project_id = p AND m.role <> 'read' AND m.user_id IS DISTINCT FROM but $$;
CREATE FUNCTION settled(p text, a text) RETURNS void LANGUAGE sql AS $$ UPDATE news SET seen = now_ms() WHERE project_id = p AND about = a AND seen IS NULL AND kind IN ('approve', 'question') $$;

CREATE FUNCTION request_news() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE a text := 'r:' || NEW.number; me text := current_setting('counterpart.actor', true); robot boolean; app text;
BEGIN
  IF NEW.imported OR (TG_OP = 'UPDATE' AND NEW.state = OLD.state AND NEW.assignee IS NOT DISTINCT FROM OLD.assignee) THEN RETURN NULL; END IF;
  IF TG_OP = 'UPDATE' THEN PERFORM settled(NEW.project_id, a); END IF;
  -- The parts of a goal are news only when they need a person.
  IF NEW.goal IS NOT NULL AND NEW.state NOT IN ('question', 'review', 'failed') THEN RETURN NULL; END IF;
  SELECT u.robot INTO robot FROM users u WHERE u.id = NEW.assignee;
  IF NEW.state = 'pending' THEN
    IF NEW.assignee IS NULL THEN PERFORM tell_builders(NEW.project_id, NEW.requester, 'approve', a, NEW.title, NEW.requester, '');
    ELSE PERFORM tell(NEW.project_id, CASE WHEN robot THEN NEW.requester ELSE NEW.assignee END, 'approve', a, NEW.title, NEW.requester, ''); END IF;
  ELSIF NEW.state = 'approved' AND TG_OP = 'INSERT' AND NOT coalesce(robot, false) THEN PERFORM tell(NEW.project_id, NEW.assignee, 'asked', a, NEW.title, NEW.requester, '');
  ELSIF NEW.state = 'question' THEN PERFORM tell(NEW.project_id, NEW.requester, 'question', a, NEW.title, NEW.assignee, '');
  ELSIF NEW.state = 'review' THEN PERFORM tell(NEW.project_id, CASE WHEN robot THEN NEW.requester ELSE NEW.assignee END, 'approve', a, NEW.title, NULL, '');
  ELSIF NEW.state = 'proposed' THEN PERFORM tell(NEW.project_id, NEW.requester, 'approve', a, NEW.title, NULL, '');
  ELSIF NEW.state = 'failed' THEN PERFORM tell(NEW.project_id, CASE WHEN robot THEN NEW.requester ELSE NEW.assignee END, 'result', a, NEW.title, NULL, '');
  ELSIF NEW.state IN ('accepted', 'declined', 'rejected') AND NEW.requester IS DISTINCT FROM me THEN PERFORM tell(NEW.project_id, NEW.requester, 'result', a, NEW.title, NEW.assignee, '');
  END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER request_news AFTER INSERT OR UPDATE OF state, assignee ON requests FOR EACH ROW EXECUTE FUNCTION request_news();

CREATE FUNCTION goal_news() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' AND NEW.state = OLD.state THEN RETURN NULL; END IF;
  PERFORM settled(NEW.project_id, 'g:' || NEW.number);
  IF NEW.state IN ('asked', 'ready') THEN PERFORM tell(NEW.project_id, NEW.creator, 'approve', 'g:' || NEW.number, NEW.title, NULL, '');
  ELSIF NEW.state IN ('done', 'failed') THEN PERFORM tell(NEW.project_id, NEW.creator, 'result', 'g:' || NEW.number, NEW.title, NULL, ''); END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER goal_news AFTER INSERT OR UPDATE OF state ON goals FOR EACH ROW EXECUTE FUNCTION goal_news();

CREATE FUNCTION note_news() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE a text := 'n:' || NEW.number;
BEGIN
  IF TG_OP = 'UPDATE' AND NEW.state = OLD.state AND NEW.kind = OLD.kind THEN RETURN NULL; END IF;
  IF NEW.state <> 'proposed' THEN PERFORM settled(NEW.project_id, a); END IF;
  IF NEW.kind = 'decision' AND NEW.state = 'proposed' THEN PERFORM tell_builders(NEW.project_id, NULL, 'approve', a, NEW.title, NEW.author, NEW.app);
  ELSIF NEW.kind = 'handoff' THEN PERFORM tell_builders(NEW.project_id, NEW.author, 'handoff', a, NEW.title, NEW.author, NEW.app); END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER note_news AFTER INSERT OR UPDATE OF state, kind ON notes FOR EACH ROW EXECUTE FUNCTION note_news();
CREATE FUNCTION proposal_news() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'DELETE' THEN PERFORM settled(OLD.project_id, 'n:' || OLD.note); ELSE PERFORM tell_builders(NEW.project_id, NULL, 'approve', 'n:' || NEW.note, NEW.title, NEW.author, NEW.app); END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER proposal_news AFTER INSERT OR UPDATE OR DELETE ON note_proposals FOR EACH ROW EXECUTE FUNCTION proposal_news();

CREATE FUNCTION test_news() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE a text := 't:' || NEW.number; t text := CASE WHEN NEW.pull IS NOT NULL THEN 'Pull request #' || NEW.pull WHEN NEW.branch <> '' THEN NEW.branch ELSE 'Main branch' END;
BEGIN
  IF TG_OP = 'UPDATE' AND NEW.state = OLD.state THEN RETURN NULL; END IF;
  PERFORM settled(NEW.project_id, a);
  IF NEW.state = 'waiting' THEN PERFORM tell_builders(NEW.project_id, NULL, 'approve', a, t, NEW.asked_by, NEW.asked_with);
  ELSIF NEW.state IN ('done', 'lost') AND NEW.asked_by IS NOT NULL THEN PERFORM tell(NEW.project_id, NEW.asked_by, 'result', a, t, NEW.computer, ''); END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER test_news AFTER INSERT OR UPDATE OF state ON test_runs FOR EACH ROW EXECUTE FUNCTION test_news();

-- The admins hear of a tool that is missing in the app too. Their email about it is sent by mcp.rs.
CREATE FUNCTION wish_news() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  PERFORM tell(NEW.project_id, x.u, 'tool', 'x:tools', replace(NEW.tool, '_', ' '), NEW.user_id, NEW.app) FROM (SELECT o.user_id u FROM org_members o JOIN projects p ON p.org_id = o.org_id WHERE p.id = NEW.project_id AND o.role IN ('owner', 'admin') UNION SELECT m.user_id FROM project_members m WHERE m.project_id = NEW.project_id AND m.role = 'admin') x;
  RETURN NULL;
END $$;
CREATE TRIGGER wish_news AFTER INSERT ON tool_wishes FOR EACH ROW EXECUTE FUNCTION wish_news();

-- Secrets for a person: what for, until when, how often, for all their computers, or to be opened once.
-- 'browser' is a key that one browser made and keeps. It opens nothing but copies of secrets locked for it.
ALTER TABLE tokens DROP CONSTRAINT tokens_kind_check, ADD CONSTRAINT tokens_kind_check CHECK (kind IN ('cli','device','access','machine','account','browser'));
ALTER TABLE secrets ADD COLUMN purpose text NOT NULL DEFAULT '', ADD COLUMN remind_days integer, ADD COLUMN reminded bigint;
ALTER TABLE grants DROP CONSTRAINT grants_state_check, ADD CONSTRAINT grants_state_check CHECK (state IN ('asked','granted','opened')),
  ADD COLUMN at bigint NOT NULL DEFAULT now_ms(), ADD COLUMN until bigint, ADD COLUMN uses integer, ADD COLUMN every boolean NOT NULL DEFAULT false, ADD COLUMN once boolean NOT NULL DEFAULT false, ADD COLUMN opened bigint, ADD COLUMN opened_on text, ADD COLUMN used bigint;
CREATE FUNCTION grant_news() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE o text;
BEGIN
  IF TG_OP = 'UPDATE' AND NEW.state = OLD.state THEN RETURN NULL; END IF;
  SELECT owner INTO o FROM secrets WHERE project_id = NEW.project_id AND name = NEW.name;
  IF o = NEW.user_id THEN RETURN NULL; END IF;
  -- Their owner put in a new value. That is no question from anybody.
  IF NEW.state = 'asked' AND current_setting('counterpart.actor', true) = o THEN RETURN NULL; END IF;
  IF NEW.state = 'asked' THEN PERFORM tell(NEW.project_id, o, 'approve', 's:' || NEW.name, NEW.name, NEW.user_id, '');
  ELSIF NEW.state = 'granted' THEN PERFORM settled(NEW.project_id, 's:' || NEW.name); PERFORM tell(NEW.project_id, NEW.user_id, 'secret', 's:' || NEW.name, NEW.name, o, '');
  ELSE PERFORM tell(NEW.project_id, o, 'opened', 's:' || NEW.name, NEW.name, NEW.user_id, ''); END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER grant_news AFTER INSERT OR UPDATE OF state ON grants FOR EACH ROW EXECUTE FUNCTION grant_news();
